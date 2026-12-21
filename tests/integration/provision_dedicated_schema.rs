//! Integration and security tests for dedicated-schema provisioning DDL
//! (migrations `009`, `010`, `013`) via the unified `promotion_service` flow.
//!
//! Verifies:
//! 1. Full empty-tenant promotion lifecycle (DDL, concurrent GIN + HNSW m=24/ef=128,
//!    ingestion, HTTP hybrid search, RLS isolation, chunk immutability,
//!    physical `document_chunks_single_tenant` CHECK constraint, and `app_runtime`
//!    EXECUTE denial on provisioning SQL functions).
//! 2. Max-length 63-byte schema name (`tenant_` + 56 chars) without PostgreSQL
//!    identifier truncation, plus idempotent retry.
//! 3. Error paths & guards: invalid schema name (`Validation`), missing tenant
//!    (`NotFound`), double-promotion to a different schema (`ALREADY_PROMOTED`),
//!    SQL `provision_dedicated_schema()` refusal on non-empty tenants (`55000`),
//!    and zero-data-loss rollback preserving schema DDL.

use axum::http::{Method, StatusCode};
use common_auth::{TenantContext, TenantRole};
use common_database::begin_tenant_tx;
use common_errors::AppError;
use common_messaging::IngestionEvent;
use serde_json::json;
use tenant_saas::services::{
    ingestion_service::{self, IngestionDeps, ProcessOutcome},
    promotion_service::{self, PromotionOptions},
    provision_service::{self, DEDICATED_HNSW_INDEX_NAME, DEDICATED_TSV_INDEX_NAME},
};
use test_support::TestApp;
use uuid::Uuid;

const DOC_TEXT: &[u8] =
    b"Helios telemetry beacon calibration manual for deep-space relay stations.";

async fn drop_schema(app: &TestApp, schema_name: &str) {
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(app.owner())
    .await
    .expect("drop test schema");
}

