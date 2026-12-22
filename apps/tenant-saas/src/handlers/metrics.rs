//! `GET /metrics` Prometheus exposition endpoint (Phase 7, design §18.2, ADR-010 H6).
//!
//! Protected by an optional `METRICS_AUTH_TOKEN` bearer token (open in local dev
//! when unset; requires `Authorization: Bearer <token>` when set). Refreshes live
//! DB pool, active stream, and circuit-breaker gauges right before rendering.

use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use common_errors::AppError;

use crate::app_state::AppState;

const PROMETHEUS_CONTENT_TYPE: &str = "text/plain; version=0.0.4; charset=utf-8";

/// Refreshes point-in-time operational gauges from `AppState`.
pub fn refresh_live_gauges(state: &AppState) {
    metrics::gauge!("db_pool_connections_size").set(state.db.size() as f64);
    metrics::gauge!("db_pool_connections_idle").set(state.db.num_idle() as f64);
    metrics::gauge!("rag_active_streams").set(state.tenant_stream_slots.total_active() as f64);
    metrics::gauge!("circuit_breaker_open", "dependency" => "redis_rate_limiter").set(
        if state.rate_limiter.is_circuit_open() {
            1.0
        } else {
            0.0
        },
    );
    metrics::gauge!("circuit_breaker_open", "dependency" => "embedding_cache").set(
        if state.embedding_cache.is_circuit_open() {
            1.0
        } else {
            0.0
        },
    );
    metrics::gauge!("circuit_breaker_open", "dependency" => "llm").set(
        if state.llm_breaker.is_open_snapshot() {
            1.0
        } else {
            0.0
        },
    );
    metrics::gauge!("circuit_breaker_open", "dependency" => "embedding").set(
        if state.embedding_breaker.is_open_snapshot() {
            1.0
        } else {
            0.0
        },
    );
    metrics::gauge!("circuit_breaker_open", "dependency" => "docling").set(
        if state.docling_breaker.is_open_snapshot() {
            1.0
        } else {
            0.0
        },
    );
}

/// Renders the Prometheus metrics text exposition format.
pub async fn prometheus(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    if let Some(expected) = state.config.telemetry.metrics_auth_token.as_deref() {
        let provided = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|raw| raw.strip_prefix("Bearer "));
        if provided != Some(expected) {
            return Err(AppError::Unauthorized);
        }
    }

    refresh_live_gauges(&state);
    let body = state.metrics_handle.render();

    Ok((
        StatusCode::OK,
        [(header::CONTENT_TYPE, PROMETHEUS_CONTENT_TYPE)],
        body,
    )
        .into_response())
}
