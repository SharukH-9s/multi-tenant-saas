//! Multi-turn conversation management, CoreBPE-bounded memory assembly,
//! follow-up query condensation, turn persistence, and cumulative summarization.
//!
//! ## Security & Transaction Discipline
//! - Enforces `Permission::DocumentsSearch` on all active tenant roles.
//! - Uses `begin_tenant_tx` so both `app_tenant_id()` and `app_user_id()` are
//!   enforced at PostgreSQL RLS in addition to explicit `tenant_id` / `user_id`
//!   predicates in `conversation_repo`.
//! - DB transactions are strictly micro-scoped and committed before any LLM I/O.
//! - Never logs raw user questions, answers, or conversation summaries.

use std::{
    str::FromStr,
    time::{Duration, Instant},
};

use common_auth::{Permission, TenantContext};
use common_database::begin_tenant_tx;
use common_errors::AppError;
use serde_json::json;
use uuid::Uuid;

use crate::{
    ai::LlmRequest,
    app_state::AppState,
    auth::request_context::RequestContext,
    domain::{
        conversation::{
            assemble_conversation_memory, build_rewrite_prompts, build_summary_prompts,
            AssembledMemory, ConversationTitle, HistoryMessage, MessageRole,
        },
        rag::{estimate_cost_usd, RagOperation, RagOutcome, SourceCitation},
    },
    repositories::conversation_repo::{
        self, ConversationCursor, ConversationMessageRow, ConversationRow, NewTurnMessage,
    },
    services::{
        rag_service::{
            complete_with_retry, estimate_fallback_usage, is_breaker_failure,
            record_usage_best_effort, RagUsageSummary, UsageWrite,
        },
        search_service::SearchMode,
    },
};

const MAX_STORED_MESSAGE_CHARS: usize = 32_000;
const MAX_STORED_SUMMARY_CHARS: usize = 16_000;

/// Bounded conversation memory loaded before retrieval for a multi-turn RAG request.
#[derive(Debug, Clone)]
pub struct MemorySnapshot {
    pub conversation_id: Uuid,
    pub summary_up_to_seq: i32,
    pub assembled: AssembledMemory,
}

// ── CRUD Operations ───────────────────────────────────────────────────────────

pub async fn create(
    state: &AppState,
    ctx: &RequestContext,
    title: Option<&str>,
) -> Result<ConversationRow, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let parsed_title = match title {
        Some(raw) => ConversationTitle::parse(raw)?,
        None => ConversationTitle::parse("New chat")?,
    };
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let row = conversation_repo::create(
        &mut tx,
        ctx.tenant_id(),
        ctx.user_id(),
        parsed_title.as_str(),
    )
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn list(
    state: &AppState,
    ctx: &RequestContext,
    cursor: Option<ConversationCursor>,
    limit: i64,
) -> Result<Vec<ConversationRow>, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let rows =
        conversation_repo::list(&mut tx, ctx.tenant_id(), ctx.user_id(), cursor, limit).await?;
    tx.commit().await?;
    Ok(rows)
}

pub async fn get_with_messages(
    state: &AppState,
    ctx: &RequestContext,
    conversation_id: Uuid,
) -> Result<(ConversationRow, Vec<ConversationMessageRow>), AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let conv =
        conversation_repo::get_by_id(&mut tx, ctx.tenant_id(), ctx.user_id(), conversation_id)
            .await?;
    let msgs = conversation_repo::list_messages(
        &mut tx,
        ctx.tenant_id(),
        ctx.user_id(),
        conversation_id,
        0,
    )
    .await?;
    tx.commit().await?;
    Ok((conv, msgs))
}

pub async fn rename(
    state: &AppState,
    ctx: &RequestContext,
    conversation_id: Uuid,
    title: &str,
) -> Result<ConversationRow, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let parsed = ConversationTitle::parse(title)?;
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let row = conversation_repo::rename(
        &mut tx,
        ctx.tenant_id(),
        ctx.user_id(),
        conversation_id,
        parsed.as_str(),
    )
    .await?;
    tx.commit().await?;
    Ok(row)
}

pub async fn delete(
    state: &AppState,
    ctx: &RequestContext,
    conversation_id: Uuid,
) -> Result<(), AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    conversation_repo::delete(&mut tx, ctx.tenant_id(), ctx.user_id(), conversation_id).await?;
    tx.commit().await?;
    Ok(())
}

// ── Memory Assembly, Follow-up Condensation & Cumulative Summarization ────────

