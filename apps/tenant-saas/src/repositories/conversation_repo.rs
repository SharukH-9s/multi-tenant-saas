//! Conversation & message persistence with dual `(tenant_id, user_id)` RLS
//! and explicit predicate scoping (migration `018_conversations.sql`).

use chrono::{DateTime, Utc};
use common_database::Tx;
use common_errors::AppError;
use serde_json::Value;
use sqlx::FromRow;
use uuid::Uuid;

use super::db_error::map_db_error;

#[derive(Debug, Clone, FromRow)]
pub struct ConversationRow {
    pub id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub title: String,
    pub summary: Option<String>,
    pub summary_up_to_seq: i32,
    pub next_seq: i32,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, FromRow)]
pub struct ConversationMessageRow {
    pub id: Uuid,
    pub conversation_id: Uuid,
    pub tenant_id: Uuid,
    pub user_id: Uuid,
    pub seq: i32,
    pub role: String,
    pub content: String,
    pub token_count: i32,
    pub citations: Value,
    pub retrieval_mode: Option<String>,
    pub model: Option<String>,
    pub finish_reason: Option<String>,
    pub usage: Option<Value>,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy)]
pub struct ConversationCursor {
    pub updated_at: DateTime<Utc>,
    pub id: Uuid,
}

pub struct NewTurnMessage {
    pub content: String,
    pub token_count: i32,
    pub citations: Value,
    pub retrieval_mode: Option<String>,
    pub model: Option<String>,
    pub finish_reason: Option<String>,
    pub usage: Option<Value>,
}

pub async fn create(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    title: &str,
) -> Result<ConversationRow, AppError> {
    sqlx::query_as::<_, ConversationRow>(
        "INSERT INTO public.conversations (tenant_id, user_id, title) \
         VALUES ($1, $2, $3) \
         RETURNING id, tenant_id, user_id, title, summary, summary_up_to_seq, \
                   next_seq, created_at, updated_at",
    )
    .bind(tenant_id)
    .bind(user_id)
    .bind(title)
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)
}

pub async fn list(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    cursor: Option<ConversationCursor>,
    limit: i64,
) -> Result<Vec<ConversationRow>, AppError> {
    match cursor {
        None => sqlx::query_as::<_, ConversationRow>(
            "SELECT id, tenant_id, user_id, title, summary, summary_up_to_seq, \
                    next_seq, created_at, updated_at \
               FROM public.conversations \
              WHERE tenant_id = $1 AND user_id = $2 \
              ORDER BY updated_at DESC, id DESC \
              LIMIT $3",
        )
        .bind(tenant_id)
        .bind(user_id)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db_error),
        Some(c) => sqlx::query_as::<_, ConversationRow>(
            "SELECT id, tenant_id, user_id, title, summary, summary_up_to_seq, \
                    next_seq, created_at, updated_at \
               FROM public.conversations \
              WHERE tenant_id = $1 AND user_id = $2 \
                AND (updated_at, id) < ($3, $4) \
              ORDER BY updated_at DESC, id DESC \
              LIMIT $5",
        )
        .bind(tenant_id)
        .bind(user_id)
        .bind(c.updated_at)
        .bind(c.id)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db_error),
    }
}

