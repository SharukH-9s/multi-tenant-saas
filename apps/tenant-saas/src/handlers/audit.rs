//! `GET /api/v1/tenants/{tenant_id}/audit-logs`: cursor-paginated immutable
//! tenant audit trail (Phase 7, design §13.6, ADR-010 H4).
//!
//! RBAC: `Permission::AuditView` (`Owner` and `Admin` only; `Member`/`Viewer` → `403`).

use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Utc};
use common_errors::AppError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::extractors::TenantCtx,
    repositories::audit_repo::{AuditFilter, AuditLogRow},
    services::audit_service,
};

pub fn router() -> Router<AppState> {
    Router::new().route("/audit-logs", get(list_audit_logs))
}

#[derive(Deserialize)]
struct AuditLogsQuery {
    action: Option<String>,
    resource_type: Option<String>,
    actor_user_id: Option<Uuid>,
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
    after_created_at: Option<DateTime<Utc>>,
    after_id: Option<Uuid>,
    #[serde(default = "default_limit")]
    limit: i64,
}

fn default_limit() -> i64 {
    50
}

#[derive(Serialize)]
struct AuditLogItem {
    id: Uuid,
    tenant_id: Uuid,
    actor_user_id: Option<Uuid>,
    action: String,
    resource_type: String,
    resource_id: Option<String>,
    request_id: Option<String>,
    source_ip: Option<String>,
    metadata: Value,
    created_at: DateTime<Utc>,
}

impl From<AuditLogRow> for AuditLogItem {
    fn from(r: AuditLogRow) -> Self {
        Self {
            id: r.id,
            tenant_id: r.tenant_id,
            actor_user_id: r.actor_user_id,
            action: r.action,
            resource_type: r.resource_type,
            resource_id: r.resource_id,
            request_id: r.request_id,
            source_ip: r.source_ip,
            metadata: r.metadata,
            created_at: r.created_at,
        }
    }
}

#[derive(Serialize)]
struct AuditCursor {
    after_created_at: DateTime<Utc>,
    after_id: Uuid,
}

#[derive(Serialize)]
struct AuditLogsResponse {
    items: Vec<AuditLogItem>,
    next_cursor: Option<AuditCursor>,
}

async fn list_audit_logs(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Query(q): Query<AuditLogsQuery>,
) -> Result<Json<AuditLogsResponse>, AppError> {
    let limit = q.limit.clamp(1, 100);
    let filter = AuditFilter {
        action: q.action,
        resource_type: q.resource_type,
        actor_user_id: q.actor_user_id,
        from: q.from,
        to: q.to,
        after_created_at: q.after_created_at,
        after_id: q.after_id,
        limit,
    };

    let rows = audit_service::list(&state, &ctx, filter).await?;
    let next_cursor = if rows.len() as i64 == limit {
        rows.last().map(|r| AuditCursor {
            after_created_at: r.created_at,
            after_id: r.id,
        })
    } else {
        None
    };

    Ok(Json(AuditLogsResponse {
        items: rows.into_iter().map(AuditLogItem::from).collect(),
        next_cursor,
    }))
}
