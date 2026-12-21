//! 5-phase live tenant promotion protocol (Phase 5 / Option B.1).
//!
//! Migrates an existing (or empty) tenant's chunks from `public.document_chunks`
//! into its own `tenant_<suffix>.document_chunks` schema with zero search
//! downtime, zero lost writes or deletes, and true zero-data-loss rollback.
//!
//! ## Phases (read top-to-bottom)
//!
//! - **Phase 0 (`provision_schema_ddl`)**: creates the schema, single-tenant
//!   `document_chunks` table (`CHECK (tenant_id = '<uuid>')`), RLS, and grants
//!   without modifying `public.tenants` or building GIN prematurely. Enforces
//!   cross-tenant schema ownership before any rows are copied.
//! - **Phase 1 (`batched_keyset_copy`)**: keyset-paginated batched copy (5,000
//!   rows/tx) into the GIN-free dedicated heap using an explicit 11-column list
//!   (excluding generated `tsv_content`) and `ON CONFLICT DO NOTHING`.
//! - **Phase 1b (`build_gin_index` + `build_hnsw_index`)**: builds the GIN
//!   full-text index and dedicated HNSW index (`m = 24, ef_construction = 128`)
//!   concurrently outside any transaction. Auto-drops any `INVALID` leftover.
//! - **Phase 1c (`phase_1c_catchup_delta`)**: lock-free catch-up pass after
//!   Phase 1b to absorb the HNSW-build write backlog into the dedicated indexes
//!   before acquiring any write lock.
//! - **Phase 2 & 3 (`phase_2_and_3_fence_delta_flip`)**: one short transaction
//!   that acquires the exclusive per-tenant advisory lock (`pg_advisory_xact_lock`,
//!   draining in-flight `persist` and `delete` transactions), runs an exact
//!   tenant-scoped `id`-based set diff, verifies row-count parity, and atomically
//!   flips `tenants.dedicated_schema = <schema>, promotion_fenced = false`.
//! - **Phase 4**: verifies both GIN and HNSW indexes are valid while leaving
//!   `public.document_chunks` rows intact for the 24-hour observation window.
//! - **Phase 5 (`cleanup_public_chunks`)**: run separately by the operator
//!   (`promote-tenant --cleanup`) after the observation window. Verifies the
//!   tenant is promoted, unfenced, fully indexed (GIN + HNSW), and missing zero
//!   live documents/chunks before batch-deleting old `public.document_chunks`
//!   rows. Optional `--reindex-public` calls [`reclaim_public_index`].
//!
//! ## Zero-data-loss rollback & manual fencing
//!
//! - [`rollback_promotion`] reverse-syncs any post-cutover uploads, re-ingests,
//!   and soft-deletes from `<schema>.document_chunks` back into
//!   `public.document_chunks` before atomically clearing `dedicated_schema`.
//! - [`set_promotion_fence`] exposes the `promotion_fenced` column as an
//!   emergency manual write-fence (`promote-tenant --fence` / `--unfence`),
//!   draining in-flight writers under `pg_advisory_xact_lock`.
//!
//! ## Pool requirement
//!
//! All functions here require a `db_owner` pool (`DB_OWNER_URL`). They must
//! never be exposed on HTTP routes or run with `app_runtime` credentials.

use std::time::{Duration, Instant};

use sqlx::{PgPool, Postgres, Transaction};
use tracing::info;
use uuid::Uuid;

use crate::{
    domain::{
        audit::{AuditAction, AuditEntry, AuditMetadata, AuditResourceType},
        chunk::{promotion_lock_key, ValidatedSchema},
    },
    repositories::audit_repo,
    services::provision_service,
};
use common_errors::AppError;

// ── Constants ─────────────────────────────────────────────────────────────────

/// Explicit 11-column list for copying rows between `public.document_chunks`
/// and `<schema>.document_chunks`. Excludes the `GENERATED ALWAYS` column
/// `tsv_content`, which PostgreSQL populates automatically on INSERT.
const CHUNK_COPY_COLUMNS: &str = "\
    id, tenant_id, document_id, chunk_index, content, \
    token_count, embedding, embedding_model, embedding_version, \
    metadata, created_at";

/// Same 11 columns qualified with table alias `p.` for Phase 3 delta inserts.
const CHUNK_COPY_COLUMNS_P: &str = "\
    p.id, p.tenant_id, p.document_id, p.chunk_index, p.content, \
    p.token_count, p.embedding, p.embedding_model, p.embedding_version, \
    p.metadata, p.created_at";

/// Same 11 columns qualified with table alias `d.` for rollback reverse-sync.
const CHUNK_COPY_COLUMNS_D: &str = "\
    d.id, d.tenant_id, d.document_id, d.chunk_index, d.content, \
    d.token_count, d.embedding, d.embedding_model, d.embedding_version, \
    d.metadata, d.created_at";

pub const DEFAULT_COPY_BATCH_SIZE: i64 = 5_000;
pub const DEFAULT_CLEANUP_BATCH_SIZE: i64 = 5_000;
pub const DEFAULT_CLEANUP_PAUSE: Duration = Duration::from_millis(100);
pub const DEFAULT_LOCK_TIMEOUT: Duration = Duration::from_secs(30);

// ── Public types ──────────────────────────────────────────────────────────────

/// Tunable operational parameters with safe production defaults.
#[derive(Debug, Clone)]
pub struct PromotionOptions {
    /// Maximum rows copied per Phase 1 / Phase 1c / rollback pre-copy batch tx.
    pub copy_batch_size: i64,
    /// Maximum rows deleted per Phase 5 cleanup batch transaction.
    pub cleanup_batch_size: i64,
    /// Pause between Phase 5 cleanup batches to avoid WAL spikes.
    pub cleanup_batch_pause: Duration,
    /// Transaction-local `lock_timeout` when acquiring the exclusive fence lock.
    pub lock_timeout: Duration,
}

impl Default for PromotionOptions {
    fn default() -> Self {
        Self {
            copy_batch_size: DEFAULT_COPY_BATCH_SIZE,
            cleanup_batch_size: DEFAULT_CLEANUP_BATCH_SIZE,
            cleanup_batch_pause: DEFAULT_CLEANUP_PAUSE,
            lock_timeout: DEFAULT_LOCK_TIMEOUT,
        }
    }
}

impl PromotionOptions {
    pub fn validate(&self) -> Result<(), AppError> {
        if self.copy_batch_size <= 0 {
            return Err(AppError::Validation(
                "copy_batch_size must be greater than 0".into(),
            ));
        }
        if self.cleanup_batch_size <= 0 {
            return Err(AppError::Validation(
                "cleanup_batch_size must be greater than 0".into(),
            ));
        }
        if self.lock_timeout.is_zero() {
            return Err(AppError::Validation(
                "lock_timeout must be greater than 0".into(),
            ));
        }
        Ok(())
    }
}

