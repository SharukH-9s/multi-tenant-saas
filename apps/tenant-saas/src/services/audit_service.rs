//! Audit trail recording and tenant-scoped querying (Phase 7, ADR-010 H4).
//!
//! - [`record_in_tx`] appends an audit event inside the caller's mutating
//!   transaction so domain state changes and their audit records commit atomically.
//! - [`record_best_effort`] opens a short tenant-scoped transaction for events
//!   whose primary path did not commit (e.g., pre-tx `quota.exceeded` rejections).
//! - [`list`] gates on [`Permission::AuditView`] (`Owner` / `Admin` only).

use std::str::FromStr;

use common_auth::{Permission, TenantContext};
use common_database::{begin_tenant_tx, Tx};
use common_errors::AppError;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    domain::{
        audit::{AuditAction, AuditEntry, AuditMetadata, AuditRequestMeta, AuditResourceType},
        quota::{QuotaKind, TenantPlan},
    },
    repositories::audit_repo::{self, AuditFilter, AuditLogRow},
};

/// Appends an immutable audit entry inside an already-open tenant transaction.
pub async fn record_in_tx(tx: &mut Tx, entry: &AuditEntry) -> Result<Uuid, AppError> {
    audit_repo::insert(tx, entry).await
}

/// Appends an immutable audit entry in its own short tenant transaction.
/// Failures are logged structurally without masking the caller's primary error.
pub async fn record_best_effort(state: &AppState, ctx: &TenantContext, entry: &AuditEntry) {
    let result: Result<Uuid, AppError> = async {
        let mut tx = begin_tenant_tx(&state.db, ctx).await?;
        let id = audit_repo::insert(&mut tx, entry).await?;
        tx.commit().await?;
        Ok(id)
    }
    .await;

    if let Err(e) = result {
        tracing::error!(
            target: "audit",
            tenant_id = %entry.tenant_id,
            action = entry.action.as_str(),
            resource_type = entry.resource_type.as_str(),
            error = %e,
            "best-effort audit_logs insert failed"
        );
    }
}

/// Best-effort audit record for a `quota.exceeded` rejection outside a rolled-back tx.
pub async fn record_quota_exceeded_best_effort(
    state: &AppState,
    ctx: &TenantContext,
    kind: QuotaKind,
    plan: TenantPlan,
    meta: &AuditRequestMeta,
) {
    record_best_effort(
        state,
        ctx,
        &AuditEntry {
            tenant_id: ctx.tenant_id(),
            actor_user_id: Some(ctx.user_id()),
            action: AuditAction::QuotaExceeded,
            resource_type: AuditResourceType::Quota,
            resource_id: Some(kind.as_str().to_owned()),
            request_id: meta.request_id.clone(),
            source_ip: meta.source_ip.clone(),
            metadata: AuditMetadata::quota_exceeded(kind.as_str(), plan.as_str()),
        },
    )
    .await;
}

/// Queries tenant audit logs with cursor pagination and optional filters.
/// Enforces `Permission::AuditView` (`Owner` and `Admin` only; `Member`/`Viewer` → `403`).
pub async fn list(
    state: &AppState,
    ctx: &TenantContext,
    filter: AuditFilter,
) -> Result<Vec<AuditLogRow>, AppError> {
    ctx.require(Permission::AuditView)?;

    if let (Some(from), Some(to)) = (filter.from, filter.to) {
        if from > to {
            return Err(AppError::Validation(
                "'from' must be earlier than or equal to 'to'".into(),
            ));
        }
    }
    if let Some(ref action) = filter.action {
        AuditAction::from_str(action)?;
    }
    if let Some(ref rt) = filter.resource_type {
        AuditResourceType::from_str(rt)?;
    }
    if filter.after_created_at.is_some() != filter.after_id.is_some() {
        return Err(AppError::Validation(
            "'after_created_at' and 'after_id' must be provided together".into(),
        ));
    }

    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let rows = audit_repo::list(&mut tx, ctx.tenant_id(), &filter).await?;
    tx.commit().await?;
    Ok(rows)
}
