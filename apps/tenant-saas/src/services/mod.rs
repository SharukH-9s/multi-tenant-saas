//! Business logic. Services check permissions and call repositories.

pub mod audit_service;
pub mod auth_service;
pub mod circuit_breaker;
pub mod conversation_service;
pub mod document_service;
pub mod embedding_cache;
pub mod ingestion_service;
pub mod membership_service;
pub mod object_key;
pub mod promotion_service;
pub mod provision_service;
pub mod rag_service;
pub mod rate_limiter;
pub mod search_service;
pub mod storage_reconciler;
pub mod stream_slots;
pub mod tenant_service;
pub mod upload_validator;

use chrono::Utc;
use common_config::QuotaConfig;
use common_database::Tx;
use common_errors::AppError;
use uuid::Uuid;

use crate::{
    domain::quota::{
        check_monthly_ai_quota, utc_month_start, MonthlyAiUsage, QuotaDecision, QuotaKind,
        TenantPlan,
    },
    repositories::usage_repo,
};

/// Records standard metrics & structured warning when a quota check denies a request.
pub(crate) fn log_quota_decision(
    tenant_id: Uuid,
    plan: TenantPlan,
    decision: QuotaDecision,
) -> Result<(), (QuotaKind, String)> {
    match decision {
        QuotaDecision::Allowed => Ok(()),
        QuotaDecision::Denied { kind, message } => {
            metrics::counter!("quota_rejections_total", "class" => kind.as_str()).increment(1);
            tracing::warn!(
                target: "quota",
                event = "quota.exceeded",
                %tenant_id,
                plan = plan.as_str(),
                quota = kind.as_str(),
            );
            Err((kind, message))
        }
    }
}

/// Evaluates the tenant's current UTC calendar-month AI token & USD quotas inside `tx`.
pub(crate) async fn check_monthly_ai_quota_in_tx(
    tx: &mut Tx,
    tenant_id: Uuid,
    plan: TenantPlan,
    quota_cfg: &QuotaConfig,
) -> Result<Result<(), (QuotaKind, String)>, AppError> {
    let totals = usage_repo::monthly_totals(tx, tenant_id, utc_month_start(Utc::now())).await?;
    let limits = plan.limits(quota_cfg);
    let usage = MonthlyAiUsage {
        total_tokens: totals.total_tokens.max(0) as u64,
        total_cost_usd: totals.total_cost_usd.max(0.0),
    };
    Ok(log_quota_decision(
        tenant_id,
        plan,
        check_monthly_ai_quota(plan, &limits, usage),
    ))
}