/// Summary returned by [`promote_tenant`] after Phases 0–4 succeed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionReport {
    pub tenant_id: Uuid,
    pub schema_name: String,
    pub already_promoted: bool,
    pub pre_copy_rows: u64,
    pub pre_copy_batches: u64,
    pub catchup_pruned_rows: u64,
    pub catchup_inserted_rows: u64,
    pub delta_pruned_rows: u64,
    pub delta_inserted_rows: u64,
    pub public_chunk_count: i64,
    pub dedicated_chunk_count: i64,
    pub phase0_ddl_ms: u64,
    pub phase1_pre_copy_ms: u64,
    pub phase1b_gin_ms: u64,
    pub phase1b_hnsw_ms: u64,
    pub phase1c_catchup_ms: u64,
    pub phase2_3_cutover_ms: u64,
    pub total_ms: u64,
}

/// Summary returned by [`rollback_promotion`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RollbackReport {
    pub tenant_id: Uuid,
    pub previous_schema: Option<String>,
    pub pre_copied_rows: u64,
    pub pruned_public_rows: u64,
    pub restored_rows: u64,
    pub duration_ms: u64,
}

/// Summary returned by [`set_promotion_fence`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FenceReport {
    pub tenant_id: Uuid,
    pub previous_fenced: bool,
    pub promotion_fenced: bool,
    pub duration_ms: u64,
}

/// Summary returned by [`cleanup_public_chunks`] (Phase 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CleanupReport {
    pub tenant_id: Uuid,
    pub schema_name: String,
    pub deleted_rows: u64,
    pub batches: u64,
    pub remaining_public_rows: i64,
    pub dry_run: bool,
    pub duration_ms: u64,
}

/// Summary returned by [`reclaim_public_index`] (`--reindex-public`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReclaimReport {
    pub vacuum_ms: u64,
    pub reindex_ms: u64,
    pub total_ms: u64,
}

/// Live read-only diagnostic snapshot returned by [`get_promotion_status`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromotionStatus {
    pub tenant_id: Uuid,
    pub schema_name: String,
    pub dedicated_schema: Option<String>,
    pub promotion_fenced: bool,
    pub schema_exists: bool,
    pub gin_index_valid: bool,
    pub hnsw_index_valid: bool,
    pub public_chunk_count: i64,
    pub dedicated_chunk_count: Option<i64>,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Runs Phases 0 → 1 → 1b (GIN + HNSW) → 1c (lock-free catch-up) → 2+3 → 4
/// for `tenant_id`.
///
/// Leaves `public.document_chunks` intact so rollback via [`rollback_promotion`]
/// stays fast and zero-data-loss during the observation window. Idempotent:
/// safe to re-run after an interruption or on an already-promoted tenant.
pub async fn promote_tenant(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
    opts: &PromotionOptions,
) -> Result<PromotionReport, AppError> {
    let total_started = Instant::now();
    let validated = validate_schema_arg(schema_name)?;
    let schema = validated.as_str();
    opts.validate()?;

    // ── Pre-flight state check ───────────────────────────────────────────────
    let state = provision_service::get_tenant_provision_state(owner_pool, tenant_id).await?;
    match classify_preflight(state.as_ref(), schema)? {
        PreflightDecision::AlreadyPromoted => {
            info!(%tenant_id, schema_name = schema, "tenant already promoted to target schema");
            let t_gin = Instant::now();
            provision_service::build_gin_index(owner_pool, schema).await?;
            let phase1b_gin_ms = t_gin.elapsed().as_millis() as u64;

            let t_hnsw = Instant::now();
            provision_service::build_hnsw_index(owner_pool, schema).await?;
            let phase1b_hnsw_ms = t_hnsw.elapsed().as_millis() as u64;

            let public_chunk_count = count_public_chunks(owner_pool, tenant_id).await?;
            let dedicated_chunk_count =
                count_dedicated_chunks(owner_pool, schema, tenant_id).await?;
            return Ok(PromotionReport {
                tenant_id,
                schema_name: schema.to_owned(),
                already_promoted: true,
                pre_copy_rows: 0,
                pre_copy_batches: 0,
                catchup_pruned_rows: 0,
                catchup_inserted_rows: 0,
                delta_pruned_rows: 0,
                delta_inserted_rows: 0,
                public_chunk_count,
                dedicated_chunk_count,
                phase0_ddl_ms: 0,
                phase1_pre_copy_ms: 0,
                phase1b_gin_ms,
                phase1b_hnsw_ms,
                phase1c_catchup_ms: 0,
                phase2_3_cutover_ms: 0,
                total_ms: total_started.elapsed().as_millis() as u64,
            });
        }
        PreflightDecision::Proceed => {}
    }

    // ── Phase 0: DDL only (no GIN yet; tenants.dedicated_schema stays NULL) ──
    info!(%tenant_id, schema_name = schema, "Phase 0: provisioning dedicated schema DDL");
    let t_p0 = Instant::now();
    provision_service::provision_schema_ddl(owner_pool, tenant_id, schema).await?;
    let phase0_ddl_ms = t_p0.elapsed().as_millis() as u64;

    // ── Phase 1: Online batched pre-copy (into GIN-free dedicated heap) ──────
    info!(
        %tenant_id,
        schema_name = schema,
        batch_size = opts.copy_batch_size,
        "Phase 1: starting online batched pre-copy"
    );
    let t_p1 = Instant::now();
    let dedicated_table = format!("{schema}.document_chunks");
    let pre_copy = batched_keyset_copy(
        owner_pool,
        "public.document_chunks",
        &dedicated_table,
        tenant_id,
        opts.copy_batch_size,
        "Phase 1 pre-copy",
    )
    .await?;
    let phase1_pre_copy_ms = t_p1.elapsed().as_millis() as u64;

    // ── Phase 1b: Build GIN + HNSW indexes concurrently (outside any tx) ─────
    info!(%tenant_id, schema_name = schema, "Phase 1b: building dedicated GIN index");
    let t_p1b_gin = Instant::now();
    provision_service::build_gin_index(owner_pool, schema).await?;
    let phase1b_gin_ms = t_p1b_gin.elapsed().as_millis() as u64;

    info!(%tenant_id, schema_name = schema, "Phase 1b: building dedicated HNSW index");
    let t_p1b_hnsw = Instant::now();
    provision_service::build_hnsw_index(owner_pool, schema).await?;
    let phase1b_hnsw_ms = t_p1b_hnsw.elapsed().as_millis() as u64;

    // ── Phase 1c: Lock-free catch-up delta pass (absorbs Phase 1b backlog) ───
    info!(%tenant_id, schema_name = schema, "Phase 1c: running lock-free catch-up delta pass");
    let t_p1c = Instant::now();
    let catchup =
        phase_1c_catchup_delta(owner_pool, tenant_id, schema, opts.copy_batch_size).await?;
    let phase1c_catchup_ms = t_p1c.elapsed().as_millis() as u64;

    // ── Phase 2 & 3: Atomic fence, drain, delta sync & schema flip ───────────
    info!(%tenant_id, schema_name = schema, "Phase 2 & 3: acquiring write fence for delta sync and cutover");
    let t_p23 = Instant::now();
    let cutover = phase_2_and_3_fence_delta_flip(owner_pool, tenant_id, schema, opts).await?;
    let phase2_3_cutover_ms = t_p23.elapsed().as_millis() as u64;

    // ── Phase 4: Post-flip verification (public rows kept intact) ────────────
    let gin_valid = provision_service::gin_index_exists(owner_pool, schema).await?;
    let hnsw_valid = provision_service::hnsw_index_exists(owner_pool, schema).await?;
    if !gin_valid || !hnsw_valid {
        return Err(AppError::Internal(format!(
            "Phase 4 verification failed for {schema}.document_chunks \
             (gin_valid={gin_valid}, hnsw_valid={hnsw_valid})"
        )));
    }

    let total_ms = total_started.elapsed().as_millis() as u64;
    info!(
        %tenant_id,
        schema_name = schema,
        pre_copy_rows = pre_copy.inserted_rows,
        pre_copy_batches = pre_copy.batches,
        catchup_pruned = catchup.pruned_rows,
        catchup_inserted = catchup.inserted_rows,
        delta_pruned = cutover.pruned_rows,
        delta_inserted = cutover.inserted_rows,
        public_chunks = cutover.public_count,
        dedicated_chunks = cutover.dedicated_count,
        phase0_ddl_ms,
        phase1_pre_copy_ms,
        phase1b_gin_ms,
        phase1b_hnsw_ms,
        phase1c_catchup_ms,
        phase2_3_cutover_ms,
        total_ms,
        "Phase 4: promotion verified ✓ (public.document_chunks preserved for observation window)"
    );

    Ok(PromotionReport {
        tenant_id,
        schema_name: schema.to_owned(),
        already_promoted: cutover.already_promoted,
        pre_copy_rows: pre_copy.inserted_rows,
        pre_copy_batches: pre_copy.batches,
        catchup_pruned_rows: catchup.pruned_rows,
        catchup_inserted_rows: catchup.inserted_rows,
        delta_pruned_rows: cutover.pruned_rows,
        delta_inserted_rows: cutover.inserted_rows,
        public_chunk_count: cutover.public_count,
        dedicated_chunk_count: cutover.dedicated_count,
        phase0_ddl_ms,
        phase1_pre_copy_ms,
        phase1b_gin_ms,
        phase1b_hnsw_ms,
        phase1c_catchup_ms,
        phase2_3_cutover_ms,
        total_ms,
    })
}

