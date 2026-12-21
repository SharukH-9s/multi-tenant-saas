//! Integration tests for Task 13: 5-phase live tenant promotion protocol.
//!
//! Exercises `promotion_service`, migration `010_provision_schema_ddl_only.sql`,
//! and the shared advisory-lock write fence in `ingestion_service` and
//! `document_service` against real PostgreSQL (`pgvector:0.8.0-pg16`):
//!
//! 1. Full Phases 0–4 lifecycle: multi-batch keyset pre-copy, HNSW build,
//!    atomic cutover, HTTP search continuity, post-flip write routing, and
//!    idempotent re-run.
//! 2. Concurrency & exact-set delta sync: real advisory-lock drain of an
//!    in-flight writer committing during Phase 1/2, plus Phase 3 pruning of
//!    documents soft-deleted between Phase 1 and cutover.
//! 3. Write fence enforcement: `promotion_fenced = true` pauses ingestion
//!    (`ProcessOutcome::Unavailable` without setting `failure_code`) and
//!    returns `503 Service Unavailable` on `DELETE /documents/:id`.
//! 4. Instant rollback: reverts `dedicated_schema = NULL` while preserving the
//!    schema DDL and immediately serving search from `public.document_chunks`.
//! 5. Phase 5 deferred cleanup: preconditions (`NOT_PROMOTED`,
//!    `CLEANUP_PARITY_MISMATCH`), tolerance for documents legitimately
//!    soft-deleted during the observation window, `--dry-run`, and batched
//!    deletes leaving dedicated search intact.
//! 6. Error mapping & `lock_timeout`: `Validation`, `NotFound`,
//!    `ALREADY_PROMOTED`, `PROVISION_INCOMPLETE`, and `PROMOTION_LOCK_TIMEOUT`.

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common_auth::{TenantContext, TenantRole};
use common_database::begin_tenant_tx;
use common_errors::AppError;
use common_messaging::IngestionEvent;
use serde_json::json;
use tenant_saas::{
    domain::chunk::ValidatedSchema,
    repositories::{
        chunk_repo::{self, NewChunk},
        tenant_repo::{self, ChunkWriteTarget},
    },
    services::{
        ingestion_service::{self, IngestionDeps, ProcessOutcome},
        promotion_service::{self, PromotionOptions},
        provision_service,
    },
};
use test_support::TestApp;
use uuid::Uuid;

async fn drop_schema(app: &TestApp, schema_name: &str) {
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(app.owner())
    .await
    .expect("drop test schema");
}

/// Uploads a small text document via HTTP and runs `ingestion_service::process`
/// synchronously, returning `(document_id, job_id)`.
async fn upload_and_ingest(
    app: &TestApp,
    tenant_id: Uuid,
    token: &str,
    filename: &str,
    title: &str,
    body_bytes: &[u8],
) -> (Uuid, Uuid) {
    let (status, body) = app
        .upload_file(tenant_id, token, filename, body_bytes, Some(title))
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

    let deps = IngestionDeps::new(app.state.clone(), format!("worker-{}", Uuid::new_v4()));
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, document_id))
            .await;
    assert!(
        matches!(outcome, ProcessOutcome::Succeeded { chunks: 1 }),
        "ingestion must succeed: {outcome:?}"
    );

    (document_id, job_id)
}

async fn search_doc_ids(app: &TestApp, tenant_id: Uuid, token: &str, query: &str) -> Vec<Uuid> {
    let (status, body) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({ "query": query })),
            Some(token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["results"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["document_id"].as_str().unwrap().parse::<Uuid>().unwrap())
        .collect()
}

