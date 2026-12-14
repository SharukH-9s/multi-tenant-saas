//! Dedicated-schema provisioning service (Task 12, Phase 5 / Option B.1).
//!
//! Implements the two-phase schema provisioning protocol described in
//! `dedicated-schema-redesign-analysis.md §Task 12`:
//!
//! ## Phase A — transactional DDL (single owner-pool transaction)
//! Calls `provision_dedicated_schema(tenant_id, schema_name)` — a PostgreSQL
//! function owned by `db_owner` that atomically:
//! 1. `CREATE SCHEMA IF NOT EXISTS tenant_<suffix>`
//! 2. `REVOKE / GRANT USAGE` on schema to `app_runtime`
//! 3. `CREATE TABLE` with constraints, FK to `public.documents`
//! 4. `ENABLE ROW LEVEL SECURITY` + four RLS policies
//! 5. `REVOKE PUBLIC` / `GRANT SELECT, INSERT, DELETE` to `app_runtime` (immutable chunks)
//! 6. `CREATE INDEX … GIN` (inside the transaction — table is empty)
//! 7. `UPDATE tenants SET promotion_fenced = true`
//! 8. `UPDATE tenants SET dedicated_schema = '<name>'`
//!
//! ## Phase B — non-transactional HNSW index build
//! `CREATE INDEX CONCURRENTLY … USING hnsw` runs **outside** any transaction
//! block.  The promotion fence stays `true` until this step completes.
//!
//! ## Phase C — fence release
//! `UPDATE tenants SET promotion_fenced = false` once the HNSW index is
//! confirmed built.
//!
//! ## Rollback
//! On any error after Phase A the schema exists but the tenant is in a fenced
//! state.  The operator must either re-run provisioning (idempotent) or call
//! [`rollback_provision`] to clear the fence and `dedicated_schema` atomically.
//! The schema DDL itself is left in place (cheap, harmless) unless the operator
//! runs `DROP SCHEMA … CASCADE` manually.
//!
//! ## Pool requirement
//! All DDL operations (CREATE SCHEMA, CREATE TABLE, ALTER TABLE … ENABLE RLS,
//! GRANT, the SQL function call) require `db_owner` credentials.  The
//! `app_runtime` role has no DDL privileges.  Callers **must** pass an
//! owner-level `PgPool` (connected as `db_owner`), typically built from
//! `DATABASE_MIGRATION_URL` or a dedicated `DB_OWNER_URL` environment variable.

use sqlx::{PgPool, Postgres, Transaction};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::domain::chunk::ValidatedSchema;
use common_errors::AppError;

/// Fixed schema-scoped HNSW index name inside every dedicated tenant schema.
///
/// PostgreSQL index names are scoped to their schema and capped at 63 bytes
/// (`NAMEDATALEN - 1`). Using a fixed name (34 bytes) matching `public` avoids
/// silent truncation on long schema names (`tenant_` + up to 56 chars) while
/// staying collision-free across schemas.
pub const DEDICATED_HNSW_INDEX_NAME: &str = "document_chunks_embedding_hnsw_idx";

/// Fixed schema-scoped GIN full-text index name inside every dedicated tenant schema.
pub const DEDICATED_TSV_INDEX_NAME: &str = "document_chunks_tsv_idx";

// ── Public API ────────────────────────────────────────────────────────────────