/// True zero-data-loss rollback to `public.document_chunks`.
///
/// 1. Runs a lock-free batched pre-copy from `<schema>.document_chunks` back
///    into `public.document_chunks` so large post-cutover write volumes (or
///    post-Phase-5 rollbacks) do not extend the write-lock window.
/// 2. Acquires the exclusive per-tenant advisory lock (`pg_advisory_xact_lock`),
///    prunes stale rows in `public` (from post-cutover soft-deletes or
///    re-ingests), delta-inserts any remaining rows from dedicated into
///    `public`, verifies exact parity, clears `dedicated_schema = NULL` and
///    `promotion_fenced = false`, and appends an audit log entry.
///
/// Never drops the dedicated schema.
pub async fn rollback_promotion(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    opts: &PromotionOptions,
) -> Result<RollbackReport, AppError> {
    let started = Instant::now();
    opts.validate()?;

    info!(%tenant_id, "rollback_promotion: starting zero-data-loss rollback to public");

    // 1. Pre-flight check + lock-free reverse pre-copy if currently promoted.
    let state = provision_service::get_tenant_provision_state(owner_pool, tenant_id)
        .await?
        .ok_or(AppError::NotFound)?;

    let mut pre_copied_rows = 0u64;
    if let Some(ref raw_schema) = state.0 {
        let validated = ValidatedSchema::from_db(raw_schema)?;
        let schema = validated.as_str();
        if provision_service::schema_exists(owner_pool, schema).await? {
            let dedicated_table = format!("{schema}.document_chunks");
            let pre = batched_keyset_copy(
                owner_pool,
                &dedicated_table,
                "public.document_chunks",
                tenant_id,
                opts.copy_batch_size,
                "rollback pre-copy",
            )
            .await?;
            pre_copied_rows = pre.inserted_rows;
        }
    }

    // 2. Locked cutover transaction: drain writers, reconcile exact set equality
    //    into public.document_chunks, clear routing, and audit.
    let mut tx =
        provision_service::begin_owner_tenant_tx(owner_pool, tenant_id, "rollback_promotion")
            .await?;
    set_lock_timeout(&mut tx, opts.lock_timeout).await?;
    acquire_exclusive_lock(&mut tx, tenant_id).await?;

    let row: Option<(Option<String>,)> = sqlx::query_as(
        "SELECT dedicated_schema
           FROM public.tenants
          WHERE id = $1
            FOR UPDATE",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("rollback_promotion: tenant lock failed: {e}")))?;

    let Some((previous_schema,)) = row else {
        let _ = tx.rollback().await;
        return Err(AppError::NotFound);
    };

    let mut pruned_public_rows = 0u64;
    let mut delta_restored_rows = 0u64;

    if let Some(ref raw_schema) = previous_schema {
        let validated = ValidatedSchema::from_db(raw_schema)?;
        let schema = validated.as_str();

        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
                .bind(schema)
                .fetch_one(&mut *tx)
                .await
                .map_err(|e| {
                    AppError::Internal(format!(
                        "rollback_promotion: pg_namespace check failed: {e}"
                    ))
                })?;

        if exists {
            // Remove rows in public whose id disappeared from dedicated
            // (covers post-cutover soft-deletes and old chunks of re-ingested docs).
            let prune_public_sql = format!(
                "DELETE FROM public.document_chunks p \
                  WHERE p.tenant_id = $1 \
                    AND NOT EXISTS ( \
                        SELECT 1 \
                          FROM {schema}.document_chunks d \
                         WHERE d.tenant_id = $1 \
                           AND d.id = p.id \
                    )"
            );
            pruned_public_rows = sqlx::query(sqlx::AssertSqlSafe(prune_public_sql.as_str()))
                .bind(tenant_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    AppError::Internal(format!("rollback_promotion: public prune failed: {e}"))
                })?
                .rows_affected();

            // Copy any remaining rows from dedicated back into public.
            let restore_sql = format!(
                "INSERT INTO public.document_chunks ({CHUNK_COPY_COLUMNS}) \
                 SELECT {CHUNK_COPY_COLUMNS_D} \
                   FROM {schema}.document_chunks d \
                  WHERE d.tenant_id = $1 \
                    AND NOT EXISTS ( \
                        SELECT 1 \
                          FROM public.document_chunks p \
                         WHERE p.tenant_id = $1 \
                           AND p.id = d.id \
                    )"
            );
            delta_restored_rows = sqlx::query(sqlx::AssertSqlSafe(restore_sql.as_str()))
                .bind(tenant_id)
                .execute(&mut *tx)
                .await
                .map_err(|e| {
                    AppError::Internal(format!("rollback_promotion: reverse delta failed: {e}"))
                })?
                .rows_affected();

            let dedicated_table = format!("{schema}.document_chunks");
            let public_count =
                count_chunks_in_tx(&mut tx, "public.document_chunks", tenant_id).await?;
            let dedicated_count = count_chunks_in_tx(&mut tx, &dedicated_table, tenant_id).await?;
            if public_count != dedicated_count {
                let _ = tx.rollback().await;
                return Err(AppError::Internal(format!(
                    "rollback_promotion parity mismatch for tenant {tenant_id}: \
                     public={public_count}, dedicated={dedicated_count}"
                )));
            }
        }
    }

    sqlx::query(
        "UPDATE public.tenants
            SET dedicated_schema = NULL,
                promotion_fenced = false
          WHERE id = $1",
    )
    .bind(tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        AppError::Internal(format!(
            "rollback_promotion: failed to revert tenant {tenant_id}: {e}"
        ))
    })?;

    let total_restored = pre_copied_rows + delta_restored_rows;
    audit_repo::insert(
        &mut tx,
        &AuditEntry {
            tenant_id,
            actor_user_id: None,
            action: AuditAction::TenantPromotionRolledBack,
            resource_type: AuditResourceType::Tenant,
            resource_id: Some(tenant_id.to_string()),
            request_id: None,
            source_ip: None,
            metadata: AuditMetadata::tenant_promotion_rolled_back(
                previous_schema.as_deref(),
                total_restored,
                pruned_public_rows,
            ),
        },
    )
    .await?;

    tx.commit().await.map_err(|e| {
        AppError::Internal(format!(
            "rollback_promotion: commit failed for tenant {tenant_id}: {e}"
        ))
    })?;

    let duration_ms = started.elapsed().as_millis() as u64;
    info!(
        %tenant_id,
        previous_schema = ?previous_schema.as_deref(),
        pre_copied_rows,
        pruned_public_rows,
        restored_rows = total_restored,
        duration_ms,
        "rollback_promotion: tenant reverted to public.document_chunks ✓"
    );

    Ok(RollbackReport {
        tenant_id,
        previous_schema,
        pre_copied_rows,
        pruned_public_rows,
        restored_rows: total_restored,
        duration_ms,
    })
}

