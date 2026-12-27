//! Tenant CRUD repository.
//!
//! All mutating functions run inside a transaction whose GUCs (`app.current_user_id`
//! and/or `app.current_tenant_id`) are already set by `begin_user_tx` /
//! `begin_tenant_tx`. RLS enforces the tenant boundary — no extra filtering needed.

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use sqlx::FromRow;
use uuid::Uuid;

use super::db_error::map_db_error;
use crate::domain::{
    chunk::{promotion_lock_key, ChunkTarget},
    tenant::ActiveOrSuspended,
};

// ── Row types ────────────────────────────────────────────────────────────────

/// Full tenant record returned from insert / get / patch.
#[derive(Debug, FromRow)]
pub struct TenantRow {
    pub id: Uuid,
    pub name: String,
    pub slug: String,
    pub plan: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// `None` → tenant uses `public.document_chunks` (the default).
    /// `Some` → tenant has been promoted to a dedicated schema.
    pub dedicated_schema: Option<String>,
    /// Emergency manual write-fence toggled via `promote-tenant --fence` /
    /// `--unfence` (or during standalone empty-tenant SQL provisioning).
    /// Live promotion cutovers serialize via `pg_advisory_xact_lock`.
    pub promotion_fenced: bool,
}

/// Lightweight row used in `GET /tenants` — includes the caller's role.
#[derive(Debug, FromRow)]
pub struct UserTenantRow {
    pub tenant_id: Uuid,
    pub name: String,
    pub slug: String,
    pub plan: String,
    pub tenant_status: String,
    pub role: String,
    pub membership_status: String,
}

/// Partial update. Only `Some` fields are written.
#[derive(Debug, Default)]
pub struct TenantPatch {
    pub name: Option<String>,
    pub slug: Option<String>,
    pub status: Option<ActiveOrSuspended>,
}

// ── Write operations (user-scoped tx) ────────────────────────────────────────

/// Inserts a new tenant row and returns it.
///
/// The transaction must be user-scoped (`begin_user_tx(user_id)`) with
/// `app.current_tenant_id` also set to `id` before calling this, so the
/// `tenants` RLS INSERT policy (`id = app_tenant_id()`) passes and `RETURNING`
/// gives back the row. The caller (`tenant_service::create_tenant`) sets both
/// GUCs in one transaction for the atomic create + first-owner insert.
///
/// Unique violation on `tenants_slug_key` → `AppError::Conflict { code: "SLUG_TAKEN" }`.
pub async fn insert(tx: &mut Tx, id: Uuid, name: &str, slug: &str) -> Result<TenantRow, AppError> {
    sqlx::query_as::<_, TenantRow>(
        "INSERT INTO tenants (id, name, slug)
         VALUES ($1, $2, $3)
         RETURNING id, name, slug, plan, status, created_at, updated_at,
                   dedicated_schema, promotion_fenced",
    )
    .bind(id)
    .bind(name)
    .bind(slug)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)
}

/// Counts tenants where the user is an *active* owner, to enforce the per-user
/// tenant-creation cap. Runs on a user-scoped transaction.
pub async fn count_owned(tx: &mut Tx, user_id: Uuid) -> Result<i64, AppError> {
    Ok(sqlx::query_scalar::<_, i64>(
        "SELECT count(*)
           FROM memberships m
           JOIN tenants t ON t.id = m.tenant_id
          WHERE m.user_id = $1
            AND m.role    = 'owner'
            AND m.status  = 'active'
            AND t.status  = 'active'",
    )
    .bind(user_id)
    .fetch_one(&mut **tx)
    .await?)
}

// ── Read operations (user-scoped tx) ─────────────────────────────────────────

/// Lists every active tenant the caller belongs to, ordered by name then id.
///
/// Uses cursor-based pagination: pass the `id` of the last row from the
/// previous page as `after` to get the next page. `limit` is capped by the
/// caller (default 50, max 100).
///
/// The query joins through `memberships` so RLS only needs `app.current_user_id`
/// (the `memberships` U-branch policy).
pub async fn list_for_user(
    tx: &mut Tx,
    user_id: Uuid,
    after: Option<Uuid>,
    limit: i64,
) -> Result<Vec<UserTenantRow>, AppError> {
    // Cursor pagination: (name, id) is a stable, index-friendly sort key.
    // When `after` is None we use a sentinel that sorts before every real row.
    Ok(sqlx::query_as::<_, UserTenantRow>(
        "SELECT t.id    AS tenant_id,
                t.name,
                t.slug,
                t.plan,
                t.status AS tenant_status,
                m.role,
                m.status AS membership_status
           FROM memberships m
           JOIN tenants t ON t.id = m.tenant_id
          WHERE m.user_id = $1
            AND m.status  = 'active'
            AND t.status  = 'active'
            AND (
                  $2::uuid IS NULL
                  OR (t.name, t.id) > (
                       SELECT name, id FROM tenants WHERE id = $2
                     )
                )
          ORDER BY t.name, t.id
          LIMIT $3",
    )
    .bind(user_id)
    .bind(after)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await?)
}

// ── Read operations (tenant-scoped tx) ───────────────────────────────────────

