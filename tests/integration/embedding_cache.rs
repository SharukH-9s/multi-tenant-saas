//! Phase 7 integration tests for the tenant-scoped Redis query embedding cache
//! (`emb:v1:{tenant_id}:{model}:{sha256}`, ADR-010 H5).

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use redis::AsyncCommands;
use serde_json::json;
use tenant_saas::{
    ai::{fake::FakeEmbedder, EmbedOutput, EmbeddingError, EmbeddingProvider},
    services::embedding_cache::cache_key,
};
use test_support::{TestApp, TestAppOptions};

use crate::rag_support::ingest_doc;

struct CountingEmbedder {
    inner: FakeEmbedder,
    calls: AtomicUsize,
}

impl CountingEmbedder {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            inner: FakeEmbedder::new("text-embedding-3-small", 1536),
            calls: AtomicUsize::new(0),
        })
    }

    fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl EmbeddingProvider for CountingEmbedder {
    fn model(&self) -> &str {
        self.inner.model()
    }

    fn dim(&self) -> usize {
        self.inner.dim()
    }

    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.embed(inputs).await
    }

    async fn embed_with_usage(&self, inputs: &[String]) -> Result<EmbedOutput, EmbeddingError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.inner.embed_with_usage(inputs).await
    }
}

async fn redis_conn() -> Option<redis::aio::MultiplexedConnection> {
    let url = std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".to_string());
    let client = redis::Client::open(url).ok()?;
    tokio::time::timeout(
        Duration::from_millis(300),
        client.get_multiplexed_async_connection(),
    )
    .await
    .ok()?
    .ok()
}

#[tokio::test]
async fn query_embedding_cache_hits_on_repeat_isolates_tenants_and_stores_zero_raw_query() {
    let Some(mut conn) = redis_conn().await else {
        eprintln!("skipping: Redis is not reachable");
        return;
    };

    let Some(base) = TestApp::spawn_with_options(TestAppOptions {
        cache_embedding_enabled: Some(true),
        cache_embedding_ttl_secs: Some(300),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let counting = CountingEmbedder::new();
    let app = base
        .clone()
        .with_state(base.state.clone().with_embedder(counting.clone()));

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
        b"Confidential acquisition timetable for Project Nightingale.",
    )
    .await;
    ingest_doc(
        &app,
        tenant_b,
        &session.access_token,
        "b.txt",
        "Doc B",
        b"Confidential acquisition timetable for Project Nightingale.",
    )
    .await;

    let calls_before_search = counting.calls();
    let secret_query = "Project   Nightingale   CONFIDENTIAL";
    let normalized_variant = "project nightingale confidential";

    // 1. First search by Tenant A -> MISS, populates Redis cache.
    let (s1, b1) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": secret_query })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["mode"], "hybrid");
    assert_eq!(counting.calls(), calls_before_search + 1);

    // 2. Repeat search by Tenant A with equivalent whitespace/case -> HIT (0 new embed calls).
    let (s2, b2) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": normalized_variant })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(b2["mode"], "hybrid");
    assert_eq!(
        counting.calls(),
        calls_before_search + 1,
        "normalized repeat query in same tenant must hit embedding cache"
    );

    // 3. Same query by Tenant B -> MISS (strict tenant isolation in cache key).
    let (s3, b3) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/search"),
            Some(json!({ "query": normalized_variant })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s3, StatusCode::OK, "{b3}");
    assert_eq!(b3["mode"], "hybrid");
    assert_eq!(
        counting.calls(),
        calls_before_search + 2,
        "Tenant B must NOT hit Tenant A's embedding cache entry"
    );

    // 4. Inspect Redis key and value directly: zero raw query text stored, exact 1536 * 4 bytes.
    let key_a = cache_key(tenant_a, "text-embedding-3-small", secret_query);
    assert!(!key_a.to_lowercase().contains("nightingale"));
    assert!(!key_a.to_lowercase().contains("confidential"));

    let raw_bytes: Option<Vec<u8>> = conn.get(&key_a).await.expect("redis GET");
    let raw_bytes = raw_bytes.expect("cache key must exist in Redis");
    assert_eq!(raw_bytes.len(), 1536 * 4);
    assert!(
        !String::from_utf8_lossy(&raw_bytes)
            .to_lowercase()
            .contains("nightingale"),
        "raw query text must never be stored in Redis value"
    );
}

#[tokio::test]
async fn query_embedding_cache_fails_open_when_redis_is_unreachable() {
    let Some(base) = TestApp::spawn_with_options(TestAppOptions {
        redis_url: Some("redis://127.0.0.1:1".into()),
        cache_embedding_enabled: Some(true),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let counting = CountingEmbedder::new();
    let app = base
        .clone()
        .with_state(base.state.clone().with_embedder(counting.clone()));

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let calls_before = counting.calls();
    for _ in 0..3 {
        let (status, body) = app
            .request(
                Method::POST,
                &format!("/api/v1/tenants/{tenant_id}/search"),
                Some(json!({ "query": "fail open test" })),
                Some(&session.access_token),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["mode"], "hybrid");
    }

    assert_eq!(counting.calls(), calls_before + 3);
    assert!(
        app.state.embedding_cache.is_circuit_open(),
        "cache circuit breaker must open after repeated Redis errors"
    );
}