/// Emergency manual write-fence toggle (`promote-tenant --fence` / `--unfence`).
///
/// Acquires the exclusive per-tenant advisory lock (`pg_advisory_xact_lock`)
/// before mutating `tenants.promotion_fenced` so in-flight ingestion persists
/// and document deletes drain cleanly.
pub async fn set_promotion_fence(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    fenced: bool,
    opts: &PromotionOptions,
) -> Result<FenceReport, AppError> {
    let started = Instant::now();
    if opts.lock_timeout.is_zero() {
        return Err(AppError::Validation(
            "lock_timeout must be greater than 0".into(),
        ));
    }

    let mut tx =
        provision_service::begin_owner_tenant_tx(owner_pool, tenant_id, "set_promotion_fence")
            .await?;
    set_lock_timeout(&mut tx, opts.lock_timeout).await?;
    acquire_exclusive_lock(&mut tx, tenant_id).await?;

    let existing: Option<(bool,)> = sqlx::query_as(
        "SELECT promotion_fenced
           FROM public.tenants
          WHERE id = $1
            FOR UPDATE",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("set_promotion_fence: lock tenant failed: {e}")))?;

    let Some((previous_fenced,)) = existing else {
        let _ = tx.rollback().await;
        return Err(AppError::NotFound);
    };

    sqlx::query("UPDATE public.tenants SET promotion_fenced = $2 WHERE id = $1")
        .bind(tenant_id)
        .bind(fenced)
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            AppError::Internal(format!(
                "set_promotion_fence: failed to update tenant {tenant_id}: {e}"
            ))
        })?;

    tx.commit().await.map_err(|e| {
        AppError::Internal(format!(
            "set_promotion_fence: commit failed for tenant {tenant_id}: {e}"
        ))
    })?;

    let duration_ms = started.elapsed().as_millis() as u64;
    info!(
        %tenant_id,
        previous_fenced,
        promotion_fenced = fenced,
        duration_ms,
        "set_promotion_fence: updated ✓"
    );

    Ok(FenceReport {
        tenant_id,
        previous_fenced,
        promotion_fenced: fenced,
        duration_ms,
    })
}

/// Phase 5: deferred batched deletion of old rows from `public.document_chunks`.
///
/// Enforces hard safety preconditions before deleting a single row:
/// 1. Tenant exists, has `dedicated_schema IS NOT NULL`, and `promotion_fenced = false`.
/// 2. Dedicated schema exists and both GIN and HNSW indexes are valid (`indisvalid = true`).
/// 3. Zero live (`documents.deleted_at IS NULL`) chunks in `public.document_chunks`
///    are missing from the dedicated table (tolerates both documents soft-deleted
///    and documents cleanly re-ingested with new chunk UUIDs during the observation window).
///
/// Each delete batch runs in its own short transaction under the shared
/// advisory lock and re-verifies the tenant is still promoted before deleting.
pub async fn cleanup_public_chunks(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    opts: &PromotionOptions,
    dry_run: bool,
) -> Result<CleanupReport, AppError> {
    let started = Instant::now();
    opts.validate()?;

    // ── Precondition 1: tenant must be actively promoted and unfenced ────────
    let (raw_schema, fenced) = provision_service::get_tenant_provision_state(owner_pool, tenant_id)
        .await?
        .ok_or(AppError::NotFound)?;

    if fenced {
        return Err(AppError::Conflict {
            code: "PROMOTION_FENCED",
            message: format!(
                "Tenant {tenant_id} is currently promotion-fenced; refusing Phase 5 cleanup"
            ),
        });
    }
    let raw_schema = raw_schema.ok_or_else(|| AppError::Conflict {
        code: "NOT_PROMOTED",
        message: format!(
            "Tenant {tenant_id} is not promoted to a dedicated schema; refusing Phase 5 cleanup"
        ),
    })?;
    let validated = ValidatedSchema::from_db(&raw_schema)?;
    let schema = validated.as_str();

    // ── Precondition 2: dedicated schema & valid GIN + HNSW indexes exist ────
    let schema_ok = provision_service::schema_exists(owner_pool, schema).await?;
    let gin_ok = provision_service::gin_index_exists(owner_pool, schema).await?;
    let hnsw_ok = provision_service::hnsw_index_exists(owner_pool, schema).await?;
    if !schema_ok || !gin_ok || !hnsw_ok {
        return Err(AppError::Conflict {
            code: "DEDICATED_SCHEMA_NOT_READY",
            message: format!(
                "Dedicated schema '{schema}' is not ready \
                 (schema_exists={schema_ok}, gin_valid={gin_ok}, hnsw_valid={hnsw_ok})"
            ),
        });
    }

    // ── Precondition 3: zero live public chunks missing from dedicated ───────
    let missing_live = count_missing_live_chunks(owner_pool, schema, tenant_id).await?;
    if missing_live > 0 {
        return Err(AppError::Conflict {
            code: "CLEANUP_PARITY_MISMATCH",
            message: format!(
                "Refusing cleanup: {missing_live} live chunk(s) in public.document_chunks \
                 are missing from {schema}.document_chunks"
            ),
        });
    }

    if dry_run {
        let remaining = count_public_chunks(owner_pool, tenant_id).await?;
        info!(
            %tenant_id,
            schema_name = schema,
            remaining_public_rows = remaining,
            "Phase 5 dry-run: preconditions passed; 0 rows deleted"
        );
        return Ok(CleanupReport {
            tenant_id,
            schema_name: schema.to_owned(),
            deleted_rows: 0,
            batches: 0,
            remaining_public_rows: remaining,
            dry_run: true,
            duration_ms: started.elapsed().as_millis() as u64,
        });
    }

    // ── Batched delete loop ──────────────────────────────────────────────────
    let mut deleted_rows = 0u64;
    let mut batches = 0u64;

    loop {
        let batch_deleted =
            delete_one_public_batch(owner_pool, tenant_id, schema, opts.cleanup_batch_size).await?;

        if batch_deleted == 0 {
            break;
        }

        batches += 1;
        deleted_rows += batch_deleted;
        info!(
            %tenant_id,
            schema_name = schema,
            batch = batches,
            batch_deleted,
            total_deleted = deleted_rows,
            "Phase 5 cleanup batch committed"
        );

        if (batch_deleted as i64) < opts.cleanup_batch_size {
            break;
        }
        if !opts.cleanup_batch_pause.is_zero() {
            tokio::time::sleep(opts.cleanup_batch_pause).await;
        }
    }

    let duration_ms = started.elapsed().as_millis() as u64;
    let remaining_public_rows = count_public_chunks(owner_pool, tenant_id).await?;
    info!(
        %tenant_id,
        schema_name = schema,
        deleted_rows,
        batches,
        remaining_public_rows,
        duration_ms,
        "Phase 5 cleanup complete ✓"
    );

    Ok(CleanupReport {
        tenant_id,
        schema_name: schema.to_owned(),
        deleted_rows,
        batches,
        remaining_public_rows,
        dry_run: false,
        duration_ms,
    })
}

