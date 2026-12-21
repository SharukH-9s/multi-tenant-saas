//! Phase 7 integration tests for per-tenant rate limiting, conservative Redis
//! fallback, per-tenant SSE stream concurrency caps, and tenant storage/AI quotas
//! (ADR-010 H1–H3).

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use tenant_saas::ai::LlmStreamEvent;
use test_support::{TestApp, TestAppOptions};
use tokio::sync::Notify;

use crate::rag_support::{ingest_doc, ScriptedLlm, StreamStep};

async fn redis_is_live() -> bool {
    let url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string());
    let Ok(client) = redis::Client::open(url) else {
        return false;
    };
    matches!(
        tokio::time::timeout(
            Duration::from_millis(300),
            client.get_multiplexed_async_connection(),
        )
        .await,
        Ok(Ok(_))
    )
}

#[tokio::test]
async fn tenant_search_rate_limit_isolates_tenants_and_sets_headers() {
    if !redis_is_live().await {
        eprintln!("skipping: Redis is not reachable");
        return;
    }
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        tenant_search_rpm: Some(2),
        tenant_rl_window_secs: Some(60),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let session = app.create_session().await;
    let tenant_a = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let path_a = format!("/api/v1/tenants/{tenant_a}/search");
    let path_b = format!("/api/v1/tenants/{tenant_b}/search");
    let query = json!({ "query": "isolation check" });

    // Tenant A uses its 2 allowed tokens and receives X-RateLimit-* headers.
    let (status1, _, headers1) = app
        .request_full(
            Method::POST,
            &path_a,
            Some(query.clone()),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status1, StatusCode::OK);
    assert_eq!(headers1.get("x-ratelimit-limit").unwrap(), "2");
    assert_eq!(headers1.get("x-ratelimit-remaining").unwrap(), "1");
    assert!(headers1.get("x-ratelimit-reset").is_some());

    let (status2, _, headers2) = app
        .request_full(
            Method::POST,
            &path_a,
            Some(query.clone()),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status2, StatusCode::OK);
    assert_eq!(headers2.get("x-ratelimit-remaining").unwrap(), "0");

    // 3rd request for Tenant A -> 429 RATE_LIMITED with Retry-After + X-RateLimit-*.
    let (status3, body3, headers3) = app
        .request_full(
            Method::POST,
            &path_a,
            Some(query.clone()),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status3, StatusCode::TOO_MANY_REQUESTS, "{body3}");
    assert_eq!(body3["error"]["code"], "RATE_LIMITED");
    assert!(body3["error"]["request_id"].is_string());
    assert!(headers3.get("retry-after").is_some());
    assert_eq!(headers3.get("x-ratelimit-limit").unwrap(), "2");
    assert_eq!(headers3.get("x-ratelimit-remaining").unwrap(), "0");

    // Tenant B is completely unaffected!
    let (status_b, body_b, headers_b) = app
        .request_full(
            Method::POST,
            &path_b,
            Some(query),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status_b, StatusCode::OK, "{body_b}");
    assert_eq!(headers_b.get("x-ratelimit-limit").unwrap(), "2");
    assert_eq!(headers_b.get("x-ratelimit-remaining").unwrap(), "1");
}

#[tokio::test]
async fn pro_plan_receives_scaled_rate_limit_capacity() {
    if !redis_is_live().await {
        eprintln!("skipping: Redis is not reachable");
        return;
    }
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        tenant_search_rpm: Some(2),
        tenant_rl_window_secs: Some(60),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let session = app.create_session().await;
    let tenant_pro = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    app.set_tenant_plan(tenant_pro, "pro").await;

    let path = format!("/api/v1/tenants/{tenant_pro}/search");
    let (status, _, headers) = app
        .request_full(
            Method::POST,
            &path,
            Some(json!({ "query": "pro plan test" })),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status, StatusCode::OK);
    // Base 2 * default pro multiplier 5 = 10.
    assert_eq!(headers.get("x-ratelimit-limit").unwrap(), "10");
    assert_eq!(headers.get("x-ratelimit-remaining").unwrap(), "9");
}

