//! Phase 7 failure-injection integration suite (design §16.3, §19.4, ADR-010 H10).
//!
//! Exercises controlled degradation and recovery across every external dependency:
//! 1. Redis outage: auth fails open, expensive routes use conservative local fallback,
//!    embedding cache fails open, outbox rows stay durable and publish once Redis returns.
//! 2. PostgreSQL unavailability: `/health/ready` & `/health/dependencies` return `503`,
//!    and DB-backed API routes return safe `503 SERVICE_UNAVAILABLE` with zero SQL leaks.
//! 3. Object storage outage during upload: clean `503` rollback with zero orphaned DB rows.
//! 4. Embedding provider `429`/timeout (lexical-only fallback) & LLM provider `429`/timeout
//!    (pre-stream retry + circuit breaker opening to `503`).
//! 5. Worker crash / expired lease recovery via `ingestion_repo::sweep` -> successful re-processing.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use async_trait::async_trait;
use axum::http::{Method, StatusCode};
use bytes::Bytes;
use common_messaging::{IngestionEvent, StreamClient, StreamConfig};
use common_storage::{FileStorage, ObjectWriter, StorageError, StoredObject};
use serde_json::json;
use sqlx::postgres::PgPoolOptions;
use tenant_saas::{
    ai::{EmbedOutput, EmbeddingError, EmbeddingProvider},
    app_state::AppState,
    repositories::ingestion_repo,
    services::ingestion_service::{self, IngestionDeps, ProcessOutcome},
    workers::outbox_publisher,
};
use test_support::{unique, TestApp, TestAppOptions, INGEST_GLOBAL};
use uuid::Uuid;

use crate::rag_support::{ingest_doc, CompleteStep, ScriptedLlm};

// ── Test doubles ──────────────────────────────────────────────────────────────

struct FailingStorage;

struct FailingWriter;

#[async_trait]
impl ObjectWriter for FailingWriter {
    async fn write(&mut self, _chunk: Bytes) -> Result<(), StorageError> {
        Err(StorageError::Unavailable(
            "simulated S3 write failure".into(),
        ))
    }

    async fn finish(&mut self) -> Result<(), StorageError> {
        Err(StorageError::Unavailable(
            "simulated S3 finish failure".into(),
        ))
    }

    async fn abort(&mut self) -> Result<(), StorageError> {
        Ok(())
    }
}

#[async_trait]
impl FileStorage for FailingStorage {
    async fn put(&self, _key: &str, _data: Bytes) -> Result<(), StorageError> {
        Err(StorageError::Unavailable("simulated S3 outage".into()))
    }

    async fn begin_write(&self, _key: &str) -> Result<Box<dyn ObjectWriter>, StorageError> {
        Ok(Box::new(FailingWriter))
    }

    async fn get(&self, _key: &str) -> Result<Bytes, StorageError> {
        Err(StorageError::Unavailable("simulated S3 outage".into()))
    }

    async fn delete(&self, _key: &str) -> Result<(), StorageError> {
        Err(StorageError::Unavailable("simulated S3 outage".into()))
    }

    async fn list(&self, _prefix: &str) -> Result<Vec<StoredObject>, StorageError> {
        Err(StorageError::Unavailable("simulated S3 outage".into()))
    }

    async fn health(&self) -> Result<(), StorageError> {
        Err(StorageError::Unavailable("simulated S3 outage".into()))
    }
}

struct FailingEmbedder {
    mode: FailEmbedMode,
    calls: AtomicUsize,
}

enum FailEmbedMode {
    RateLimited429,
    SlowTimeout,
}

#[async_trait]
impl EmbeddingProvider for FailingEmbedder {
    fn model(&self) -> &str {
        "failing-embedder"
    }

    fn dim(&self) -> usize {
        1536
    }

    async fn embed(&self, _inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.mode {
            FailEmbedMode::RateLimited429 => Err(EmbeddingError::Transient {
                reason: "HTTP 429 rate limited".into(),
                retry_after: Some(Duration::from_secs(1)),
            }),
            FailEmbedMode::SlowTimeout => {
                tokio::time::sleep(Duration::from_secs(10)).await;
                Ok(vec![vec![0.0; 1536]])
            }
        }
    }

