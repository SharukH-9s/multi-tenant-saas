//! Multi-turn RAG conversation endpoints under `/tenants/{tenant_id}/conversations`.
//!
//! Strictly scoped per `(tenant_id, user_id)` via both PostgreSQL RLS and
//! explicit service/repo predicates.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    response::IntoResponse,
    routing::get,
    Json, Router,
};
use chrono::{DateTime, Utc};
use common_errors::{ApiJson, AppError};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::extractors::TenantCtx,
    repositories::conversation_repo::{
        ConversationCursor, ConversationMessageRow, ConversationRow,
    },
    services::conversation_service,
};

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/conversations",
            get(list_conversations).post(create_conversation),
        )
        .route(
            "/conversations/{conversation_id}",
            get(get_conversation)
                .patch(rename_conversation)
                .delete(delete_conversation),
        )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CreateConversationRequest {
    title: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameConversationRequest {
    title: String,
}

#[derive(Deserialize)]
struct ListConversationsQuery {
    after_updated_at: Option<DateTime<Utc>>,
    after_id: Option<Uuid>,
    #[serde(default = "default_limit")]
    limit: i64,
}

fn default_limit() -> i64 {
    20
}

#[derive(Serialize)]
struct ConversationSummary {
    id: Uuid,
    title: String,
    has_summary: bool,
    summary_up_to_seq: i32,
    next_seq: i32,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}

impl From<ConversationRow> for ConversationSummary {
    fn from(r: ConversationRow) -> Self {
        let has_summary = r.summary.as_deref().is_some_and(|s| !s.trim().is_empty());
        Self {
            id: r.id,
            title: r.title,
            has_summary,
            summary_up_to_seq: r.summary_up_to_seq,
            next_seq: r.next_seq,
            created_at: r.created_at,
            updated_at: r.updated_at,
        }
    }
}

#[derive(Serialize)]
struct ConversationCursorDto {
    after_updated_at: DateTime<Utc>,
    after_id: Uuid,
}

#[derive(Serialize)]
struct ConversationListResponse {
    items: Vec<ConversationSummary>,
    next_cursor: Option<ConversationCursorDto>,
}

#[derive(Serialize)]
struct ConversationMessageDto {
    id: Uuid,
    seq: i32,
    role: String,
    content: String,
    citations: Value,
    retrieval_mode: Option<String>,
    model: Option<String>,
    finish_reason: Option<String>,
    usage: Option<Value>,
    created_at: DateTime<Utc>,
}

impl From<ConversationMessageRow> for ConversationMessageDto {
    fn from(r: ConversationMessageRow) -> Self {
        Self {
            id: r.id,
            seq: r.seq,
            role: r.role,
            content: r.content,
            citations: r.citations,
            retrieval_mode: r.retrieval_mode,
            model: r.model,
            finish_reason: r.finish_reason,
            usage: r.usage,
            created_at: r.created_at,
        }
    }
}

#[derive(Serialize)]
struct ConversationDetailResponse {
    conversation: ConversationSummary,
    messages: Vec<ConversationMessageDto>,
}

async fn create_conversation(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    ApiJson(body): ApiJson<CreateConversationRequest>,
) -> Result<impl IntoResponse, AppError> {
    let row = conversation_service::create(&state, &ctx, body.title.as_deref()).await?;
    Ok((StatusCode::CREATED, Json(ConversationSummary::from(row))))
}

async fn list_conversations(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Query(q): Query<ListConversationsQuery>,
) -> Result<Json<ConversationListResponse>, AppError> {
    let limit = q.limit.clamp(1, 100);
    let cursor = match (q.after_updated_at, q.after_id) {
        (Some(ts), Some(id)) => Some(ConversationCursor { updated_at: ts, id }),
        (None, None) => None,
        _ => {
            return Err(AppError::Validation(
                "after_updated_at and after_id must both be provided together".into(),
            ));
        }
    };

    let rows = conversation_service::list(&state, &ctx, cursor, limit).await?;
    let next_cursor = if rows.len() as i64 == limit {
        rows.last().map(|r| ConversationCursorDto {
            after_updated_at: r.updated_at,
            after_id: r.id,
        })
    } else {
        None
    };

    Ok(Json(ConversationListResponse {
        items: rows.into_iter().map(ConversationSummary::from).collect(),
        next_cursor,
    }))
}

async fn get_conversation(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Path((_tenant_id, conversation_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ConversationDetailResponse>, AppError> {
    let (conv, msgs) =
        conversation_service::get_with_messages(&state, &ctx, conversation_id).await?;
    Ok(Json(ConversationDetailResponse {
        conversation: ConversationSummary::from(conv),
        messages: msgs.into_iter().map(ConversationMessageDto::from).collect(),
    }))
}

async fn rename_conversation(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Path((_tenant_id, conversation_id)): Path<(Uuid, Uuid)>,
    ApiJson(body): ApiJson<RenameConversationRequest>,
) -> Result<Json<ConversationSummary>, AppError> {
    let row = conversation_service::rename(&state, &ctx, conversation_id, &body.title).await?;
    Ok(Json(ConversationSummary::from(row)))
}

async fn delete_conversation(
    State(state): State<AppState>,
    TenantCtx(ctx): TenantCtx,
    Path((_tenant_id, conversation_id)): Path<(Uuid, Uuid)>,
) -> Result<impl IntoResponse, AppError> {
    conversation_service::delete(&state, &ctx, conversation_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