#[tokio::test]
async fn provision_full_lifecycle_security_and_e2e_routing() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;
    let schema_name = format!("tenant_{}", tenant_id.simple());
    let opts = PromotionOptions::default();

    // 1. Promote an empty tenant via the unified promotion_service flow
    let report = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .expect("promote_tenant on empty tenant must succeed");
    assert!(!report.already_promoted);
    assert_eq!(report.public_chunk_count, 0);
    assert_eq!(report.dedicated_chunk_count, 0);

    // 2. Verify schema, indexes (GIN + HNSW m=24/ef=128), and unfenced tenant row
    assert!(
        provision_service::schema_exists(app.owner(), &schema_name)
            .await
            .unwrap(),
        "schema must exist in pg_namespace"
    );
    assert!(
        provision_service::gin_index_exists(app.owner(), &schema_name)
            .await
            .unwrap(),
        "GIN index must be valid"
    );
    assert!(
        provision_service::hnsw_index_exists(app.owner(), &schema_name)
            .await
            .unwrap(),
        "HNSW index must be valid"
    );

    let indexes: Vec<(String, String)> = sqlx::query_as(
        "SELECT indexname, indexdef FROM pg_indexes \
          WHERE schemaname = $1 AND tablename = 'document_chunks' \
            AND indexname IN ($2, $3)",
    )
    .bind(&schema_name)
    .bind(DEDICATED_TSV_INDEX_NAME)
    .bind(DEDICATED_HNSW_INDEX_NAME)
    .fetch_all(app.owner())
    .await
    .unwrap();
    assert_eq!(indexes.len(), 2, "expected GIN + HNSW indexes: {indexes:?}");
    for (name, def) in &indexes {
        if name == DEDICATED_TSV_INDEX_NAME {
            assert!(def.contains("USING gin (tsv_content)"), "{def}");
        } else {
            assert!(def.contains("USING hnsw"), "{def}");
            assert!(def.contains("vector_cosine_ops"), "{def}");
            assert!(def.contains("m='24'") || def.contains("m = 24"), "{def}");
            assert!(
                def.contains("ef_construction='128'") || def.contains("ef_construction = 128"),
                "{def}"
            );
        }
    }

    let state = provision_service::get_tenant_provision_state(app.owner(), tenant_id)
        .await
        .unwrap();
    assert_eq!(
        state,
        Some((Some(schema_name.clone()), false)),
        "tenant must be registered and unfenced after promotion"
    );

    // 3. Verify app_runtime cannot invoke provision_dedicated_schema()
    let runtime_call = sqlx::query("SELECT provision_dedicated_schema($1::uuid, $2::text)")
        .bind(tenant_id)
        .bind(&schema_name)
        .execute(&app.runtime_pool)
        .await
        .unwrap_err();
    assert!(
        runtime_call.to_string().contains("permission denied")
            || runtime_call.to_string().contains("42501"),
        "app_runtime must be denied EXECUTE on provision_dedicated_schema: {runtime_call}"
    );

    // 4. Verify physical single-tenant CHECK constraint blocks foreign-tenant inserts even as db_owner
    let foreign_session = app.create_session().await;
    let foreign_tenant_id = app
        .seed_membership(foreign_session.user_id, "owner", "active")
        .await;
    let (fs, fb) = app
        .upload_file(
            foreign_tenant_id,
            &foreign_session.access_token,
            "foreign.txt",
            b"Foreign tenant document.",
            Some("Foreign"),
        )
        .await;
    assert_eq!(fs, StatusCode::ACCEPTED, "{fb}");
    let foreign_doc_id: Uuid = fb["id"].as_str().unwrap().parse().unwrap();
    let zero_vec = format!("[{}]", vec!["0.01"; 1536].join(","));
    let foreign_insert = sqlx::query(sqlx::AssertSqlSafe(
        format!(
            "INSERT INTO {schema_name}.document_chunks \
                 (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) \
             VALUES ($1, $2, 0, 'cross tenant', 2, $3::vector, 'fake', 'v1')"
        )
        .as_str(),
    ))
    .bind(foreign_tenant_id)
    .bind(foreign_doc_id)
    .bind(&zero_vec)
    .execute(app.owner())
    .await
    .unwrap_err();
    assert!(
        foreign_insert
            .to_string()
            .contains("document_chunks_single_tenant"),
        "physical CHECK constraint must reject foreign tenant rows even as db_owner: {foreign_insert}"
    );

    // 5. Ingest a document and verify chunks land ONLY in the provisioned dedicated schema
    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "helios.txt",
            DOC_TEXT,
            Some("Helios Calibration"),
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

    let deps = IngestionDeps::new(app.state.clone(), format!("worker-{}", Uuid::new_v4()));
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, document_id))
            .await;
    assert!(
        matches!(outcome, ProcessOutcome::Succeeded { chunks: 1 }),
        "ingestion must succeed: {outcome:?}"
    );

    let (dedicated_count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT count(*) FROM {schema_name}.document_chunks WHERE document_id = $1")
            .as_str(),
    ))
    .bind(document_id)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(dedicated_count, 1);

    let (public_count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE document_id = $1")
            .bind(document_id)
            .fetch_one(app.owner())
            .await
            .unwrap();
    assert_eq!(public_count, 0);

    // 6. Verify HTTP hybrid search retrieves the chunk from the provisioned schema
    let (search_status, search_body) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/search"),
            Some(json!({"query": "helios telemetry calibration"})),
            Some(&session.access_token),
        )
        .await;
    assert_eq!(search_status, StatusCode::OK, "{search_body}");
    let results = search_body["results"].as_array().unwrap();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0]["document_id"], document_id.to_string());

    // 7. Verify chunk immutability: app_runtime UPDATE must be denied
    {
        let ctx =
            TenantContext::from_verified_membership(tenant_id, session.user_id, TenantRole::Owner);
        let mut tx = begin_tenant_tx(&app.state.db, &ctx).await.unwrap();
        let err = sqlx::query(sqlx::AssertSqlSafe(
            format!(
                "UPDATE {schema_name}.document_chunks SET content = 'tampered' WHERE document_id = $1"
            )
            .as_str(),
        ))
        .bind(document_id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert!(
            err.to_string().contains("permission denied") || err.to_string().contains("42501"),
            "app_runtime must not have UPDATE permission on provisioned chunks: {err}"
        );
        tx.rollback().await.unwrap();
    }

    // 8. Verify RLS isolation on the provisioned table under app_runtime
    {
        let foreign_ctx = TenantContext::from_verified_membership(
            foreign_tenant_id,
            foreign_session.user_id,
            TenantRole::Owner,
        );
        let mut tx = begin_tenant_tx(&app.state.db, &foreign_ctx).await.unwrap();
        let rows: Vec<(Uuid,)> = sqlx::query_as(sqlx::AssertSqlSafe(
            format!("SELECT id FROM {schema_name}.document_chunks WHERE tenant_id = $1").as_str(),
        ))
        .bind(tenant_id)
        .fetch_all(&mut *tx)
        .await
        .unwrap();
        assert!(
            rows.is_empty(),
            "RLS must block foreign tenant reads on provisioned schema"
        );
        tx.rollback().await.unwrap();
    }

    // Cleanup (rollback reverse-syncs the post-cutover chunk back to public!)
    let rb = promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    assert_eq!(rb.restored_rows, 1);
    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn provision_max_63_byte_schema_is_not_truncated_and_is_idempotent() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let tenant_id = app.create_tenant().await;
    let opts = PromotionOptions::default();
    // Exactly 63 bytes: "tenant_" (7) + 32 hex uuid + 24 'x' chars = 63 bytes (NAMEDATALEN - 1)
    let schema_name = format!("tenant_{}{}", tenant_id.simple(), "x".repeat(24));
    assert_eq!(schema_name.len(), 63);

    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .expect("63-byte schema must promote cleanly");

    assert!(provision_service::schema_exists(app.owner(), &schema_name)
        .await
        .unwrap());
    assert!(
        provision_service::gin_index_exists(app.owner(), &schema_name)
            .await
            .unwrap()
    );
    assert!(
        provision_service::hnsw_index_exists(app.owner(), &schema_name)
            .await
            .unwrap(),
        "HNSW index lookup must match without 63-byte truncation"
    );

    // Re-running with the same schema name must be idempotent
    let rerun = promotion_service::promote_tenant(app.owner(), tenant_id, &schema_name, &opts)
        .await
        .expect("idempotent re-promote must succeed");
    assert!(rerun.already_promoted);

    let state = provision_service::get_tenant_provision_state(app.owner(), tenant_id)
        .await
        .unwrap();
    assert_eq!(state, Some((Some(schema_name.clone()), false)));

    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_name).await;
}