/// Optional post-cleanup maintenance (`promote-tenant --cleanup --reindex-public`).
///
/// Runs `REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx`
/// **before** `VACUUM public.document_chunks` outside any transaction block so
/// dead HNSW graph entries left by Phase 5 bulk deletions are reclaimed from
/// shared RAM and disk without wasting minutes repairing dead vectors inside
/// the doomed bloated HNSW graph (pgvector's HNSW `ambulkdelete` scans and
/// re-links every dead node during `VACUUM`).
///
/// Order matters:
/// 1. `REINDEX INDEX CONCURRENTLY` builds a compact HNSW index over only live
///    rows, atomically swaps it in, and drops the old bloated HNSW index.
/// 2. `VACUUM public.document_chunks` then cleans dead heap/GIN/B-tree tuples
///    against the small fresh HNSW index in seconds instead of minutes.
pub async fn reclaim_public_index(owner_pool: &PgPool) -> Result<ReclaimReport, AppError> {
    let total_started = Instant::now();

    info!(
        "reclaim_public_index: running REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx"
    );
    let t_reidx = Instant::now();
    sqlx::query("REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx")
        .execute(owner_pool)
        .await
        .map_err(|e| {
            AppError::Internal(format!(
                "REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx failed: {e}"
            ))
        })?;
    let reindex_ms = t_reidx.elapsed().as_millis() as u64;

    info!(
        reindex_ms,
        "reclaim_public_index: running VACUUM public.document_chunks"
    );
    let t_vac = Instant::now();
    sqlx::query("VACUUM public.document_chunks")
        .execute(owner_pool)
        .await
        .map_err(|e| AppError::Internal(format!("VACUUM public.document_chunks failed: {e}")))?;
    let vacuum_ms = t_vac.elapsed().as_millis() as u64;
    let total_ms = total_started.elapsed().as_millis() as u64;

    info!(
        reindex_ms,
        vacuum_ms, total_ms, "reclaim_public_index: complete ✓"
    );
    Ok(ReclaimReport {
        vacuum_ms,
        reindex_ms,
        total_ms,
    })
}

/// Returns a read-only diagnostic snapshot of a tenant's promotion state.
pub async fn get_promotion_status(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<PromotionStatus, AppError> {
    let validated = validate_schema_arg(schema_name)?;
    let schema = validated.as_str();

    let (dedicated_schema, promotion_fenced) =
        provision_service::get_tenant_provision_state(owner_pool, tenant_id)
            .await?
            .ok_or(AppError::NotFound)?;

    let schema_exists = provision_service::schema_exists(owner_pool, schema).await?;
    let (gin_index_valid, hnsw_index_valid) = if schema_exists {
        (
            provision_service::gin_index_exists(owner_pool, schema).await?,
            provision_service::hnsw_index_exists(owner_pool, schema).await?,
        )
    } else {
        (false, false)
    };
    let public_chunk_count = count_public_chunks(owner_pool, tenant_id).await?;
    let dedicated_chunk_count = if schema_exists {
        Some(count_dedicated_chunks(owner_pool, schema, tenant_id).await?)
    } else {
        None
    };

    Ok(PromotionStatus {
        tenant_id,
        schema_name: schema.to_owned(),
        dedicated_schema,
        promotion_fenced,
        schema_exists,
        gin_index_valid,
        hnsw_index_valid,
        public_chunk_count,
        dedicated_chunk_count,
    })
}

// ── Pre-flight classification (pure, unit-tested) ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreflightDecision {
    Proceed,
    AlreadyPromoted,
}

fn classify_preflight(
    state: Option<&(Option<String>, bool)>,
    target_schema: &str,
) -> Result<PreflightDecision, AppError> {
    let Some((dedicated_schema, promotion_fenced)) = state else {
        return Err(AppError::NotFound);
    };

    match (dedicated_schema.as_deref(), *promotion_fenced) {
        (None, _) => Ok(PreflightDecision::Proceed),
        (Some(existing), false) if existing == target_schema => {
            Ok(PreflightDecision::AlreadyPromoted)
        }
        (Some(existing), true) if existing == target_schema => Err(AppError::Conflict {
            code: "PROVISION_INCOMPLETE",
            message: format!(
                "Tenant has dedicated_schema '{existing}' registered while promotion_fenced = true; \
                 unfence or roll back before re-running promotion"
            ),
        }),
        (Some(other), _) => Err(AppError::Conflict {
            code: "ALREADY_PROMOTED",
            message: format!(
                "Tenant is already promoted to schema '{other}' — cannot re-promote to '{target_schema}'"
            ),
        }),
    }
}

// ── Private phase helpers ─────────────────────────────────────────────────────

struct PreCopySummary {
    inserted_rows: u64,
    batches: u64,
}

