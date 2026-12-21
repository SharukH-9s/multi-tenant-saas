//! Append-only `audit_logs` repository (Phase 7, design §8.11, ADR-010 H4).
//!
//! Runs inside a tenant-scoped transaction (`begin_tenant_tx` or `begin_owner_tenant_tx`)
//! so PostgreSQL RLS applies alongside explicit `tenant_id` scoping. `app_runtime`
//! holds `SELECT, INSERT` only — `UPDATE` and `DELETE` are revoked at the DB level.

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use serde::Serialize;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::db_error::map_db_error;
use crate::domain::audit::AuditEntry;

/// One row from `public.audit_logs`.
#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AuditLogRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<String>,
    pub request_id: Option<String>,
    pub source_ip: Option<String>,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

/// Filter and keyset pagination parameters for [`list`].
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub action: Option<String>,
    pub resource_type: Option<String>,
    pub actor_user_id: Option<Uuid>,
    pub from: Option<DateTime<Utc>>,
    pub to: Option<DateTime<Utc>>,
    pub after_created_at: Option<DateTime<Utc>>,
    pub after_id: Option<Uuid>,
    pub limit: i64,
}

/// Appends a single immutable audit event and returns its generated UUID.
pub async fn insert(tx: &mut Tx, entry: &AuditEntry) -> Result<Uuid, AppError> {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO public.audit_logs \
             (tenant_id, actor_user_id, action, resource_type, resource_id, \
              request_id, source_ip, metadata) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         RETURNING id",
    )
    .bind(entry.tenant_id)
    .bind(entry.actor_user_id)
    .bind(entry.action.as_str())
    .bind(entry.resource_type.as_str())
    .bind(entry.resource_id.as_deref())
    .bind(entry.request_id.as_deref())
    .bind(entry.source_ip.as_deref())
    .bind(entry.metadata.as_value())
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(id)
}

/// Keyset-paginated audit log query, newest first (`(created_at DESC, id DESC)`).
/// Enforces dual tenant isolation: PostgreSQL RLS + explicit `tenant_id = $1`.
pub async fn list(
    tx: &mut Tx,
    tenant_id: Uuid,
    filter: &AuditFilter,
) -> Result<Vec<AuditLogRow>, AppError> {
    let limit = filter.limit.clamp(1, 100);
    let (cursor_ts, cursor_id) = match (filter.after_created_at, filter.after_id) {
        (Some(ts), Some(id)) => (Some(ts), Some(id)),
        _ => (None, None),
    };

    sqlx::query_as::<_, AuditLogRow>(
        "SELECT id, tenant_id, actor_user_id, action, resource_type, resource_id, \
                request_id, source_ip, metadata, created_at \
           FROM public.audit_logs \
          WHERE tenant_id = $1 \
            AND ($2::text        IS NULL OR action = $2) \
            AND ($3::text        IS NULL OR resource_type = $3) \
            AND ($4::uuid        IS NULL OR actor_user_id = $4) \
            AND ($5::timestamptz IS NULL OR created_at >= $5) \
            AND ($6::timestamptz IS NULL OR created_at <= $6) \
            AND ($7::timestamptz IS NULL OR (created_at, id) < ($7, $8)) \
          ORDER BY created_at DESC, id DESC \
          LIMIT $9",
    )
    .bind(tenant_id)
    .bind(filter.action.as_deref())
    .bind(filter.resource_type.as_deref())
    .bind(filter.actor_user_id)
    .bind(filter.from)
    .bind(filter.to)
    .bind(cursor_ts)
    .bind(cursor_id)
    .bind(limit)
    .fetch_all(&mut **tx)
    .await
    .map_err(map_db_error)
}