    async fn embed_with_usage(&self, inputs: &[String]) -> Result<EmbedOutput, EmbeddingError> {
        let vectors = self.embed(inputs).await?;
        Ok(EmbedOutput {
            vectors,
            prompt_tokens: None,
        })
    }
}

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

// ── 1. Redis outage + outbox durability until Redis returns ───────────────────

#[tokio::test]
async fn redis_outage_degrades_gracefully_and_outbox_recovers_when_redis_returns() {
    let _global = INGEST_GLOBAL.lock().await;

    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        redis_url: Some("redis://127.0.0.1:1".into()),
        tenant_upload_rpm: Some(8), // 25% local fallback = 2
        tenant_local_fallback_pct: Some(25),
        cache_embedding_enabled: Some(true),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    // Auth fails open with dead Redis.
    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // Upload succeeds durably into Postgres + outbox_events despite dead Redis.
    let (up_status, up_body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "durable.txt",
            b"Outbox durability survives Redis outages.",
            Some("Durable Doc"),
        )
        .await;
    assert_eq!(up_status, StatusCode::ACCEPTED, "{up_body}");
    let doc_id: Uuid = up_body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    // Search with embedding cache enabled fails open transparently despite dead Redis.
    let (s_status, s_body) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": "outbox durability" })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s_status, StatusCode::OK, "{s_body}");

    // Outbox publisher against dead Redis returns RedisUnavailable and releases the claim.
    let stream_name = format!("fi:stream:{}", Uuid::new_v4().simple());
    let dead_streams = StreamClient::new_lazy(StreamConfig::new(
        "redis://127.0.0.1:1",
        stream_name.clone(),
        "fi-group",
    ))
    .unwrap();
    let pub_err = outbox_publisher::publish_batch(
        &app.runtime_pool,
        &dead_streams,
        &app.state.config.ingestion,
    )
    .await;
    assert!(
        pub_err.is_err(),
        "publishing to dead Redis must surface an error"
    );

    // Outbox row remains unpublished and claim was released (`claimed_until IS NULL`).
    let (published_at, claimed_until): (
        Option<chrono::DateTime<chrono::Utc>>,
        Option<chrono::DateTime<chrono::Utc>>,
    ) = sqlx::query_as(
        "SELECT published_at, claimed_until FROM outbox_events \
          WHERE aggregate_id = $1 ORDER BY created_at DESC LIMIT 1",
    )
    .bind(job_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert!(published_at.is_none());
    assert!(claimed_until.is_none(), "failed publish must release claim");

    // Once Redis is reachable again, the durable outbox row publishes cleanly.
    if redis_is_live().await {
        let redis_url =
            std::env::var("REDIS_URL").unwrap_or_else(|_| "redis://localhost:6379".into());
        let live_streams =
            StreamClient::new_lazy(StreamConfig::new(redis_url, stream_name, "fi-group")).unwrap();
        // Drain unpublished outbox batches (earlier parallel tests may have left >50 rows).
        let mut total_published = 0usize;
        loop {
            let report = outbox_publisher::publish_batch(
                &app.runtime_pool,
                &live_streams,
                &app.state.config.ingestion,
            )
            .await
            .expect("outbox publish must succeed once Redis returns");
            total_published += report.published;
            if report.handled() == 0 {
                break;
            }
        }
        assert!(total_published >= 1);

        let (published_after,): (Option<chrono::DateTime<chrono::Utc>>,) = sqlx::query_as(
            "SELECT published_at FROM outbox_events \
              WHERE aggregate_id = $1 ORDER BY created_at DESC LIMIT 1",
        )
        .bind(job_id)
        .fetch_one(app.owner())
        .await
        .unwrap();
        assert!(published_after.is_some());
    }
}

// ── 2. PostgreSQL outage / pool timeout returns controlled 503 ────────────────

#[tokio::test]
async fn postgres_outage_returns_controlled_503_without_leaking_sql() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };

    // Create a valid JWT while DB is healthy, then swap in a dead PgPool.
    let session = base.create_session().await;
    let tenant_id = base
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let dead_pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(150))
        .connect_lazy("postgres://app_runtime:runtime_password@127.0.0.1:1/tenant_saas")
        .unwrap();
    let dead_state = AppState::new(dead_pool, Arc::clone(&base.state.config)).unwrap();
    let broken_app = base.with_state(dead_state);

    let (ready_status, ready_body) = broken_app
        .request(Method::GET, "/health/ready", None, None)
        .await;
    assert_eq!(ready_status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready_body["db"], "unavailable");

    let (deps_status, deps_body) = broken_app
        .request(Method::GET, "/health/dependencies", None, None)
        .await;
    assert_eq!(deps_status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(deps_body["database"], "unavailable");

    // DB-backed authenticated endpoint returns controlled 503 SERVICE_UNAVAILABLE, no SQL/host leak.
    let (api_status, api_body) = broken_app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_id}/documents"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(api_status, StatusCode::SERVICE_UNAVAILABLE, "{api_body}");
    assert_eq!(api_body["error"]["code"], "SERVICE_UNAVAILABLE");
    assert!(!api_body.to_string().contains("127.0.0.1"));
    assert!(!api_body.to_string().to_lowercase().contains("sql"));
}

