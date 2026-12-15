//! `POST /tenants/{tenant_id}/rag/ask` (JSON) and
//! `POST /tenants/{tenant_id}/rag/ask/stream` (SSE) (Phase 6, design §12, §13.5).

use std::time::Duration;

use axum::{
    extract::State,
    http::HeaderMap,
    response::sse::{KeepAlive, KeepAliveStream, Sse},
    routing::post,
    Json, Router,
};
use common_errors::{ApiJson, AppError};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::extractors::TenantCtx,
    domain::rag::RagQuery,
    services::rag_service::{self, RagAnswer, RagSseStream},
};

const SSE_KEEP_ALIVE: Duration = Duration::from_secs(15);

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/rag/ask", post(ask))
        .route("/rag/ask/stream", post(ask_stream))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RagAskRequest {
    question: String,
    top_k: Option<usize>,
    document_ids: Option<Vec<Uuid>>,
}

fn extract_request_id(headers: &HeaderMap) -> String {
    headers
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| Uuid::new_v4().to_string())
}

async fn ask(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RagAskRequest>,
) -> Result<Json<RagAnswer>, AppError> {
    let query = RagQuery::parse(
        &body.question,
        body.top_k,
        body.document_ids,
        &state.config.rag,
    )?;
    let request_id = extract_request_id(&headers);
    let answer = rag_service::ask(&state, &ctx, query, request_id).await?;
    Ok(Json(answer))
}

async fn ask_stream(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    headers: HeaderMap,
    ApiJson(body): ApiJson<RagAskRequest>,
) -> Result<Sse<KeepAliveStream<RagSseStream>>, AppError> {
    let query = RagQuery::parse(
        &body.question,
        body.top_k,
        body.document_ids,
        &state.config.rag,
    )?;
    let request_id = extract_request_id(&headers);
    let stream = rag_service::ask_stream(&state, &ctx, query, request_id).await?;
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(SSE_KEEP_ALIVE).text("keep-alive")))
}