#[tokio::test]
async fn promote_full_lifecycle_preserves_search_and_routes_new_writes() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema = ValidatedSchema::default_for_tenant(tenant_id);
    let schema_name = schema.as_str().to_owned();

    // 1. Seed 3 documents into public.document_chunks
    let (doc1, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "alpha.txt",
        "Zephyr Reactor Alpha",
        b"Zephyr reactor alpha containment thermal calibration manual.",
    )
    .await;
    let (doc2, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "beta.txt",
        "Zephyr Reactor Beta",
        b"Zephyr reactor beta cryogenic coolant manifold manual.",
    )
    .await;
    let (doc3, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "gamma.txt",
        "Zephyr Reactor Gamma",
        b"Zephyr reactor gamma harmonic shielding specification.",
    )
    .await;

    // Verify search works before promotion
    let pre_hits = search_doc_ids(&app, tenant_id, &session.access_token, "zephyr reactor").await;
    assert_eq!(pre_hits.len(), 3);

    // 2. Promote using copy_batch_size = 2 to exercise multi-batch keyset pagination
    let opts = PromotionOptions {
        copy_batch_size: 2,
        ..Default::default()
    };
    let report = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .expect("promotion must succeed");

    assert!(!report.already_promoted);
    assert_eq!(report.pre_copy_rows, 3);
    assert_eq!(report.pre_copy_batches, 2);
    assert_eq!(report.delta_pruned_rows, 0);
    assert_eq!(report.delta_inserted_rows, 0);
    assert_eq!(report.public_chunk_count, 3);
    assert_eq!(report.dedicated_chunk_count, 3);

    // 3. Verify status snapshot
    let status = promotion_service::get_promotion_status(app.owner(), tenant_id, &schema_name)
        .await
        .unwrap();
    assert_eq!(
        status.dedicated_schema.as_deref(),
        Some(schema_name.as_str())
    );
    assert!(!status.promotion_fenced);
    assert!(status.schema_exists);
    assert!(status.gin_index_valid);
    assert!(status.hnsw_index_valid);
    assert_eq!(status.public_chunk_count, 3);
    assert_eq!(status.dedicated_chunk_count, Some(3));

    // 4. HTTP search continues returning all 3 docs (now from dedicated schema)
    let post_hits = search_doc_ids(&app, tenant_id, &session.access_token, "zephyr reactor").await;
    assert_eq!(post_hits.len(), 3);
    assert!(post_hits.contains(&doc1));
    assert!(post_hits.contains(&doc2));
    assert!(post_hits.contains(&doc3));

    // 5. New ingestion after cutover writes ONLY to dedicated schema
    let (doc4, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "delta.txt",
        "Zephyr Reactor Delta",
        b"Zephyr reactor delta plasma thruster diagnostic guide.",
    )
    .await;

    let status_after =
        promotion_service::get_promotion_status(app.owner(), tenant_id, &schema_name)
            .await
            .unwrap();
    assert_eq!(status_after.public_chunk_count, 3);
    assert_eq!(status_after.dedicated_chunk_count, Some(4));

    let delta_hits =
        search_doc_ids(&app, tenant_id, &session.access_token, "plasma thruster").await;
    assert_eq!(delta_hits.len(), 4);
    assert_eq!(
        delta_hits[0], doc4,
        "newly ingested doc must rank first in hybrid search: {delta_hits:?}"
    );

    // 6. Re-running promote_tenant on same schema is an idempotent no-op
    let rerun = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .expect("idempotent re-run must succeed");
    assert!(rerun.already_promoted);
    assert_eq!(rerun.dedicated_chunk_count, 4);

    // Cleanup
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn promote_drains_in_flight_writers_and_prunes_soft_deletes() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    // ── Part A: real advisory-lock drain + Phase 3 delta insert ──────────────
    let session_a = app.create_session().await;
    let tenant_a = app
        .seed_membership(session_a.user_id, "owner", "active")
        .await;
    let schema_a = ValidatedSchema::default_for_tenant(tenant_a)
        .as_str()
        .to_owned();

    let (_doc1, _) = upload_and_ingest(
        &app,
        tenant_a,
        &session_a.access_token,
        "base.txt",
        "Base Manual",
        b"Base satellite attitude determination manual.",
    )
    .await;

    // Upload a second document (so FK exists), but we'll insert its chunk while
    // holding the shared advisory lock during promote_tenant().
    let (status, body) = app
        .upload_file(
            tenant_a,
            &session_a.access_token,
            "inflight.txt",
            b"Inflight concurrent telemetry calibration protocol.",
            Some("Inflight Manual"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let inflight_doc: Uuid = body["id"].as_str().unwrap().parse().unwrap();

    // Acquire the shared advisory lock on app_runtime BEFORE spawning promote_tenant
    let ctx_a =
        TenantContext::from_verified_membership(tenant_a, session_a.user_id, TenantRole::Owner);
    let mut writer_tx = begin_tenant_tx(&app.state.db, &ctx_a).await.unwrap();
    let write_target = tenant_repo::acquire_chunk_write_target(&mut writer_tx, tenant_a)
        .await
        .unwrap();
    let ChunkWriteTarget::Ready(target) = write_target else {
        panic!("expected Ready write target");
    };
    assert!(target.is_shared());

    // Spawn promote_tenant concurrently; it will run Phase 0, 1, 1b and then
    // block at Phase 2's pg_advisory_xact_lock until writer_tx commits.
    let owner_clone = app.owner().clone();
    let schema_a_clone = schema_a.clone();
    let promote_task = tokio::spawn(async move {
        promotion_service::promote_tenant(
            &owner_clone,
            tenant_a,
            &schema_a_clone,
            &PromotionOptions::default(),
        )
        .await
    });

    // Deterministically wait until Phase 0 (DDL), Phase 1 (pre-copy of the 1 base
    // row), AND Phase 1b (HNSW build) have all finished so promote_tenant is
    // guaranteed to be blocked specifically on Phase 2's pg_advisory_xact_lock.
    let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
    loop {
        let ready = provision_service::hnsw_index_exists(app.owner(), &schema_a)
            .await
            .unwrap();
        if ready {
            let (copied,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
                format!("SELECT count(*) FROM {schema_a}.document_chunks WHERE tenant_id = $1")
                    .as_str(),
            ))
            .bind(tenant_a)
            .fetch_one(app.owner())
            .await
            .unwrap();
            if copied == 1 {
                break;
            }
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for promote_tenant to reach Phase 2 advisory lock"
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    // Give Phase 2 a brief beat to enter pg_advisory_xact_lock, then verify it's waiting.
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(
        !promote_task.is_finished(),
        "promote_tenant must wait for in-flight writer holding shared advisory lock"
    );

    // Commit the in-flight chunk write to public.document_chunks and mark doc ready
    let dummy_vec = vec![0.05f32; 1536];
    let chunks = [NewChunk {
        index: 0,
        content: "Inflight concurrent telemetry calibration protocol.",
        token_count: 8,
        embedding: &dummy_vec,
        metadata: json!({}),
    }];
    chunk_repo::replace_for_document(
        &mut writer_tx,
        &target,
        tenant_a,
        inflight_doc,
        "fake-embed",
        "p4-v1",
        &chunks,
    )
    .await
    .unwrap();
    sqlx::query("UPDATE documents SET status = 'ready', chunk_count = 1 WHERE id = $1")
        .bind(inflight_doc)
        .execute(&mut *writer_tx)
        .await
        .unwrap();
    writer_tx.commit().await.unwrap();

    // Now promote_tenant drains cleanly and copies the committed delta row!
    let report_a = promote_task
        .await
        .expect("task join")
        .expect("promotion must succeed after drain");
    assert_eq!(report_a.pre_copy_rows, 1);
    assert_eq!(report_a.delta_inserted_rows, 1);
    assert_eq!(report_a.public_chunk_count, 2);
    assert_eq!(report_a.dedicated_chunk_count, 2);

    let hits = search_doc_ids(
        &app,
        tenant_a,
        &session_a.access_token,
        "inflight concurrent telemetry",
    )
    .await;
    assert_eq!(hits.len(), 2);
    assert_eq!(
        hits[0], inflight_doc,
        "delta-synced doc must rank first in hybrid search: {hits:?}"
    );

    // ── Part B: soft-delete between Phase 1 and Phase 3 is pruned cleanly ───
    let session_b = app.create_session().await;
    let tenant_b = app
        .seed_membership(session_b.user_id, "owner", "active")
        .await;
    let schema_b = ValidatedSchema::default_for_tenant(tenant_b)
        .as_str()
        .to_owned();

    let (doc_keep, _) = upload_and_ingest(
        &app,
        tenant_b,
        &session_b.access_token,
        "keep.txt",
        "Keep Doc",
        b"Solstice orbital navigation keeper specification.",
    )
    .await;
    let (doc_del, _) = upload_and_ingest(
        &app,
        tenant_b,
        &session_b.access_token,
        "remove.txt",
        "Remove Doc",
        b"Solstice orbital navigation deprecated draft to remove.",
    )
    .await;

    // Simulate Phase 0 + Phase 1 having copied both documents before doc_del is deleted
    provision_service::provision_schema_ddl(app.owner(), tenant_b, &schema_b)
        .await
        .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(
        format!(
            "INSERT INTO {schema_b}.document_chunks \
             (id, tenant_id, document_id, chunk_index, content, token_count, \
              embedding, embedding_model, embedding_version, metadata, created_at) \
             SELECT id, tenant_id, document_id, chunk_index, content, token_count, \
                    embedding, embedding_model, embedding_version, metadata, created_at \
               FROM public.document_chunks WHERE tenant_id = $1"
        )
        .as_str(),
    ))
    .bind(tenant_b)
    .execute(app.owner())
    .await
    .unwrap();

    // Soft-delete doc_del via HTTP (deletes from public; dedicated still has stale copy)
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_b}/documents/{doc_del}"),
            None,
            Some(&session_b.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);

    // Promote completes: Phase 1c (lock-free catch-up) prunes doc_del's stale chunk
    // before Phase 2+3 even takes the exclusive lock!
    let report_b = promotion_service::promote_tenant(
        app.owner(),
        tenant_b,
        &schema_b,
        &PromotionOptions::default(),
    )
    .await
    .expect("promotion with soft-delete must succeed");
    assert_eq!(report_b.catchup_pruned_rows, 1);
    assert_eq!(report_b.delta_pruned_rows, 0);
    assert_eq!(report_b.public_chunk_count, 1);
    assert_eq!(report_b.dedicated_chunk_count, 1);

    let hits_b = search_doc_ids(
        &app,
        tenant_b,
        &session_b.access_token,
        "solstice orbital navigation",
    )
    .await;
    assert_eq!(hits_b, vec![doc_keep]);

    // Cleanup both schemas
    promotion_service::rollback_promotion(app.owner(), tenant_a, &PromotionOptions::default())
        .await
        .unwrap();
    promotion_service::rollback_promotion(app.owner(), tenant_b, &PromotionOptions::default())
        .await
        .unwrap();
    drop_schema(&app, &schema_a).await;
    drop_schema(&app, &schema_b).await;
}

