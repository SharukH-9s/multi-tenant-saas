//! Phase 6 integration tests for `GET /tenants/{id}/usage` and append-only
//! `usage_records` database privileges.
//!
//! Covers:
//! - Accurate aggregation of `total_requests`, `total_input_tokens`,
//!   `total_output_tokens`, `total_embedding_tokens`, `total_estimated_cost_usd`,
//!   and `by_model`.
//! - RBAC matrix: Owner/Admin (`scope = "tenant"`), Member (`scope = "self"`),
//!   Viewer (`403 Forbidden`).
//! - Date-range filtering and `from > to` validation (`422`).
//! - Append-only enforcement: `app_runtime` denied `UPDATE` and `DELETE`.

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use chrono::{Duration, Utc};
use common_auth::{TenantContext, TenantRole};
use common_database::begin_tenant_tx;
use serde_json::json;
use tenant_saas::ai::LlmUsage;
use test_support::TestApp;
use uuid::Uuid;

use crate::rag_support::{ingest_doc, CompleteStep, ScriptedLlm};

const DOC_TEXT: &[u8] = b"Meridian SLA policy: critical incidents receive a 15-minute response.";

fn ask_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/rag/ask")
}

fn usage_path(tenant_id: Uuid) -> String {
    format!("/api/v1/tenants/{tenant_id}/usage")
}

#[tokio::test]
async fn usage_summary_aggregates_tokens_models_and_cost_accurately() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let llm = ScriptedLlm::with_complete([
        CompleteStep::Ok {
            text: "Response time is 15 minutes [1].".into(),
            finish_reason: "stop".into(),
            usage: Some(LlmUsage {
                input_tokens: 120,
                output_tokens: 25,
            }),
        },
        CompleteStep::Ok {
            text: "SLA applies to critical incidents [1].".into(),
            finish_reason: "stop".into(),
            usage: Some(LlmUsage {
                input_tokens: 180,
                output_tokens: 35,
            }),
        },
    ]);
    let mut cfg = (*base.state.config).clone();
    cfg.rag.input_cost_per_1m_usd = 0.15;
    cfg.rag.output_cost_per_1m_usd = 0.60;
    cfg.rag.embed_cost_per_1m_usd = 0.02;
    let mut state = base.state.clone().with_llm(llm);
    state.config = Arc::new(cfg);
    let app = base.with_state(state);

    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;
    let _doc = ingest_doc(
        &app,
        tenant_id,
        &owner.access_token,
        "sla.txt",
        "SLA Policy",
        DOC_TEXT,
    )
    .await;

    // Two succeeded asks + one zero-context ask (unmatched doc filter).
    for _ in 0..2 {
        let (s, b) = app
            .request(
                Method::POST,
                &ask_path(tenant_id),
                Some(json!({ "question": "What is the SLA response time?" })),
                Some(&owner.access_token),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }
    let (s, b) = app
        .request(
            Method::POST,
            &ask_path(tenant_id),
            Some(json!({
                "question": "What is the SLA response time?",
                "document_ids": [Uuid::new_v4()]
            })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{b}");
    assert_eq!(b["finish_reason"], "no_context");

    let (status, summary) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    assert_eq!(summary["scope"], "tenant");
    assert_eq!(summary["total_requests"], 4);
    assert_eq!(summary["total_input_tokens"], 300);
    assert_eq!(summary["total_output_tokens"], 60);
    assert!(summary["total_embedding_tokens"].as_i64().unwrap() > 0);
    assert!(summary["total_estimated_cost_usd"].as_f64().unwrap() > 0.0);

    let by_model = summary["by_model"].as_array().unwrap();
    assert_eq!(
        by_model.len(),
        3,
        "expected succeeded + no_context + ingestion_embed groups: {by_model:?}"
    );

    let succeeded = by_model
        .iter()
        .find(|r| r["outcome"] == "succeeded" && r["provider"] == "scripted")
        .expect("scripted succeeded bucket");
    assert_eq!(succeeded["provider"], "scripted");
    assert_eq!(succeeded["model"], "scripted-gpt");
    assert_eq!(succeeded["requests"], 2);
    assert_eq!(succeeded["input_tokens"], 300);
    assert_eq!(succeeded["output_tokens"], 60);

    let embedded = by_model
        .iter()
        .find(|r| r["outcome"] == "succeeded" && r["provider"] == "fake")
        .expect("ingestion_embed bucket");
    assert_eq!(embedded["model"], "fake:text-embedding-3-small");
    assert_eq!(embedded["requests"], 1);
    assert_eq!(embedded["input_tokens"], 0);
    assert_eq!(embedded["output_tokens"], 0);

    let no_ctx = by_model
        .iter()
        .find(|r| r["outcome"] == "no_context")
        .expect("no_context bucket");
    assert_eq!(no_ctx["requests"], 1);
    assert_eq!(no_ctx["input_tokens"], 0);
    assert_eq!(no_ctx["output_tokens"], 0);
}

#[tokio::test]
async fn usage_rbac_matrix_owner_admin_member_viewer() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let admin = app.create_session().await;
    let member1 = app.create_session().await;
    let member2 = app.create_session().await;
    let viewer = app.create_session().await;

    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;
    app.add_member(tenant_id, admin.user_id, "admin", "active")
        .await;
    app.add_member(tenant_id, member1.user_id, "member", "active")
        .await;
    app.add_member(tenant_id, member2.user_id, "member", "active")
        .await;
    app.add_member(tenant_id, viewer.user_id, "viewer", "active")
        .await;

    let _doc = ingest_doc(
        &app,
        tenant_id,
        &owner.access_token,
        "sla.txt",
        "SLA Policy",
        DOC_TEXT,
    )
    .await;

    // Owner makes 2 requests; admin, member1, member2 each make 1 request (5 total).
    for token in [
        &owner.access_token,
        &owner.access_token,
        &admin.access_token,
        &member1.access_token,
        &member2.access_token,
    ] {
        let (s, b) = app
            .request(
                Method::POST,
                &ask_path(tenant_id),
                Some(json!({ "question": "Meridian SLA" })),
                Some(token),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{b}");
    }

    // Owner sees all 6 (1 ingestion_embed + 5 RAG asks; `scope = "tenant"`).
    let (s, body) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "tenant");
    assert_eq!(body["total_requests"], 6);

    // Admin sees all 6 (`scope = "tenant"`).
    let (s, body) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "tenant");
    assert_eq!(body["total_requests"], 6);

    // Member1 sees ONLY own 1 (`scope = "self"`).
    let (s, body) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&member1.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "self");
    assert_eq!(body["total_requests"], 1);

    // Member2 sees ONLY own 1 (`scope = "self"`).
    let (s, body) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&member2.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["scope"], "self");
    assert_eq!(body["total_requests"], 1);

    // Viewer gets 403 Forbidden.
    let (s, body) = app
        .request(
            Method::GET,
            &usage_path(tenant_id),
            None,
            Some(&viewer.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "FORBIDDEN");
}