#[tokio::test]
async fn dead_redis_switches_tenant_routes_to_conservative_local_fallback_while_auth_stays_open() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        redis_url: Some("redis://127.0.0.1:1".into()),
        tenant_rag_rpm: Some(8), // 25% local fallback = 2 RPM
        tenant_local_fallback_pct: Some(25),
        tenant_rl_window_secs: Some(60),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    // Auth remains fail-open even when Redis is dead.
    let session = app.create_session().await;
    let tenant_a = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let path_a = format!("/api/v1/tenants/{tenant_a}/rag/ask");
    let path_b = format!("/api/v1/tenants/{tenant_b}/rag/ask");
    let req = json!({ "question": "Does local fallback work?" });

    // First 2 requests for Tenant A succeed with degraded limit = 2.
    for expected_rem in ["1", "0"] {
        let (status, body, headers) = app
            .request_full(
                Method::POST,
                &path_a,
                Some(req.clone()),
                Some(&session.access_token),
                Some(&app.client_ip),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(headers.get("x-ratelimit-limit").unwrap(), "2");
        assert_eq!(headers.get("x-ratelimit-remaining").unwrap(), expected_rem);
    }

    // 3rd request for Tenant A is blocked by the in-process 25% fallback limiter.
    let (status3, body3, headers3) = app
        .request_full(
            Method::POST,
            &path_a,
            Some(req.clone()),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status3, StatusCode::TOO_MANY_REQUESTS, "{body3}");
    assert_eq!(body3["error"]["code"], "RATE_LIMITED");
    assert!(headers3.get("retry-after").is_some());

    // Tenant B still has its own independent local fallback bucket.
    let (status_b, body_b, _) = app
        .request_full(
            Method::POST,
            &path_b,
            Some(req),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status_b, StatusCode::OK, "{body_b}");
}