#[tokio::test]
async fn fenced_tenant_blocks_ingestion_and_document_delete() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    let (doc_existing, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "existing.txt",
        "Existing",
        b"Existing chunked document before fence is raised.",
    )
    .await;

    // Upload a second document to ingest while fenced
    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "queued.txt",
            b"Queued document that must defer while promotion_fenced is true.",
            Some("Queued"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let doc_queued: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(tenant_id)
            .bind(doc_queued)
            .fetch_one(app.owner())
            .await
            .unwrap();

    // Raise promotion_fenced = true
    {
        let mut tx = app.owner_scoped_tx(tenant_id, session.user_id).await;
        sqlx::query("UPDATE public.tenants SET promotion_fenced = true WHERE id = $1")
            .bind(tenant_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    // 1. Ingestion worker defers cleanly (Unavailable, 0 chunks, no failure_code)
    let deps = IngestionDeps::new(app.state.clone(), format!("worker-{}", Uuid::new_v4()));
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_queued))
            .await;
    assert_eq!(outcome, ProcessOutcome::Unavailable);

    let (queued_chunks,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE document_id = $1")
            .bind(doc_queued)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(queued_chunks, 0);

    let (failure_code,): (Option<String>,) =
        sqlx::query_as("SELECT failure_code FROM public.documents WHERE id = $1")
            .bind(doc_queued)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert!(
        failure_code.is_none(),
        "fenced deferral must not stamp a user-visible failure_code"
    );

    // 2. Document DELETE returns 503 Service Unavailable and preserves chunks
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc_existing}"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::SERVICE_UNAVAILABLE);

    let (existing_chunks,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE document_id = $1")
            .bind(doc_existing)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(existing_chunks, 1);

    // 3. Clear fence -> DELETE immediately succeeds
    {
        let mut tx = app.owner_scoped_tx(tenant_id, session.user_id).await;
        sqlx::query("UPDATE public.tenants SET promotion_fenced = false WHERE id = $1")
            .bind(tenant_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc_existing}"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn rollback_is_instant_and_restores_public_search() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema_name = ValidatedSchema::default_for_tenant(tenant_id)
        .as_str()
        .to_owned();

    let (doc_id, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "rollback.txt",
        "Rollback Spec",
        b"Meridian emergency rollback verification procedure.",
    )
    .await;

    let opts = PromotionOptions::default();
    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .unwrap();

    // Instant rollback
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();

    let state = provision_service::get_tenant_provision_state(app.owner(), tenant_id)
        .await
        .unwrap();
    assert_eq!(state, Some((None, false)));
    assert!(
        provision_service::schema_exists(app.owner(), &schema_name)
            .await
            .unwrap(),
        "rollback must preserve schema DDL"
    );

    // Search immediately serves from public.document_chunks again
    let hits = search_doc_ids(
        &app,
        tenant_id,
        &session.access_token,
        "meridian emergency rollback",
    )
    .await;
    assert_eq!(hits, vec![doc_id]);

    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn phase5_cleanup_guards_dry_run_and_batched_delete() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema_name = ValidatedSchema::default_for_tenant(tenant_id)
        .as_str()
        .to_owned();

    let opts = PromotionOptions {
        cleanup_batch_size: 2,
        cleanup_batch_pause: Duration::ZERO,
        ..Default::default()
    };

    // 1. Refuses cleanup before promotion
    let err = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, false)
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            AppError::Conflict {
                code: "NOT_PROMOTED",
                ..
            }
        ),
        "expected NOT_PROMOTED, got: {err:?}"
    );

    // 2. Seed 3 docs and promote
    let (doc1, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "c1.txt",
        "Cleanup One",
        b"Kestrel propulsion manifold stage one diagnostics.",
    )
    .await;
    let (doc2, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "c2.txt",
        "Cleanup Two",
        b"Kestrel propulsion manifold stage two diagnostics.",
    )
    .await;
    let (doc3, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "c3.txt",
        "Cleanup Three",
        b"Kestrel propulsion manifold stage three diagnostics.",
    )
    .await;

    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .unwrap();

    // 3. Simulate a missing live chunk in dedicated -> cleanup MUST refuse!
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DELETE FROM {schema_name}.document_chunks WHERE document_id = $1").as_str(),
    ))
    .bind(doc1)
    .execute(app.owner())
    .await
    .unwrap();

    let err = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, false)
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            AppError::Conflict {
                code: "CLEANUP_PARITY_MISMATCH",
                ..
            }
        ),
        "expected CLEANUP_PARITY_MISMATCH, got: {err:?}"
    );

    // Restore doc1 into dedicated
    sqlx::query(sqlx::AssertSqlSafe(
        format!(
            "INSERT INTO {schema_name}.document_chunks \
             (id, tenant_id, document_id, chunk_index, content, token_count, \
              embedding, embedding_model, embedding_version, metadata, created_at) \
             SELECT id, tenant_id, document_id, chunk_index, content, token_count, \
                    embedding, embedding_model, embedding_version, metadata, created_at \
               FROM public.document_chunks WHERE tenant_id = $1 AND document_id = $2"
        )
        .as_str(),
    ))
    .bind(tenant_id)
    .bind(doc1)
    .execute(app.owner())
    .await
    .unwrap();

    // 4. Legitimately soft-delete doc3 during observation window (removes from dedicated,
    //    leaves old row in public) — cleanup must still allow deleting public rows!
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc3}"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);

    // 5. Dry-run checks preconditions and deletes 0 rows
    let dry = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, true)
        .await
        .unwrap();
    assert!(dry.dry_run);
    assert_eq!(dry.deleted_rows, 0);
    assert_eq!(dry.remaining_public_rows, 3);

    // 6. Live cleanup deletes all 3 public rows in 2 batches (batch_size = 2)
    let clean = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, false)
        .await
        .unwrap();
    assert!(!clean.dry_run);
    assert_eq!(clean.deleted_rows, 3);
    assert_eq!(clean.batches, 2);
    assert_eq!(clean.remaining_public_rows, 0);

    // Dedicated search still returns doc1 and doc2 (and not deleted doc3)
    let hits = search_doc_ids(
        &app,
        tenant_id,
        &session.access_token,
        "kestrel propulsion manifold",
    )
    .await;
    assert_eq!(hits.len(), 2);
    assert!(hits.contains(&doc1));
    assert!(hits.contains(&doc2));

    // Cleanup test schema
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn promote_error_mapping_and_lock_timeout() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let opts = PromotionOptions::default();
    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // 1. Invalid schema name -> Validation
    let err = promotion_service::promote_tenant(
        app.owner(),
        tenant_id,
        "'; DROP SCHEMA public; --",
        &opts,
    )
    .await
    .unwrap_err();
    assert!(matches!(err, AppError::Validation(_)), "{err:?}");

    // 2. Missing tenant -> NotFound
    let missing = Uuid::new_v4();
    let missing_schema = ValidatedSchema::default_for_tenant(missing);
    let err =
        promotion_service::promote_tenant(app.owner(), missing, missing_schema.as_str(), &opts)
            .await
            .unwrap_err();
    assert!(matches!(err, AppError::NotFound), "{err:?}");

    // 3. Lock timeout -> PROMOTION_LOCK_TIMEOUT, leaves tenant unfenced and unpromoted
    let schema_a = ValidatedSchema::default_for_tenant(tenant_id)
        .as_str()
        .to_owned();
    {
        let ctx =
            TenantContext::from_verified_membership(tenant_id, session.user_id, TenantRole::Owner);
        let mut hold_tx = begin_tenant_tx(&app.state.db, &ctx).await.unwrap();
        let _ = tenant_repo::acquire_chunk_write_target(&mut hold_tx, tenant_id)
            .await
            .unwrap();

        let fast_timeout = PromotionOptions {
            lock_timeout: Duration::from_millis(150),
            ..Default::default()
        };
        let err =
            promotion_service::promote_tenant(app.owner(), tenant_id, &schema_a, &fast_timeout)
                .await
                .unwrap_err();
        assert!(
            matches!(
                err,
                AppError::Conflict {
                    code: "PROMOTION_LOCK_TIMEOUT",
                    ..
                }
            ),
            "expected PROMOTION_LOCK_TIMEOUT, got: {err:?}"
        );
        hold_tx.rollback().await.unwrap();
    }
    assert_eq!(
        provision_service::get_tenant_provision_state(app.owner(), tenant_id)
            .await
            .unwrap(),
        Some((None, false))
    );

    // 4. Promote cleanly, then reject double-promotion to a different schema
    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_a, &opts)
        .await
        .unwrap();
    let schema_b = format!("tenant_alt_{}", &tenant_id.simple().to_string()[..16]);
    let err = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_b, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            AppError::Conflict {
                code: "ALREADY_PROMOTED",
                ..
            }
        ),
        "expected ALREADY_PROMOTED, got: {err:?}"
    );

    // 5. Simulate interrupted Task 12 provision (same schema + fenced = true) -> PROVISION_INCOMPLETE
    {
        let mut tx = app.owner_scoped_tx(tenant_id, session.user_id).await;
        sqlx::query("UPDATE public.tenants SET promotion_fenced = true WHERE id = $1")
            .bind(tenant_id)
            .execute(&mut *tx)
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let err = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_a, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(
            err,
            AppError::Conflict {
                code: "PROVISION_INCOMPLETE",
                ..
            }
        ),
        "expected PROVISION_INCOMPLETE, got: {err:?}"
    );

    // Cleanup
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_a).await;
}

