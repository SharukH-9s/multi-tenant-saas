//! Low-level dedicated-schema DDL, concurrent index, and state primitives
//! (Phase 5 / Option B.1).
//!
//! Callers should orchestrate tenant promotions, rollbacks, fencing, and
//! cleanup through [`crate::services::promotion_service`] (`promote-tenant` CLI)
//! rather than calling these helpers directly.
//!
//! ## Pool requirement
//!
//! All functions here require a `db_owner` pool (`DB_OWNER_URL`). `app_runtime`
//! has no DDL privileges and is denied `EXECUTE` on the SQL provisioning
//! functions.

use sqlx::{PgPool, Postgres, Transaction};
use tracing::{info, warn};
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

// ── Public helpers ────────────────────────────────────────────────────────────

/// Runs ONLY the transactional DDL step (`provision_dedicated_schema_ddl`,
/// migrations `010` + `013`): creates the schema, single-tenant `document_chunks`
/// table, RLS policies, and `app_runtime` grants **without** modifying
/// `public.tenants` or building indexes prematurely.
///
/// Enforces per-tenant schema ownership (rejects collisions with
/// `SCHEMA_ALREADY_CLAIMED` before any rows are copied). Used by Phase 0 of
/// `promotion_service::promote_tenant`.
pub async fn provision_schema_ddl(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError> {
    let validated = validate_schema(schema_name)?;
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

/// Builds the dedicated GIN full-text index (`tsv_content`) outside any
/// transaction block (`CREATE INDEX CONCURRENTLY`) after Phase 1 bulk pre-copy.
///
/// Idempotent and self-healing: skips if `indisvalid = true`, and drops/rebuilds
/// any `INVALID` leftover from an interrupted prior run.
pub async fn build_gin_index(owner_pool: &PgPool, schema_name: &str) -> Result<(), AppError> {
    let validated = validate_schema(schema_name)?;
    let schema = validated.as_str();
    let create_sql = format!(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS {DEDICATED_TSV_INDEX_NAME} \
         ON {schema}.document_chunks \
         USING gin (tsv_content)"
    );
    build_concurrent_index(
        owner_pool,
        schema,
        DEDICATED_TSV_INDEX_NAME,
        "GIN",
        &create_sql,
    )
    .await
}

/// Builds the dedicated HNSW index (`m = 24, ef_construction = 128`) outside
/// any transaction block (`CREATE INDEX CONCURRENTLY`).
///
/// Idempotent and self-healing:
/// - If a **valid** index already exists (`pg_index.indisvalid = true`), skips.
/// - If an interrupted previous run left an **invalid** index (`indisvalid = false`),
///   drops it concurrently before rebuilding.
pub async fn build_hnsw_index(owner_pool: &PgPool, schema_name: &str) -> Result<(), AppError> {
    let validated = validate_schema(schema_name)?;
    let schema = validated.as_str();
    let create_sql = format!(
        "CREATE INDEX CONCURRENTLY IF NOT EXISTS {DEDICATED_HNSW_INDEX_NAME} \
         ON {schema}.document_chunks \
         USING hnsw (embedding vector_cosine_ops) \
         WITH (m = 24, ef_construction = 128)"
    );
    build_concurrent_index(
        owner_pool,
        schema,
        DEDICATED_HNSW_INDEX_NAME,
        "HNSW",
        &create_sql,
    )
    .await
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
pub async fn schema_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
            .bind(schema_name)
            .fetch_one(owner_pool)
            .await
            .map_err(|e| AppError::Internal(format!("schema_exists query failed: {e}")))?;

    Ok(exists)
}

/// Returns `true` if the GIN index on `<schema>.document_chunks` exists and is
/// **valid** (`pg_index.indisvalid = true`).
pub async fn gin_index_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError> {
    Ok(index_state(owner_pool, schema_name, DEDICATED_TSV_INDEX_NAME).await? == Some(true))
}

/// Returns `true` if the HNSW index on `<schema>.document_chunks` exists and is
/// **valid** (`pg_index.indisvalid = true`).
pub async fn hnsw_index_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError> {
    Ok(index_state(owner_pool, schema_name, DEDICATED_HNSW_INDEX_NAME).await? == Some(true))
}

// ── Internal helpers ──────────────────────────────────────────────────────────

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

fn validate_schema(schema_name: &str) -> Result<ValidatedSchema, AppError> {
    ValidatedSchema::from_db(schema_name).map_err(|_| {
        AppError::Validation(format!(
            "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
        ))
    })
}

/// Reads `pg_index.indisvalid` for `index_name` in `schema_name`.
/// Returns `Ok(None)` if absent, `Ok(Some(true))` if valid, `Ok(Some(false))` if invalid.
async fn index_state(
    owner_pool: &PgPool,
    schema_name: &str,
    index_name: &str,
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
    .bind(index_name)
    .fetch_optional(owner_pool)
    .await
    .map_err(|e| AppError::Internal(format!("index_state({index_name}) query failed: {e}")))?;

    Ok(state.map(|(valid,)| valid))
}

/// Builds a named index outside any transaction block (`CREATE INDEX CONCURRENTLY`),
/// skipping if already valid and dropping/rebuilding if `indisvalid = false`.
async fn build_concurrent_index(
    owner_pool: &PgPool,
    schema_name: &str,
    index_name: &str,
    label: &str,
    create_sql: &str,
) -> Result<(), AppError> {
    match index_state(owner_pool, schema_name, index_name).await? {
        Some(true) => {
            warn!(
                schema_name,
                index_name,
                kind = label,
                "valid dedicated index already exists, skipping"
            );
            return Ok(());
        }
        Some(false) => {
            warn!(
                schema_name,
                index_name,
                kind = label,
                "found INVALID dedicated index from an interrupted build; dropping before rebuild"
            );
            let drop_sql = format!("DROP INDEX CONCURRENTLY IF EXISTS {schema_name}.{index_name}");
            // SAFETY: `schema_name` was validated by `ValidatedSchema::from_db`
            // and `index_name` is a compile-time constant.
            sqlx::query(sqlx::AssertSqlSafe(drop_sql.as_str()))
                .execute(owner_pool)
                .await
                .map_err(|e| {
                    AppError::Internal(format!(
                        "failed to drop invalid {label} index on {schema_name}: {e}"
                    ))
                })?;
        }
        None => {}
    }

    // SAFETY: `schema_name` was validated by `ValidatedSchema::from_db`
    // and `index_name` is a compile-time constant (<= 34 bytes <= 63-byte PG limit).
    sqlx::query(sqlx::AssertSqlSafe(create_sql))
        .execute(owner_pool)
        .await
        .map_err(|e| {
            AppError::Internal(format!(
                "{label} index creation failed for schema {schema_name}: {e}"
            ))
        })?;

    info!(
        schema_name,
        index_name,
        kind = label,
        "dedicated index built"
    );
    Ok(())
}

/// Translates PostgreSQL errors from `provision_dedicated_schema_ddl()` into
/// typed `AppError` variants.
fn map_provision_sql_error(e: sqlx::Error, tenant_id: Uuid, schema_name: &str) -> AppError {
    if let sqlx::Error::Database(ref db_err) = e {
        match db_err.code().as_deref() {
            // SQLSTATE P0002 = no_data_found — tenant does not exist
            Some("P0002") => return AppError::NotFound,
            // SQLSTATE 23505 = unique_violation — either schema claimed by another tenant
            // or this tenant is already promoted to a different schema.
            Some("23505") => {
                if db_err.constraint() == Some("tenants_dedicated_schema_unique") {
                    return AppError::Conflict {
                        code: "SCHEMA_ALREADY_CLAIMED",
                        message: format!(
                            "Dedicated schema '{schema_name}' is already owned by another tenant"
                        ),
                    };
                }
                return AppError::Conflict {
                    code: "ALREADY_PROMOTED",
                    message: format!(
                        "Tenant {tenant_id} is already promoted to a different schema"
                    ),
                };
            }
            // SQLSTATE 22023 = invalid_parameter_value — validate_dedicated_schema_name
            Some("22023") => {
                return AppError::Validation(format!(
                    "Invalid schema name '{schema_name}': must match ^tenant_[a-z0-9_]{{1,56}}$"
                ))
            }
            _ => {}
        }
    }

    AppError::Internal(format!(
        "provision DDL: SQL function failed for schema {schema_name}: {e}"
    ))
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dedicated_index_names_fit_pg_identifier_limit() {
        assert_eq!(
            DEDICATED_HNSW_INDEX_NAME,
            "document_chunks_embedding_hnsw_idx"
        );
        assert_eq!(DEDICATED_TSV_INDEX_NAME, "document_chunks_tsv_idx");
        assert!(DEDICATED_HNSW_INDEX_NAME.len() <= 63);
        assert!(DEDICATED_TSV_INDEX_NAME.len() <= 63);
    }

    #[test]
    fn validated_schema_max_length_roundtrips() {
        let suffix = "a".repeat(56);
        let name = format!("tenant_{suffix}");
        assert_eq!(name.len(), 63);
        assert!(ValidatedSchema::from_db(&name).is_ok());
    }

    #[test]
    fn invalid_schema_name_is_rejected_before_db() {
        let bad = "'; DROP SCHEMA public; --";
        assert!(ValidatedSchema::from_db(bad).is_err());
    }
}