#[tokio::test]
async fn per_tenant_sse_stream_cap_blocks_noisy_tenant_without_starving_other_tenants() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };

    let dropped_a = Arc::new(AtomicBool::new(false));
    let drop_notify_a = Arc::new(Notify::new());
    let llm = ScriptedLlm::with_stream([
        // Tenant A's held stream: emits first token, then hangs until client drops.
        StreamStep::HangAfterFirst {
            first_text: "Holding A ".into(),
            dropped: Arc::clone(&dropped_a),
            drop_notify: Arc::clone(&drop_notify_a),
        },
        // Tenant B's stream finishes immediately.
        StreamStep::Events(vec![
            Ok(LlmStreamEvent::Delta("Fast B [1]".into())),
            Ok(LlmStreamEvent::Done {
                finish_reason: "stop".into(),
            }),
        ]),
    ]);

    // Global cap stays 64, per-tenant cap is 1!
    let state = base.state.clone().with_llm(llm).with_tenant_stream_slots(1);
    let app = base.with_state(state);

    let session = app.create_session().await;
    let tenant_a = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    ingest_doc(
        &app,
        tenant_a,
        &session.access_token,
        "a.txt",
        "Doc A",
        b"Alpha protocol specification for tenant A testing stream isolation.",
    )
    .await;
    ingest_doc(
        &app,
        tenant_b,
        &session.access_token,
        "b.txt",
        "Doc B",
        b"Beta protocol specification for tenant B testing stream isolation.",
    )
    .await;

    // 1. Open stream #1 for Tenant A (holds Tenant A's single slot).
    let resp_a1 = app
        .request_response(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/rag/ask/stream"),
            Some(json!({ "question": "Alpha protocol" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp_a1.status(), StatusCode::OK);
    let mut body_a1 = resp_a1.into_body();
    // Consume first frame so producer is definitely active and holding the slot.
    let _ = body_a1.frame().await;

    // 2. Concurrent stream #2 for Tenant A must be rejected with 429 RATE_LIMITED + Retry-After: 5.
    let (status_a2, body_a2, headers_a2) = app
        .request_full(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/rag/ask/stream"),
            Some(json!({ "question": "Alpha protocol" })),
            Some(&session.access_token),
            Some(&app.client_ip),
        )
        .await;
    assert_eq!(status_a2, StatusCode::TOO_MANY_REQUESTS, "{body_a2}");
    assert_eq!(body_a2["error"]["code"], "RATE_LIMITED");
    assert_eq!(headers_a2.get("retry-after").unwrap(), "5");

    // 3. Meanwhile, Tenant B can still stream freely (global cap is 64, Tenant B has 0 active).
    let resp_b = app
        .request_response(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/rag/ask/stream"),
            Some(json!({ "question": "Beta protocol" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(resp_b.status(), StatusCode::OK);
    let bytes_b = resp_b.into_body().collect().await.unwrap().to_bytes();
    assert!(String::from_utf8_lossy(&bytes_b).contains("Fast B"));

    // 4. Drop Tenant A's client stream and verify both upstream stream and per-tenant slot are freed.
    drop(body_a1);
    tokio::time::timeout(Duration::from_secs(2), async {
        while !dropped_a.load(Ordering::SeqCst)
            || app.state.tenant_stream_slots.active_for(tenant_a) > 0
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("Tenant A stream slot must be released on disconnect");
}

// ── T2: Tenant Storage & Monthly AI Quota Enforcement ─────────────────────────

#[tokio::test]
async fn document_count_quota_blocks_excess_uploads_allows_dedup_and_isolates_tenants() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        quota_free_max_documents: Some(2),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let session = app.create_session().await;
    let tenant_a = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // 1. First 2 distinct uploads succeed for Tenant A.
    let (s1, b1) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc1.txt",
            b"First unique document payload",
            Some("Doc 1"),
        )
        .await;
    assert_eq!(s1, StatusCode::ACCEPTED, "{b1}");
    let doc1_id = b1["id"].as_str().unwrap().to_owned();

    let (s2, b2) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc2.txt",
            b"Second unique document payload",
            Some("Doc 2"),
        )
        .await;
    assert_eq!(s2, StatusCode::ACCEPTED, "{b2}");

    // 2. Duplicate re-upload of doc1 still returns 200 OK (does not consume a new slot).
    let (s_dup, b_dup) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc1.txt",
            b"First unique document payload",
            Some("Doc 1"),
        )
        .await;
    assert_eq!(s_dup, StatusCode::OK, "{b_dup}");
    assert_eq!(b_dup["id"].as_str().unwrap(), doc1_id);

    // 3. 3rd distinct upload for Tenant A is blocked with 429 RATE_LIMITED.
    let (s3, b3) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc3.txt",
            b"Third unique document payload",
            Some("Doc 3"),
        )
        .await;
    assert_eq!(s3, StatusCode::TOO_MANY_REQUESTS, "{b3}");
    assert_eq!(b3["error"]["code"], "RATE_LIMITED");
    assert!(
        b3["error"]["message"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("document"),
        "expected safe quota message: {b3}"
    );

    // 4. Tenant B is completely unaffected by Tenant A hitting its cap.
    let (sb, bb) = app
        .upload_file(
            tenant_b,
            &session.access_token,
            "b1.txt",
            b"Tenant B independent payload",
            Some("B1"),
        )
        .await;
    assert_eq!(sb, StatusCode::ACCEPTED, "{bb}");

    // 5. Deleting doc1 frees a document slot so doc3 succeeds for Tenant A.
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_a}/documents/{doc1_id}"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);

    let (s3_retry, b3_retry) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc3.txt",
            b"Third unique document payload",
            Some("Doc 3"),
        )
        .await;
    assert_eq!(s3_retry, StatusCode::ACCEPTED, "{b3_retry}");

    // 6. Upgrading Tenant A to 'pro' raises the limit immediately (default pro = 2000).
    app.set_tenant_plan(tenant_a, "pro").await;
    let (s4, b4) = app
        .upload_file(
            tenant_a,
            &session.access_token,
            "doc4.txt",
            b"Fourth unique document payload after upgrade",
            Some("Doc 4"),
        )
        .await;
    assert_eq!(s4, StatusCode::ACCEPTED, "{b4}");
}

#[tokio::test]
async fn storage_bytes_quota_rejects_oversized_cumulative_uploads() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        quota_free_max_storage_bytes: Some(100),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // 60 bytes <= 100 -> ACCEPTED
    let (s1, b1) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "sixty.txt",
            &[b'a'; 60],
            Some("Sixty"),
        )
        .await;
    assert_eq!(s1, StatusCode::ACCEPTED, "{b1}");

    // +50 bytes = 110 > 100 -> 429 RATE_LIMITED
    let (s2, b2) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "fifty.txt",
            &[b'b'; 50],
            Some("Fifty"),
        )
        .await;
    assert_eq!(s2, StatusCode::TOO_MANY_REQUESTS, "{b2}");
    assert_eq!(b2["error"]["code"], "RATE_LIMITED");
    assert!(
        b2["error"]["message"]
            .as_str()
            .unwrap()
            .to_lowercase()
            .contains("storage"),
        "expected safe storage quota message: {b2}"
    );
}

