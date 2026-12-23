//! T9: Ingestion pipeline and idempotent persistence integration tests.
//!
//! Tests claim, download, parse, chunk, embed, and persist against a real DB
//! with RLS enforced under `app_runtime`, verifying idempotency, lease
//! enforcement, stale worker protection, and privacy logging.

use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use async_trait::async_trait;
use axum::http::StatusCode;
use bytes::Bytes;
use common_database::begin_system_tenant_tx;
use common_messaging::{IngestionEvent, StreamClient, StreamConfig};
use sha2::{Digest, Sha256};
use sqlx::Row;
use tenant_saas::{
    ai::{
        fake_vision::FakeVision, EmbeddingError, EmbeddingProvider, LlmError, LlmUsage,
        VisionCaptionRequest, VisionCaptionResult, VisionProvider,
    },
    domain::ingestion::FailureCode,
    ingestion::{
        parser::{
            BoundingBox, ElementType, ExtractedFigure, ParseLimits, ParsedDocument, Section,
            SourceType,
        },
        pdf_parser::{DoclingConfig, DoclingPdfParser, PdfParseBackendError, PdfParser},
    },
    repositories::ingestion_repo,
    services::ingestion_service::{self, IngestionDeps, ProcessOutcome},
};
use test_support::{captured_logs, TestApp};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

const FIXTURE_SIMPLE_TXT: &[u8] =
    include_bytes!("../../apps/tenant-saas/tests/fixtures/ingestion/simple.txt");
const FIXTURE_HEADINGS_MD: &[u8] =
    include_bytes!("../../apps/tenant-saas/tests/fixtures/ingestion/headings.md");
const FIXTURE_TWO_PAGES_PDF: &[u8] =
    include_bytes!("../../apps/tenant-saas/tests/fixtures/ingestion/two_pages.pdf");
const FIXTURE_CORRUPT_PDF: &[u8] =
    include_bytes!("../../apps/tenant-saas/tests/fixtures/ingestion/corrupt.pdf");
const FIXTURE_EMPTY_PDF: &[u8] =
    include_bytes!("../../apps/tenant-saas/tests/fixtures/ingestion/empty_text_layer.pdf");

struct Fixture {
    app: TestApp,
    tenant_id: Uuid,
    document_id: Uuid,
    job_id: Uuid,
    event: IngestionEvent,
    deps: IngestionDeps,
}

async fn create_fixture(filename: &str, content: &[u8]) -> Option<Fixture> {
    let app = TestApp::spawn().await?;
    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "admin", "active")
        .await;

    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            filename,
            content,
            Some("Pipeline Test Document"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");

    let document_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let event = IngestionEvent::new(job_id, tenant_id, document_id);
    let worker_id = format!("worker-test-{}", Uuid::new_v4().simple());
    let deps = IngestionDeps::new(app.state.clone(), worker_id);

    Some(Fixture {
        app,
        tenant_id,
        document_id,
        job_id,
        event,
        deps,
    })
}

// ---------------------------------------------------------------------------
// Test 1: Happy paths (TXT, MD, PDF)
// ---------------------------------------------------------------------------

#[tokio::test]
async fn happy_paths_txt_md_pdf() {
    // 1. Plain Text
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    match outcome {
        ProcessOutcome::Succeeded { chunks } => {
            assert!(chunks > 0, "expected at least one chunk");
        }
        other => panic!("expected Succeeded, got {other:?}"),
    }

    let (doc_status, chunk_count, failure_code): (String, Option<i32>, Option<String>) =
        sqlx::query_as("SELECT status, chunk_count, failure_code FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(doc_status, "ready");
    assert!(chunk_count.unwrap() > 0);
    assert!(failure_code.is_none());

    let rows = sqlx::query(
        "SELECT chunk_index, token_count, vector_dims(embedding) as dims, \
                embedding_model, embedding_version \
           FROM document_chunks \
          WHERE document_id = $1 \
          ORDER BY chunk_index ASC",
    )
    .bind(fix.document_id)
    .fetch_all(fix.app.owner())
    .await
    .unwrap();

    assert_eq!(rows.len(), chunk_count.unwrap() as usize);
    for (i, row) in rows.iter().enumerate() {
        let chunk_index: i32 = row.get("chunk_index");
        let dims: i32 = row.get("dims");
        let model: String = row.get("embedding_model");
        let version: String = row.get("embedding_version");

        assert_eq!(chunk_index, i as i32);
        assert_eq!(dims, 1536);
        assert_eq!(model, "fake:text-embedding-3-small");
        assert_eq!(version, tenant_saas::ingestion::chunker::EMBEDDING_VERSION);
    }

    // 2. Markdown
    let fix_md = match create_fixture("headings.md", FIXTURE_HEADINGS_MD).await {
        Some(f) => f,
        None => return,
    };
    let outcome_md = ingestion_service::process(&fix_md.deps, &fix_md.event).await;
    assert!(matches!(outcome_md, ProcessOutcome::Succeeded { .. }));

    let (doc_status_md,): (String,) = sqlx::query_as("SELECT status FROM documents WHERE id = $1")
        .bind(fix_md.document_id)
        .fetch_one(fix_md.app.owner())
        .await
        .unwrap();
    assert_eq!(doc_status_md, "ready");

    // 3. PDF
    let fix_pdf = match create_fixture("two_pages.pdf", FIXTURE_TWO_PAGES_PDF).await {
        Some(f) => f,
        None => return,
    };
    let outcome_pdf = ingestion_service::process(&fix_pdf.deps, &fix_pdf.event).await;
    assert!(matches!(outcome_pdf, ProcessOutcome::Succeeded { .. }));

    let (doc_status_pdf,): (String,) = sqlx::query_as("SELECT status FROM documents WHERE id = $1")
        .bind(fix_pdf.document_id)
        .fetch_one(fix_pdf.app.owner())
        .await
        .unwrap();
    assert_eq!(doc_status_pdf, "ready");
}

// ---------------------------------------------------------------------------
// Test 2: Same event twice, sequential
// ---------------------------------------------------------------------------

#[tokio::test]
async fn same_event_twice_sequential() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let outcome1 = ingestion_service::process(&fix.deps, &fix.event).await;
    assert!(matches!(outcome1, ProcessOutcome::Succeeded { .. }));

    let initial_chunk_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM document_chunks WHERE document_id = $1 ORDER BY chunk_index ASC",
    )
    .bind(fix.document_id)
    .fetch_all(fix.app.owner())
    .await
    .unwrap();

    // Second execution with same event
    let outcome2 = ingestion_service::process(&fix.deps, &fix.event).await;
    assert_eq!(outcome2, ProcessOutcome::Skipped);

    let subsequent_chunk_ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM document_chunks WHERE document_id = $1 ORDER BY chunk_index ASC",
    )
    .bind(fix.document_id)
    .fetch_all(fix.app.owner())
    .await
    .unwrap();

    assert_eq!(initial_chunk_ids, subsequent_chunk_ids);
}

// ---------------------------------------------------------------------------
// Test 3: Same event, two concurrent tasks
// ---------------------------------------------------------------------------