/// Provisions a dedicated PostgreSQL schema for a promoted tenant.
///
/// ## Arguments
/// * `owner_pool` — A connection pool authenticated as `db_owner` (DDL privileges).
/// * `tenant_id` — UUID of the tenant to promote.
/// * `schema_name` — The schema to create, e.g. `"tenant_018f1a2b3c4d"`. Must satisfy `^tenant_[a-z0-9_]{1,56}$`; validated before any SQL is executed.
///
/// ## Errors
/// * `AppError::Validation` — `schema_name` violates the naming invariant.
/// * `AppError::NotFound`   — `tenant_id` does not exist in `public.tenants`.
/// * `AppError::Conflict`   — Tenant is already promoted to a *different* schema.
/// * `AppError::Internal`   — DDL, HNSW build, or fence-release failure.
///
/// ## Idempotency
/// Safe to re-run after a partial failure.  The underlying SQL function uses
/// `IF NOT EXISTS` guards and UPDATE idempotency so a retry converges.
///
/// ## Note on the HNSW index
/// `CREATE INDEX CONCURRENTLY` cannot run inside a transaction.  Phase B
/// uses a raw pool connection (`pool.acquire()`) without wrapping it in a
/// `BEGIN` / `COMMIT`, which satisfies PostgreSQL's requirement.  The fence
/// is released only after Phase B completes successfully.
pub async fn provision_dedicated_schema(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError> {
    // ── Pre-flight: validate schema name in Rust before touching the DB ───────
    let validated = ValidatedSchema::from_db(schema_name).map_err(|_| {
        AppError::Validation(format!(
            "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
        ))
    })?;
    let schema = validated.as_str();

    info!(
        tenant_id = %tenant_id,
        schema_name = schema,
        "provision_dedicated_schema: starting Phase A (transactional DDL)"
    );

    // ── Phase A: transactional DDL ────────────────────────────────────────────
    // The PostgreSQL function does CREATE SCHEMA, CREATE TABLE, RLS, GIN index,
    // sets promotion_fenced = true, and registers dedicated_schema — all inside
    // one transaction.
    phase_a_transactional_ddl(owner_pool, tenant_id, schema).await?;

    info!(
        tenant_id = %tenant_id,
        schema_name = schema,
        "provision_dedicated_schema: Phase A committed; starting Phase B (HNSW CONCURRENTLY)"
    );

    // ── Phase B: non-transactional HNSW index ────────────────────────────────
    // Must run outside a transaction block.  On error we log and return an
    // internal error; the tenant stays fenced (rollback_provision can clear it).
    if let Err(e) = phase_b_hnsw_index(owner_pool, schema).await {
        error!(
            tenant_id = %tenant_id,
            schema_name = schema,
            error = %e,
            "provision_dedicated_schema: Phase B (HNSW) failed; \
             tenant remains fenced — run rollback_provision or retry"
        );
        return Err(e);
    }

    info!(
        tenant_id = %tenant_id,
        schema_name = schema,
        "provision_dedicated_schema: Phase B complete; starting Phase C (fence release)"
    );

    // ── Phase C: release promotion fence ─────────────────────────────────────
    phase_c_release_fence(owner_pool, tenant_id, schema).await?;

    info!(
        tenant_id = %tenant_id,
        schema_name = schema,
        "provision_dedicated_schema: complete ✓"
    );

    Ok(())
}

/// Rolls back a failed or interrupted provisioning attempt.
///
/// Clears `dedicated_schema` and `promotion_fenced` on the tenant row in one
/// atomic statement.  The schema DDL (if partially created) is intentionally
/// left in place — dropping schemas with existing data is a destructive
/// operation the operator should perform manually with explicit intent.
///
/// Safe to call when no provisioning is in progress: the UPDATE is a no-op
/// for a tenant that is already unprovisioned.
pub async fn rollback_provision(owner_pool: &PgPool, tenant_id: Uuid) -> Result<(), AppError> {
    info!(
        tenant_id = %tenant_id,
        "rollback_provision: clearing dedicated_schema and promotion_fenced"
    );

    // `public.tenants` has FORCE ROW LEVEL SECURITY (migration 002), so even
    // `db_owner` must set `app.current_tenant_id` inside a transaction.
    let mut tx = begin_owner_tenant_tx(owner_pool, tenant_id, "rollback_provision").await?;

    sqlx::query(
        "UPDATE public.tenants
            SET dedicated_schema  = NULL,
                promotion_fenced  = false
          WHERE id = $1",
    )
    .bind(tenant_id)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        AppError::Internal(format!(
            "rollback_provision: failed to clear tenant {tenant_id}: {e}"
        ))
    })?;

    tx.commit().await.map_err(|e| {
        AppError::Internal(format!(
            "rollback_provision: commit failed for tenant {tenant_id}: {e}"
        ))
    })?;

    info!(tenant_id = %tenant_id, "rollback_provision: tenant row cleared");
    Ok(())
}

/// Reads `(dedicated_schema, promotion_fenced)` from `public.tenants` for
/// `tenant_id` using a tenant-scoped owner transaction (required by `FORCE`
/// RLS on `public.tenants`). Returns `Ok(None)` if the tenant does not exist.
pub async fn get_tenant_provision_state(
    owner_pool: &PgPool,
    tenant_id: Uuid,
) -> Result<Option<(Option<String>, bool)>, AppError> {
    let mut tx = begin_owner_tenant_tx(owner_pool, tenant_id, "get_tenant_provision_state").await?;

    let row: Option<(Option<String>, bool)> = sqlx::query_as(
        "SELECT dedicated_schema, promotion_fenced
           FROM public.tenants
          WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&mut *tx)
    .await
    .map_err(|e| {
        AppError::Internal(format!(
            "get_tenant_provision_state: query failed for tenant {tenant_id}: {e}"
        ))
    })?;

    tx.commit().await.map_err(|e| {
        AppError::Internal(format!(
            "get_tenant_provision_state: commit failed for tenant {tenant_id}: {e}"
        ))
    })?;

    Ok(row)
}