/// Keyset-paginated batched copy between `src_table` and `dst_table` ordered by
/// `(document_id, chunk_index)` (backed by `document_chunks_position_unique`).
/// Used by both Phase 1 (`public → dedicated`) and rollback pre-copy
/// (`dedicated → public`).
async fn batched_keyset_copy(
    owner_pool: &PgPool,
    src_table: &str,
    dst_table: &str,
    tenant_id: Uuid,
    batch_size: i64,
    phase_label: &str,
) -> Result<PreCopySummary, AppError> {
    let first_sql = format!(
        "WITH batch AS ( \
             SELECT {CHUNK_COPY_COLUMNS} \
               FROM {src_table} \
              WHERE tenant_id = $1 \
              ORDER BY document_id, chunk_index \
              LIMIT $2 \
         ), \
         ins AS ( \
             INSERT INTO {dst_table} ({CHUNK_COPY_COLUMNS}) \
             SELECT {CHUNK_COPY_COLUMNS} FROM batch \
             ON CONFLICT DO NOTHING \
             RETURNING 1 \
         ), \
         tail AS ( \
             SELECT document_id, chunk_index \
               FROM batch \
              ORDER BY document_id DESC, chunk_index DESC \
              LIMIT 1 \
         ) \
         SELECT t.document_id, \
                t.chunk_index, \
                (SELECT count(*) FROM batch)::bigint, \
                (SELECT count(*) FROM ins)::bigint \
           FROM tail t"
    );

    let next_sql = format!(
        "WITH batch AS ( \
             SELECT {CHUNK_COPY_COLUMNS} \
               FROM {src_table} \
              WHERE tenant_id = $1 \
                AND (document_id, chunk_index) > ($2, $3) \
              ORDER BY document_id, chunk_index \
              LIMIT $4 \
         ), \
         ins AS ( \
             INSERT INTO {dst_table} ({CHUNK_COPY_COLUMNS}) \
             SELECT {CHUNK_COPY_COLUMNS} FROM batch \
             ON CONFLICT DO NOTHING \
             RETURNING 1 \
         ), \
         tail AS ( \
             SELECT document_id, chunk_index \
               FROM batch \
              ORDER BY document_id DESC, chunk_index DESC \
              LIMIT 1 \
         ) \
         SELECT t.document_id, \
                t.chunk_index, \
                (SELECT count(*) FROM batch)::bigint, \
                (SELECT count(*) FROM ins)::bigint \
           FROM tail t"
    );

    let mut cursor: Option<(Uuid, i32)> = None;
    let mut inserted_rows = 0u64;
    let mut scanned_rows = 0u64;
    let mut batches = 0u64;

    loop {
        let mut tx = owner_pool
            .begin()
            .await
            .map_err(|e| AppError::Internal(format!("{phase_label} begin failed: {e}")))?;

        // SAFETY: table identifiers come exclusively from `"public.document_chunks"`
        // or a `ValidatedSchema`, and `CHUNK_COPY_COLUMNS` is a compile-time constant.
        let step: Option<(Uuid, i32, i64, i64)> = match cursor {
            None => sqlx::query_as(sqlx::AssertSqlSafe(first_sql.as_str()))
                .bind(tenant_id)
                .bind(batch_size)
                .fetch_optional(&mut *tx)
                .await
                .map_err(|e| AppError::Internal(format!("{phase_label} batch failed: {e}")))?,
            Some((last_doc_id, last_chunk_idx)) => {
                sqlx::query_as(sqlx::AssertSqlSafe(next_sql.as_str()))
                    .bind(tenant_id)
                    .bind(last_doc_id)
                    .bind(last_chunk_idx)
                    .bind(batch_size)
                    .fetch_optional(&mut *tx)
                    .await
                    .map_err(|e| AppError::Internal(format!("{phase_label} batch failed: {e}")))?
            }
        };

        tx.commit()
            .await
            .map_err(|e| AppError::Internal(format!("{phase_label} commit failed: {e}")))?;

        let Some((last_doc_id, last_chunk_idx, scanned, inserted)) = step else {
            break;
        };

        batches += 1;
        scanned_rows += scanned.max(0) as u64;
        inserted_rows += inserted.max(0) as u64;
        info!(
            %tenant_id,
            phase = phase_label,
            batch = batches,
            scanned_rows,
            inserted_rows,
            "batched keyset copy progress"
        );

        if scanned < batch_size {
            break;
        }
        cursor = Some((last_doc_id, last_chunk_idx));
    }

    Ok(PreCopySummary {
        inserted_rows,
        batches,
    })
}

struct CatchupSummary {
    pruned_rows: u64,
    inserted_rows: u64,
}

/// Phase 1c: lock-free catch-up pass run after Phase 1b (GIN + HNSW build) and
/// before Phase 2+3 takes the exclusive advisory lock. Absorbs the write backlog
/// accumulated during the HNSW build into the dedicated indexes with zero write
/// blocking so the locked cutover window stays sub-second.
async fn phase_1c_catchup_delta(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema: &str,
    batch_size: i64,
) -> Result<CatchupSummary, AppError> {
    // 1. Prune stale rows deleted/replaced during Phase 1 / 1b.
    let prune_sql = format!(
        "DELETE FROM {schema}.document_chunks d \
          WHERE d.tenant_id = $1 \
            AND NOT EXISTS ( \
                SELECT 1 \
                  FROM public.document_chunks p \
                 WHERE p.tenant_id = $1 \
                   AND p.id = d.id \
            )"
    );
    let pruned_rows = sqlx::query(sqlx::AssertSqlSafe(prune_sql.as_str()))
        .bind(tenant_id)
        .execute(owner_pool)
        .await
        .map_err(|e| AppError::Internal(format!("Phase 1c catch-up prune failed: {e}")))?
        .rows_affected();

    // 2. Insert rows added to public during Phase 1 / 1b in bounded batches.
    let insert_sql = format!(
        "INSERT INTO {schema}.document_chunks ({CHUNK_COPY_COLUMNS}) \
         SELECT {CHUNK_COPY_COLUMNS_P} \
           FROM public.document_chunks p \
          WHERE p.tenant_id = $1 \
            AND NOT EXISTS ( \
                SELECT 1 \
                  FROM {schema}.document_chunks d \
                 WHERE d.tenant_id = $1 \
                   AND d.id = p.id \
            ) \
          ORDER BY p.document_id, p.chunk_index \
          LIMIT $2 \
         ON CONFLICT DO NOTHING"
    );

    let mut inserted_rows = 0u64;
    loop {
        let batch_inserted = sqlx::query(sqlx::AssertSqlSafe(insert_sql.as_str()))
            .bind(tenant_id)
            .bind(batch_size)
            .execute(owner_pool)
            .await
            .map_err(|e| AppError::Internal(format!("Phase 1c catch-up insert failed: {e}")))?
            .rows_affected();

        inserted_rows += batch_inserted;
        if batch_inserted == 0 || (batch_inserted as i64) < batch_size {
            break;
        }
    }

    Ok(CatchupSummary {
        pruned_rows,
        inserted_rows,
    })
}

struct CutoverSummary {
    already_promoted: bool,
    pruned_rows: u64,
    inserted_rows: u64,
    public_count: i64,
    dedicated_count: i64,
}