#[tokio::test]
async fn same_event_two_concurrent_tasks() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let deps1 = IngestionDeps::new(fix.app.state.clone(), "worker-1".into());
    let deps2 = IngestionDeps::new(fix.app.state.clone(), "worker-2".into());
    let event1 = fix.event.clone();
    let event2 = fix.event.clone();

    let task1 = tokio::spawn(async move { ingestion_service::process(&deps1, &event1).await });
    let task2 = tokio::spawn(async move { ingestion_service::process(&deps2, &event2).await });

    let (res1, res2) = tokio::join!(task1, task2);
    let (res1, res2) = (res1.unwrap(), res2.unwrap());

    let (succeeded, skipped) = match (&res1, &res2) {
        (ProcessOutcome::Succeeded { chunks }, ProcessOutcome::Skipped) => (*chunks, true),
        (ProcessOutcome::Skipped, ProcessOutcome::Succeeded { chunks }) => (*chunks, true),
        other => panic!("expected exactly one Succeeded and one Skipped, got {other:?}"),
    };
    assert!(skipped);

    let (doc_chunk_count,): (Option<i32>,) =
        sqlx::query_as("SELECT chunk_count FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(doc_chunk_count.unwrap() as usize, succeeded);

    let db_chunks: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_chunks WHERE document_id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(db_chunks as usize, succeeded);
}

// ---------------------------------------------------------------------------
// Test 4: Duplicate after a forced reprocess
// ---------------------------------------------------------------------------

#[tokio::test]
async fn duplicate_after_forced_reprocess() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let outcome1 = ingestion_service::process(&fix.deps, &fix.event).await;
    assert!(matches!(outcome1, ProcessOutcome::Succeeded { .. }));

    // Reset job to pending and document to pending through owner pool
    sqlx::query(
        "UPDATE ingestion_jobs \
            SET status = 'pending', lease_token = NULL, locked_until = NULL, attempts = 0 \
          WHERE id = $1",
    )
    .bind(fix.job_id)
    .execute(fix.app.owner())
    .await
    .unwrap();

    sqlx::query("UPDATE documents SET status = 'pending' WHERE id = $1")
        .bind(fix.document_id)
        .execute(fix.app.owner())
        .await
        .unwrap();

    // Process again with same event
    let outcome2 = ingestion_service::process(&fix.deps, &fix.event).await;
    assert!(matches!(outcome2, ProcessOutcome::Succeeded { .. }));

    let (status, count): (String, Option<i32>) =
        sqlx::query_as("SELECT status, chunk_count FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "ready");

    let chunk_rows: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_chunks WHERE document_id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(chunk_rows, count.unwrap() as i64);
}

// ---------------------------------------------------------------------------
// Test 5: Stale worker superseded
// ---------------------------------------------------------------------------

#[tokio::test]
async fn stale_worker_superseded() {
    // Expires a lease on purpose, so it must not overlap a sweep (sweeper tests).
    let _global = test_support::INGEST_GLOBAL.lock().await;
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    // Worker A claims
    let mut tx_a = begin_system_tenant_tx(&fix.app.runtime_pool, fix.tenant_id)
        .await
        .unwrap();
    let claim_a = ingestion_repo::claim(&mut tx_a, fix.job_id, fix.document_id, "worker-a", 300)
        .await
        .unwrap();
    tx_a.commit().await.unwrap();

    let claimed_a = match claim_a {
        ingestion_repo::ClaimResult::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };

    // Expire Worker A's lease via owner pool
    sqlx::query(
        "UPDATE ingestion_jobs SET locked_until = now() - interval '1 second' WHERE id = $1",
    )
    .bind(fix.job_id)
    .execute(fix.app.owner())
    .await
    .unwrap();

    // Worker B claims
    let mut tx_b = begin_system_tenant_tx(&fix.app.runtime_pool, fix.tenant_id)
        .await
        .unwrap();
    let claim_b = ingestion_repo::claim(&mut tx_b, fix.job_id, fix.document_id, "worker-b", 300)
        .await
        .unwrap();
    tx_b.commit().await.unwrap();

    let claimed_b = match claim_b {
        ingestion_repo::ClaimResult::Claimed(c) => c,
        other => panic!("expected Claimed, got {other:?}"),
    };

    // Worker B completes
    let mut tx_b_persist = begin_system_tenant_tx(&fix.app.runtime_pool, fix.tenant_id)
        .await
        .unwrap();
    let emb_b = vec![0.1f32; 1536];
    let chunks_b = [tenant_saas::repositories::chunk_repo::NewChunk {
        index: 0,
        content: "chunk by b",
        token_count: 3,
        embedding: &emb_b,
        metadata: serde_json::json!({}),
    }];
    let target = tenant_saas::domain::chunk::ChunkTarget::Shared;
    let ok_b = ingestion_repo::complete(
        &mut tx_b_persist,
        &target,
        &claimed_b,
        "text-embedding-3-small",
        "p4-v1",
        &chunks_b,
    )
    .await
    .unwrap();
    assert!(ok_b);
    tx_b_persist.commit().await.unwrap();

    let chunk_ids_b: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM document_chunks WHERE document_id = $1")
            .bind(fix.document_id)
            .fetch_all(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(chunk_ids_b.len(), 1);

    // Worker A now attempts to complete with its stale lease token
    let mut tx_a_persist = begin_system_tenant_tx(&fix.app.runtime_pool, fix.tenant_id)
        .await
        .unwrap();
    let emb_a = vec![0.2f32; 1536];
    let chunks_a = [tenant_saas::repositories::chunk_repo::NewChunk {
        index: 0,
        content: "chunk by a",
        token_count: 3,
        embedding: &emb_a,
        metadata: serde_json::json!({}),
    }];
    let ok_a = ingestion_repo::complete(
        &mut tx_a_persist,
        &target,
        &claimed_a,
        "text-embedding-3-small",
        "p4-v1",
        &chunks_a,
    )
    .await
    .unwrap();
    assert!(!ok_a, "stale worker A must not complete");
    tx_a_persist.rollback().await.unwrap();

    // Verify B's chunk IDs survived
    let final_chunk_ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM document_chunks WHERE document_id = $1")
            .bind(fix.document_id)
            .fetch_all(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(chunk_ids_b, final_chunk_ids);
}

// ---------------------------------------------------------------------------
// Test 6: Lease lost during embedding
// ---------------------------------------------------------------------------

struct LeaseExpiringEmbedder {
    calls: AtomicUsize,
    owner_pool: sqlx::PgPool,
    job_id: Uuid,
}

#[async_trait]
impl EmbeddingProvider for LeaseExpiringEmbedder {
    fn model(&self) -> &str {
        "lease-expiring"
    }
    fn dim(&self) -> usize {
        1536
    }
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        let call_idx = self.calls.fetch_add(1, Ordering::SeqCst);
        if call_idx == 0 {
            // Invalidate the lease token in DB during batch 0
            sqlx::query("UPDATE ingestion_jobs SET lease_token = gen_random_uuid() WHERE id = $1")
                .bind(self.job_id)
                .execute(&self.owner_pool)
                .await
                .unwrap();
        }
        Ok(inputs.iter().map(|_| vec![0.1f32; 1536]).collect())
    }
}

#[tokio::test]
async fn lease_lost_during_embedding() {
    let fix = match create_fixture("headings.md", FIXTURE_HEADINGS_MD).await {
        Some(f) => f,
        None => return,
    };

    let embedder = Arc::new(LeaseExpiringEmbedder {
        calls: AtomicUsize::new(0),
        owner_pool: fix.app.owner().clone(),
        job_id: fix.job_id,
    });

    let state = fix.app.state.clone().with_embedder(embedder.clone());
    let deps = IngestionDeps::new(state, "lease-test-worker".into());

    let outcome = ingestion_service::process(&deps, &fix.event).await;
    assert_eq!(outcome, ProcessOutcome::Superseded);

    // Verify no further calls beyond the first
    assert_eq!(embedder.calls.load(Ordering::SeqCst), 1);
}

// ---------------------------------------------------------------------------
// Test 7: Document deleted after claim, before persist
// ---------------------------------------------------------------------------

struct DeletingEmbedder {
    owner_pool: sqlx::PgPool,
    document_id: Uuid,
}

#[async_trait]
impl EmbeddingProvider for DeletingEmbedder {
    fn model(&self) -> &str {
        "deleting"
    }
    fn dim(&self) -> usize {
        1536
    }
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        // Soft delete the document during embedding
        sqlx::query("UPDATE documents SET status = 'deleted', deleted_at = now() WHERE id = $1")
            .bind(self.document_id)
            .execute(&self.owner_pool)
            .await
            .unwrap();
        Ok(inputs.iter().map(|_| vec![0.1f32; 1536]).collect())
    }
}