#[tokio::test]
async fn provision_error_mapping_and_non_empty_sql_guard() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let opts = PromotionOptions::default();
    let session = app.create_session().await;
    let tenant_id = app
        .seed_membership(session.user_id, "owner", "active")
        .await;

    // 1. Invalid schema name rejected before DB -> AppError::Validation
    for bad in [
        "'; DROP SCHEMA public; --",
        "tenant_",
        "public",
        &format!("tenant_{}", "a".repeat(57)),
    ] {
        let err = promotion_service::promote_tenant(app.owner(), tenant_id, bad, &opts)
            .await
            .unwrap_err();
        assert!(
            matches!(err, AppError::Validation(_)),
            "expected Validation for '{bad}', got: {err:?}"
        );
    }

    // 2. Non-existent tenant -> AppError::NotFound (SQLSTATE P0002 under FORCE RLS)
    let missing_tenant = Uuid::new_v4();
    let missing_schema = format!("tenant_{}", missing_tenant.simple());
    let err =
        promotion_service::promote_tenant(app.owner(), missing_tenant, &missing_schema, &opts)
            .await
            .unwrap_err();
    assert!(
        matches!(err, AppError::NotFound),
        "expected NotFound for missing tenant, got: {err:?}"
    );
    assert!(
        !provision_service::schema_exists(app.owner(), &missing_schema)
            .await
            .unwrap(),
        "failed Phase 0 must not create schema"
    );

    // 3. SQL helper `provision_dedicated_schema()` refuses a non-empty tenant (migration 013 guard)
    let (status, body) = app
        .upload_file(
            tenant_id,
            &session.access_token,
            "seed.txt",
            DOC_TEXT,
            Some("Seed"),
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
    let deps = IngestionDeps::new(app.state.clone(), format!("worker-{}", Uuid::new_v4()));
    let outcome =
        ingestion_service::process(&deps, &IngestionEvent::new(job_id, tenant_id, doc_id)).await;
    assert!(matches!(outcome, ProcessOutcome::Succeeded { chunks: 1 }));

    let schema_a = format!("tenant_{}", tenant_id.simple());
    let non_empty_err = sqlx::query("SELECT public.provision_dedicated_schema($1::uuid, $2::text)")
        .bind(tenant_id)
        .bind(&schema_a)
        .execute(app.owner())
        .await
        .unwrap_err();
    assert!(
        non_empty_err.to_string().contains("55000")
            || non_empty_err.to_string().contains("use promote-tenant"),
        "SQL provision_dedicated_schema must refuse non-empty tenants: {non_empty_err}"
    );

    // 4. Double-promotion to a different schema -> AppError::Conflict("ALREADY_PROMOTED")
    let schema_b = format!("tenant_alt_{}", &tenant_id.simple().to_string()[..16]);
    promotion_service::promote_tenant(app.owner(), tenant_id, &schema_a, &opts)
        .await
        .unwrap();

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
        "expected Conflict(ALREADY_PROMOTED), got: {err:?}"
    );

    // 5. Rollback clears tenants row while preserving schema DDL
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .unwrap();
    let state = provision_service::get_tenant_provision_state(app.owner(), tenant_id)
        .await
        .unwrap();
    assert_eq!(state, Some((None, false)));
    assert!(
        provision_service::schema_exists(app.owner(), &schema_a)
            .await
            .unwrap(),
        "rollback must never drop the schema automatically"
    );

    drop_schema(&app, &schema_a).await;
}