/// Phase 2 & 3: single short transaction that drains in-flight chunk writers via
/// `pg_advisory_xact_lock`, reconciles the dedicated table to exact set equality
/// with `public.document_chunks`, checks parity, and atomically flips
/// `public.tenants.dedicated_schema`.
async fn phase_2_and_3_fence_delta_flip(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema: &str,
    opts: &PromotionOptions,
) -> Result<CutoverSummary, AppError> {
    let mut tx =
        provision_service::begin_owner_tenant_tx(owner_pool, tenant_id, "promotion cutover")
            .await?;

    // 1. Acquire exclusive advisory lock FIRST (deadlock-free lock order D4).
    set_lock_timeout(&mut tx, opts.lock_timeout).await?;
    acquire_exclusive_lock(&mut tx, tenant_id).await?;

    // 2. Lock tenant row and re-check state under the lock.
    let row: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT dedicated_schema, promotion_fenced
           FROM public.tenants
          WHERE id = $1
            FOR UPDATE",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Phase 2/3 tenant lock failed: {e}")))?;

    if matches!(
        classify_preflight(row.as_ref(), schema)?,
        PreflightDecision::AlreadyPromoted
    ) {
        let public_count = count_chunks_in_tx(&mut tx, "public.document_chunks", tenant_id).await?;
        let dedicated_table = format!("{schema}.document_chunks");
        let dedicated_count = count_chunks_in_tx(&mut tx, &dedicated_table, tenant_id).await?;
        tx.commit()
            .await
            .map_err(|e| AppError::Internal(format!("Phase 2/3 commit failed: {e}")))?;
        return Ok(CutoverSummary {
            already_promoted: true,
            pruned_rows: 0,
            inserted_rows: 0,
            public_count,
            dedicated_count,
        });
    }

    // 3. Prune any rows in dedicated (strictly scoped to d.tenant_id = $1!)
    //    whose id disappeared from public during Phase 1 / 1b / 1c.
    let prune_sql = format!(
        "DELETE FROM {schema}.document_chunks d \
          WHERE d.tenant_id = $1 \
            AND NOT EXISTS ( \
                SELECT 1 \
                  FROM public.document_chunks p \
                 WHERE p.tenant_id = $1 \
                   AND p.id = d.id \
            )"
    );
    let pruned_rows = sqlx::query(sqlx::AssertSqlSafe(prune_sql.as_str()))
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Phase 3 delta prune failed: {e}")))?
        .rows_affected();

    // 4. Insert every row present in public that is not yet in dedicated.
    //    Uses exact id comparison — immune to clock skew and MVCC start-time skew.
    let delta_sql = format!(
        "INSERT INTO {schema}.document_chunks ({CHUNK_COPY_COLUMNS}) \
         SELECT {CHUNK_COPY_COLUMNS_P} \
           FROM public.document_chunks p \
          WHERE p.tenant_id = $1 \
            AND NOT EXISTS ( \
                SELECT 1 \
                  FROM {schema}.document_chunks d \
                 WHERE d.tenant_id = $1 \
                   AND d.id = p.id \
            )"
    );
    let inserted_rows = sqlx::query(sqlx::AssertSqlSafe(delta_sql.as_str()))
        .bind(tenant_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Phase 3 delta insert failed: {e}")))?
        .rows_affected();

    // 5. Verify exact row-count parity BEFORE flipping traffic.
    let dedicated_table = format!("{schema}.document_chunks");
    let public_count = count_chunks_in_tx(&mut tx, "public.document_chunks", tenant_id).await?;
    let dedicated_count = count_chunks_in_tx(&mut tx, &dedicated_table, tenant_id).await?;
    if public_count != dedicated_count {
        let _ = tx.rollback().await;
        return Err(AppError::Internal(format!(
            "Phase 3 parity mismatch before cutover for tenant {tenant_id}: \
             public={public_count}, dedicated={dedicated_count}"
        )));
    }

    // 6. Atomic schema flip + ensure fence is cleared.
    let flipped = sqlx::query(
        "UPDATE public.tenants
            SET dedicated_schema = $2,
                promotion_fenced = false
          WHERE id = $1
            AND dedicated_schema IS NULL",
    )
    .bind(tenant_id)
    .bind(schema)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        if let sqlx::Error::Database(ref db_err) = e {
            if db_err.code().as_deref() == Some("23505")
                && db_err.constraint() == Some("tenants_dedicated_schema_unique")
            {
                return AppError::Conflict {
                    code: "SCHEMA_ALREADY_CLAIMED",
                    message: format!(
                        "Dedicated schema '{schema}' is already owned by another tenant"
                    ),
                };
            }
        }
        AppError::Internal(format!("Phase 3 schema flip failed: {e}"))
    })?;

    if flipped.rows_affected() != 1 {
        let _ = tx.rollback().await;
        return Err(AppError::Internal(format!(
            "Phase 3 schema flip expected 1 updated row for tenant {tenant_id}, got {}",
            flipped.rows_affected()
        )));
    }

    audit_repo::insert(
        &mut tx,
        &AuditEntry {
            tenant_id,
            actor_user_id: None,
            action: AuditAction::TenantPromoted,
            resource_type: AuditResourceType::Tenant,
            resource_id: Some(tenant_id.to_string()),
            request_id: None,
            source_ip: None,
            metadata: AuditMetadata::tenant_promoted(schema, dedicated_count),
        },
    )
    .await?;

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Phase 3 cutover commit failed: {e}")))?;

    Ok(CutoverSummary {
        already_promoted: false,
        pruned_rows,
        inserted_rows,
        public_count,
        dedicated_count,
    })
}

/// Deletes at most `batch_size` rows for `tenant_id` from `public.document_chunks`
/// in one short transaction, re-verifying under the shared advisory lock that
/// the tenant is still actively promoted to `expected_schema`.
async fn delete_one_public_batch(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    expected_schema: &str,
    batch_size: i64,
) -> Result<u64, AppError> {
    let mut tx =
        provision_service::begin_owner_tenant_tx(owner_pool, tenant_id, "Phase 5 cleanup").await?;

    // Shared lock serializes cleanly against a concurrent --rollback or --fence.
    sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
        .bind(promotion_lock_key(tenant_id))
        .execute(&mut *tx)
        .await
        .map_err(|e| AppError::Internal(format!("Phase 5 advisory lock failed: {e}")))?;

    let state: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT dedicated_schema, promotion_fenced
           FROM public.tenants
          WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Phase 5 tenant state check failed: {e}")))?;

    match state {
        Some((Some(ref s), false)) if s == expected_schema => {}
        _ => {
            let _ = tx.rollback().await;
            return Err(AppError::Conflict {
                code: "CLEANUP_ABORTED",
                message: format!(
                    "Tenant {tenant_id} is no longer promoted to '{expected_schema}' (rolled back or fenced); aborting cleanup"
                ),
            });
        }
    }

    let deleted = sqlx::query(
        "DELETE FROM public.document_chunks
          WHERE id IN (
              SELECT id
                FROM public.document_chunks
               WHERE tenant_id = $1
               LIMIT $2
          )",
    )
    .bind(tenant_id)
    .bind(batch_size)
    .execute(&mut *tx)
    .await
    .map_err(|e| AppError::Internal(format!("Phase 5 batch delete failed: {e}")))?
    .rows_affected();

    tx.commit()
        .await
        .map_err(|e| AppError::Internal(format!("Phase 5 batch commit failed: {e}")))?;

    Ok(deleted)
}

// ── Small SQL utilities ───────────────────────────────────────────────────────

fn validate_schema_arg(schema_name: &str) -> Result<ValidatedSchema, AppError> {
    ValidatedSchema::from_db(schema_name).map_err(|_| {
        AppError::Validation(format!(
            "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
        ))
    })
}

async fn set_lock_timeout(
    tx: &mut Transaction<'static, Postgres>,
    timeout: Duration,
) -> Result<(), AppError> {
    let ms = format!("{}ms", timeout.as_millis().max(1));
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(ms)
        .execute(&mut **tx)
        .await
        .map_err(|e| AppError::Internal(format!("failed to set lock_timeout: {e}")))?;
    Ok(())
}