#[tokio::test]
async fn document_deleted_after_claim_before_persist() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let embedder = Arc::new(DeletingEmbedder {
        owner_pool: fix.app.owner().clone(),
        document_id: fix.document_id,
    });

    let state = fix.app.state.clone().with_embedder(embedder);
    let deps = IngestionDeps::new(state, "del-worker".into());

    let outcome = ingestion_service::process(&deps, &fix.event).await;
    assert_eq!(outcome, ProcessOutcome::Superseded);

    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM document_chunks WHERE document_id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(count, 0);

    let deleted_at: Option<chrono::DateTime<chrono::Utc>> =
        sqlx::query_scalar("SELECT deleted_at FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert!(deleted_at.is_some());
}

// ---------------------------------------------------------------------------
// Test 8: Event with Tenant B and Tenant A's job
// ---------------------------------------------------------------------------

#[tokio::test]
async fn event_cross_tenant_mismatch_poison() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let other_tenant_id = Uuid::new_v4();
    let poison_event = IngestionEvent::new(fix.job_id, other_tenant_id, fix.document_id);

    let outcome = ingestion_service::process(&fix.deps, &poison_event).await;
    assert_eq!(outcome, ProcessOutcome::Poison);

    // Job and document remain untouched in Tenant A
    let (status,): (String,) = sqlx::query_as("SELECT status FROM ingestion_jobs WHERE id = $1")
        .bind(fix.job_id)
        .fetch_one(fix.app.owner())
        .await
        .unwrap();
    assert_eq!(status, "pending");
}

// ---------------------------------------------------------------------------
// Test 9: Object removed from storage
// ---------------------------------------------------------------------------

#[tokio::test]
async fn object_missing_from_storage() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let (object_key,): (String,) = sqlx::query_as("SELECT object_key FROM documents WHERE id = $1")
        .bind(fix.document_id)
        .fetch_one(fix.app.owner())
        .await
        .unwrap();

    fix.app.state.storage.delete(&object_key).await.unwrap();

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    assert_eq!(
        outcome,
        ProcessOutcome::Failed {
            code: FailureCode::ObjectMissing
        }
    );

    let (status, failure_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, failure_code FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(failure_code.as_deref(), Some("OBJECT_MISSING"));
}

// ---------------------------------------------------------------------------
// Test 10: Object bytes replaced
// ---------------------------------------------------------------------------

#[tokio::test]
async fn object_corrupt_mismatch() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let (object_key,): (String,) = sqlx::query_as("SELECT object_key FROM documents WHERE id = $1")
        .bind(fix.document_id)
        .fetch_one(fix.app.owner())
        .await
        .unwrap();

    fix.app
        .state
        .storage
        .put(&object_key, Bytes::from_static(b"tampered content"))
        .await
        .unwrap();

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    assert_eq!(
        outcome,
        ProcessOutcome::Failed {
            code: FailureCode::ObjectCorrupt
        }
    );

    let (status, failure_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, failure_code FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(failure_code.as_deref(), Some("OBJECT_CORRUPT"));
}

// ---------------------------------------------------------------------------
// Test 11: Corrupt PDF fixture
// ---------------------------------------------------------------------------