/// Fetches a single tenant by id.
///
/// RLS enforces access — returns `NotFound` for non-members exactly like a
/// non-existent tenant (concealment per design D7).
pub async fn get_by_id(tx: &mut Tx, tenant_id: Uuid) -> Result<TenantRow, AppError> {
    sqlx::query_as::<_, TenantRow>(
        "SELECT id, name, slug, plan, status, created_at, updated_at,
                dedicated_schema, promotion_fenced
           FROM tenants
          WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(AppError::NotFound)
}

/// Reads the tenant's current `plan` inside an already-open transaction
/// (e.g. under a quota advisory lock so plan downgrades take effect immediately).
pub async fn get_plan_in_tx(
    tx: &mut Tx,
    tenant_id: Uuid,
) -> Result<crate::domain::quota::TenantPlan, AppError> {
    let raw: Option<String> =
        sqlx::query_scalar("SELECT plan FROM tenants WHERE id = $1 AND status = 'active'")
            .bind(tenant_id)
            .fetch_optional(&mut **tx)
            .await
            .map_err(map_db_error)?;
    let raw = raw.ok_or(AppError::NotFound)?;
    Ok(crate::domain::quota::TenantPlan::from_db(&raw))
}

// ── Write operations (tenant-scoped tx) ──────────────────────────────────────

/// Applies a partial update to a tenant and returns the updated row.
///
/// Only the `Some` fields in `patch` are changed; all others keep their
/// current DB values via `COALESCE`. An empty patch is a no-op that still
/// returns the current row.
///
/// Unique violation on `tenants_slug_key` → `AppError::Conflict { code: "SLUG_TAKEN" }`.
pub async fn update(
    tx: &mut Tx,
    tenant_id: Uuid,
    patch: TenantPatch,
) -> Result<TenantRow, AppError> {
    sqlx::query_as::<_, TenantRow>(
        "UPDATE tenants
            SET name   = COALESCE($2, name),
                slug   = COALESCE($3, slug),
                status = COALESCE($4, status)
          WHERE id = $1
          RETURNING id, name, slug, plan, status, created_at, updated_at,
                    dedicated_schema, promotion_fenced",
    )
    .bind(tenant_id)
    .bind(patch.name)
    .bind(patch.slug)
    .bind(patch.status.map(ActiveOrSuspended::as_str))
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

/// Platform-admin only: updates `tenants.plan` and records an audit log entry
/// atomically via the narrow `SECURITY DEFINER` function `admin_set_tenant_plan`.
pub async fn admin_set_plan(
    tx: &mut Tx,
    tenant_id: Uuid,
    plan: &str,
    request_id: Option<&str>,
    source_ip: Option<&str>,
) -> Result<TenantRow, AppError> {
    sqlx::query_as::<_, TenantRow>(
        "SELECT id, name, slug, plan, status, created_at, updated_at,
                dedicated_schema, promotion_fenced
           FROM public.admin_set_tenant_plan($1, $2, $3, $4)",
    )
    .bind(tenant_id)
    .bind(plan)
    .bind(request_id)
    .bind(source_ip)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

// ── Schema routing (worker path) ─────────────────────────────────────────────

/// Chunk write destination acquired under the tenant's shared promotion
/// advisory lock (`pg_advisory_xact_lock_shared`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChunkWriteTarget {
    /// Safe to insert or delete chunks in `target` within this transaction.
    Ready(ChunkTarget),
    /// `tenants.promotion_fenced` is `true`; caller must abort its write and
    /// retry after promotion completes.
    Fenced,
}

/// Acquires the shared transaction-scoped promotion advisory lock for
/// `tenant_id` and then reads `(dedicated_schema, promotion_fenced)`.
///
/// Must be called **first** in any transaction that mutates `document_chunks`
/// (before locking `documents` or `ingestion_jobs` rows) to preserve the
/// deadlock-free lock order (Plan D4).
///
/// - Normal concurrent writers share the lock and do not block each other.
/// - During a promotion cutover, rollback, or manual fence change, writers
///   wait briefly for the exclusive lock to commit, then observe the newly
///   committed `(dedicated_schema, promotion_fenced)` under PostgreSQL's
///   `READ COMMITTED` snapshot rules.
pub async fn acquire_chunk_write_target(
    tx: &mut Tx,
    tenant_id: Uuid,
) -> Result<ChunkWriteTarget, AppError> {
    // IMPORTANT: Keep lock acquisition and the `public.tenants` read as TWO
    // separate SQL statements! Under PostgreSQL `READ COMMITTED`, a single
    // statement (even `WITH _lock AS MATERIALIZED (SELECT pg_advisory_xact_lock_shared(...))
    // SELECT ... FROM tenants`) takes its MVCC snapshot BEFORE acquiring the
    // advisory lock — so a writer blocked on a promotion cutover would wake up
    // with a stale pre-cutover snapshot (`dedicated_schema = NULL`) and write
    // into `public.document_chunks` after cutover committed.
    sqlx::query("SELECT pg_advisory_xact_lock_shared($1)")
        .bind(promotion_lock_key(tenant_id))
        .execute(&mut **tx)
        .await
        .map_err(map_db_error)?;

    // Fresh READ COMMITTED statement snapshot taken strictly AFTER the lock is
    // granted — guaranteed to observe any cutover, rollback, or fence commit.
    let (raw_schema, fenced): (Option<String>, bool) = sqlx::query_as(
        "SELECT dedicated_schema, promotion_fenced
           FROM public.tenants
          WHERE id = $1",
    )
    .bind(tenant_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)?;

    if fenced {
        return Ok(ChunkWriteTarget::Fenced);
    }

    Ok(ChunkWriteTarget::Ready(ChunkTarget::from_db_opt(
        raw_schema.as_deref(),
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenant_patch_default_is_all_none() {
        let patch = TenantPatch::default();
        assert!(patch.name.is_none());
        assert!(patch.slug.is_none());
        assert!(patch.status.is_none());
    }

    #[test]
    fn tenant_patch_partial_construction() {
        let patch = TenantPatch {
            name: Some("Acme".into()),
            ..Default::default()
        };
        assert_eq!(patch.name.as_deref(), Some("Acme"));
        assert!(patch.slug.is_none());
    }
}
