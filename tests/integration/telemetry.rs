//! Phase 7 integration tests for Prometheus `/metrics` exposition, metric updates,
//! optional `METRICS_AUTH_TOKEN` bearer gating, and zero high-cardinality labels
//! (ADR-010 H6, L7).

use axum::http::{Method, StatusCode};
use http_body_util::BodyExt;
use serde_json::json;
use test_support::{TestApp, TestAppOptions};

use crate::rag_support::ingest_doc;

#[tokio::test]
async fn metrics_endpoint_exposes_core_series_without_high_cardinality_labels() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        quota_free_max_documents: Some(1),
        tenant_search_rpm: Some(1),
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

    // 1. Ingest a document (records ingestion_jobs_processed_total & ingestion_chunks_created_total).
    let doc_id = ingest_doc(
        &app,
        tenant_id,
        &session.access_token,
        "telemetry.txt",
        "Telemetry Guide",
        b"Prometheus metrics track latency, throughput, and saturation cleanly.",
    )
    .await;

    // 2. Trigger a quota rejection (records quota_rejections_total).
    let (q_status, _) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "second.txt",
            b"Second file blocked by doc quota",
            Some("Second"),
        )
        .await;
    assert_eq!(q_status, StatusCode::TOO_MANY_REQUESTS);

    // 3. Run one search + one RAG ask (records ai_embed_*, ai_llm_*, ai_tokens_*, http_*).
    let secret_query = "unique-telemetry-needle-987654";
    let (s1, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": secret_query })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s1, StatusCode::OK);

    // 2nd search immediately hits per-tenant search rate limit (records rate_limit_rejections_total).
    let (s2, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": "Prometheus metrics" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s2, StatusCode::TOO_MANY_REQUESTS);

    let (r_status, r_body) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/rag/ask"),
            Some(json!({ "question": "What do Prometheus metrics track?" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(r_status, StatusCode::OK, "{r_body}");

    // 4. Scrape GET /metrics (open when METRICS_AUTH_TOKEN is unset).
    let resp = app
        .request_response(Method::GET, "/metrics", None, None)
        .await;
    assert_eq!(resp.status(), StatusCode::OK);
    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        ct.starts_with("text/plain"),
        "unexpected content-type: {ct}"
    );

    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    let text = String::from_utf8(bytes.to_vec()).unwrap();

    for expected_metric in [
        "http_requests_total",
        "http_request_duration_seconds",
        "db_pool_connections_size",
        "db_pool_connections_idle",
        "db_pool_acquire_duration_seconds",
        "rag_active_streams",
        "circuit_breaker_open",
        "rate_limit_rejections_total",
        "quota_rejections_total",
        "ingestion_jobs_processed_total",
        "ingestion_chunks_created_total",
        "ai_embed_requests_total",
        "ai_embed_duration_seconds",
        "ai_llm_requests_total",
        "ai_llm_duration_seconds",
        "ai_tokens_total",
        "rag_citations_verified_total",
    ] {
        assert!(
            text.contains(expected_metric),
            "expected metric '{expected_metric}' in /metrics output:\n{text}"
        );
    }

    // MatchedPath route template is emitted — never raw UUIDs or queries!
    assert!(
        text.contains(r#"route="/api/v1/tenants/{tenant_id}/search""#),
        "expected matched route template in http_requests_total"
    );
    assert!(
        !text.contains(&tenant_id.to_string()),
        "tenant_id must NEVER appear in Prometheus metrics"
    );
    assert!(
        !text.contains(&session.user_id.to_string()),
        "user_id must NEVER appear in Prometheus metrics"
    );
    assert!(
        !text.contains(&doc_id.to_string()),
        "document_id must NEVER appear in Prometheus metrics"
    );
    assert!(
        !text.contains(secret_query),
        "raw query text must NEVER appear in Prometheus metrics"
    );
}

#[tokio::test]
async fn metrics_endpoint_enforces_optional_bearer_auth_token() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        metrics_auth_token: Some("scrape-secret-token-77".into()),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    // Missing Authorization header -> 401
    let resp_none = app
        .request_response(Method::GET, "/metrics", None, None)
        .await;
    assert_eq!(resp_none.status(), StatusCode::UNAUTHORIZED);

    // Wrong token -> 401
    let resp_bad = app
        .request_response(Method::GET, "/metrics", None, Some("wrong-token"))
        .await;
    assert_eq!(resp_bad.status(), StatusCode::UNAUTHORIZED);

    // Exact configured bearer token -> 200
    let resp_ok = app
        .request_response(
            Method::GET,
            "/metrics",
            None,
            Some("scrape-secret-token-77"),
        )
        .await;
    assert_eq!(resp_ok.status(), StatusCode::OK);
}
