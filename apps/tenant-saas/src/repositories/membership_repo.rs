//! Membership repository.
//!
//! Split by transaction scope:
//!
//! **User-scoped** (`begin_user_tx`): `load_access`, `insert_owner`,
//! `list_invited_for_user`, `accept_invitation`.
//!
//! **Tenant-scoped** (`begin_tenant_tx`): `list_members`, `find_member`,
//! `upsert_invited`, `update_member`, `delete_member`.
//!
//! All strings for `role` and `status` match the DB check constraints exactly
//! (`'owner'|'admin'|'member'|'viewer'` and `'invited'|'active'|'suspended'`).
//! The service layer converts to/from `TenantRole`.

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use sqlx::FromRow;
use uuid::Uuid;

use super::db_error::map_db_error;

// ── Row types ────────────────────────────────────────────────────────────────

/// Everything needed to decide whether a user may act inside a tenant.
///
/// The membership and tenant columns are `None` when there is no such
/// membership, or when RLS hides the tenant (see `load_access`).
///
/// `dedicated_schema` is `None` for every tenant that has not yet been
/// promoted to a dedicated schema (the default). When present it is
/// forwarded to `ChunkTarget` by `tenant_resolver::decide`.
#[derive(Debug, FromRow)]
pub struct AccessRow {
    pub user_status: String,
    pub role: Option<String>,
    pub membership_status: Option<String>,
    pub tenant_status: Option<String>,
    pub tenant_plan: Option<String>,
    pub dedicated_schema: Option<String>,
}

/// One row from `GET /invitations` — pending invitations for the caller.
#[derive(Debug, FromRow)]
pub struct InvitationRow {
    pub tenant_id: Uuid,
    pub tenant_name: String,
    pub tenant_slug: String,
    pub role: String,
    pub invited_by: Option<Uuid>,
    pub created_at: DateTime<Utc>,
}

/// One row from `GET /tenants/:id/members` via the `tenant_member_directory()`
/// definer function. Includes email (safe: only active members of the tenant
/// can query the function; it reads `app.current_tenant_id` internally).
#[derive(Debug, FromRow)]
pub struct MemberRow {
    pub user_id: Uuid,
    pub email: String,
    pub role: String,
    pub status: String,
    pub joined_at: DateTime<Utc>,
}

/// Single membership row used for update / delete guard checks.
#[derive(Debug, FromRow)]
pub struct MembershipRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub role: String,
    pub status: String,
    pub updated_at: DateTime<Utc>,
}

// ── User-scoped queries ───────────────────────────────────────────────────────