async fn acquire_exclusive_lock(
    tx: &mut Transaction<'static, Postgres>,
    tenant_id: Uuid,
) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(promotion_lock_key(tenant_id))
        .execute(&mut **tx)
        .await
        .map_err(|e| {
            if let sqlx::Error::Database(ref db_err) = e {
                // SQLSTATE 55P03 = lock_not_available (lock_timeout expired)
                if db_err.code().as_deref() == Some("55P03") {
                    return AppError::Conflict {
                        code: "PROMOTION_LOCK_TIMEOUT",
                        message: format!(
                            "Timed out waiting for in-flight chunk writes to drain for tenant {tenant_id}"
                        ),
                    };
                }
            }
            AppError::Internal(format!("failed to acquire promotion advisory lock: {e}"))
        })?;
    Ok(())
}

async fn count_public_chunks(owner_pool: &PgPool, tenant_id: Uuid) -> Result<i64, AppError> {
    let (count,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE tenant_id = $1")
            .bind(tenant_id)
            .fetch_one(owner_pool)
            .await
            .map_err(|e| AppError::Internal(format!("count public chunks failed: {e}")))?;
    Ok(count)
}

async fn count_dedicated_chunks(
    owner_pool: &PgPool,
    schema: &str,
    tenant_id: Uuid,
) -> Result<i64, AppError> {
    let sql = format!("SELECT count(*) FROM {schema}.document_chunks WHERE tenant_id = $1");
    let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .fetch_one(owner_pool)
        .await
        .map_err(|e| AppError::Internal(format!("count dedicated chunks failed: {e}")))?;
    Ok(count)
}

async fn count_chunks_in_tx(
    tx: &mut Transaction<'static, Postgres>,
    qualified_table: &str,
    tenant_id: Uuid,
) -> Result<i64, AppError> {
    let sql = format!("SELECT count(*) FROM {qualified_table} WHERE tenant_id = $1");
    let (count,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .fetch_one(&mut **tx)
        .await
        .map_err(|e| {
            AppError::Internal(format!("count chunks in {qualified_table} failed: {e}"))
        })?;
    Ok(count)
}

/// Counts live (`documents.deleted_at IS NULL`) chunks in `public.document_chunks`
/// for `tenant_id` that are NOT covered by `<schema>.document_chunks`.
///
/// A chunk is considered covered if either:
/// 1. Its exact `id` exists in `<schema>.document_chunks`, OR
/// 2. Its parent document was cleanly re-ingested on the dedicated schema during
///    the observation window (`doc.status = 'ready'`, `doc.chunk_count > 0`, and
///    `<schema>.document_chunks` holds `doc.chunk_count` chunks for that document).
///
/// Partial or full chunk loss in `<schema>.document_chunks` still triggers
/// `CLEANUP_PARITY_MISMATCH`.
async fn count_missing_live_chunks(
    owner_pool: &PgPool,
    schema: &str,
    tenant_id: Uuid,
) -> Result<i64, AppError> {
    let sql = format!(
        "SELECT count(*) \
           FROM public.document_chunks p \
           JOIN public.documents doc \
             ON doc.tenant_id = p.tenant_id AND doc.id = p.document_id \
          WHERE p.tenant_id = $1 \
            AND doc.deleted_at IS NULL \
            AND NOT EXISTS ( \
                SELECT 1 \
                  FROM {schema}.document_chunks d \
                 WHERE d.tenant_id = $1 \
                   AND d.id = p.id \
            ) \
            AND NOT ( \
                doc.status = 'ready' \
                AND doc.chunk_count > 0 \
                AND ( \
                    SELECT count(*) \
                      FROM {schema}.document_chunks d2 \
                     WHERE d2.tenant_id = $1 \
                       AND d2.document_id = doc.id \
                ) = doc.chunk_count \
            )"
    );
    let (missing,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(tenant_id)
        .fetch_one(owner_pool)
        .await
        .map_err(|e| AppError::Internal(format!("Phase 5 parity check failed: {e}")))?;
    Ok(missing)
}

// ── Unit tests (no DB required) ───────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_options_are_valid() {
        assert!(PromotionOptions::default().validate().is_ok());
    }

    #[test]
    fn invalid_options_are_rejected() {
        let bad_copy = PromotionOptions {
            copy_batch_size: 0,
            ..Default::default()
        };
        assert!(matches!(bad_copy.validate(), Err(AppError::Validation(_))));

        let bad_cleanup = PromotionOptions {
            cleanup_batch_size: -5,
            ..Default::default()
        };
        assert!(matches!(
            bad_cleanup.validate(),
            Err(AppError::Validation(_))
        ));

        let bad_timeout = PromotionOptions {
            lock_timeout: Duration::ZERO,
            ..Default::default()
        };
        assert!(matches!(
            bad_timeout.validate(),
            Err(AppError::Validation(_))
        ));
    }

    #[test]
    fn copy_column_lists_match_and_exclude_generated_tsv_content() {
        let bare: Vec<&str> = CHUNK_COPY_COLUMNS.split(',').map(str::trim).collect();
        let qualified_p: Vec<&str> = CHUNK_COPY_COLUMNS_P
            .split(',')
            .map(|c| c.trim().strip_prefix("p.").expect("p. prefix"))
            .collect();
        let qualified_d: Vec<&str> = CHUNK_COPY_COLUMNS_D
            .split(',')
            .map(|c| c.trim().strip_prefix("d.").expect("d. prefix"))
            .collect();

        assert_eq!(bare, qualified_p);
        assert_eq!(bare, qualified_d);
        assert_eq!(bare.len(), 11);
        assert!(
            !bare.contains(&"tsv_content"),
            "GENERATED ALWAYS column tsv_content must be excluded from INSERT"
        );

        let sql = include_str!("../../migrations/004_ingestion.sql");
        let table = sql
            .split("CREATE TABLE document_chunks")
            .nth(1)
            .expect("document_chunks table");
        for col in &bare {
            assert!(
                table.contains(col),
                "copied column '{col}' missing from 004_ingestion.sql"
            );
        }
    }

    #[test]
    fn preflight_classification_covers_all_states() {
        assert!(matches!(
            classify_preflight(None, "tenant_abc"),
            Err(AppError::NotFound)
        ));

        assert_eq!(
            classify_preflight(Some(&(None, false)), "tenant_abc").unwrap(),
            PreflightDecision::Proceed
        );
        assert_eq!(
            classify_preflight(Some(&(None, true)), "tenant_abc").unwrap(),
            PreflightDecision::Proceed
        );

        assert_eq!(
            classify_preflight(Some(&(Some("tenant_abc".into()), false)), "tenant_abc").unwrap(),
            PreflightDecision::AlreadyPromoted
        );

        assert!(matches!(
            classify_preflight(Some(&(Some("tenant_abc".into()), true)), "tenant_abc"),
            Err(AppError::Conflict {
                code: "PROVISION_INCOMPLETE",
                ..
            })
        ));

        assert!(matches!(
            classify_preflight(Some(&(Some("tenant_other".into()), false)), "tenant_abc"),
            Err(AppError::Conflict {
                code: "ALREADY_PROMOTED",
                ..
            })
        ));
    }
}