// ── 3. Object storage outage during upload leaves zero DB orphans ─────────────

#[tokio::test]
async fn object_storage_failure_during_upload_returns_503_with_zero_db_orphans() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };
    let app = base
        .clone()
        .with_state(base.state.clone().with_storage(Arc::new(FailingStorage)));

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "s3-down.txt",
            b"This payload should not leave a DB row when S3 fails.",
            Some("S3 Down"),
        )
        .await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert_eq!(body["error"]["code"], "SERVICE_UNAVAILABLE");

    let (doc_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM documents WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(
        doc_count, 0,
        "failed S3 upload must leave zero document rows"
    );

    let (job_count,): (i64,) =
        sqlx::query_as("SELECT COUNT(*) FROM ingestion_jobs WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(
        job_count, 0,
        "failed S3 upload must leave zero ingestion_jobs"
    );
}

// ── 4. Provider 429/timeout: lexical fallback + LLM retry & circuit breaker ───

#[tokio::test]
async fn embedding_429_and_timeout_degrade_to_lexical_only_and_llm_429_opens_breaker() {
    let Some(base) = TestApp::spawn().await else {
        return;
    };

    let session = base.create_session().await;
    let tenant_id = base
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let marker = unique("resilience");
    let content =
        format!("Operational fallback manual: identifier {marker} documents lexical recovery.");
    ingest_doc(
        &base,
        tenant_id,
        &session.access_token,
        "fallback.txt",
        "Fallback Manual",
        content.as_bytes(),
    )
    .await;

    // 4a. Embedding provider HTTP 429 -> search degrades gracefully to lexical_only and still finds doc!
    let embed_429 = Arc::new(FailingEmbedder {
        mode: FailEmbedMode::RateLimited429,
        calls: AtomicUsize::new(0),
    });
    let app_429 = base
        .clone()
        .with_state(base.state.clone().with_embedder(embed_429));
    let (s1, b1) = app_429
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": marker })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s1, StatusCode::OK, "{b1}");
    assert_eq!(b1["mode"], "lexical_only");
    assert!(
        !b1["results"].as_array().unwrap().is_empty(),
        "lexical_only fallback must still return matching chunk"
    );

    // 4b. Embedding provider timeout -> also degrades cleanly to lexical_only within embed_timeout_ms.
    let mut fast_cfg = (*base.state.config).clone();
    fast_cfg.search.embed_timeout_ms = 150;
    let timeout_state = AppState::new(base.runtime_pool.clone(), Arc::new(fast_cfg))
        .unwrap()
        .with_embedder(Arc::new(FailingEmbedder {
            mode: FailEmbedMode::SlowTimeout,
            calls: AtomicUsize::new(0),
        }));
    let app_timeout = base.clone().with_state(timeout_state);
    let (s2, b2) = app_timeout
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": marker })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(s2, StatusCode::OK, "{b2}");
    assert_eq!(b2["mode"], "lexical_only");

    // 4c. LLM provider transient 429 failures: each call retries once (2 attempts),
    //     3 failing requests open `llm_breaker`, 4th fails fast with 0 LLM calls.
    let llm = ScriptedLlm::with_complete([
        CompleteStep::Transient(Some(Duration::from_millis(5))),
        CompleteStep::Transient(Some(Duration::from_millis(5))),
        CompleteStep::Transient(Some(Duration::from_millis(5))),
        CompleteStep::Transient(Some(Duration::from_millis(5))),
        CompleteStep::Transient(Some(Duration::from_millis(5))),
        CompleteStep::Transient(Some(Duration::from_millis(5))),
    ]);
    let llm_app = base
        .clone()
        .with_state(base.state.clone().with_llm(llm.clone()));
    for _ in 0..3 {
        let (st, body) = llm_app
            .request(
                Method::POST,
                &format!("/api/v1/tenants/{tenant_id}/rag/ask"),
                Some(json!({ "question": marker })),
                Some(&session.access_token),
            )
            .await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    }
    assert!(
        llm_app.state.llm_breaker.is_open(),
        "LLM circuit breaker must open after 3 failed requests"
    );
    let calls_at_open = llm.call_count();
    assert_eq!(calls_at_open, 6, "3 requests * (1 initial + 1 retry) = 6");

    let (fast_st, _) = llm_app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/rag/ask"),
            Some(json!({ "question": marker })),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(fast_st, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        llm.call_count(),
        calls_at_open,
        "open breaker must fail fast without calling LLM"
    );
}