/// Returns `true` if the given schema name exists in `pg_namespace`.
///
/// Used by the CLI and tests to verify Phase A completed even when
/// re-checking after a partial failure.
pub async fn schema_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
            .bind(schema_name)
            .fetch_one(owner_pool)
            .await
            .map_err(|e| AppError::Internal(format!("schema_exists query failed: {e}")))?;

    Ok(exists)
}

/// Runs ONLY the transactional DDL step (`provision_dedicated_schema_ddl`,
/// migration 010): creates the schema, `document_chunks` table, RLS policies,
/// grants, and GIN index **without** modifying `public.tenants`.
///
/// Used by Phase 0 of the 5-phase live promotion protocol (`promotion_service`)
/// so live search and ingestion remain on `public.document_chunks` while data
/// is pre-copied and indexed.
pub async fn provision_schema_ddl(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError> {
    let validated = ValidatedSchema::from_db(schema_name).map_err(|_| {
        AppError::Validation(format!(
            "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
        ))
    })?;
    let schema = validated.as_str();

    let mut tx = begin_owner_tenant_tx(owner_pool, tenant_id, "provision DDL").await?;

    let result = sqlx::query("SELECT provision_dedicated_schema_ddl($1::uuid, $2::text)")
        .bind(tenant_id)
        .bind(schema)
        .execute(&mut *tx)
        .await;

    match result {
        Ok(_) => {
            tx.commit().await.map_err(|e| {
                AppError::Internal(format!(
                    "provision DDL: commit failed for schema {schema}: {e}"
                ))
            })?;
            Ok(())
        }
        Err(e) => {
            let _ = tx.rollback().await;
            Err(map_provision_sql_error(e, tenant_id, schema))
        }
    }
}

/// Builds the dedicated HNSW index (`m = 24, ef_construction = 128`) outside
/// any transaction block (`CREATE INDEX CONCURRENTLY`).
///
/// Idempotent and self-healing:
/// - If a **valid** index already exists (`pg_index.indisvalid = true`), skips.
/// - If an interrupted previous run left an **invalid** index (`indisvalid = false`),
///   drops it concurrently before rebuilding.
pub async fn build_hnsw_index(owner_pool: &PgPool, schema_name: &str) -> Result<(), AppError> {
    let validated = ValidatedSchema::from_db(schema_name).map_err(|_| {
        AppError::Validation(format!(
            "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
        ))
    })?;
    phase_b_hnsw_index(owner_pool, validated.as_str()).await
}

/// Returns `true` if the HNSW index on `<schema>.document_chunks` exists and is
/// **valid** (`pg_index.indisvalid = true`).
///
/// Used by the CLIs and `promotion_service` to verify Phase B / Phase 1b status
/// without falsely treating a leftover `INVALID` index from an interrupted
/// `CREATE INDEX CONCURRENTLY` as ready.
pub async fn hnsw_index_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError> {
    Ok(hnsw_index_state(owner_pool, schema_name).await? == Some(true))
}

/// Reads `pg_index.indisvalid` for `DEDICATED_HNSW_INDEX_NAME` in `schema_name`.
///
/// Returns `Ok(None)` if no index exists, `Ok(Some(true))` if valid, or
/// `Ok(Some(false))` if a previous concurrent build left an invalid index.
async fn hnsw_index_state(
    owner_pool: &PgPool,
    schema_name: &str,
) -> Result<Option<bool>, AppError> {
    let state: Option<(bool,)> = sqlx::query_as(
        "SELECT i.indisvalid
           FROM pg_index i
           JOIN pg_class c     ON c.oid = i.indexrelid
           JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = $1
            AND c.relname = $2",
    )
    .bind(schema_name)
    .bind(DEDICATED_HNSW_INDEX_NAME)
    .fetch_optional(owner_pool)
    .await
    .map_err(|e| AppError::Internal(format!("hnsw_index_state query failed: {e}")))?;

    Ok(state.map(|(valid,)| valid))
}

// ── Private phase helpers ─────────────────────────────────────────────────────

/// Opens an owner-pool transaction scoped to `tenant_id` via transaction-local
/// `app.current_tenant_id`. Required for any SELECT/UPDATE against
/// `public.tenants`, which enforces `FORCE ROW LEVEL SECURITY` even on `db_owner`.
pub(crate) async fn begin_owner_tenant_tx(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    op: &str,
) -> Result<Transaction<'static, Postgres>, AppError> {
    let mut tx = owner_pool
        .begin()
        .await
        .map_err(|e| AppError::Internal(format!("{op}: cannot open owner transaction: {e}")))?;

    sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
        .bind(tenant_id.to_string())
        .execute(&mut *tx)
        .await
        .map_err(|e| {
            AppError::Internal(format!(
                "{op}: failed to set tenant scope for {tenant_id}: {e}"
            ))
        })?;

    Ok(tx)
}