/// Loads the caller's user status plus their membership in `tenant_id`.
///
/// Runs on a user-scoped transaction (`begin_user_tx`). It starts from `users`
/// and uses LEFT JOINs on purpose: the `tenants` policy only shows a tenant to
/// users with an *active* membership, so an inner join would make invited and
/// suspended members look like strangers (404 instead of 403).
///
/// Returns `None` only when the user row itself does not exist.
pub async fn load_access(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
) -> Result<Option<AccessRow>, AppError> {
    Ok(sqlx::query_as::<_, AccessRow>(
        "SELECT u.status AS user_status,
                m.role,
                m.status AS membership_status,
                t.status AS tenant_status,
                t.plan   AS tenant_plan,
                t.dedicated_schema
           FROM users u
           LEFT JOIN memberships m ON m.user_id = u.id AND m.tenant_id = $1
           LEFT JOIN tenants     t ON t.id = m.tenant_id
          WHERE u.id = $2",
    )
    .bind(tenant_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Inserts the first `owner/active` membership for a newly created tenant.
///
/// Must run on a transaction that has *both* GUCs set (tenant + user), since
/// the `memberships` INSERT policy checks `tenant_id = app_tenant_id()`.
/// `tenant_service::create_tenant` sets them atomically before this call.
pub async fn insert_owner(tx: &mut Tx, tenant_id: Uuid, user_id: Uuid) -> Result<(), AppError> {
    sqlx::query(
        "INSERT INTO memberships (tenant_id, user_id, role, status)
         VALUES ($1, $2, 'owner', 'active')",
    )
    .bind(tenant_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(())
}

/// Lists the caller's pending (`invited`) memberships across all tenants.
/// Used for `GET /invitations`.
pub async fn list_invited_for_user(
    tx: &mut Tx,
    user_id: Uuid,
) -> Result<Vec<InvitationRow>, AppError> {
    Ok(sqlx::query_as::<_, InvitationRow>(
        "SELECT m.tenant_id,
                t.name  AS tenant_name,
                t.slug  AS tenant_slug,
                m.role,
                m.invited_by,
                m.created_at
           FROM memberships m
           JOIN tenants t ON t.id = m.tenant_id
          WHERE m.user_id = $1
            AND m.status  = 'invited'
            AND t.status  = 'active'
          ORDER BY m.created_at DESC",
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?)
}

/// Transitions the caller's `invited` membership for `tenant_id` to `active`.
///
/// Runs on a **tenant-scoped** transaction (GUC = T + U). RLS's
/// `memberships` UPDATE policy (`tenant_id = app_tenant_id()`) ensures the
/// caller can only flip their own invited row in the right tenant. If the
/// membership doesn't exist or is not in `invited` state, `NotFound` is
/// returned (conceals whether the tenant exists).
pub async fn accept_invitation(
    tx: &mut Tx,
    user_id: Uuid,
    tenant_id: Uuid,
) -> Result<(), AppError> {
    let rows_affected = sqlx::query(
        "UPDATE memberships
            SET status = 'active'
          WHERE tenant_id = $1
            AND user_id   = $2
            AND status    = 'invited'
            AND EXISTS (
                SELECT 1
                  FROM tenants t
                 WHERE t.id = memberships.tenant_id
                   AND t.status = 'active'
            )",
    )
    .bind(tenant_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?
    .rows_affected();

    if rows_affected == 0 {
        Err(AppError::NotFound)
    } else {
        Ok(())
    }
}

// ── Tenant-scoped queries ─────────────────────────────────────────────────────

/// Lists all members of the current tenant via the `tenant_member_directory()`
/// SECURITY DEFINER function.
///
/// The function reads `app.current_tenant_id` internally — it takes no
/// parameter — so it cannot be redirected to another tenant.
pub async fn list_members(tx: &mut Tx) -> Result<Vec<MemberRow>, AppError> {
    Ok(sqlx::query_as::<_, MemberRow>(
        "SELECT user_id, email::text AS email, role, status, created_at AS joined_at
           FROM tenant_member_directory()
          ORDER BY created_at",
    )
    .fetch_all(&mut **tx)
    .await?)
}

/// Loads a single membership by target user id within the current tenant,
/// taking an exclusive `FOR UPDATE` row lock to serialize concurrent role/status mutations.
/// Returns `None` when the membership doesn't exist (RLS hides it too).
pub async fn find_member_for_update(
    tx: &mut Tx,
    target_user_id: Uuid,
) -> Result<Option<MembershipRow>, AppError> {
    Ok(sqlx::query_as::<_, MembershipRow>(
        "SELECT id, user_id, role, status, updated_at
           FROM memberships
          WHERE user_id = $1
          FOR UPDATE",
    )
    .bind(target_user_id)
    .fetch_optional(&mut **tx)
    .await?)
}

/// Inserts an invited membership for `target_user_id`, returning `true` when
/// created or `false` when the user already holds a membership row (any status)
/// without aborting the surrounding PostgreSQL transaction.
pub async fn upsert_invited(
    tx: &mut Tx,
    target_user_id: Uuid,
    role: &str,
    invited_by: Uuid,
) -> Result<bool, AppError> {
    // `tenant_id` comes from `app.current_tenant_id` via RLS / policy;
    // we still need to pass it explicitly to the INSERT because the GUC is for
    // row filtering (WITH CHECK), not for column defaults.
    let inserted: Option<(Uuid,)> = sqlx::query_as(
        "INSERT INTO memberships (tenant_id, user_id, role, status, invited_by)
         SELECT (SELECT app_tenant_id()), $1, $2, 'invited', $3
         ON CONFLICT (tenant_id, user_id) DO NOTHING
         RETURNING id",
    )
    .bind(target_user_id)
    .bind(role)
    .bind(invited_by)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(inserted.is_some())
}

/// Updates `role` and/or `status` for a membership row.
///
/// Only `Some` fields are changed (COALESCE). Returns the updated row.
/// When `forbid_owner_target` is `true`, rows currently at `role = 'owner'`
/// are excluded as defense-in-depth against Admin-vs-Owner promotion races.
/// If the update would leave the tenant with no active owner, the
/// `memberships_protect_last_owner` trigger raises P0001/LAST_OWNER,
/// which `map_db_error` converts to `Conflict { code: "LAST_OWNER" }`.
pub async fn update_member(
    tx: &mut Tx,
    target_user_id: Uuid,
    role: Option<&str>,
    status: Option<&str>,
    forbid_owner_target: bool,
) -> Result<MembershipRow, AppError> {
    sqlx::query_as::<_, MembershipRow>(
        "UPDATE memberships
            SET role   = COALESCE($2, role),
                status = COALESCE($3, status)
          WHERE user_id = $1
            AND (NOT $4 OR role <> 'owner')
          RETURNING id, user_id, role, status, updated_at",
    )
    .bind(target_user_id)
    .bind(role)
    .bind(status)
    .bind(forbid_owner_target)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or_else(|| {
        if forbid_owner_target {
            AppError::Forbidden
        } else {
            AppError::NotFound
        }
    })
}

/// Removes a membership row from the current tenant.
///
/// If the target is the last active owner the trigger raises LAST_OWNER.
/// Returns `NotFound` when the membership doesn't exist (also RLS-hidden rows).
pub async fn delete_member(
    tx: &mut Tx,
    target_user_id: Uuid,
    forbid_owner_target: bool,
) -> Result<(), AppError> {
    let rows_affected = sqlx::query(
        "DELETE FROM memberships
          WHERE user_id = $1
            AND (NOT $2 OR role <> 'owner')",
    )
    .bind(target_user_id)
    .bind(forbid_owner_target)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?
    .rows_affected();

    if rows_affected == 0 {
        Err(if forbid_owner_target {
            AppError::Forbidden
        } else {
            AppError::NotFound
        })
    } else {
        Ok(())
    }
}