#[tokio::test]
async fn corrupt_pdf_fixture() {
    let fix = match create_fixture("corrupt.pdf", FIXTURE_CORRUPT_PDF).await {
        Some(f) => f,
        None => return,
    };

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    assert_eq!(
        outcome,
        ProcessOutcome::Failed {
            code: FailureCode::ParseFailed
        }
    );

    let (status, failure_code, failure_detail): (String, Option<String>, Option<String>) =
        sqlx::query_as("SELECT status, failure_code, failure_detail FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(failure_code.as_deref(), Some("PARSE_FAILED"));
    let detail = failure_detail.unwrap();
    assert!(detail.contains("corrupt document"));
    assert!(!detail.contains("raw/"));
}

// ---------------------------------------------------------------------------
// Test 12: Empty-text-layer PDF
// ---------------------------------------------------------------------------

#[tokio::test]
async fn empty_text_layer_pdf() {
    let fix = match create_fixture("empty_text_layer.pdf", FIXTURE_EMPTY_PDF).await {
        Some(f) => f,
        None => return,
    };

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    assert_eq!(
        outcome,
        ProcessOutcome::Failed {
            code: FailureCode::DocumentEmpty
        }
    );

    let (status, failure_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, failure_code FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(failure_code.as_deref(), Some("DOCUMENT_EMPTY"));
}

// ---------------------------------------------------------------------------
// Test 13: Wrong embedding dimension
// ---------------------------------------------------------------------------

struct WrongDimEmbedder;

#[async_trait]
impl EmbeddingProvider for WrongDimEmbedder {
    fn model(&self) -> &str {
        "wrong-dim"
    }
    fn dim(&self) -> usize {
        1536
    }
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        // Return 768 dimensions instead of 1536
        Ok(inputs.iter().map(|_| vec![0.1f32; 768]).collect())
    }
}

#[tokio::test]
async fn scripted_embedder_wrong_dimension() {
    let fix = match create_fixture("simple.txt", FIXTURE_SIMPLE_TXT).await {
        Some(f) => f,
        None => return,
    };

    let state = fix
        .app
        .state
        .clone()
        .with_embedder(Arc::new(WrongDimEmbedder));
    let deps = IngestionDeps::new(state, "dim-worker".into());

    let outcome = ingestion_service::process(&deps, &fix.event).await;
    assert_eq!(
        outcome,
        ProcessOutcome::Failed {
            code: FailureCode::EmbeddingInvalid
        }
    );

    let (status, failure_code): (String, Option<String>) =
        sqlx::query_as("SELECT status, failure_code FROM documents WHERE id = $1")
            .bind(fix.document_id)
            .fetch_one(fix.app.owner())
            .await
            .unwrap();
    assert_eq!(status, "failed");
    assert_eq!(failure_code.as_deref(), Some("EMBEDDING_INVALID_RESPONSE"));
}

// ---------------------------------------------------------------------------
// Test 14: Log privacy check
// ---------------------------------------------------------------------------

#[tokio::test]
async fn logs_contain_no_object_key_or_content() {
    let secret_sentence = "SecretSentenceUniqueToThisPrivacyCheck2026";
    let content = format!("Header\n\n{secret_sentence}\n\nFooter");

    let fix = match create_fixture("privacy.txt", content.as_bytes()).await {
        Some(f) => f,
        None => return,
    };

    let (object_key,): (String,) = sqlx::query_as("SELECT object_key FROM documents WHERE id = $1")
        .bind(fix.document_id)
        .fetch_one(fix.app.owner())
        .await
        .unwrap();

    let outcome = ingestion_service::process(&fix.deps, &fix.event).await;
    assert!(matches!(outcome, ProcessOutcome::Succeeded { .. }));

    let logs = captured_logs();
    assert!(
        !logs.contains(secret_sentence),
        "captured logs must never contain document text"
    );
    assert!(
        !logs.contains(&object_key),
        "captured logs must never contain object storage keys"
    );
}

// ---------------------------------------------------------------------------
// Test 15: Consumer end to end
// ---------------------------------------------------------------------------

#[tokio::test]
async fn consumer_end_to_end() {
    let app = match TestApp::spawn().await {
        Some(a) => a,
        None => return,
    };

    let stream = format!("test:consumer:{}", Uuid::new_v4());
    let streams = Arc::new(
        StreamClient::new_lazy(StreamConfig::new(
            &app.state.config.redis.url,
            &stream,
            "test-group",
        ))
        .unwrap(),
    );

    if !streams.health().await {
        assert!(
            std::env::var_os("CI").is_none(),
            "Redis must be reachable in CI for the consumer end-to-end test"
        );
        eprintln!("Redis unreachable: skipping consumer end-to-end test");
        return;
    }
    streams.ensure_group().await.unwrap();

    let cancel = CancellationToken::new();
    let deps = Arc::new(IngestionDeps::new(
        app.state.clone(),
        format!("consumer-test-{}", Uuid::new_v4().simple()),
    ));

    let consumer_handle = tokio::spawn(tenant_saas::workers::ingestion_consumer::run(
        deps.clone(),
        streams.clone(),
        cancel.clone(),
    ));

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "admin", "active")
        .await;

    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "consumer.txt",
            FIXTURE_SIMPLE_TXT,
            Some("Consumer Document"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");

    let document_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let event = IngestionEvent::new(job_id, tenant_id, document_id);
    let outbox_id = Uuid::new_v4();

    streams.publish(&event, outbox_id).await.unwrap();

    // Wait up to 10 seconds for document to become ready
    let mut ready = false;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        let (status,): (String,) = sqlx::query_as("SELECT status FROM documents WHERE id = $1")
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
        if status == "ready" {
            ready = true;
            break;
        }
    }
    assert!(ready, "document did not reach 'ready' status within 10s");

    // Check message is acknowledged (pending == 0)
    let stats = streams.stats().await.unwrap();
    assert_eq!(
        stats.pending, 0,
        "expected pending stream messages to be 0 after ack"
    );

    cancel.cancel();
    let _ = consumer_handle.await;

    // Clean up Redis stream
    let client = redis::Client::open(app.state.config.redis.url.as_str()).unwrap();
    if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
        let _: Result<(), _> = redis::AsyncCommands::del(&mut conn, &stream).await;
    }
}

struct GatedEmbedder {
    entered: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}

#[async_trait]
impl EmbeddingProvider for GatedEmbedder {
    fn provider_name(&self) -> &'static str {
        "gated"
    }
    fn model(&self) -> &str {
        "gated-embed"
    }
    fn dim(&self) -> usize {
        1536
    }
    async fn embed(&self, inputs: &[String]) -> Result<Vec<Vec<f32>>, EmbeddingError> {
        self.entered.notify_waiters();
        self.release.notified().await;
        Ok(inputs.iter().map(|_| vec![0.1f32; 1536]).collect())
    }
}

#[tokio::test]
async fn worker_graceful_shutdown_drains_in_flight_job_to_commit_and_ack() {
    let app = match TestApp::spawn().await {
        Some(a) => a,
        None => return,
    };

    let stream = format!("test:drain:{}", Uuid::new_v4());
    let streams = Arc::new(
        StreamClient::new_lazy(StreamConfig::new(
            &app.state.config.redis.url,
            &stream,
            "test-group",
        ))
        .unwrap(),
    );
    if !streams.health().await {
        eprintln!("Redis unreachable: skipping shutdown drain test");
        return;
    }
    streams.ensure_group().await.unwrap();

    let entered = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let gated_state = app.state.clone().with_embedder(Arc::new(GatedEmbedder {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    }));

    let cancel = CancellationToken::new();
    let deps = Arc::new(IngestionDeps::new(
        gated_state,
        format!("drain-worker-{}", Uuid::new_v4().simple()),
    ));

    let consumer_handle = tokio::spawn(tenant_saas::workers::ingestion_consumer::run(
        deps,
        streams.clone(),
        cancel.clone(),
    ));

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "admin", "active")
        .await;
    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "drain.txt",
            FIXTURE_SIMPLE_TXT,
            Some("Drain Doc"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let document_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    streams
        .publish(
            &IngestionEvent::new(job_id, tenant_id, document_id),
            Uuid::new_v4(),
        )
        .await
        .unwrap();

    // Wait until the consumer is mid-job inside GatedEmbedder::embed(), then trigger cancel.
    tokio::time::timeout(Duration::from_secs(10), entered.notified())
        .await
        .expect("worker entered embed");
    cancel.cancel();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !consumer_handle.is_finished(),
        "consumer must wait for in-flight delivery instead of dropping it"
    );

    release.notify_waiters();
    tokio::time::timeout(Duration::from_secs(10), consumer_handle)
        .await
        .expect("consumer drained")
        .expect("consumer task clean");

    let (doc_status,): (String,) = sqlx::query_as("SELECT status FROM documents WHERE id = $1")
        .bind(document_id)
        .fetch_one(app.owner())
        .await
        .unwrap();
    assert_eq!(doc_status, "ready");
    assert_eq!(streams.stats().await.unwrap().pending, 0);

    let client = redis::Client::open(app.state.config.redis.url.as_str()).unwrap();
    if let Ok(mut conn) = client.get_multiplexed_async_connection().await {
        let _: Result<(), _> = redis::AsyncCommands::del(&mut conn, &stream).await;
    }
}