/// Loads the conversation metadata and unsummarized messages (`seq > summary_up_to_seq`)
/// in a single short read transaction, then assembles CoreBPE-bounded memory.
/// Returns `AppError::NotFound` if the conversation does not exist or belongs to
/// another user/tenant.
pub async fn load_memory_snapshot(
    state: &AppState,
    ctx: &RequestContext,
    conversation_id: Uuid,
) -> Result<MemorySnapshot, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    let conv =
        conversation_repo::get_by_id(&mut tx, ctx.tenant_id(), ctx.user_id(), conversation_id)
            .await?;
    let rows = conversation_repo::list_messages(
        &mut tx,
        ctx.tenant_id(),
        ctx.user_id(),
        conversation_id,
        conv.summary_up_to_seq,
    )
    .await?;
    tx.commit().await?;

    let mut history = Vec::with_capacity(rows.len());
    for row in rows {
        history.push(HistoryMessage {
            seq: row.seq,
            role: MessageRole::from_str(&row.role)?,
            content: row.content,
            token_count: row.token_count.max(0) as usize,
        });
    }

    let cfg = &state.config.rag;
    let assembled = assemble_conversation_memory(
        conv.summary.as_deref(),
        conv.summary_up_to_seq,
        &history,
        cfg.history_max_tokens,
        cfg.min_recent_messages,
        state.rag_tokenizer.as_ref(),
    );

    Ok(MemorySnapshot {
        conversation_id,
        summary_up_to_seq: conv.summary_up_to_seq,
        assembled,
    })
}

/// Shared fail-open auxiliary LLM runner used for follow-up query condensation
/// (`rag_rewrite`) and cumulative summarization (`rag_summarize`).
async fn run_aux_llm(
    state: &AppState,
    ctx: &TenantContext,
    request_id: &str,
    operation: RagOperation,
    system_prompt: String,
    user_prompt: String,
    max_output_tokens: u32,
) -> Option<String> {
    if state.llm_breaker.is_open() {
        return None;
    }

    let cfg = &state.config.rag;
    let started = Instant::now();
    let llm_req = LlmRequest {
        system_prompt,
        user_prompt,
        max_output_tokens,
        temperature: cfg.temperature.map(|t| t.min(0.1)),
    };
    let timeout = Duration::from_secs(cfg.llm_timeout_secs);

    match complete_with_retry(state.llm.as_ref(), &llm_req, timeout).await {
        Ok(comp) => {
            state.llm_breaker.record_success();
            let llm_usage = comp
                .usage
                .unwrap_or_else(|| estimate_fallback_usage(state, &llm_req, &comp.text));
            let usage = RagUsageSummary {
                input_tokens: llm_usage.input_tokens,
                output_tokens: llm_usage.output_tokens,
                embedding_tokens: 0,
                estimated_cost_usd: estimate_cost_usd(
                    llm_usage.input_tokens,
                    llm_usage.output_tokens,
                    0,
                    cfg,
                ),
            };
            record_usage_best_effort(
                state,
                ctx,
                &UsageWrite {
                    request_id,
                    operation,
                    outcome: RagOutcome::Succeeded,
                    usage: &usage,
                    duration_ms: started.elapsed().as_millis() as u64,
                },
            )
            .await;
            let trimmed = comp.text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        }
        Err(err) => {
            if is_breaker_failure(&err) {
                state.llm_breaker.record_failure();
            }
            let fail_usage = RagUsageSummary {
                input_tokens: 0,
                output_tokens: 0,
                embedding_tokens: 0,
                estimated_cost_usd: 0.0,
            };
            record_usage_best_effort(
                state,
                ctx,
                &UsageWrite {
                    request_id,
                    operation,
                    outcome: RagOutcome::Failed,
                    usage: &fail_usage,
                    duration_ms: started.elapsed().as_millis() as u64,
                },
            )
            .await;
            tracing::warn!(
                target: "rag",
                tenant_id = %ctx.tenant_id(),
                request_id,
                operation = operation.as_str(),
                error = %err,
                "auxiliary llm call failed; failing open"
            );
            None
        }
    }
}

/// Rewrites a follow-up question into a standalone search query using prior
/// conversation memory. Fails open to `raw_question` on circuit-breaker open,
/// timeout, or LLM error, and records `RagOperation::Rewrite` usage best-effort.
pub async fn condense_followup_query(
    state: &AppState,
    ctx: &TenantContext,
    request_id: &str,
    memory: &AssembledMemory,
    raw_question: &str,
) -> String {
    if memory.is_empty() {
        return raw_question.to_owned();
    }
    let cfg = &state.config.rag;
    let (system_prompt, user_prompt) = build_rewrite_prompts(
        memory.summary.as_deref(),
        &memory.recent_messages,
        raw_question,
    );
    match run_aux_llm(
        state,
        ctx,
        request_id,
        RagOperation::Rewrite,
        system_prompt,
        user_prompt,
        cfg.rewrite_max_tokens,
    )
    .await
    {
        Some(rewritten) if rewritten.chars().count() <= cfg.question_max_chars => rewritten,
        _ => raw_question.to_owned(),
    }
}