#[tokio::test]
async fn rollback_is_zero_data_loss_across_post_cutover_uploads_reingests_and_deletes() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema_name = ValidatedSchema::default_for_tenant(tenant_id)
        .as_str()
        .to_owned();
    let opts = PromotionOptions {
        copy_batch_size: 2,
        ..Default::default()
    };

    // 1. Seed 3 documents in public and promote
    let (doc_keep, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "keep.txt",
        "Keep Doc",
        b"Chronos baseline keep document unchanged during observation.",
    )
    .await;
    let (doc_reingest, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "reingest.txt",
        "Reingest Doc",
        b"Chronos reingest document original version before promotion.",
    )
    .await;
    let (doc_delete, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "delete.txt",
        "Delete Doc",
        b"Chronos deleted document removed during observation window.",
    )
    .await;

    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .unwrap();

    // 2. Post-cutover mutations (all target dedicated schema ONLY):
    //    (a) Upload a brand-new doc4
    let (doc_new, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "new_post.txt",
        "New Post-Cutover Doc",
        b"Chronos post-cutover nebula upload must survive rollback.",
    )
    .await;

    //    (b) Re-ingest doc_reingest (replaces its chunk UUID in dedicated while old UUID stays in public)
    let new_reingest_chunk_vec = vec![0.02f32; 1536];
    let reingest_chunks = [NewChunk {
        index: 0,
        content: "Chronos reingest document UPDATED v2 content after promotion.",
        token_count: 9,
        embedding: &new_reingest_chunk_vec,
        metadata: json!({}),
    }];
    {
        let ctx =
            TenantContext::from_verified_membership(tenant_id, session.user_id, TenantRole::Owner);
        let mut tx = begin_tenant_tx(&app.state.db, &ctx).await.unwrap();
        let ChunkWriteTarget::Ready(target) =
            tenant_repo::acquire_chunk_write_target(&mut tx, tenant_id)
                .await
                .unwrap()
        else {
            panic!("expected Ready");
        };
        assert!(!target.is_shared());
        chunk_repo::replace_for_document(
            &mut tx,
            &target,
            tenant_id,
            doc_reingest,
            "fake-embed",
            "p5-reingest",
            &reingest_chunks,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    //    (c) Soft-delete doc_delete (removed from dedicated, stale row left in public)
    let (del_status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc_delete}"),
            None,
            Some(&session.access_token),
        )
        .await;
    assert_eq!(del_status, StatusCode::NO_CONTENT);

    // 3. Roll back -> must reverse-sync doc_new, updated doc_reingest, and prune doc_delete!
    let rb = promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .expect("zero-data-loss rollback must succeed");
    assert_eq!(rb.previous_schema.as_deref(), Some(schema_name.as_str()));
    assert!(
        rb.restored_rows >= 2,
        "must restore doc_new + v2 doc_reingest: {rb:?}"
    );
    assert!(
        rb.pruned_public_rows >= 2,
        "must prune doc_delete + old doc_reingest: {rb:?}"
    );

    // 4. Verify public.document_chunks matches dedicated exactly and HTTP search finds all live docs
    let (pub_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(pub_count, 3, "keep + reingest v2 + new_post = 3 chunks");

    let new_hits = search_doc_ids(
        &app,
        tenant_id,
        &session.access_token,
        "post-cutover nebula upload",
    )
    .await;
    assert!(
        new_hits.contains(&doc_new),
        "post-cutover upload must remain searchable after rollback: {new_hits:?}"
    );

    let v2_hits =
        search_doc_ids(&app, tenant_id, &session.access_token, "UPDATED v2 content").await;
    assert!(
        v2_hits.contains(&doc_reingest),
        "re-ingested v2 content must survive rollback: {v2_hits:?}"
    );

    let all_hits = search_doc_ids(&app, tenant_id, &session.access_token, "Chronos").await;
    assert!(all_hits.contains(&doc_keep));
    assert!(!all_hits.contains(&doc_delete));

    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn phase5_cleanup_tolerates_reingest_and_supports_fence_and_reindex_public() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema_name = ValidatedSchema::default_for_tenant(tenant_id)
        .as_str()
        .to_owned();
    let opts = PromotionOptions {
        cleanup_batch_pause: Duration::ZERO,
        ..Default::default()
    };

    let (doc1, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "re1.txt",
        "Reingest One",
        b"Hyperion telemetry specification revision one.",
    )
    .await;
    let (_doc2, _) = upload_and_ingest(
        &app,
        tenant_id,
        &session.access_token,
        "re2.txt",
        "Reingest Two",
        b"Hyperion navigation calibration manual.",
    )
    .await;

    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .unwrap();

    // 1. Re-ingest doc1 on the dedicated schema (replaces chunk UUID; old UUID stays in public)
    let v = vec![0.03f32; 1536];
    let replaced = [NewChunk {
        index: 0,
        content: "Hyperion telemetry specification revision TWO replaced on dedicated.",
        token_count: 9,
        embedding: &v,
        metadata: json!({}),
    }];
    {
        let ctx =
            TenantContext::from_verified_membership(tenant_id, session.user_id, TenantRole::Owner);
        let mut tx = begin_tenant_tx(&app.state.db, &ctx).await.unwrap();
        let ChunkWriteTarget::Ready(target) =
            tenant_repo::acquire_chunk_write_target(&mut tx, tenant_id)
                .await
                .unwrap()
        else {
            panic!("expected Ready");
        };
        chunk_repo::replace_for_document(
            &mut tx,
            &target,
            tenant_id,
            doc1,
            "fake-embed",
            "p5-v2",
            &replaced,
        )
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    // 2. Test emergency manual --fence / --unfence via promotion_service::set_promotion_fence
    let f_on = promotion_service::set_promotion_fence(app.owner(), tenant_id, true, &opts)
        .await
        .expect("fence on must succeed");
    assert!(!f_on.previous_fenced);
    assert!(f_on.promotion_fenced);

    // While fenced, Phase 5 cleanup refuses with PROMOTION_FENCED
    let fenced_err = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, false)
        .await
        .unwrap_err();
    assert!(
        matches!(
            fenced_err,
            AppError::Conflict {
                code: "PROMOTION_FENCED",
                ..
            }
        ),
        "expected PROMOTION_FENCED, got: {fenced_err:?}"
    );

    let f_off = promotion_service::set_promotion_fence(app.owner(), tenant_id, false, &opts)
        .await
        .expect("fence off must succeed");
    assert!(f_off.previous_fenced);
    assert!(!f_off.promotion_fenced);

    // 3. Phase 5 cleanup MUST succeed despite doc1 having a brand-new chunk UUID in dedicated!
    let clean = promotion_service::cleanup_public_chunks(app.owner(), tenant_id, &opts, false)
        .await
        .expect("cleanup must tolerate re-ingested doc with valid chunk_count in dedicated");
    assert_eq!(clean.deleted_rows, 2);
    assert_eq!(clean.remaining_public_rows, 0);

    // 4. Opt-in --reindex-public (`VACUUM` + `REINDEX INDEX CONCURRENTLY`) succeeds as db_owner
    let reclaim = promotion_service::reclaim_public_index(app.owner())
        .await
        .expect("reclaim_public_index must succeed");
    assert!(reclaim.total_ms >= reclaim.vacuum_ms);

    // Cleanup test schema
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_name).await;
}

