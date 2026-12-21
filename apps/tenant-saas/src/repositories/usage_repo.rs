//! Append-only `usage_records` access (Phase 6, ADR-009 R6).
//!
//! Runs inside a `begin_tenant_tx` transaction so PostgreSQL RLS applies in
//! addition to explicit `tenant_id` scoping. `app_runtime` has `SELECT, INSERT`
//! only (no `UPDATE` or `DELETE`).

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use serde::Serialize;
use sqlx::FromRow;
use uuid::Uuid;

use super::db_error::map_db_error;
use crate::domain::rag::{RagOperation, RagOutcome};

/// One append-only usage row to persist after a RAG request completes or cancels.
pub struct NewUsageRecord<'a> {
    pub tenant_id: Uuid,
    pub actor_user_id: Option<Uuid>,
    pub request_id: &'a str,
    pub operation: RagOperation,
    pub provider: &'a str,
    pub model: &'a str,
    pub prompt_version: &'a str,
    pub outcome: RagOutcome,
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub embedding_tokens: i32,
    /// Decimal string formatted via `domain::rag::format_cost_numeric` for `numeric(12, 8)`.
    pub estimated_cost_usd: &'a str,
    pub duration_ms: i32,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct UsageTotals {
    pub total_requests: i64,
    pub total_input_tokens: i64,
    pub total_output_tokens: i64,
    pub total_embedding_tokens: i64,
    pub total_estimated_cost_usd: f64,
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct ModelUsageRow {
    pub provider: String,
    pub model: String,
    pub outcome: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub embedding_tokens: i64,
    pub estimated_cost_usd: f64,
}

/// Current-month aggregate tokens & estimated USD spend for quota checks (Phase 7).
#[derive(Debug, Clone, Copy, FromRow)]
pub struct MonthlyUsageTotals {
    pub total_tokens: i64,
    pub total_cost_usd: f64,
}

/// Appends one usage record and returns its generated UUID.
pub async fn insert(tx: &mut Tx, rec: &NewUsageRecord<'_>) -> Result<Uuid, AppError> {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO public.usage_records \
             (tenant_id, actor_user_id, request_id, operation, provider, model, \
              prompt_version, outcome, input_tokens, output_tokens, \
              embedding_tokens, estimated_cost_usd, duration_ms) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12::numeric, $13) \
         RETURNING id",
    )
    .bind(rec.tenant_id)
    .bind(rec.actor_user_id)
    .bind(rec.request_id)
    .bind(rec.operation.as_str())
    .bind(rec.provider)
    .bind(rec.model)
    .bind(rec.prompt_version)
    .bind(rec.outcome.as_str())
    .bind(rec.input_tokens)
    .bind(rec.output_tokens)
    .bind(rec.embedding_tokens)
    .bind(rec.estimated_cost_usd)
    .bind(rec.duration_ms)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(id)
}

/// Aggregates usage totals and per-(provider, model, outcome) breakdowns over
/// `[from, to]` for `tenant_id`, optionally filtered to a single caller
/// (`UsageViewOwn`).
pub async fn summary(
    tx: &mut Tx,
    tenant_id: Uuid,
    actor_filter: Option<Uuid>,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<(UsageTotals, Vec<ModelUsageRow>), AppError> {
    let totals = sqlx::query_as::<_, UsageTotals>(
        "SELECT COUNT(*)::bigint                                              AS total_requests, \
                COALESCE(SUM(input_tokens), 0)::bigint                        AS total_input_tokens, \
                COALESCE(SUM(output_tokens), 0)::bigint                       AS total_output_tokens, \
                COALESCE(SUM(embedding_tokens), 0)::bigint                    AS total_embedding_tokens, \
                COALESCE(SUM(estimated_cost_usd)::double precision, 0.0)      AS total_estimated_cost_usd \
           FROM public.usage_records \
          WHERE tenant_id = $1 \
            AND created_at >= $2 \
            AND created_at <= $3 \
            AND ($4::uuid IS NULL OR actor_user_id = $4)",
    )
    .bind(tenant_id)
    .bind(from)
    .bind(to)
    .bind(actor_filter)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)?;

    let by_model = sqlx::query_as::<_, ModelUsageRow>(
        "SELECT provider, \
                model, \
                outcome, \
                COUNT(*)::bigint                                              AS requests, \
                COALESCE(SUM(input_tokens), 0)::bigint                        AS input_tokens, \
                COALESCE(SUM(output_tokens), 0)::bigint                       AS output_tokens, \
                COALESCE(SUM(embedding_tokens), 0)::bigint                    AS embedding_tokens, \
                COALESCE(SUM(estimated_cost_usd)::double precision, 0.0)      AS estimated_cost_usd \
           FROM public.usage_records \
          WHERE tenant_id = $1 \
            AND created_at >= $2 \
            AND created_at <= $3 \
            AND ($4::uuid IS NULL OR actor_user_id = $4) \
          GROUP BY provider, model, outcome \
          ORDER BY provider, model, outcome",
    )
    .bind(tenant_id)
    .bind(from)
    .bind(to)
    .bind(actor_filter)
    .fetch_all(&mut **tx)
    .await
    .map_err(map_db_error)?;

    Ok((totals, by_model))
}

/// Aggregates total AI tokens (`input + output + embedding`) and estimated USD
/// spend for `tenant_id` from `month_start` onward (dual isolation: RLS + explicit `tenant_id`).
pub async fn monthly_totals(
    tx: &mut Tx,
    tenant_id: Uuid,
    month_start: DateTime<Utc>,
) -> Result<MonthlyUsageTotals, AppError> {
    sqlx::query_as::<_, MonthlyUsageTotals>(
        "SELECT COALESCE(SUM(input_tokens + output_tokens + embedding_tokens), 0)::bigint AS total_tokens, \
                COALESCE(SUM(estimated_cost_usd)::double precision, 0.0)                  AS total_cost_usd \
           FROM public.usage_records \
          WHERE tenant_id = $1 \
            AND created_at >= $2",
    )
    .bind(tenant_id)
    .bind(month_start)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)
}
