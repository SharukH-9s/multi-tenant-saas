//! Security tests: RAG context, citations, usage records, and logs never cross
//! tenant boundaries or leak sensitive text (Phase 6, design §12.4, §14, ADR-009).

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use common_auth::{TenantContext, TenantRole};
use common_database::begin_tenant_tx;
use common_messaging::IngestionEvent;
use http_body_util::BodyExt;
use serde_json::json;
use tenant_saas::{
    ai::{
        LlmCompletion, LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage,
    },
    domain::rag::NO_CONTEXT_ANSWER,
    services::ingestion_service::{self, IngestionDeps, ProcessOutcome},
};
use test_support::{captured_logs, TestApp};
use tokio::sync::mpsc;
use uuid::Uuid;

/// Spy LLM that records every request and counts calls.
struct SpyLlm {
    answer: String,
    calls: AtomicUsize,
    requests: Mutex<Vec<LlmRequest>>,
}

impl SpyLlm {
    fn new(answer: impl Into<String>) -> Arc<Self> {
        Arc::new(Self {
            answer: answer.into(),
            calls: AtomicUsize::new(0),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

struct MpscStream(mpsc::Receiver<Result<LlmStreamEvent, LlmError>>);

impl futures_util::Stream for MpscStream {
    type Item = Result<LlmStreamEvent, LlmError>;
    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

#[async_trait]
impl LlmProvider for SpyLlm {
    fn provider_name(&self) -> &'static str {
        "spy"
    }
    fn model(&self) -> &str {
        "spy-model"
    }
    async fn complete(&self, req: &LlmRequest) -> Result<LlmCompletion, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(req.clone());
        Ok(LlmCompletion {
            text: self.answer.clone(),
            finish_reason: "stop".into(),
            usage: Some(LlmUsage {
                input_tokens: 40,
                output_tokens: 10,
            }),
        })
    }
    async fn stream(&self, req: &LlmRequest) -> Result<LlmTokenStream, LlmError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.requests.lock().unwrap().push(req.clone());
        let ans = self.answer.clone();
        let (tx, rx) = mpsc::channel(8);
        tokio::spawn(async move {
            let _ = tx.send(Ok(LlmStreamEvent::Delta(ans))).await;
            let _ = tx
                .send(Ok(LlmStreamEvent::Usage(LlmUsage {
                    input_tokens: 40,
                    output_tokens: 10,
                })))
                .await;
            let _ = tx
                .send(Ok(LlmStreamEvent::Done {
                    finish_reason: "stop".into(),
                }))
                .await;
        });
        Ok(Box::pin(MpscStream(rx)))
    }
}

struct TenantFixture {
    id: Uuid,
    user_id: Uuid,
    token: String,
    document_id: Uuid,
}

async fn ingest_for_tenant(app: &TestApp, tenant_id: Uuid, token: &str, content: &[u8]) -> Uuid {
    let (status, body) = app
        .upload_file(
            tenant_id,
            token,
            "secret.txt",
            content,
            Some("Confidential"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let doc_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();

    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
    let deps = IngestionDeps::new(app.state.clone(), format!("sec-rag-{}", Uuid::new_v4()));
    let out =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(matches!(out, ProcessOutcome::Succeeded { .. }), "{out:?}");
    doc_id
}

async fn tenant_with_doc(app: &TestApp, content: &[u8]) -> TenantFixture {
    let session = app.create_session().await;
    let id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let document_id = ingest_for_tenant(app, id, &session.access_token, content).await;
    TenantFixture {
        id,
        user_id: session.user_id,
        token: session.access_token,
        document_id,
    }
}

async fn drop_schema(app: &TestApp, schema_name: &str) {
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(app.owner())
    .await
    .expect("drop dedicated schema");
}

#[tokio::test]
async fn cross_tenant_rag_shared_schema_never_leaks_context_or_calls_llm() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let spy = SpyLlm::new("Answer [S1].");
    let state = base.state.clone().with_llm(spy.clone());
    let app = base.with_state(state);

    let secret = format!("zqsecret{}", Uuid::new_v4().simple());
    let tenant_a =
        tenant_with_doc(&app, format!("Top secret launch code {secret}.").as_bytes()).await;

    // Empty Tenant B asks about Tenant A's secret (both ask and stream, with and without foreign doc_id).
    let session_b = app.create_session().await;
    let tenant_b = app
        .seed_membership(session_b.user_id, "owner", "active")
        .await;

    for payload in [
        json!({ "question": secret }),
        json!({ "question": secret, "document_ids": [tenant_a.document_id] }),
    ] {
        let (status, body) = app
            .request(
                Method::POST,
                &format!("/api/v1/tenants/{tenant_b}/rag/ask"),
                Some(payload.clone()),
                Some(&session_b.access_token),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["finish_reason"], "no_context");
        assert_eq!(body["answer"], NO_CONTEXT_ANSWER);
        assert_eq!(body["citations"], json!([]));
        assert!(!body.to_string().contains(&secret));

        let resp = app
            .request_response(
                Method::POST,
                &format!("/api/v1/tenants/{tenant_b}/rag/ask/stream"),
                Some(payload),
                Some(&session_b.access_token),
            )
            .await;
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.contains(r#""finish_reason":"no_context""#), "{text}");
        assert!(!text.contains(&secret));
    }
    assert_eq!(
        spy.calls(),
        0,
        "LLM must never be invoked for cross-tenant zero-context queries"
    );

    // Tenant B calling Tenant A's path returns identical 404 to an unknown tenant UUID.
    let (s_a, err_a) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{}/rag/ask", tenant_a.id),
            Some(json!({ "question": secret })),
            Some(&session_b.access_token),
        )
        .await;
    let (s_rand, err_rand) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{}/rag/ask", Uuid::new_v4()),
            Some(json!({ "question": secret })),
            Some(&session_b.access_token),
        )
        .await;
    assert_eq!(s_a, StatusCode::NOT_FOUND);
    assert_eq!(s_rand, StatusCode::NOT_FOUND);
    assert_eq!(err_a["error"]["code"], err_rand["error"]["code"]);
    assert_eq!(err_a["error"]["message"], err_rand["error"]["message"]);
}

#[tokio::test]
async fn cross_tenant_rag_dedicated_schema_never_leaks() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let spy = SpyLlm::new("Answer [S1].");
    let state = base.state.clone().with_llm(spy.clone());
    let app = base.with_state(state);

    // Tenant A on dedicated Option B.1 schema.
    let sess_a = app.create_session().await;
    let tenant_a = app.seed_membership(sess_a.user_id, "owner", "active").await;
    let schema_a = format!("tenant_{}", tenant_a.simple());
    tenant_saas::services::promotion_service::promote_tenant(
        app.owner(),
        tenant_a,
        &schema_a,
        &tenant_saas::services::promotion_service::PromotionOptions::default(),
    )
    .await
    .expect("promote A");

    let secret = format!("dedsecret{}", Uuid::new_v4().simple());
    let doc_a = ingest_for_tenant(
        &app,
        tenant_a,
        &sess_a.access_token,
        format!("Dedicated schema secret {secret}.").as_bytes(),
    )
    .await;

    // Tenant B (shared) and Tenant C (also dedicated) must never see A's chunks.
    let sess_b = app.create_session().await;
    let tenant_b = app.seed_membership(sess_b.user_id, "owner", "active").await;

    let sess_c = app.create_session().await;
    let tenant_c = app.seed_membership(sess_c.user_id, "owner", "active").await;
    let schema_c = format!("tenant_{}", tenant_c.simple());
    tenant_saas::services::promotion_service::promote_tenant(
        app.owner(),
        tenant_c,
        &schema_c,
        &tenant_saas::services::promotion_service::PromotionOptions::default(),
    )
    .await
    .expect("promote C");

    for (tid, tok) in [
        (tenant_b, sess_b.access_token.as_str()),
        (tenant_c, sess_c.access_token.as_str()),
    ] {
        let (status, body) = app
            .request(
                Method::POST,
                &format!("/api/v1/tenants/{tid}/rag/ask"),
                Some(json!({ "question": secret, "document_ids": [doc_a] })),
                Some(tok),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["finish_reason"], "no_context");
        assert!(!body.to_string().contains(&secret));
    }
    assert_eq!(spy.calls(), 0);

    // Sanity check: Tenant A itself CAN answer using its dedicated schema.
    let (status, own) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/rag/ask"),
            Some(json!({ "question": secret })),
            Some(&sess_a.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    assert_eq!(own["finish_reason"], "stop");
    assert_eq!(own["citations"][0]["document_id"], doc_a.to_string());
    assert_eq!(spy.calls(), 1);

    drop_schema(&app, &schema_a).await;
    drop_schema(&app, &schema_c).await;
}

#[tokio::test]
async fn cross_tenant_usage_isolated_over_http_and_rls() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let a = tenant_with_doc(&app, b"Tenant A billing architecture overview.").await;
    let b = tenant_with_doc(&app, b"Tenant B customer handbook.").await;

    // Tenant A runs a RAG query so it has a usage_records row.
    let (s, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{}/rag/ask", a.id),
            Some(json!({ "question": "billing architecture" })),
            Some(&a.token),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    // 1. Tenant B HTTP GET /usage sees only its own ingestion_embed (1), never Tenant A's rag_ask.
    let (s, body_b) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{}/usage", b.id),
            None,
            Some(&b.token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body_b}");
    assert_eq!(body_b["total_requests"], 1);
    let by_model_b = body_b["by_model"].as_array().unwrap();
    assert_eq!(by_model_b.len(), 1);
    assert_eq!(by_model_b[0]["provider"], "fake");

    // 2. Tenant B calling Tenant A's /usage returns 404.
    let (s, _) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{}/usage", a.id),
            None,
            Some(&b.token),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // 3. Direct SQL under app_runtime scoped to Tenant B cannot read or insert Tenant A's rows.
    let ctx_b = TenantContext::from_verified_membership(b.id, b.user_id, TenantRole::Owner);
    let mut tx = begin_tenant_tx(&app.runtime_pool, &ctx_b).await.unwrap();

    let leaked: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM usage_records WHERE tenant_id = $1")
        .bind(a.id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert!(
        leaked.is_empty(),
        "RLS must hide Tenant A usage_records from Tenant B"
    );

    let bad_insert = sqlx::query(
        "INSERT INTO usage_records \
            (tenant_id, actor_user_id, request_id, operation, provider, model, \
             prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, \
             estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, 'forged', 'rag_ask', 'fake', 'gpt-4o-mini', 'rag-v1', \
                 'succeeded', 1, 1, 1, 0, 1)",
    )
    .bind(a.id)
    .bind(b.user_id)
    .execute(&mut *tx)
    .await;
    assert!(
        bad_insert.is_err(),
        "RLS WITH CHECK must reject inserting usage_records for a foreign tenant"
    );
    let _ = tx.rollback().await;

    // 4. Direct SQL with NO GUC set on app_runtime fails closed (0 rows for Tenant A).
    let no_guc: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM usage_records WHERE tenant_id = $1")
        .bind(a.id)
        .fetch_all(&app.runtime_pool)
        .await
        .unwrap();
    assert!(
        no_guc.is_empty(),
        "usage_records with no GUC must return 0 rows"
    );
}

#[tokio::test]
async fn rag_logs_never_leak_question_chunk_content_or_answer() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let q_marker = format!("QSECRET_{}", Uuid::new_v4().simple());
    let chunk_marker = format!("CHUNKSECRET_{}", Uuid::new_v4().simple());
    let answer_marker = format!("ANSSECRET_{}", Uuid::new_v4().simple());

    let spy = SpyLlm::new(format!("Confidential {answer_marker} [S1]."));
    let state = base.state.clone().with_llm(spy);
    let app = base.with_state(state);

    let t = tenant_with_doc(
        &app,
        format!("Internal memo containing {chunk_marker} policy.").as_bytes(),
    )
    .await;

    // Run both non-streaming and streaming RAG paths.
    let (s, ask_body) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{}/rag/ask", t.id),
            Some(json!({ "question": format!("Explain {q_marker} and {chunk_marker}") })),
            Some(&t.token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{ask_body}");
    let ask_req_id = ask_body["request_id"].as_str().unwrap().to_owned();

    let resp = app
        .request_response(
            Method::POST,
            &format!("/api/v1/tenants/{}/rag/ask/stream", t.id),
            Some(json!({ "question": format!("Stream {q_marker} and {chunk_marker}") })),
            Some(&t.token),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let _ = resp.into_body().collect().await.unwrap();

    // Wait for stream producer slot release so its completion log is emitted.
    let _permits = app
        .state
        .rag_stream_slots
        .acquire_many(app.state.config.rag.max_concurrent_streams as u32)
        .await
        .unwrap();

    let logs = captured_logs();
    assert!(
        logs.contains(&ask_req_id),
        "safe telemetry (request_id) should be logged"
    );
    assert!(
        !logs.contains(&q_marker),
        "raw user question must NEVER appear in logs"
    );
    assert!(
        !logs.contains(&chunk_marker),
        "raw chunk content must NEVER appear in logs"
    );
    assert!(
        !logs.contains(&answer_marker),
        "raw LLM answer must NEVER appear in logs"
    );
}

#[tokio::test]
async fn conversations_enforce_dual_tenant_and_user_rls_isolation() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    // Seed User A (owner) and User B (admin) in the SAME Tenant 1, plus User C in Tenant 2.
    let session_a = app.create_session().await;
    let session_b = app.create_session().await;
    let session_c = app.create_session().await;

    let tenant_1 = app
        .seed_membership(session_a.user_id, "owner", "active")
        .await;
    // Add User B to Tenant 1 using the scoped test helper.
    app.add_member(tenant_1, session_b.user_id, "admin", "active")
        .await;

    let tenant_2 = app
        .seed_membership(session_c.user_id, "owner", "active")
        .await;

    // User A creates a private conversation in Tenant 1.
    let (st, created) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_1}/conversations"),
            Some(json!({ "title": "Private strategy thread" })),
            Some(&session_a.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let conv_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();

    // 1. Cross-user isolation within the SAME Tenant 1: User B gets 404 on GET/PATCH/DELETE/ask/ask_stream,
    //    and sees empty list on GET /conversations.
    let (st, list_b) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_1}/conversations"),
            None,
            Some(&session_b.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert!(list_b["items"].as_array().unwrap().is_empty());

    for (method, path, body) in [
        (
            Method::GET,
            format!("/api/v1/tenants/{tenant_1}/conversations/{conv_id}"),
            None,
        ),
        (
            Method::PATCH,
            format!("/api/v1/tenants/{tenant_1}/conversations/{conv_id}"),
            Some(json!({ "title": "Hijacked" })),
        ),
        (
            Method::DELETE,
            format!("/api/v1/tenants/{tenant_1}/conversations/{conv_id}"),
            None,
        ),
        (
            Method::POST,
            format!("/api/v1/tenants/{tenant_1}/rag/ask"),
            Some(json!({ "question": "Read thread", "conversation_id": conv_id })),
        ),
    ] {
        let (st, _) = app
            .request(method, &path, body, Some(&session_b.access_token))
            .await;
        assert_eq!(
            st,
            StatusCode::NOT_FOUND,
            "same-tenant User B must get 404 for {path}"
        );
    }

    let resp_stream = app
        .request_response(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_1}/rag/ask/stream"),
            Some(json!({ "question": "Stream foreign thread", "conversation_id": conv_id })),
            Some(&session_b.access_token),
        )
        .await;
    assert_eq!(resp_stream.status(), StatusCode::NOT_FOUND);

    // 2. Cross-tenant isolation: User C in Tenant 2 gets 404 for User A's conversation.
    let (st, _) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_2}/conversations/{conv_id}"),
            None,
            Some(&session_c.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 3. Raw SQL RLS check on app_runtime: no GUC -> 0 rows; Tenant 1 + User B GUC -> 0 rows.
    let no_guc: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM conversations WHERE id = $1")
        .bind(conv_id)
        .fetch_all(&app.runtime_pool)
        .await
        .unwrap();
    assert!(no_guc.is_empty());

    let ctx_b =
        TenantContext::from_verified_membership(tenant_1, session_b.user_id, TenantRole::Admin);
    let mut tx_b = begin_tenant_tx(&app.runtime_pool, &ctx_b).await.unwrap();
    let rls_b: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM conversations WHERE id = $1")
        .bind(conv_id)
        .fetch_all(&mut *tx_b)
        .await
        .unwrap();
    assert!(
        rls_b.is_empty(),
        "PostgreSQL RLS must conceal User A's conversation from User B"
    );
    tx_b.rollback().await.unwrap();
}