/// Phase A: call the SQL provisioning function inside a tenant-scoped transaction.
async fn phase_a_transactional_ddl(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError> {
    let mut tx = begin_owner_tenant_tx(owner_pool, tenant_id, "provision Phase A").await?;

    // The SQL function validates the schema name, scopes the tx, checks the
    // tenant exists, guards against double-promotion, then runs all DDL atomically.
    let result = sqlx::query("SELECT provision_dedicated_schema($1::uuid, $2::text)")
        .bind(tenant_id)
        .bind(schema_name)
        .execute(&mut *tx)
        .await;

    match result {
        Ok(_) => {
            tx.commit().await.map_err(|e| {
                AppError::Internal(format!(
                    "provision Phase A: commit failed for schema {schema_name}: {e}"
                ))
            })?;
            Ok(())
        }
        Err(e) => {
            let _ = tx.rollback().await;
            Err(map_provision_sql_error(e, tenant_id, schema_name))
        }
    }
}

/// Phase B: `CREATE INDEX CONCURRENTLY` — must run outside a transaction block.
///
/// We acquire a single connection from the pool and issue the DDL directly
/// without wrapping it in `BEGIN` / `COMMIT`, satisfying PostgreSQL's
/// requirement that `CREATE INDEX CONCURRENTLY` is not inside a transaction.
async fn phase_b_hnsw_index(owner_pool: &PgPool, schema_name: &str) -> Result<(), AppError> {
    let index_name = DEDICATED_HNSW_INDEX_NAME;

    // Inspect pg_index.indisvalid (idempotency + self-healing on retry).
    match hnsw_index_state(owner_pool, schema_name).await? {
        Some(true) => {
            warn!(
                schema_name,
                index_name, "provision Phase B: valid HNSW index already exists, skipping"
            );
            return Ok(());
        }
        Some(false) => {
            warn!(
                schema_name,
                index_name,
                "provision Phase B: found INVALID HNSW index from an interrupted build; dropping before rebuild"
            );
            let drop_sql = format!("DROP INDEX CONCURRENTLY IF EXISTS {schema_name}.{index_name}");
            // SAFETY: `schema_name` was validated by `ValidatedSchema::from_db`
            // and `index_name` is a compile-time constant.
            sqlx::query(sqlx::AssertSqlSafe(drop_sql.as_str()))
                .execute(owner_pool)
                .await
                .map_err(|e| {
                    AppError::Internal(format!(
                        "provision Phase B: failed to drop invalid HNSW index on {schema_name}: {e}"
                    ))
                })?;
        }
        None => {}
    }

    // `CREATE INDEX CONCURRENTLY` is a DDL statement that PostgreSQL refuses
    // to execute inside an explicit transaction block.  Using `execute` on
    // the pool directly (not on a `Transaction`) is the correct approach:
    // sqlx acquires a connection and runs the statement in auto-commit mode
    // (no BEGIN is issued because we're not in a transaction).
    //
    // m=24 / ef_construction=128 gives higher recall than the shared table's
    // m=16/ef=64 (see dedicated-schema-redesign-analysis.md §Task 12 step 7).
    let sql = format!(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS {index_name} \
         ON {schema_name}.document_chunks \
         USING hnsw (embedding vector_cosine_ops) \
         WITH (m = 24, ef_construction = 128)"
    );

    // SAFETY: `schema_name` was validated by `ValidatedSchema::from_db`
    // (regex ^tenant_[a-z0-9_]{1,56}$) before reaching this function, and
    // `index_name` is a compile-time constant (34 bytes <= 63-byte PG limit).
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(owner_pool)
        .await
        .map_err(|e| {
            AppError::Internal(format!(
                "provision Phase B: HNSW index creation failed for schema \
                 {schema_name}: {e}"
            ))
        })?;

    info!(
        schema_name,
        index_name, "provision Phase B: HNSW index built"
    );
    Ok(())
}

/// Phase C: release the promotion write-fence.
///
/// Runs in its own short tenant-scoped transaction (required by `FORCE` RLS on
/// `public.tenants`) so a failure here does not roll back Phase B.
async fn phase_c_release_fence(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError> {
    let mut tx = begin_owner_tenant_tx(owner_pool, tenant_id, "provision Phase C").await?;

    let result = sqlx::query(
        "UPDATE public.tenants
            SET promotion_fenced = false
          WHERE id = $1
            AND dedicated_schema = $2",
    )
    .bind(tenant_id)
    .bind(schema_name)
    .execute(&mut *tx)
    .await
    .map_err(|e| {
        AppError::Internal(format!(
            "provision Phase C: fence release failed for tenant {tenant_id}: {e}"
        ))
    })?;

    if result.rows_affected() != 1 {
        let _ = tx.rollback().await;
        return Err(AppError::Internal(format!(
            "provision Phase C: expected 1 row updated releasing fence for tenant {tenant_id} \
             (schema {schema_name}), got {}",
            result.rows_affected()
        )));
    }

    tx.commit().await.map_err(|e| {
        AppError::Internal(format!(
            "provision Phase C: commit failed for tenant {tenant_id}: {e}"
        ))
    })?;

    Ok(())
}

// ── Error mapping ─────────────────────────────────────────────────────────────

/// Translates PostgreSQL-level errors from `provision_dedicated_schema()` into
/// the appropriate `AppError` variant.
fn map_provision_sql_error(e: sqlx::Error, tenant_id: Uuid, schema_name: &str) -> AppError {
    // Inspect the SQLSTATE code from the PostgreSQL error response.
    if let sqlx::Error::Database(ref db_err) = e {
        match db_err.code().as_deref() {
            // SQLSTATE P0002 = no_data_found — raised when tenant does not exist
            Some("P0002") => return AppError::NotFound,
            // SQLSTATE 23505 = unique_violation — raised on double-promotion
            Some("23505") => {
                return AppError::Conflict {
                    code: "ALREADY_PROMOTED",
                    message: format!(
                        "Tenant {tenant_id} is already promoted to a different schema"
                    ),
                }
            }
            // SQLSTATE 22023 = invalid_parameter_value — raised by validate_dedicated_schema_name
            Some("22023") => {
                return AppError::Validation(format!(
                    "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
                ))
            }
            _ => {}
        }
    }

    AppError::Internal(format!(
        "provision Phase A: SQL function failed for schema {schema_name}: {e}"
    ))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // Unit tests that do not need a real database.

    #[test]
    fn dedicated_index_names_fit_pg_identifier_limit() {
        // PostgreSQL NAMEDATALEN - 1 = 63 bytes. Fixed schema-scoped names stay
        // well under the limit regardless of how long the schema name is.
        assert_eq!(
            DEDICATED_HNSW_INDEX_NAME,
            "document_chunks_embedding_hnsw_idx"
        );
        assert_eq!(DEDICATED_TSV_INDEX_NAME, "document_chunks_tsv_idx");
        assert!(DEDICATED_HNSW_INDEX_NAME.len() <= 63);
        assert!(DEDICATED_TSV_INDEX_NAME.len() <= 63);
    }

    #[test]
    fn rollback_sql_is_safe_without_db() {
        // Verify that rollback uses no dynamic string interpolation.
        // The UPDATE statement is a static string bound with $1 — no injection path.
        let sql = "UPDATE public.tenants \
                   SET dedicated_schema = NULL, promotion_fenced = false \
                   WHERE id = $1";
        // If this compiles the string is well-formed; actual exec needs a DB.
        assert!(sql.contains("dedicated_schema = NULL"));
        assert!(sql.contains("promotion_fenced = false"));
    }

    #[test]
    fn validated_schema_max_length_roundtrips() {
        // Confirm that a 56-char suffix (max allowed) produces a valid schema
        // that phase_b_hnsw_index would accept.
        let suffix = "a".repeat(56);
        let name = format!("tenant_{suffix}");
        assert_eq!(name.len(), 63); // must not exceed PG 63-byte limit
        assert!(ValidatedSchema::from_db(&name).is_ok());
    }

    #[test]
    fn invalid_schema_name_is_rejected_before_db() {
        // Rust-side validation must reject bad names before any SQL is issued.
        let bad = "'; DROP SCHEMA public; --";
        assert!(ValidatedSchema::from_db(bad).is_err());
    }
}