#[tokio::test]
async fn usage_date_range_filtering_and_validation() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;
    let _doc = ingest_doc(
        &app,
        tenant_id,
        &owner.access_token,
        "sla.txt",
        "SLA Policy",
        DOC_TEXT,
    )
    .await;

    let (s, _) = app
        .request(
            Method::POST,
            &ask_path(tenant_id),
            Some(json!({ "question": "Meridian SLA" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    // from > to -> 422 VALIDATION_ERROR
    let now = Utc::now();
    let later = (now + Duration::hours(1)).to_rfc3339();
    let earlier = (now - Duration::hours(1)).to_rfc3339();
    let (s, body) = app
        .request(
            Method::GET,
            &format!(
                "{}?from={}&to={}",
                usage_path(tenant_id),
                url_encode(&later),
                url_encode(&earlier)
            ),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["code"], "VALIDATION_ERROR");

    // Future range -> 0 requests
    let f1 = (now + Duration::hours(2)).to_rfc3339();
    let f2 = (now + Duration::hours(3)).to_rfc3339();
    let (s, body) = app
        .request(
            Method::GET,
            &format!(
                "{}?from={}&to={}",
                usage_path(tenant_id),
                url_encode(&f1),
                url_encode(&f2)
            ),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{body}");
    assert_eq!(body["total_requests"], 0);
    assert_eq!(body["by_model"], json!([]));
}

#[tokio::test]
async fn app_runtime_cannot_update_or_delete_usage_records() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    // Trigger one usage record via zero-context RAG call.
    let (s, _) = app
        .request(
            Method::POST,
            &ask_path(tenant_id),
            Some(json!({ "question": "hello" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::OK);

    let ctx = TenantContext::from_verified_membership(tenant_id, owner.user_id, TenantRole::Owner);

    // UPDATE must be rejected by PostgreSQL privileges for app_runtime.
    let mut tx = begin_tenant_tx(&app.runtime_pool, &ctx).await.unwrap();
    let upd = sqlx::query("UPDATE usage_records SET input_tokens = 0 WHERE tenant_id = $1")
        .bind(tenant_id)
        .execute(&mut *tx)
        .await;
    assert!(
        upd.is_err(),
        "app_runtime must be denied UPDATE on usage_records"
    );
    let _ = tx.rollback().await;

    // DELETE must be rejected by PostgreSQL privileges for app_runtime.
    let mut tx = begin_tenant_tx(&app.runtime_pool, &ctx).await.unwrap();
    let del = sqlx::query("DELETE FROM usage_records WHERE tenant_id = $1")
        .bind(tenant_id)
        .execute(&mut *tx)
        .await;
    assert!(
        del.is_err(),
        "app_runtime must be denied DELETE on usage_records"
    );
    let _ = tx.rollback().await;
}

/// Minimal percent-encoder for `+` and `:` in RFC 3339 timestamps inside query strings.
fn url_encode(ts: &str) -> String {
    ts.replace('+', "%2B").replace(':', "%3A")
}