/// Persists a completed `(user, assistant)` turn in a short write transaction
/// with exact `CoreBPE` token counts, then runs cumulative structured
/// summarization (optimistic CAS on `summary_up_to_seq`, fail-open) whenever
/// at least 2 unsummarized messages have aged past the verbatim window.
#[allow(clippy::too_many_arguments)]
pub async fn persist_turn_and_maybe_summarize(
    state: &AppState,
    ctx: &TenantContext,
    request_id: &str,
    snapshot: &MemorySnapshot,
    user_question: &str,
    assistant_answer: &str,
    citations: &[SourceCitation],
    retrieval_mode: SearchMode,
    model: &str,
    finish_reason: &str,
    usage: &RagUsageSummary,
) {
    let bpe = state.rag_tokenizer.as_ref();
    let user_content = clamp_chars(user_question.trim(), MAX_STORED_MESSAGE_CHARS);
    let assistant_content = clamp_chars(assistant_answer.trim(), MAX_STORED_MESSAGE_CHARS);
    if user_content.is_empty() || assistant_content.is_empty() {
        return;
    }

    let user_tokens = bpe.encode_ordinary(&user_content).len();
    let assistant_tokens = bpe.encode_ordinary(&assistant_content).len();

    let user_msg = NewTurnMessage {
        content: user_content.clone(),
        token_count: i32::try_from(user_tokens).unwrap_or(i32::MAX),
        citations: json!([]),
        retrieval_mode: None,
        model: None,
        finish_reason: None,
        usage: None,
    };
    let assistant_msg = NewTurnMessage {
        content: assistant_content.clone(),
        token_count: i32::try_from(assistant_tokens).unwrap_or(i32::MAX),
        citations: serde_json::to_value(citations).unwrap_or_else(|_| json!([])),
        retrieval_mode: Some(retrieval_mode.as_str().to_owned()),
        model: Some(clamp_chars(model, 200)),
        finish_reason: Some(finish_reason.to_owned()),
        usage: serde_json::to_value(usage).ok(),
    };

    let append_res: Result<i32, AppError> = async {
        let mut tx = begin_tenant_tx(&state.db, ctx).await?;
        let (_, _, assistant_seq) = conversation_repo::append_turn(
            &mut tx,
            ctx.tenant_id(),
            ctx.user_id(),
            snapshot.conversation_id,
            &user_msg,
            &assistant_msg,
        )
        .await?;
        tx.commit().await?;
        Ok(assistant_seq)
    }
    .await;

    let assistant_seq = match append_res {
        Ok(seq) => seq,
        Err(err) => {
            tracing::error!(
                target: "rag",
                tenant_id = %ctx.tenant_id(),
                conversation_id = %snapshot.conversation_id,
                request_id,
                error = %err,
                "failed to persist conversation turn"
            );
            return;
        }
    };

    // Re-evaluate bounded memory after appending this turn (0 extra DB queries).
    let cfg = &state.config.rag;
    let mut unsummarized = Vec::with_capacity(
        snapshot.assembled.evicted_messages.len() + snapshot.assembled.recent_messages.len() + 2,
    );
    unsummarized.extend(snapshot.assembled.evicted_messages.iter().cloned());
    unsummarized.extend(snapshot.assembled.recent_messages.iter().cloned());
    unsummarized.push(HistoryMessage {
        seq: assistant_seq - 1,
        role: MessageRole::User,
        content: user_content,
        token_count: user_tokens,
    });
    unsummarized.push(HistoryMessage {
        seq: assistant_seq,
        role: MessageRole::Assistant,
        content: assistant_content,
        token_count: assistant_tokens,
    });

    let post_turn = assemble_conversation_memory(
        snapshot.assembled.summary.as_deref(),
        snapshot.summary_up_to_seq,
        &unsummarized,
        cfg.history_max_tokens,
        cfg.min_recent_messages,
        bpe,
    );

    if post_turn.evicted_messages.len() < 2 {
        return;
    }

    let (system_prompt, user_prompt) = build_summary_prompts(
        post_turn.summary.as_deref(),
        &post_turn.evicted_messages,
        cfg.summary_max_tokens,
    );
    let Some(raw_summary) = run_aux_llm(
        state,
        ctx,
        request_id,
        RagOperation::Summarize,
        system_prompt,
        user_prompt,
        cfg.summary_max_tokens,
    )
    .await
    else {
        return;
    };

    let new_summary = clamp_chars(&raw_summary, MAX_STORED_SUMMARY_CHARS);
    if new_summary.is_empty() {
        return;
    }

    let cas_res: Result<bool, AppError> = async {
        let mut tx = begin_tenant_tx(&state.db, ctx).await?;
        let updated = conversation_repo::update_summary_if_cursor_matches(
            &mut tx,
            ctx.tenant_id(),
            ctx.user_id(),
            snapshot.conversation_id,
            snapshot.summary_up_to_seq,
            &new_summary,
            post_turn.evicted_up_to_seq,
        )
        .await?;
        tx.commit().await?;
        Ok(updated)
    }
    .await;

    if let Err(err) = cas_res {
        tracing::warn!(
            target: "rag",
            tenant_id = %ctx.tenant_id(),
            conversation_id = %snapshot.conversation_id,
            request_id,
            error = %err,
            "failed to store cumulative conversation summary; retaining previous summary"
        );
    }
}

fn clamp_chars(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        s.chars().take(max_chars).collect()
    }
}