#[tokio::test]
async fn ingestion_meters_usage_enforces_ai_quota_and_matches_pdf_ligatures() {
    let Some(app) = test_support::TestApp::spawn_with_options(test_support::TestAppOptions {
        quota_free_max_monthly_tokens: Some(50),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    // 1. Upload & process a PDF containing UTF-16BE / ToUnicode ligatures (ﬁ = FB01, ﬂ = FB02).
    let cmap_bytes = b"/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n2 beginbfchar\n<01> <FB01>\n<02> <FB02>\nendbfchar\nendcmap\n";
    let mut stream_bytes = b"BT\n/F1 12 Tf\n72 720 Td\n(con".to_vec();
    stream_bytes.push(0x01);
    stream_bytes.extend_from_slice(b"dential work");
    stream_bytes.push(0x02);
    stream_bytes.extend_from_slice(b"ow policy) Tj\nET\n");

    let mut ligature_pdf: Vec<u8> = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::with_capacity(7);
    offsets.push(0usize);

    let objects: Vec<Vec<u8>> = vec![
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Count 1 /Kids [3 0 R] >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 6 0 R >>\nendobj\n".to_vec(),
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding /ToUnicode 5 0 R >>\nendobj\n".to_vec(),
        {
            let mut o = format!("5 0 obj\n<< /Length {} >>\nstream\n", cmap_bytes.len()).into_bytes();
            o.extend_from_slice(cmap_bytes);
            o.extend_from_slice(b"\nendstream\nendobj\n");
            o
        },
        {
            let mut o = format!("6 0 obj\n<< /Length {} >>\nstream\n", stream_bytes.len()).into_bytes();
            o.extend_from_slice(&stream_bytes);
            o.extend_from_slice(b"\nendstream\nendobj\n");
            o
        },
    ];
    for obj in objects {
        offsets.push(ligature_pdf.len());
        ligature_pdf.extend_from_slice(&obj);
    }
    let xref_offset = ligature_pdf.len();
    ligature_pdf.extend_from_slice(b"xref\n0 7\n0000000000 65535 f \n");
    for offset in &offsets[1..] {
        ligature_pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    ligature_pdf.extend_from_slice(
        format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes(),
    );

    let (s, body) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "ligatures.pdf",
            &ligature_pdf,
            Some("Ligatures Policy"),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{body}");
    let doc_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let deps = IngestionDeps::new(app.state.clone(), "ligature-worker".into());
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(
        matches!(outcome, ProcessOutcome::Succeeded { .. }),
        "{outcome:?}"
    );

    // FTS search for ASCII "confidential" & "workflow" matches the normalized ligature chunks.
    let (s_search, b_search) = app
        .request(
            axum::http::Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(serde_json::json!({ "query": "confidential workflow" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s_search, StatusCode::OK, "{b_search}");
    assert!(
        !b_search["results"].as_array().unwrap().is_empty(),
        "normalized ligature PDF must match FTS search: {b_search}"
    );

    // usage_records must contain operation = 'ingestion_embed' for this job.
    let (op, emb_tokens, row_outcome): (String, i32, String) = sqlx::query_as(
        "SELECT operation, embedding_tokens, outcome \
           FROM usage_records \
          WHERE tenant_id = $1 AND request_id = $2",
    )
    .bind(tenant_id)
    .bind(format!("job:{job_id}"))
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(op, "ingestion_embed");
    assert_eq!(row_outcome, "succeeded");
    assert!(emb_tokens > 0);

    // 2. Push tenant over monthly token limit (50) and verify fast-reject on upload & retry,
    //    plus worker QuotaExceeded stop for an already-queued job.
    let (s_up2, b_up2) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "queued.txt",
            b"Already uploaded before hitting quota",
            None,
        )
        .await;
    assert_eq!(s_up2, StatusCode::ACCEPTED, "{b_up2}");
    let doc2_id: Uuid = b_up2["id"].as_str().unwrap().parse().unwrap();
    let (job2_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc2_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    sqlx::query(
        "INSERT INTO usage_records \
             (tenant_id, actor_user_id, request_id, operation, provider, model, \
              prompt_version, outcome, input_tokens, output_tokens, embedding_tokens, \
              estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, 'over-cap', 'ingestion_embed', 'fake', 'fake:text-embedding-3-small', \
                 'p4-v2', 'succeeded', 0, 0, 60, 0.001, 5)",
    )
    .bind(tenant_id)
    .bind(owner.user_id)
    .execute(app.owner())
    .await
    .unwrap();

    // New upload rejected at API gate with 429 RATE_LIMITED.
    let (s_blocked, _) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "blocked.txt",
            b"Should be quota rejected",
            None,
        )
        .await;
    assert_eq!(s_blocked, StatusCode::TOO_MANY_REQUESTS);

    // Already-queued job hitting worker fails permanently with QUOTA_EXCEEDED.
    let q_outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job2_id, tenant_id, doc2_id)).await;
    assert_eq!(
        q_outcome,
        ProcessOutcome::Failed {
            code: FailureCode::QuotaExceeded
        }
    );

    // Manual retry while still over monthly quota is also blocked with 429 RATE_LIMITED.
    let (s_retry, _) = app
        .request(
            axum::http::Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc2_id}/retry"),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s_retry, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn docling_parser_persists_table_provenance_trips_breaker_and_supports_fallback() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    // Spin up a local mock docling-serve endpoint controlled by an atomic mode flag:
    // 0 = return DoclingDocument JSON with a complex table, 1 = return HTTP 503.
    let mode = Arc::new(AtomicUsize::new(0));
    let hits = Arc::new(AtomicUsize::new(0));
    let mode_h = mode.clone();
    let hits_h = hits.clone();
    let mock_router = axum::Router::new().route(
        "/v1/convert/file",
        axum::routing::post(move || {
            let mode = mode_h.clone();
            let hits = hits_h.clone();
            async move {
                use axum::response::IntoResponse as _;
                hits.fetch_add(1, Ordering::SeqCst);
                if mode.load(Ordering::SeqCst) == 1 {
                    return (StatusCode::SERVICE_UNAVAILABLE, "docling overloaded")
                        .into_response();
                }
                axum::Json(serde_json::json!({
                    "status": "success",
                    "errors": [],
                    "document": {
                        "schema_name": "DoclingDocument",
                        "version": "1.13.0",
                        "json_content": {
                            "schema_name": "DoclingDocument",
                            "version": "1.13.0",
                            "body": {
                                "children": [
                                    { "$ref": "#/texts/0" },
                                    { "$ref": "#/tables/0" }
                                ]
                            },
                            "texts": [
                                { "label": "section_header", "level": 2, "text": "2. Latency SLA", "prov": [{ "page_no": 2 }] },
                                { "label": "caption", "text": "Table 1: Regional Latency Targets", "prov": [{ "page_no": 2 }] }
                            ],
                            "tables": [
                                {
                                    "captions": [{ "$ref": "#/texts/1" }],
                                    "prov": [{ "page_no": 2, "bbox": { "l": 72.0, "t": 620.0, "r": 500.0, "b": 420.0, "coord_origin": "BOTTOMLEFT" } }],
                                    "data": {
                                        "num_rows": 2,
                                        "num_cols": 2,
                                        "table_cells": [
                                            { "text": "Region", "start_row_offset_idx": 0, "end_row_offset_idx": 1, "start_col_offset_idx": 0, "end_col_offset_idx": 1, "column_header": true },
                                            { "text": "P99 Target", "start_row_offset_idx": 0, "end_row_offset_idx": 1, "start_col_offset_idx": 1, "end_col_offset_idx": 2, "column_header": true },
                                            { "text": "eu-central-1", "start_row_offset_idx": 1, "end_row_offset_idx": 2, "start_col_offset_idx": 0, "end_col_offset_idx": 1 },
                                            { "text": "42ms", "start_row_offset_idx": 1, "end_row_offset_idx": 2, "start_col_offset_idx": 1, "end_col_offset_idx": 2 }
                                        ]
                                    }
                                }
                            ]
                        }
                    }
                }))
                .into_response()
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move {
        axum::serve(listener, mock_router).await.unwrap();
    });

    let docling = Arc::new(
        DoclingPdfParser::new(DoclingConfig {
            base_url,
            timeout: Duration::from_secs(5),
            do_ocr: true,
            force_ocr: false,
            table_mode: "accurate".into(),
            include_images: false,
            do_picture_classification: false,
            images_scale: 2.0,
        })
        .unwrap(),
    );

    let state = app.state.clone().with_pdf_parser(docling.clone());
    let deps = IngestionDeps::new(state.clone(), "docling-worker".into());

    let unique_pdf = |tag: &str| {
        let mut bytes = FIXTURE_TWO_PAGES_PDF.to_vec();
        bytes.extend_from_slice(format!("\n% {tag}\n").as_bytes());
        bytes
    };

    // 1. Happy path: Docling table provenance & p4-v3 stored in document_chunks.metadata.
    let (s, b) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "sla.pdf",
            &unique_pdf("sla"),
            Some("SLA Table Doc"),
        )
        .await;
    assert_eq!(s, StatusCode::ACCEPTED, "{b}");
    let doc_id: Uuid = b["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_id)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(matches!(outcome, ProcessOutcome::Succeeded { chunks: 1 }));
    assert_eq!(hits.load(Ordering::SeqCst), 1);

    let (content, version, meta): (String, String, serde_json::Value) = sqlx::query_as(
        "SELECT content, embedding_version, metadata \
           FROM document_chunks WHERE document_id = $1",
    )
    .bind(doc_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(version, "p4-v3");
    assert!(content.contains("| eu-central-1 | 42ms |"), "{content}");
    assert_eq!(meta["element_type"], "table");
    assert_eq!(meta["source_type"], "extracted");
    assert_eq!(meta["parser"], "docling");
    assert_eq!(meta["parser_version"], "docling-1.13.0");
    assert_eq!(meta["page_start"], 2);
    assert_eq!(meta["caption"], "Table 1: Regional Latency Targets");
    assert!(meta["bbox"].is_object());

    // Hybrid search finds table cell content.
    let (s_search, b_search) = app
        .request(
            axum::http::Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(serde_json::json!({ "query": "eu-central-1 42ms" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s_search, StatusCode::OK, "{b_search}");
    assert!(!b_search["results"].as_array().unwrap().is_empty());

    // 2. Docling 503 x3 -> transient PARSER_UNAVAILABLE + breaker opens -> 4th fast-fails (0 HTTP hits).
    mode.store(1, Ordering::SeqCst);
    for attempt in 1..=4 {
        let (su, bu) = app
            .upload_file(
                tenant_id,
                &owner.access_token,
                &format!("fail-{attempt}.pdf"),
                &unique_pdf(&format!("fail-{attempt}")),
                None,
            )
            .await;
        assert_eq!(su, StatusCode::ACCEPTED, "{bu}");
        let fail_doc: Uuid = bu["id"].as_str().unwrap().parse().unwrap();
        let (fail_job,): (Uuid,) = sqlx::query_as(
            "SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2",
        )
        .bind(tenant_id)
        .bind(fail_doc)
        .fetch_one(app.owner())
        .await
        .unwrap();

        let out =
            ingestion_service::process(&deps, &IngestionEvent::new(fail_job, tenant_id, fail_doc))
                .await;
        assert!(
            matches!(out, ProcessOutcome::RetryScheduled { .. }),
            "attempt {attempt}: {out:?}"
        );
        let (err_code,): (Option<String>,) =
            sqlx::query_as("SELECT last_error_code FROM ingestion_jobs WHERE id = $1")
                .bind(fail_job)
                .fetch_one(app.owner())
                .await
                .unwrap();
        assert_eq!(err_code.as_deref(), Some("PARSER_UNAVAILABLE"));
    }
    // 1 initial success + 3 503 failures = 4 total HTTP hits; 4th failure was fast-failed by breaker.
    assert_eq!(hits.load(Ordering::SeqCst), 4);
    assert!(state.docling_breaker.is_open_snapshot());

    // 3. With docling_fallback_to_builtin = true, open breaker falls back cleanly to BuiltinPdfParser.
    let mut cfg_fb = (*state.config).clone();
    cfg_fb.ingestion.docling_fallback_to_builtin = true;
    let mut state_fb = state.clone();
    state_fb.config = Arc::new(cfg_fb);
    let deps_fb = IngestionDeps::new(state_fb, "docling-fb-worker".into());

    let (sfb, bfb) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "fallback.pdf",
            &unique_pdf("fallback"),
            None,
        )
        .await;
    assert_eq!(sfb, StatusCode::ACCEPTED, "{bfb}");
    let fb_doc: Uuid = bfb["id"].as_str().unwrap().parse().unwrap();
    let (fb_job,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(fb_doc)
            .fetch_one(app.owner())
            .await
            .unwrap();

    let fb_out =
        ingestion_service::process(&deps_fb, &IngestionEvent::new(fb_job, tenant_id, fb_doc)).await;
    assert!(
        matches!(fb_out, ProcessOutcome::Succeeded { .. }),
        "{fb_out:?}"
    );
    assert_eq!(hits.load(Ordering::SeqCst), 4, "must not hit open docling");

    let (fb_meta,): (serde_json::Value,) =
        sqlx::query_as("SELECT metadata FROM document_chunks WHERE document_id = $1 LIMIT 1")
            .bind(fb_doc)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(fb_meta["parser"], "builtin");
}

// ---------------------------------------------------------------------------
// Step 2: Selective Vision Captioning Integration Tests
// ---------------------------------------------------------------------------

struct ScriptedPdfParser {
    doc: ParsedDocument,
}

#[async_trait]
impl PdfParser for ScriptedPdfParser {
    fn parser_name(&self) -> &'static str {
        "docling"
    }

    async fn parse_pdf(
        &self,
        _bytes: &[u8],
        _limits: &ParseLimits,
        _timeout: Duration,
    ) -> Result<ParsedDocument, PdfParseBackendError> {
        Ok(self.doc.clone())
    }
}

fn sample_figure(
    index: usize,
    page: u32,
    insert_after_section: usize,
    w: u32,
    h: u32,
    caption: Option<&str>,
    seed: u8,
) -> ExtractedFigure {
    ExtractedFigure {
        figure_id: format!("fig-{:03}", index + 1),
        figure_index: index,
        page,
        insert_after_section,
        heading: Some("2. Network Topology".into()),
        heading_path: vec!["Architecture Guide".into(), "2. Network Topology".into()],
        surrounding_text: "Network architecture and gateway routing.".into(),
        caption: caption.map(str::to_owned),
        classification: None,
        embedded_text: Vec::new(),
        width_px: w,
        height_px: h,
        page_area_bps: 800,
        bbox: Some(BoundingBox {
            l: 72.0,
            t: 610.0,
            r: 520.0,
            b: 280.0,
            coord_origin: "BOTTOMLEFT".into(),
        }),
        mime_type: "image/png".into(),
        image_bytes: vec![seed; 256],
    }
}

/// Seeds a pending PDF document and ingestion job directly without creating an
/// `outbox_events` row, so local background workers never race to claim it.
async fn seed_pending_pdf_without_outbox(
    app: &TestApp,
    tenant_id: Uuid,
    uploaded_by: Uuid,
    filename: &str,
    pdf_bytes: &[u8],
    title: &str,
) -> (Uuid, Uuid) {
    let doc_id = Uuid::new_v4();
    let job_id = Uuid::new_v4();
    let object_key = format!("tenants/{tenant_id}/documents/{doc_id}/{filename}");
    let content_hash: String = Sha256::digest(pdf_bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    app.state
        .storage
        .put(&object_key, Bytes::copy_from_slice(pdf_bytes))
        .await
        .expect("put pdf in storage");

    let mut tx = app.owner_scoped_tx(tenant_id, uploaded_by).await;
    sqlx::query(
        "INSERT INTO documents \
             (id, tenant_id, uploaded_by, title, original_filename, content_hash, \
              object_key, mime_type, size_bytes, status) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'application/pdf', $8, 'pending')",
    )
    .bind(doc_id)
    .bind(tenant_id)
    .bind(uploaded_by)
    .bind(title)
    .bind(filename)
    .bind(&content_hash)
    .bind(&object_key)
    .bind(pdf_bytes.len() as i64)
    .execute(&mut *tx)
    .await
    .expect("insert document");

    sqlx::query(
        "INSERT INTO ingestion_jobs (id, tenant_id, document_id, status, max_attempts) \
         VALUES ($1, $2, $3, 'pending', 5)",
    )
    .bind(job_id)
    .bind(tenant_id)
    .bind(doc_id)
    .execute(&mut *tx)
    .await
    .expect("insert ingestion job");
    tx.commit().await.expect("commit seeded pdf");

    (doc_id, job_id)
}

#[tokio::test]
async fn vision_captioning_persists_figure_chunks_usage_and_is_searchable() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    // 3 extracted figures:
    // - fig-001: unlabeled compact 80x80 icon (dropped by figure_filter)
    // - fig-002: 400x300 crop whose caption triggers DECORATIVE in FakeVision (skipped, usage recorded)
    // - fig-003: 500x350 architecture diagram captioned and emitted as dedicated Figure chunk
    let mut compact_icon = sample_figure(0, 1, 1, 80, 80, None, 1);
    compact_icon.surrounding_text = "Unrelated footnote.".into();
    compact_icon.page_area_bps = 100;

    let decorative_banner = sample_figure(1, 1, 1, 400, 300, Some("DECORATIVE"), 2);
    let arch_diagram = sample_figure(
        2,
        2,
        1,
        500,
        350,
        Some("Figure 1: Zero-Trust Gateway Mesh"),
        3,
    );

    let parsed = ParsedDocument {
        sections: vec![Section {
            text: "## 2. Network Topology\n\nAll ingress traffic passes through the regional edge."
                .into(),
            page: Some(1),
            heading: Some("2. Network Topology".into()),
            heading_path: vec!["Architecture Guide".into(), "2. Network Topology".into()],
            heading_level: Some(2),
            element_type: ElementType::Text,
            source_type: SourceType::Extracted,
            figure_id: None,
            caption: None,
            bbox: None,
        }],
        char_count: 78,
        parser_name: "docling".into(),
        parser_version: "docling-1.43.0".into(),
        figures: vec![compact_icon, decorative_banner, arch_diagram],
    };

    let pdf_parser = Arc::new(ScriptedPdfParser { doc: parsed });
    let vision: Arc<dyn VisionProvider> = Arc::new(FakeVision::new("gpt-4.1-mini"));
    let state = app
        .state
        .clone()
        .with_pdf_parser(pdf_parser)
        .with_vision(Some(vision));
    let deps = IngestionDeps::new(state, "vision-worker-1".into());

    let mut pdf_bytes = FIXTURE_TWO_PAGES_PDF.to_vec();
    pdf_bytes.extend_from_slice(b"\n% vision-happy-path\n");
    let (doc_id, job_id) = seed_pending_pdf_without_outbox(
        &app,
        tenant_id,
        owner.user_id,
        "arch.pdf",
        &pdf_bytes,
        "Architecture Guide",
    )
    .await;

    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(
        matches!(outcome, ProcessOutcome::Succeeded { chunks: 2 }),
        "expected 2 chunks (prose + 1 figure), got {outcome:?}"
    );

    let rows = sqlx::query(
        "SELECT chunk_index, content, metadata \
           FROM document_chunks WHERE document_id = $1 ORDER BY chunk_index ASC",
    )
    .bind(doc_id)
    .fetch_all(app.owner())
    .await
    .unwrap();
    assert_eq!(rows.len(), 2);

    let prose_meta: serde_json::Value = rows[0].get("metadata");
    assert_eq!(prose_meta["element_type"], "text");
    assert_eq!(prose_meta["source_type"], "extracted");
    assert!(prose_meta.get("vision_model").is_none());

    let fig_content: String = rows[1].get("content");
    let fig_meta: serde_json::Value = rows[1].get("metadata");
    assert!(fig_content.contains("fig-003"), "{fig_content}");
    assert!(
        fig_content.contains("Zero-Trust Gateway Mesh"),
        "{fig_content}"
    );
    assert_eq!(fig_meta["element_type"], "figure");
    assert_eq!(fig_meta["source_type"], "vision_generated");
    assert_eq!(fig_meta["figure_id"], "fig-003");
    assert_eq!(fig_meta["parser"], "docling");
    assert_eq!(fig_meta["parser_version"], "docling-1.43.0");
    assert_eq!(fig_meta["vision_model"], "gpt-4.1-mini");
    assert_eq!(fig_meta["page_start"], 2);
    assert_eq!(fig_meta["caption"], "Figure 1: Zero-Trust Gateway Mesh");
    assert!(fig_meta["bbox"].is_object());

    // Hybrid search finds the vision-generated figure chunk.
    let (s_search, b_search) = app
        .request(
            axum::http::Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(serde_json::json!({ "query": "Zero-Trust Gateway Mesh" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s_search, StatusCode::OK, "{b_search}");
    let results = b_search["results"].as_array().unwrap();
    assert!(!results.is_empty());

    // usage_records contains an ingestion_vision row with nonzero tokens.
    let (op, provider, model, prompt_ver, outcome_str, in_tok, out_tok): (
        String,
        String,
        String,
        String,
        String,
        i32,
        i32,
    ) = sqlx::query_as(
        "SELECT operation, provider, model, prompt_version, outcome, input_tokens, output_tokens \
           FROM usage_records \
          WHERE tenant_id = $1 AND operation = 'ingestion_vision'",
    )
    .bind(tenant_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(op, "ingestion_vision");
    assert_eq!(provider, "fake");
    assert_eq!(model, "gpt-4.1-mini");
    assert_eq!(prompt_ver, tenant_saas::ai::VISION_PROMPT_VERSION);
    assert_eq!(outcome_str, "succeeded");
    assert!(in_tok > 0);
    assert!(out_tok > 0);
}

#[tokio::test]
async fn vision_captioning_retries_transient_errors_and_fails_open_on_outage() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    struct FlakyVision {
        fail_first_n: usize,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl VisionProvider for FlakyVision {
        fn provider_name(&self) -> &'static str {
            "fake"
        }
        fn model(&self) -> &str {
            "gpt-4.1-mini"
        }
        async fn caption(
            &self,
            req: &VisionCaptionRequest,
        ) -> Result<VisionCaptionResult, LlmError> {
            let n = self.calls.fetch_add(1, Ordering::SeqCst);
            if n < self.fail_first_n {
                return Err(LlmError::Transient {
                    reason: "rate limited".into(),
                    retry_after: Some(Duration::ZERO),
                });
            }
            Ok(VisionCaptionResult {
                description: format!("Recovered chart description for {}", req.figure_id),
                is_decorative: false,
                usage: Some(LlmUsage {
                    input_tokens: 100,
                    output_tokens: 12,
                }),
            })
        }
    }

    let make_doc = |tag: &str, figures: Vec<ExtractedFigure>| ParsedDocument {
        sections: vec![Section {
            text: format!("Core prose content {tag} remains searchable even on outage."),
            page: Some(1),
            heading: Some("1. Results".into()),
            heading_path: vec!["1. Results".into()],
            heading_level: Some(1),
            element_type: ElementType::Text,
            source_type: SourceType::Extracted,
            figure_id: None,
            caption: None,
            bbox: None,
        }],
        char_count: 64,
        parser_name: "docling".into(),
        parser_version: "docling-1.43.0".into(),
        figures,
    };

    // Sub-case A: fails 2 times, succeeds on 3rd attempt (bounded retry = 2).
    let flaky_ok = Arc::new(FlakyVision {
        fail_first_n: 2,
        calls: AtomicUsize::new(0),
    });
    let parser_a = Arc::new(ScriptedPdfParser {
        doc: make_doc(
            "retry",
            vec![sample_figure(0, 1, 1, 400, 300, Some("Chart A"), 10)],
        ),
    });
    let state_a = app
        .state
        .clone()
        .with_pdf_parser(parser_a)
        .with_vision(Some(flaky_ok.clone()));
    let deps_a = IngestionDeps::new(state_a, "vision-retry-worker".into());

    let mut pdf_a = FIXTURE_TWO_PAGES_PDF.to_vec();
    pdf_a.extend_from_slice(b"\n% vision-retry\n");
    let (doc_a, job_a) = seed_pending_pdf_without_outbox(
        &app,
        tenant_id,
        owner.user_id,
        "retry.pdf",
        &pdf_a,
        "Retry Doc",
    )
    .await;

    let out_a =
        ingestion_service::process(&deps_a, &IngestionEvent::new(job_a, tenant_id, doc_a)).await;
    assert!(
        matches!(out_a, ProcessOutcome::Succeeded { chunks: 2 }),
        "{out_a:?}"
    );
    assert_eq!(flaky_ok.calls.load(Ordering::SeqCst), 3);

    // Sub-case B: full vision outage across 5 figures (concurrency = 1) -> breaker trips after 3
    // figure failures (3 * 3 attempts = 9 calls), figures 4-5 skip on open breaker, and text still indexes.
    let always_fail = Arc::new(FlakyVision {
        fail_first_n: 999,
        calls: AtomicUsize::new(0),
    });
    let figs_b: Vec<ExtractedFigure> = (0..5)
        .map(|i| sample_figure(i, 1, 1, 400, 300, Some("Chart"), 20 + i as u8))
        .collect();
    let parser_b = Arc::new(ScriptedPdfParser {
        doc: make_doc("outage", figs_b),
    });
    let mut cfg_b = (*app.state.config).clone();
    cfg_b.ingestion.vision_concurrency = 1;
    cfg_b.ingestion.vision_fail_open = true;
    let mut state_b = app
        .state
        .clone()
        .with_pdf_parser(parser_b)
        .with_vision(Some(always_fail.clone()));
    state_b.config = Arc::new(cfg_b);
    let deps_b = IngestionDeps::new(state_b.clone(), "vision-outage-worker".into());

    let mut pdf_b = FIXTURE_TWO_PAGES_PDF.to_vec();
    pdf_b.extend_from_slice(b"\n% vision-outage\n");
    let (doc_b, job_b) = seed_pending_pdf_without_outbox(
        &app,
        tenant_id,
        owner.user_id,
        "outage.pdf",
        &pdf_b,
        "Outage Doc",
    )
    .await;

    let out_b =
        ingestion_service::process(&deps_b, &IngestionEvent::new(job_b, tenant_id, doc_b)).await;
    assert!(
        matches!(out_b, ProcessOutcome::Succeeded { chunks: 1 }),
        "expected fail-open prose chunk only, got {out_b:?}"
    );
    assert_eq!(always_fail.calls.load(Ordering::SeqCst), 9);
    assert!(state_b.vision_breaker.is_open_snapshot());
}

#[tokio::test]
async fn vision_captioning_aborts_with_partial_usage_when_lease_lost_between_waves() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };
    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    let mut pdf_bytes = FIXTURE_TWO_PAGES_PDF.to_vec();
    pdf_bytes.extend_from_slice(b"\n% vision-lease-abort\n");
    let (doc_id, job_id) = seed_pending_pdf_without_outbox(
        &app,
        tenant_id,
        owner.user_id,
        "lease.pdf",
        &pdf_bytes,
        "Lease Abort Doc",
    )
    .await;

    struct LeaseStealingVision {
        owner_pool: sqlx::PgPool,
        job_id: Uuid,
        calls: AtomicUsize,
    }

    #[async_trait]
    impl VisionProvider for LeaseStealingVision {
        fn provider_name(&self) -> &'static str {
            "fake"
        }
        fn model(&self) -> &str {
            "gpt-4.1-mini"
        }
        async fn caption(
            &self,
            req: &VisionCaptionRequest,
        ) -> Result<VisionCaptionResult, LlmError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            // Simulate lease takeover before wave 2's extend_lease check.
            sqlx::query("UPDATE ingestion_jobs SET lease_token = gen_random_uuid() WHERE id = $1")
                .bind(self.job_id)
                .execute(&self.owner_pool)
                .await
                .unwrap();
            Ok(VisionCaptionResult {
                description: format!("Description for {}", req.figure_id),
                is_decorative: false,
                usage: Some(LlmUsage {
                    input_tokens: 75,
                    output_tokens: 10,
                }),
            })
        }
    }

    let parser = Arc::new(ScriptedPdfParser {
        doc: ParsedDocument {
            sections: vec![Section {
                text: "Section body".into(),
                page: Some(1),
                heading: None,
                heading_path: vec![],
                heading_level: None,
                element_type: ElementType::Text,
                source_type: SourceType::Extracted,
                figure_id: None,
                caption: None,
                bbox: None,
            }],
            char_count: 12,
            parser_name: "docling".into(),
            parser_version: "docling-1.43.0".into(),
            figures: vec![
                sample_figure(0, 1, 1, 400, 300, Some("Fig 1"), 31),
                sample_figure(1, 2, 1, 400, 300, Some("Fig 2"), 32),
            ],
        },
    });

    let vision = Arc::new(LeaseStealingVision {
        owner_pool: app.owner().clone(),
        job_id,
        calls: AtomicUsize::new(0),
    });

    let mut cfg = (*app.state.config).clone();
    cfg.ingestion.vision_concurrency = 1;
    let mut state = app
        .state
        .clone()
        .with_pdf_parser(parser)
        .with_vision(Some(vision.clone()));
    state.config = Arc::new(cfg);
    let deps = IngestionDeps::new(state, "vision-lease-worker".into());

    let out =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert_eq!(out, ProcessOutcome::Superseded);
    assert_eq!(vision.calls.load(Ordering::SeqCst), 1);

    let (outcome_str, in_tok, out_tok): (String, i32, i32) = sqlx::query_as(
        "SELECT outcome, input_tokens, output_tokens \
           FROM usage_records \
          WHERE tenant_id = $1 AND operation = 'ingestion_vision'",
    )
    .bind(tenant_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(outcome_str, "cancelled");
    assert_eq!(in_tok, 75);
    assert_eq!(out_tok, 10);
}