// ── 5. Worker crash / expired lease recovery ──────────────────────────────────

#[tokio::test]
async fn worker_crash_expired_lease_is_reclaimed_by_sweeper_and_processed_cleanly() {
    let _global = INGEST_GLOBAL.lock().await;
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let (st, up) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "crash-recovery.txt",
            b"Crashed worker leases expire and the sweeper re-enqueues the job.",
            Some("Crash Recovery"),
        )
        .await;
    assert_eq!(st, StatusCode::ACCEPTED, "{up}");
    let doc_id: Uuid = up["id"].as_str().unwrap().parse().unwrap();

    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    // Simulate the initial outbox event having been published and a worker crashing mid-processing.
    sqlx::query("UPDATE outbox_events SET published_at = now() WHERE aggregate_id = $1")
        .bind(job_id)
        .execute(app.owner())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE ingestion_jobs \
            SET status = 'processing', \
                attempts = 1, \
                lease_token = gen_random_uuid(), \
                locked_by = 'crashed-worker:999:deadbeef', \
                locked_until = now() - interval '5 minutes' \
          WHERE id = $1",
    )
    .bind(job_id)
    .execute(app.owner())
    .await
    .unwrap();
    sqlx::query("UPDATE documents SET status = 'processing' WHERE id = $1")
        .bind(doc_id)
        .execute(app.owner())
        .await
        .unwrap();

    // Sweeper reclaims the expired lease and re-queues the job.
    let swept = ingestion_repo::sweep(&app.runtime_pool, 500, 300)
        .await
        .expect("sweep_ingestion_jobs must succeed");
    assert!(
        swept
            .iter()
            .any(|s| s.job_id == job_id && s.action == "requeued"),
        "sweeper must requeue crashed job {job_id}: {swept:?}"
    );

    // Clear any retry backoff window so the live worker can claim immediately.
    sqlx::query(
        "UPDATE ingestion_jobs SET available_at = now() - interval '1 second' WHERE id = $1",
    )
    .bind(job_id)
    .execute(app.owner())
    .await
    .unwrap();

    // Live worker processes the recovered job to completion!
    let deps = IngestionDeps::new(app.state.clone(), "recovery-worker:1:aabbccdd".into());
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(
        matches!(outcome, ProcessOutcome::Succeeded { chunks } if chunks >= 1),
        "recovered job must succeed: {outcome:?}"
    );

    let (doc_status,): (String,) = sqlx::query_as("SELECT status FROM documents WHERE id = $1")
        .bind(doc_id)
        .fetch_one(app.owner())
        .await
        .unwrap();
    assert_eq!(doc_status, "ready");
}