pub async fn get_by_id(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
) -> Result<ConversationRow, AppError> {
    sqlx::query_as::<_, ConversationRow>(
        "SELECT id, tenant_id, user_id, title, summary, summary_up_to_seq, \
                next_seq, created_at, updated_at \
           FROM public.conversations \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

pub async fn rename(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
    title: &str,
) -> Result<ConversationRow, AppError> {
    sqlx::query_as::<_, ConversationRow>(
        "UPDATE public.conversations \
            SET title = $4, updated_at = now() \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3 \
         RETURNING id, tenant_id, user_id, title, summary, summary_up_to_seq, \
                   next_seq, created_at, updated_at",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(title)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)
}

pub async fn delete(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
) -> Result<(), AppError> {
    let res = sqlx::query(
        "DELETE FROM public.conversations \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?;
    if res.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(())
}

pub async fn list_messages(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
    after_seq: i32,
) -> Result<Vec<ConversationMessageRow>, AppError> {
    sqlx::query_as::<_, ConversationMessageRow>(
        "SELECT id, conversation_id, tenant_id, user_id, seq, role, content, \
                token_count, citations, retrieval_mode, model, finish_reason, \
                usage, created_at \
           FROM public.conversation_messages \
          WHERE conversation_id = $1 \
            AND tenant_id = $2 \
            AND user_id = $3 \
            AND seq > $4 \
          ORDER BY seq ASC",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(after_seq)
    .fetch_all(&mut **tx)
    .await
    .map_err(map_db_error)
}

async fn insert_message(
    tx: &mut Tx,
    conversation_id: Uuid,
    tenant_id: Uuid,
    user_id: Uuid,
    seq: i32,
    role: &str,
    msg: &NewTurnMessage,
) -> Result<Uuid, AppError> {
    let (id,): (Uuid,) = sqlx::query_as(
        "INSERT INTO public.conversation_messages \
             (conversation_id, tenant_id, user_id, seq, role, content, token_count, \
              citations, retrieval_mode, model, finish_reason, usage) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12) \
         RETURNING id",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(seq)
    .bind(role)
    .bind(&msg.content)
    .bind(msg.token_count)
    .bind(&msg.citations)
    .bind(msg.retrieval_mode.as_deref())
    .bind(msg.model.as_deref())
    .bind(msg.finish_reason.as_deref())
    .bind(msg.usage.as_ref())
    .fetch_one(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(id)
}

/// Atomically locks the conversation row, increments `next_seq` by 2, and
/// inserts both the user and assistant messages in sequence. Returns
/// `(user_msg_id, assistant_msg_id, assistant_seq)`.
pub async fn append_turn(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
    user_msg: &NewTurnMessage,
    assistant_msg: &NewTurnMessage,
) -> Result<(Uuid, Uuid, i32), AppError> {
    let (next_seq,): (i32,) = sqlx::query_as(
        "SELECT next_seq \
           FROM public.conversations \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3 \
            FOR UPDATE",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .fetch_optional(&mut **tx)
    .await
    .map_err(map_db_error)?
    .ok_or(AppError::NotFound)?;

    let user_seq = next_seq + 1;
    let assistant_seq = next_seq + 2;

    sqlx::query(
        "UPDATE public.conversations \
            SET next_seq = $4, updated_at = now() \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(assistant_seq)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?;

    let user_msg_id = insert_message(
        tx,
        conversation_id,
        tenant_id,
        user_id,
        user_seq,
        "user",
        user_msg,
    )
    .await?;
    let assistant_msg_id = insert_message(
        tx,
        conversation_id,
        tenant_id,
        user_id,
        assistant_seq,
        "assistant",
        assistant_msg,
    )
    .await?;

    Ok((user_msg_id, assistant_msg_id, assistant_seq))
}

/// Optimistic CAS update for the cumulative conversation summary. Returns `true`
/// if the row matched `summary_up_to_seq = expected_seq` and was updated.
pub async fn update_summary_if_cursor_matches(
    tx: &mut Tx,
    tenant_id: Uuid,
    user_id: Uuid,
    conversation_id: Uuid,
    expected_seq: i32,
    new_summary: &str,
    new_up_to_seq: i32,
) -> Result<bool, AppError> {
    let res = sqlx::query(
        "UPDATE public.conversations \
            SET summary = $5, summary_up_to_seq = $6 \
          WHERE id = $1 AND tenant_id = $2 AND user_id = $3 AND summary_up_to_seq = $4",
    )
    .bind(conversation_id)
    .bind(tenant_id)
    .bind(user_id)
    .bind(expected_seq)
    .bind(new_summary)
    .bind(new_up_to_seq)
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(res.rows_affected() > 0)
}