/// Regression test for the PostgreSQL `READ COMMITTED` single-statement MVCC
/// snapshot race: a writer that calls `acquire_chunk_write_target` while
/// Phase 2+3 holds the exclusive promotion advisory lock MUST wake up AFTER
/// cutover commits and observe the newly committed `dedicated_schema` (never
/// a stale pre-cutover `None` / `ChunkTarget::Shared`).
#[tokio::test]
async fn acquire_chunk_write_target_observes_post_cutover_schema_after_waiting() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema = ValidatedSchema::default_for_tenant(tenant_id);
    let schema_name = schema.as_str().to_owned();

    // 1. Simulate Phase 2+3 holding the exclusive promotion lock.
    let mut cutover_tx = app.owner_scoped_tx(tenant_id, session.user_id).await;
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(tenant_saas::domain::chunk::promotion_lock_key(tenant_id))
        .execute(&mut *cutover_tx)
        .await
        .unwrap();

    // 2. Spawn a concurrent writer that immediately calls `acquire_chunk_write_target`.
    //    It must block on `pg_advisory_xact_lock_shared` while `cutover_tx` holds the lock.
    let runtime_pool = app.runtime_pool.clone();
    let user_id = session.user_id;
    let writer_task = tokio::spawn(async move {
        let ctx = TenantContext::from_verified_membership(tenant_id, user_id, TenantRole::Owner);
        let mut tx = begin_tenant_tx(&runtime_pool, &ctx).await.unwrap();
        let target = tenant_repo::acquire_chunk_write_target(&mut tx, tenant_id)
            .await
            .unwrap();
        tx.rollback().await.unwrap();
        target
    });

    // Give the writer task time to enter and block inside `pg_advisory_xact_lock_shared`.
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(
        !writer_task.is_finished(),
        "writer must block while exclusive promotion advisory lock is held"
    );

    // 3. Commit the cutover update to `tenants.dedicated_schema` and release the lock.
    sqlx::query("UPDATE public.tenants SET dedicated_schema = $2 WHERE id = $1")
        .bind(tenant_id)
        .bind(&schema_name)
        .execute(&mut *cutover_tx)
        .await
        .unwrap();
    cutover_tx.commit().await.unwrap();

    // 4. Writer wakes up and MUST observe `Dedicated(schema)` — never `Shared`!
    let target = writer_task.await.unwrap();
    assert_eq!(
        target,
        tenant_repo::ChunkWriteTarget::Ready(tenant_saas::domain::chunk::ChunkTarget::Dedicated(
            schema
        )),
        "writer waiting across cutover MUST observe post-cutover dedicated_schema, not a stale snapshot"
    );
}