#[tokio::test]
async fn monthly_ai_token_and_usd_quotas_gate_rag_without_affecting_other_tenants_or_no_context() {
    let Some(base) = TestApp::spawn_with_options(TestAppOptions {
        quota_free_max_monthly_tokens: Some(100),
        quota_free_max_monthly_usd: Some(0.05),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let llm = ScriptedLlm::with_complete([crate::rag_support::CompleteStep::Ok {
        text: "Tenant B answer [1].".into(),
        finish_reason: "stop".into(),
        usage: Some(tenant_saas::ai::LlmUsage {
            input_tokens: 10,
            output_tokens: 5,
        }),
    }]);
    let app = base
        .clone()
        .with_state(base.state.clone().with_llm(llm.clone()));

    let session = app.create_session().await;
    let tenant_a = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let tenant_usd = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    ingest_doc(
        &app,
        tenant_a,
        &session.access_token,
        "a.txt",
        "Doc A",
        b"Photon resonance calibration handbook for Tenant A.",
    )
    .await;
    ingest_doc(
        &app,
        tenant_b,
        &session.access_token,
        "b.txt",
        "Doc B",
        b"Photon resonance calibration handbook for Tenant B.",
    )
    .await;
    ingest_doc(
        &app,
        tenant_usd,
        &session.access_token,
        "u.txt",
        "Doc U",
        b"Photon resonance calibration handbook for Tenant USD.",
    )
    .await;

    // Seed Tenant A at 100 tokens this month (hits token cap).
    sqlx::query(
        "INSERT INTO public.usage_records \
             (tenant_id, actor_user_id, request_id, operation, provider, model, \
              prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, \
              estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, 'seed-tok', 'rag_ask', 'fake', 'gpt-4o-mini', 'v1', 'succeeded', 60, 30, 10, 0.001, 10)",
    )
    .bind(tenant_a)
    .bind(session.user_id)
    .execute(app.owner())
    .await
    .unwrap();

    // Seed Tenant USD at 20 tokens but $0.05 cost (hits USD cap).
    sqlx::query(
        "INSERT INTO public.usage_records \
             (tenant_id, actor_user_id, request_id, operation, provider, model, \
              prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, \
              estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, 'seed-usd', 'rag_ask', 'fake', 'gpt-4o-mini', 'v1', 'succeeded', 15, 5, 0, 0.05000000, 10)",
    )
    .bind(tenant_usd)
    .bind(session.user_id)
    .execute(app.owner())
    .await
    .unwrap();

    // 1. Tenant A /rag/ask -> 429 RATE_LIMITED (token quota), 0 LLM calls made.
    let (s_a, b_a) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/rag/ask"),
            Some(json!({ "question": "Photon resonance calibration" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_a, StatusCode::TOO_MANY_REQUESTS, "{b_a}");
    assert_eq!(b_a["error"]["code"], "RATE_LIMITED");
    assert!(b_a["error"]["message"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("token"));

    // 2. Tenant A /rag/ask/stream -> 429 RATE_LIMITED before SSE 200 headers.
    let (s_stream, b_stream) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/rag/ask/stream"),
            Some(json!({ "question": "Photon resonance calibration" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_stream, StatusCode::TOO_MANY_REQUESTS, "{b_stream}");
    assert_eq!(b_stream["error"]["code"], "RATE_LIMITED");

    // 3. Tenant A with no matching documents (no_context) still returns 200 and consumes 0 LLM tokens.
    let empty_tenant = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    sqlx::query(
        "INSERT INTO public.usage_records \
             (tenant_id, actor_user_id, request_id, operation, provider, model, \
              prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, \
              estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, 'seed-empty', 'rag_ask', 'fake', 'gpt-4o-mini', 'v1', 'succeeded', 100, 0, 0, 0.001, 10)",
    )
    .bind(empty_tenant)
    .bind(session.user_id)
    .execute(app.owner())
    .await
    .unwrap();
    let (s_nc, b_nc) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{empty_tenant}/rag/ask"),
            Some(json!({ "question": "Nothing indexed here" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_nc, StatusCode::OK, "{b_nc}");
    assert_eq!(b_nc["finish_reason"], "no_context");

    // 4. Tenant USD hits spend ceiling -> 429 RATE_LIMITED with spend message.
    let (s_u, b_u) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_usd}/rag/ask"),
            Some(json!({ "question": "Photon resonance calibration" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_u, StatusCode::TOO_MANY_REQUESTS, "{b_u}");
    assert_eq!(b_u["error"]["code"], "RATE_LIMITED");
    assert!(b_u["error"]["message"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("spend"));

    // 5. Tenant B succeeds normally and invokes the LLM once.
    let (s_b, b_b) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/rag/ask"),
            Some(json!({ "question": "Photon resonance calibration" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_b, StatusCode::OK, "{b_b}");
    assert_eq!(llm.call_count(), 1);
}
