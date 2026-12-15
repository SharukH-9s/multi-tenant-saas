//! `GET /tenants/{tenant_id}/usage`: aggregated AI token & estimated-cost usage
//! (Phase 6, design §13.6, ADR-009 R6).
//!
//! RBAC:
//! - `UsageViewAll` (Owner, Admin): aggregates across the whole tenant (`scope = "tenant"`).
//! - `UsageViewOwn` (Member): aggregates only the caller's own records (`scope = "self"`).
//! - Viewer: `403 Forbidden`.

use axum::{
    extract::{Query, State},
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Duration, Utc};
use common_auth::Permission;
use common_database::begin_tenant_tx;
use common_errors::AppError;
use serde::{Deserialize, Serialize};

use crate::{
    app_state::AppState,
    auth::extractors::TenantCtx,
    repositories::usage_repo::{self, ModelUsageRow},
};

pub fn router() -> Router<AppState> {
    Router::new().route("/usage", get(get_usage))
}

#[derive(Deserialize)]
struct UsageQuery {
    from: Option<DateTime<Utc>>,
    to: Option<DateTime<Utc>>,
}

#[derive(Serialize)]
struct UsageResponse {
    scope: &'static str,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    total_requests: i64,
    total_input_tokens: i64,
    total_output_tokens: i64,
    total_embedding_tokens: i64,
    total_estimated_cost_usd: f64,
    by_model: Vec<ModelUsageRow>,
}

async fn get_usage(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Query(q): Query<UsageQuery>,
) -> Result<Json<UsageResponse>, AppError> {
    // Permission gate BEFORE touching the database.
    let (scope, actor_filter) = if ctx.has(Permission::UsageViewAll) {
        ("tenant", None)
    } else {
        ctx.require(Permission::UsageViewOwn)?;
        ("self", Some(ctx.user_id()))
    };

    let to = q.to.unwrap_or_else(Utc::now);
    let from = q.from.unwrap_or_else(|| to - Duration::days(30));
    if from > to {
        return Err(AppError::Validation(
            "'from' must be earlier than or equal to 'to'".into(),
        ));
    }

    let mut tx = begin_tenant_tx(&state.db, &ctx).await?;
    let (totals, by_model) =
        usage_repo::summary(&mut tx, ctx.tenant_id(), actor_filter, from, to).await?;
    tx.commit().await?;

    Ok(Json(UsageResponse {
        scope,
        from,
        to,
        total_requests: totals.total_requests,
        total_input_tokens: totals.total_input_tokens,
        total_output_tokens: totals.total_output_tokens,
        total_embedding_tokens: totals.total_embedding_tokens,
        total_estimated_cost_usd: totals.total_estimated_cost_usd,
        by_model,
    }))
}
