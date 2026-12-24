//! RAG orchestration service: non-streaming [`ask`] and SSE streaming
//! [`ask_stream`] (Phase 6, design §12, ADR-009).
//!
//! ## Micro-scoped transaction discipline (design §7.3.1)
//! 1. Retrieval runs inside `search_service::search`, which commits and returns
//!    the PostgreSQL connection before any LLM network I/O begins.
//! 2. LLM completion / streaming executes with **zero** database connections held.
//! 3. Append-only `usage_records` persistence runs afterward in its own short
//!    `begin_tenant_tx` (best-effort: errors are logged structurally with safe
//!    numeric/ID fields and never break a completed user answer).
//!
//! No log line ever contains the user question, chunk content, prompt, or LLM answer.

use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
    time::{Duration, Instant},
};

use axum::response::sse::Event;
use common_auth::{Permission, TenantContext};
use common_database::begin_tenant_tx;
use common_errors::AppError;
use futures_util::{Stream, StreamExt};
use serde::Serialize;
use tokio::sync::{mpsc, OwnedSemaphorePermit};
use uuid::Uuid;

use crate::{
    ai::{LlmError, LlmProvider, LlmRequest, LlmStreamEvent, LlmTokenStream, LlmUsage},
    app_state::AppState,
    auth::request_context::RequestContext,
    domain::{
        audit::AuditRequestMeta,
        rag::{
            assemble_context, assess_grounding_risk, build_prompts_with_memory,
            build_verification_prompts, estimate_cost_usd, extract_verified_citations_detailed,
            format_cost_numeric, parse_verification_outcome, verify_claim_grounding,
            AssembledContext, ClaimVerificationReport, ContextChunk, RagOperation, RagOutcome,
            RagQuery, SourceCitation, VerificationOutcome, NO_CONTEXT_ANSWER, PROMPT_VERSION,
        },
        search::SearchQuery,
    },
    repositories::usage_repo::{self, NewUsageRecord},
    services::{
        audit_service, check_monthly_ai_quota_in_tx,
        conversation_service::{self, MemorySnapshot},
        search_service::{self, SearchMode, SearchOptions},
        stream_slots::TenantStreamPermit,
    },
};

const MAX_RETRY_BACKOFF: Duration = Duration::from_secs(2);
const DEFAULT_RETRY_BACKOFF: Duration = Duration::from_millis(250);

// ── Public DTOs ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize)]
pub struct RagUsageSummary {
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub embedding_tokens: u64,
    pub estimated_cost_usd: f64,
}

/// JSON response payload for `POST /tenants/{tenant_id}/rag/ask`.
#[derive(Debug, Clone, Serialize)]
pub struct RagAnswer {
    pub request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<Uuid>,
    pub model: String,
    pub prompt_version: &'static str,
    pub retrieval_mode: &'static str,
    pub answer: String,
    pub citations: Vec<SourceCitation>,
    pub usage: RagUsageSummary,
    pub finish_reason: String,
}

/// SSE event stream returned by [`ask_stream`]. Dropping this stream closes the
/// internal channel and signals the producer task to cancel the upstream LLM.
pub struct RagSseStream(mpsc::Receiver<Result<Event, Infallible>>);

impl Stream for RagSseStream {
    type Item = Result<Event, Infallible>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

// ── SSE Wire Payloads (design §12.6, ADR-009 R4) ──────────────────────────────

#[derive(Serialize)]
struct MessageStartPayload<'a> {
    request_id: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    conversation_id: Option<Uuid>,
    model: &'a str,
    prompt_version: &'static str,
    retrieval_mode: &'static str,
    /// Metadata-only preview of retrieved sources (zero chunk content) so UIs
    /// can render `[N]` hover cards while tokens stream.
    sources: Vec<SourceCitation>,
}

#[derive(Serialize)]
struct TokenPayload<'a> {
    text: &'a str,
}

#[derive(Serialize)]
struct MessageEndPayload<'a> {
    finish_reason: &'a str,
}

#[derive(Serialize)]
struct StreamErrorPayload<'a> {
    code: &'static str,
    message: &'static str,
    request_id: &'a str,
}

// ── Non-streaming RAG (`POST /rag/ask`) ───────────────────────────────────────

pub async fn ask(
    state: &AppState,
    ctx: &RequestContext,
    query: RagQuery,
    request_id: String,
) -> Result<RagAnswer, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let started = Instant::now();
    let cfg = &state.config.rag;
    let tenant_ctx: TenantContext = (**ctx).clone();
    let (memory_snapshot, quota_checked, retrieval_question) =
        prepare_retrieval_with_memory(state, ctx, &tenant_ctx, &query, &request_id).await?;

    // 1. Micro-scoped retrieval (commits & releases DB connection immediately).
    let (retrieval_mode, embedding_tokens, assembled) = retrieve_and_assemble(
        state,
        ctx,
        &retrieval_question,
        query.top_k,
        query.document_ids.as_deref(),
    )
    .await?;

    // 2. Zero-context short-circuit: never call the LLM when no chunks match.
    if assembled.sources.is_empty() {
        let duration_ms = started.elapsed().as_millis() as u64;
        let cost = estimate_cost_usd(0, 0, embedding_tokens, cfg);
        let usage = RagUsageSummary {
            input_tokens: 0,
            output_tokens: 0,
            embedding_tokens,
            estimated_cost_usd: cost,
        };
        record_usage_best_effort(
            state,
            &tenant_ctx,
            &UsageWrite {
                request_id: &request_id,
                operation: RagOperation::Ask,
                outcome: RagOutcome::NoContext,
                usage: &usage,
                duration_ms,
            },
        )
        .await;
        if let Some(ref snap) = memory_snapshot {
            conversation_service::persist_turn_and_maybe_summarize(
                state,
                &tenant_ctx,
                &request_id,
                snap,
                &query.question,
                NO_CONTEXT_ANSWER,
                &[],
                retrieval_mode,
                state.llm.model(),
                "no_context",
                &usage,
            )
            .await;
        }
        log_rag_completed(
            ctx.tenant_id(),
            &request_id,
            RagOperation::Ask,
            RagOutcome::NoContext,
            retrieval_mode,
            0,
            0,
            0,
            0,
            &usage,
            None,
            duration_ms,
        );
        return Ok(RagAnswer {
            request_id,
            conversation_id: query.conversation_id,
            model: state.llm.model().to_owned(),
            prompt_version: PROMPT_VERSION,
            retrieval_mode: retrieval_mode.as_str(),
            answer: NO_CONTEXT_ANSWER.to_owned(),
            citations: Vec::new(),
            usage,
            finish_reason: "no_context".into(),
        });
    }

    // 2b. Monthly AI token & USD quota gate (short read tx before LLM call).
    if !quota_checked {
        enforce_ai_quota(state, ctx, &request_id).await?;
    }

    // 3. Circuit breaker gate before external LLM call.
    if state.llm_breaker.is_open() {
        let duration_ms = started.elapsed().as_millis() as u64;
        let usage = zero_llm_usage(embedding_tokens, cfg);
        record_usage_best_effort(
            state,
            &tenant_ctx,
            &UsageWrite {
                request_id: &request_id,
                operation: RagOperation::Ask,
                outcome: RagOutcome::Failed,
                usage: &usage,
                duration_ms,
            },
        )
        .await;
        return Err(AppError::ExternalService("llm".into()));
    }

    // 4. Build prompt & call LLM (zero DB connections held; 1 retry on transient error).
    let (system_prompt, user_prompt) = build_prompts_with_memory(
        &query.question,
        &assembled,
        memory_snapshot.as_ref().map(|s| &s.assembled),
    );
    let llm_req = LlmRequest {
        system_prompt,
        user_prompt,
        max_output_tokens: cfg.max_output_tokens,
        temperature: cfg.temperature,
    };
    let timeout = Duration::from_secs(cfg.llm_timeout_secs);

    let completion = match complete_with_retry(state.llm.as_ref(), &llm_req, timeout).await {
        Ok(c) => {
            state.llm_breaker.record_success();
            c
        }
        Err(err) => {
            if is_breaker_failure(&err) {
                state.llm_breaker.record_failure();
            }
            let duration_ms = started.elapsed().as_millis() as u64;
            let usage = zero_llm_usage(embedding_tokens, cfg);
            record_usage_best_effort(
                state,
                &tenant_ctx,
                &UsageWrite {
                    request_id: &request_id,
                    operation: RagOperation::Ask,
                    outcome: RagOutcome::Failed,
                    usage: &usage,
                    duration_ms,
                },
            )
            .await;
            tracing::warn!(
                target: "rag",
                tenant_id = %ctx.tenant_id(),
                request_id = %request_id,
                error = %err,
                "rag non-streaming completion failed"
            );
            return Err(AppError::ExternalService("llm".into()));
        }
    };

    // 5. Verify citations against retrieved sources (never fabricate) and strip
    //    any out-of-range `[S#]` markers from the returned non-streaming answer.
    let mut extracted = extract_verified_citations_detailed(&completion.text, &assembled.sources);
    let mut claim_report = verify_claim_grounding(
        &query.question,
        &extracted.sanitized_answer,
        &assembled.sources,
    );
    let mut llm_usage = completion
        .usage
        .unwrap_or_else(|| estimate_fallback_usage(state, &llm_req, &completion.text));
    let mut finish_reason = completion.finish_reason;

    // 5b. Risk-triggered independent grounding verification & repair pass.
    maybe_verify_answer(
        state,
        ctx,
        &request_id,
        &query.question,
        &assembled,
        timeout,
        &mut extracted,
        &mut claim_report,
        &mut llm_usage,
        &mut finish_reason,
    )
    .await;

    record_citation_metrics(
        RagOperation::Ask,
        assembled.sources.len(),
        extracted.verified.len(),
        extracted.dropped_count,
        &claim_report,
    );
    if claim_report.uncited_numeric_claims > 0 || claim_report.unsupported_numeric_claims > 0 {
        tracing::warn!(
            target: "rag",
            tenant_id = %ctx.tenant_id(),
            request_id = %request_id,
            total_numeric_claims = claim_report.total_numeric_claims,
            uncited_numeric_claims = claim_report.uncited_numeric_claims,
            unsupported_numeric_claims = claim_report.unsupported_numeric_claims,
            "claim-level verification detected ungrounded or uncited numeric/contractual claims"
        );
    }
    let cost = estimate_cost_usd(
        llm_usage.input_tokens,
        llm_usage.output_tokens,
        embedding_tokens,
        cfg,
    );
    let usage = RagUsageSummary {
        input_tokens: llm_usage.input_tokens,
        output_tokens: llm_usage.output_tokens,
        embedding_tokens,
        estimated_cost_usd: cost,
    };
    let duration_ms = started.elapsed().as_millis() as u64;

    record_usage_best_effort(
        state,
        &tenant_ctx,
        &UsageWrite {
            request_id: &request_id,
            operation: RagOperation::Ask,
            outcome: RagOutcome::Succeeded,
            usage: &usage,
            duration_ms,
        },
    )
    .await;

    if let Some(ref snap) = memory_snapshot {
        if matches!(finish_reason.as_str(), "stop" | "length" | "no_context") {
            conversation_service::persist_turn_and_maybe_summarize(
                state,
                &tenant_ctx,
                &request_id,
                snap,
                &query.question,
                &extracted.sanitized_answer,
                &extracted.verified,
                retrieval_mode,
                state.llm.model(),
                &finish_reason,
                &usage,
            )
            .await;
        }
    }

    log_rag_completed(
        ctx.tenant_id(),
        &request_id,
        RagOperation::Ask,
        RagOutcome::Succeeded,
        retrieval_mode,
        assembled.sources.len(),
        assembled.context_tokens,
        extracted.verified.len(),
        extracted.dropped_count,
        &usage,
        None,
        duration_ms,
    );

    Ok(RagAnswer {
        request_id,
        conversation_id: query.conversation_id,
        model: state.llm.model().to_owned(),
        prompt_version: PROMPT_VERSION,
        retrieval_mode: retrieval_mode.as_str(),
        answer: extracted.sanitized_answer,
        citations: extracted.verified,
        usage,
        finish_reason,
    })
}

/// Runs the risk-triggered independent grounding verification & repair pass when
/// enabled and deterministic risk signals fire; fails open to the original draft.
#[allow(clippy::too_many_arguments)]
async fn maybe_verify_answer(
    state: &AppState,
    ctx: &RequestContext,
    request_id: &str,
    question: &str,
    assembled: &AssembledContext,
    timeout: Duration,
    extracted: &mut crate::domain::rag::CitationExtraction,
    claim_report: &mut ClaimVerificationReport,
    llm_usage: &mut crate::ai::llm::LlmUsage,
    finish_reason: &mut String,
) {
    let cfg = &state.config.rag;
    if !cfg.verification_enabled || state.llm_breaker.is_open() {
        return;
    }
    let risk = assess_grounding_risk(
        question,
        &extracted.sanitized_answer,
        &assembled.sources,
        &extracted.verified,
        claim_report,
    );
    if !risk.needs_verification {
        return;
    }

    let (v_sys, v_user) = build_verification_prompts(
        question,
        &extracted.sanitized_answer,
        assembled,
        &risk,
        claim_report,
    );
    let verify_req = LlmRequest {
        system_prompt: v_sys,
        user_prompt: v_user,
        max_output_tokens: cfg.max_output_tokens,
        temperature: cfg.temperature.map(|t| t.min(0.1)),
    };
    let v_comp = match complete_with_retry(state.llm.as_ref(), &verify_req, timeout).await {
        Ok(c) => {
            state.llm_breaker.record_success();
            c
        }
        Err(err) => {
            if is_breaker_failure(&err) {
                state.llm_breaker.record_failure();
            }
            metrics::counter!("rag_grounding_verification_total", "outcome" => "failed_open")
                .increment(1);
            tracing::warn!(
                target: "rag",
                tenant_id = %ctx.tenant_id(),
                request_id = %request_id,
                error = %err,
                "grounding verification pass failed; returning original draft"
            );
            return;
        }
    };

    let v_usage = v_comp
        .usage
        .unwrap_or_else(|| estimate_fallback_usage(state, &verify_req, &v_comp.text));
    llm_usage.input_tokens = llm_usage.input_tokens.saturating_add(v_usage.input_tokens);
    llm_usage.output_tokens = llm_usage
        .output_tokens
        .saturating_add(v_usage.output_tokens);

    match parse_verification_outcome(&v_comp.text) {
        VerificationOutcome::Verified => {
            metrics::counter!("rag_grounding_verification_total", "outcome" => "verified")
                .increment(1);
        }
        VerificationOutcome::Revised(revised_text) if !revised_text.is_empty() => {
            let rev_extracted =
                extract_verified_citations_detailed(&revised_text, &assembled.sources);
            let keeps_grounding =
                extracted.verified.is_empty() || !rev_extracted.verified.is_empty();
            if keeps_grounding {
                *claim_report = verify_claim_grounding(
                    question,
                    &rev_extracted.sanitized_answer,
                    &assembled.sources,
                );
                *extracted = rev_extracted;
                *finish_reason = v_comp.finish_reason;
                metrics::counter!("rag_grounding_verification_total", "outcome" => "revised")
                    .increment(1);
                tracing::info!(
                    target: "rag",
                    tenant_id = %ctx.tenant_id(),
                    request_id = %request_id,
                    reasons = ?risk.reasons,
                    "grounding verifier revised draft answer"
                );
            } else {
                metrics::counter!(
                    "rag_grounding_verification_total",
                    "outcome" => "rejected_uncited"
                )
                .increment(1);
            }
        }
        VerificationOutcome::Revised(_) => {
            metrics::counter!("rag_grounding_verification_total", "outcome" => "failed_open")
                .increment(1);
        }
    }
}

// ── Streaming RAG (`POST /rag/ask/stream`) ────────────────────────────────────

pub async fn ask_stream(
    state: &AppState,
    ctx: &RequestContext,
    query: RagQuery,
    request_id: String,
) -> Result<RagSseStream, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let started = Instant::now();

    // 1. Bound concurrent active SSE streams: per-tenant cap FIRST, then global cap (ADR-009 R5, ADR-010 H2).
    let tenant_permit = state
        .tenant_stream_slots
        .try_acquire(ctx.tenant_id(), ctx.plan)
        .ok_or_else(|| {
            metrics::counter!(
                "rate_limit_rejections_total",
                "class" => "rag_stream",
                "outcome" => "sse_tenant",
            )
            .increment(1);
            AppError::TooManyRequests {
                retry_after_secs: 5,
            }
        })?;
    let permit = state
        .rag_stream_slots
        .clone()
        .try_acquire_owned()
        .map_err(|_| {
            metrics::counter!(
                "rate_limit_rejections_total",
                "class" => "rag_stream",
                "outcome" => "sse_global",
            )
            .increment(1);
            AppError::TooManyRequests {
                retry_after_secs: 5,
            }
        })?;
    metrics::gauge!("rag_active_streams").set(state.tenant_stream_slots.total_active() as f64);

    // 2. Load bounded conversation memory & condense follow-ups BEFORE HTTP 200 SSE headers.
    let tenant_ctx: TenantContext = (**ctx).clone();
    let (memory_snapshot, quota_checked, retrieval_question) =
        prepare_retrieval_with_memory(state, ctx, &tenant_ctx, &query, &request_id).await?;

    // 2b. Micro-scoped retrieval BEFORE starting HTTP 200 SSE headers so DB/auth
    //     errors return proper HTTP error status codes.
    let (retrieval_mode, embedding_tokens, assembled) = retrieve_and_assemble(
        state,
        ctx,
        &retrieval_question,
        query.top_k,
        query.document_ids.as_deref(),
    )
    .await?;

    // 3. Enforce monthly AI quota and circuit breaker pre-stream (HTTP 429 / 503
    //    JSON envelope before HTTP 200 SSE headers are sent; `no_context` still
    //    short-circuits with 0 LLM tokens).
    if !quota_checked && !assembled.sources.is_empty() {
        enforce_ai_quota(state, ctx, &request_id).await?;
    }
    if !assembled.sources.is_empty() && state.llm_breaker.is_open() {
        let duration_ms = started.elapsed().as_millis() as u64;
        let usage = zero_llm_usage(embedding_tokens, &state.config.rag);
        record_usage_best_effort(
            state,
            &tenant_ctx,
            &UsageWrite {
                request_id: &request_id,
                operation: RagOperation::Stream,
                outcome: RagOutcome::Failed,
                usage: &usage,
                duration_ms,
            },
        )
        .await;
        return Err(AppError::ExternalService("llm".into()));
    }

    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(32);
    let state_owned = state.clone();
    tokio::spawn(run_stream_producer(StreamProducerArgs {
        state: state_owned,
        tenant_ctx,
        query,
        memory_snapshot,
        request_id,
        retrieval_mode,
        embedding_tokens,
        assembled,
        started,
        _tenant_permit: tenant_permit,
        _permit: permit,
        tx,
    }));

    Ok(RagSseStream(rx))
}

struct StreamProducerArgs {
    state: AppState,
    tenant_ctx: TenantContext,
    query: RagQuery,
    memory_snapshot: Option<MemorySnapshot>,
    request_id: String,
    retrieval_mode: SearchMode,
    embedding_tokens: u64,
    assembled: AssembledContext,
    started: Instant,
    _tenant_permit: TenantStreamPermit,
    _permit: OwnedSemaphorePermit,
    tx: mpsc::Sender<Result<Event, Infallible>>,
}

async fn run_stream_producer(args: StreamProducerArgs) {
    let StreamProducerArgs {
        state,
        tenant_ctx,
        query,
        memory_snapshot,
        request_id,
        retrieval_mode,
        embedding_tokens,
        assembled,
        started,
        _tenant_permit,
        _permit,
        tx,
    } = args;
    let cfg = &state.config.rag;
    let model = state.llm.model().to_owned();

    // 1. Emit `message_start` with metadata-only `sources` preview (ADR-009 R4).
    let start_ev = sse_json(
        "message_start",
        &MessageStartPayload {
            request_id: &request_id,
            conversation_id: query.conversation_id,
            model: &model,
            prompt_version: PROMPT_VERSION,
            retrieval_mode: retrieval_mode.as_str(),
            sources: assembled.sources_preview(),
        },
    );
    if tx.send(Ok(start_ev)).await.is_err() {
        return;
    }

    // 2. Zero-context short-circuit.
    if assembled.sources.is_empty() {
        let usage = zero_llm_usage(embedding_tokens, cfg);
        let _ = tx
            .send(Ok(sse_json(
                "token",
                &TokenPayload {
                    text: NO_CONTEXT_ANSWER,
                },
            )))
            .await;
        let _ = tx.send(Ok(sse_json("usage", &usage))).await;
        let _ = tx
            .send(Ok(sse_json(
                "message_end",
                &MessageEndPayload {
                    finish_reason: "no_context",
                },
            )))
            .await;

        let duration_ms = started.elapsed().as_millis() as u64;
        record_usage_best_effort(
            &state,
            &tenant_ctx,
            &UsageWrite {
                request_id: &request_id,
                operation: RagOperation::Stream,
                outcome: RagOutcome::NoContext,
                usage: &usage,
                duration_ms,
            },
        )
        .await;
        if let Some(ref snap) = memory_snapshot {
            conversation_service::persist_turn_and_maybe_summarize(
                &state,
                &tenant_ctx,
                &request_id,
                snap,
                &query.question,
                NO_CONTEXT_ANSWER,
                &[],
                retrieval_mode,
                &model,
                "no_context",
                &usage,
            )
            .await;
        }
        log_rag_completed(
            tenant_ctx.tenant_id(),
            &request_id,
            RagOperation::Stream,
            RagOutcome::NoContext,
            retrieval_mode,
            0,
            0,
            0,
            0,
            &usage,
            None,
            duration_ms,
        );
        return;
    }

    // 3. Build prompts & open upstream LLM stream (with 1 pre-stream retry).
    let (system_prompt, user_prompt) = build_prompts_with_memory(
        &query.question,
        &assembled,
        memory_snapshot.as_ref().map(|s| &s.assembled),
    );
    let llm_req = LlmRequest {
        system_prompt,
        user_prompt,
        max_output_tokens: cfg.max_output_tokens,
        temperature: cfg.temperature,
    };

    let ttft_timeout = Duration::from_secs(cfg.stream_ttft_timeout_secs);
    let idle_timeout = Duration::from_secs(cfg.stream_idle_timeout_secs);
    let max_deadline =
        tokio::time::Instant::now() + Duration::from_secs(cfg.stream_max_duration_secs);

    let open_result = tokio::select! {
        biased;
        _ = tx.closed() => {
            finish_cancelled(&state, &tenant_ctx, &request_id, retrieval_mode, &assembled, &llm_req, "", embedding_tokens, None, started).await;
            return;
        }
        _ = state.shutdown_token.cancelled() => {
            let _ = tx
                .send(Ok(sse_json(
                    "message_end",
                    &MessageEndPayload {
                        finish_reason: "shutdown",
                    },
                )))
                .await;
            finish_cancelled(&state, &tenant_ctx, &request_id, retrieval_mode, &assembled, &llm_req, "", embedding_tokens, None, started).await;
            return;
        }
        res = open_stream_with_retry(state.llm.as_ref(), &llm_req, ttft_timeout) => res,
    };

    let mut upstream = match open_result {
        Ok(s) => s,
        Err(err) => {
            if is_breaker_failure(&err) {
                state.llm_breaker.record_failure();
            }
            emit_stream_error(
                &state,
                &tenant_ctx,
                &tx,
                &request_id,
                retrieval_mode,
                &assembled,
                embedding_tokens,
                started,
                &err.to_string(),
            )
            .await;
            return;
        }
    };

    // 4. Stream tokens while enforcing TTFT, idle, max-duration, and disconnect.
    let mut accumulated = String::new();
    let mut provider_usage: Option<LlmUsage> = None;
    let mut finish_reason = String::from("stop");
    let mut ttft_ms: Option<u64> = None;
    let mut got_first_event = false;

    loop {
        let step_timeout = if got_first_event {
            idle_timeout
        } else {
            ttft_timeout
        };
        let now = tokio::time::Instant::now();
        if now >= max_deadline {
            drop(upstream);
            state.llm_breaker.record_failure();
            emit_stream_error(
                &state,
                &tenant_ctx,
                &tx,
                &request_id,
                retrieval_mode,
                &assembled,
                embedding_tokens,
                started,
                "stream max duration exceeded",
            )
            .await;
            return;
        }
        let budget = step_timeout.min(max_deadline - now);

        let next_item = tokio::select! {
            biased;
            _ = tx.closed() => {
                // Client disconnected: drop upstream immediately to cancel HTTP stream.
                drop(upstream);
                finish_cancelled(
                    &state,
                    &tenant_ctx,
                    &request_id,
                    retrieval_mode,
                    &assembled,
                    &llm_req,
                    &accumulated,
                    embedding_tokens,
                    ttft_ms,
                    started,
                )
                .await;
                return;
            }
            _ = state.shutdown_token.cancelled() => {
                // Server grace deadline expired: drop upstream and send clean terminal SSE frame.
                drop(upstream);
                let _ = tx
                    .send(Ok(sse_json(
                        "message_end",
                        &MessageEndPayload {
                            finish_reason: "shutdown",
                        },
                    )))
                    .await;
                finish_cancelled(
                    &state,
                    &tenant_ctx,
                    &request_id,
                    retrieval_mode,
                    &assembled,
                    &llm_req,
                    &accumulated,
                    embedding_tokens,
                    ttft_ms,
                    started,
                )
                .await;
                return;
            }
            item = tokio::time::timeout(budget, upstream.next()) => item,
        };

        match next_item {
            Err(_) => {
                drop(upstream);
                state.llm_breaker.record_failure();
                emit_stream_error(
                    &state,
                    &tenant_ctx,
                    &tx,
                    &request_id,
                    retrieval_mode,
                    &assembled,
                    embedding_tokens,
                    started,
                    "upstream stream timed out",
                )
                .await;
                return;
            }
            Ok(None) => break,
            Ok(Some(Err(err))) => {
                drop(upstream);
                if is_breaker_failure(&err) {
                    state.llm_breaker.record_failure();
                }
                emit_stream_error(
                    &state,
                    &tenant_ctx,
                    &tx,
                    &request_id,
                    retrieval_mode,
                    &assembled,
                    embedding_tokens,
                    started,
                    &err.to_string(),
                )
                .await;
                return;
            }
            Ok(Some(Ok(LlmStreamEvent::Delta(text)))) => {
                if !got_first_event {
                    got_first_event = true;
                    let ttft = started.elapsed();
                    ttft_ms = Some(ttft.as_millis() as u64);
                    metrics::histogram!(
                        "ai_llm_ttft_seconds",
                        "provider" => state.llm.provider_name().to_owned(),
                        "model" => model.clone(),
                    )
                    .record(ttft.as_secs_f64());
                }
                accumulated.push_str(&text);
                let ev = sse_json("token", &TokenPayload { text: &text });
                if tx.send(Ok(ev)).await.is_err() {
                    drop(upstream);
                    finish_cancelled(
                        &state,
                        &tenant_ctx,
                        &request_id,
                        retrieval_mode,
                        &assembled,
                        &llm_req,
                        &accumulated,
                        embedding_tokens,
                        ttft_ms,
                        started,
                    )
                    .await;
                    return;
                }
            }
            Ok(Some(Ok(LlmStreamEvent::Usage(u)))) => {
                got_first_event = true;
                provider_usage = Some(u);
            }
            Ok(Some(Ok(LlmStreamEvent::Done { finish_reason: r }))) => {
                finish_reason = r;
                break;
            }
        }
    }

    // 5. Stream succeeded: emit verified citations, usage, and message_end.
    state.llm_breaker.record_success();
    let extracted = extract_verified_citations_detailed(&accumulated, &assembled.sources);
    let claim_report = verify_claim_grounding(
        &query.question,
        &extracted.sanitized_answer,
        &assembled.sources,
    );
    record_citation_metrics(
        RagOperation::Stream,
        assembled.sources.len(),
        extracted.verified.len(),
        extracted.dropped_count,
        &claim_report,
    );
    if claim_report.uncited_numeric_claims > 0 || claim_report.unsupported_numeric_claims > 0 {
        tracing::warn!(
            target: "rag",
            tenant_id = %tenant_ctx.tenant_id(),
            request_id = %request_id,
            total_numeric_claims = claim_report.total_numeric_claims,
            uncited_numeric_claims = claim_report.uncited_numeric_claims,
            unsupported_numeric_claims = claim_report.unsupported_numeric_claims,
            "claim-level verification detected ungrounded or uncited numeric/contractual claims"
        );
    }
    for citation in &extracted.verified {
        if tx.send(Ok(sse_json("citation", citation))).await.is_err() {
            finish_cancelled(
                &state,
                &tenant_ctx,
                &request_id,
                retrieval_mode,
                &assembled,
                &llm_req,
                &accumulated,
                embedding_tokens,
                ttft_ms,
                started,
            )
            .await;
            return;
        }
    }

    let llm_usage =
        provider_usage.unwrap_or_else(|| estimate_fallback_usage(&state, &llm_req, &accumulated));
    let cost = estimate_cost_usd(
        llm_usage.input_tokens,
        llm_usage.output_tokens,
        embedding_tokens,
        cfg,
    );
    let usage = RagUsageSummary {
        input_tokens: llm_usage.input_tokens,
        output_tokens: llm_usage.output_tokens,
        embedding_tokens,
        estimated_cost_usd: cost,
    };

    let _ = tx.send(Ok(sse_json("usage", &usage))).await;
    let _ = tx
        .send(Ok(sse_json(
            "message_end",
            &MessageEndPayload {
                finish_reason: &finish_reason,
            },
        )))
        .await;

    let duration_ms = started.elapsed().as_millis() as u64;
    record_usage_best_effort(
        &state,
        &tenant_ctx,
        &UsageWrite {
            request_id: &request_id,
            operation: RagOperation::Stream,
            outcome: RagOutcome::Succeeded,
            usage: &usage,
            duration_ms,
        },
    )
    .await;

    if let Some(ref snap) = memory_snapshot {
        if matches!(finish_reason.as_str(), "stop" | "length" | "no_context") {
            conversation_service::persist_turn_and_maybe_summarize(
                &state,
                &tenant_ctx,
                &request_id,
                snap,
                &query.question,
                &extracted.sanitized_answer,
                &extracted.verified,
                retrieval_mode,
                &model,
                &finish_reason,
                &usage,
            )
            .await;
        }
    }

    log_rag_completed(
        tenant_ctx.tenant_id(),
        &request_id,
        RagOperation::Stream,
        RagOutcome::Succeeded,
        retrieval_mode,
        assembled.sources.len(),
        assembled.context_tokens,
        extracted.verified.len(),
        extracted.dropped_count,
        &usage,
        ttft_ms,
        duration_ms,
    );
}

// ── Shared helpers ────────────────────────────────────────────────────────────

/// Loads bounded conversation memory (returning 404 before any retrieval/SSE
/// headers if missing or foreign), enforces quota when prior turns trigger
/// follow-up condensation, and returns `(memory_snapshot, quota_checked, retrieval_query)`.
async fn prepare_retrieval_with_memory(
    state: &AppState,
    ctx: &RequestContext,
    tenant_ctx: &TenantContext,
    query: &RagQuery,
    request_id: &str,
) -> Result<(Option<MemorySnapshot>, bool, String), AppError> {
    let memory_snapshot = match query.conversation_id {
        Some(conv_id) => {
            Some(conversation_service::load_memory_snapshot(state, ctx, conv_id).await?)
        }
        None => None,
    };
    match memory_snapshot.as_ref() {
        Some(snap) if !snap.assembled.is_empty() => {
            enforce_ai_quota(state, ctx, request_id).await?;
            let condensed = conversation_service::condense_followup_query(
                state,
                tenant_ctx,
                request_id,
                &snap.assembled,
                &query.question,
            )
            .await;
            Ok((memory_snapshot, true, condensed))
        }
        _ => Ok((memory_snapshot, false, query.question.clone())),
    }
}

/// Checks the tenant's current UTC calendar-month AI token & USD quotas in a
/// short read-only transaction (commits before any LLM I/O).
async fn enforce_ai_quota(
    state: &AppState,
    ctx: &RequestContext,
    request_id: &str,
) -> Result<(), AppError> {
    let acquire_started = Instant::now();
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    metrics::histogram!("db_pool_acquire_duration_seconds", "operation" => "rag_quota")
        .record(acquire_started.elapsed().as_secs_f64());
    let decision =
        check_monthly_ai_quota_in_tx(&mut tx, ctx.tenant_id(), ctx.plan, &state.config.quota)
            .await?;
    tx.commit().await?;

    if let Err((kind, message)) = decision {
        let meta = AuditRequestMeta {
            request_id: Some(request_id.to_owned()),
            source_ip: None,
        };
        audit_service::record_quota_exceeded_best_effort(state, ctx, kind, ctx.plan, &meta).await;
        return Err(AppError::QuotaExceeded(message));
    }
    Ok(())
}

async fn retrieve_and_assemble(
    state: &AppState,
    ctx: &RequestContext,
    search_text: &str,
    top_k: usize,
    document_ids: Option<&[Uuid]>,
) -> Result<(SearchMode, u64, AssembledContext), AppError> {
    let search_q = SearchQuery {
        text: search_text.to_owned(),
        limit: top_k,
        document_ids: document_ids.map(<[Uuid]>::to_vec),
    };
    let outcome = search_service::search_with_options(
        state,
        ctx,
        search_q,
        SearchOptions {
            include_snippets: false,
        },
    )
    .await?;
    let chunks: Vec<ContextChunk> = outcome
        .hits
        .into_iter()
        .map(|h| ContextChunk {
            chunk_id: h.chunk_id,
            document_id: h.document_id,
            chunk_index: h.chunk_index,
            document_title: h.document_title,
            content: h.content,
            page_start: h.page_start,
            page_end: h.page_end,
            heading: h.heading,
            heading_path: h.heading_path,
            element_type: h.element_type,
            source_type: h.source_type,
            embedding_version: h.embedding_version,
        })
        .collect();
    let assembled = assemble_context(
        &chunks,
        state.config.rag.max_context_tokens,
        state.rag_tokenizer.as_ref(),
    );
    Ok((
        outcome.mode,
        outcome.embedding_tokens.unwrap_or(0),
        assembled,
    ))
}

/// Calls `llm.complete` with at most 1 retry on `LlmError::Transient` within
/// the total `timeout` budget.
pub(crate) async fn complete_with_retry(
    llm: &dyn LlmProvider,
    req: &LlmRequest,
    timeout: Duration,
) -> Result<crate::ai::LlmCompletion, LlmError> {
    let deadline = tokio::time::Instant::now() + timeout;
    for attempt in 0..2 {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(LlmError::Transient {
                reason: "llm request timed out".into(),
                retry_after: None,
            });
        }
        match tokio::time::timeout(remaining, llm.complete(req)).await {
            Ok(Ok(done)) => return Ok(done),
            Ok(Err(LlmError::Transient { retry_after, .. })) if attempt == 0 => {
                let wait = retry_after
                    .unwrap_or(DEFAULT_RETRY_BACKOFF)
                    .min(MAX_RETRY_BACKOFF);
                let left = deadline.saturating_duration_since(tokio::time::Instant::now());
                if wait >= left {
                    return Err(LlmError::Transient {
                        reason: "llm request timed out before retry".into(),
                        retry_after: None,
                    });
                }
                tokio::time::sleep(wait).await;
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                return Err(LlmError::Transient {
                    reason: "llm request timed out".into(),
                    retry_after: None,
                });
            }
        }
    }
    unreachable!("loop always returns within 2 attempts")
}

/// Opens `llm.stream` with at most 1 pre-stream retry on `LlmError::Transient`.
async fn open_stream_with_retry(
    llm: &dyn LlmProvider,
    req: &LlmRequest,
    ttft_timeout: Duration,
) -> Result<LlmTokenStream, LlmError> {
    let deadline = tokio::time::Instant::now() + ttft_timeout;
    for attempt in 0..2 {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Err(LlmError::Transient {
                reason: "llm stream open timed out".into(),
                retry_after: None,
            });
        }
        match tokio::time::timeout(remaining, llm.stream(req)).await {
            Ok(Ok(stream)) => return Ok(stream),
            Ok(Err(LlmError::Transient { retry_after, .. })) if attempt == 0 => {
                let wait = retry_after
                    .unwrap_or(DEFAULT_RETRY_BACKOFF)
                    .min(MAX_RETRY_BACKOFF);
                let left = deadline.saturating_duration_since(tokio::time::Instant::now());
                if wait >= left {
                    return Err(LlmError::Transient {
                        reason: "llm stream open timed out before retry".into(),
                        retry_after: None,
                    });
                }
                tokio::time::sleep(wait).await;
            }
            Ok(Err(e)) => return Err(e),
            Err(_) => {
                return Err(LlmError::Transient {
                    reason: "llm stream open timed out".into(),
                    retry_after: None,
                });
            }
        }
    }
    unreachable!("loop always returns within 2 attempts")
}

pub(crate) fn is_breaker_failure(err: &LlmError) -> bool {
    matches!(err, LlmError::Transient { .. })
}

fn zero_llm_usage(embedding_tokens: u64, cfg: &common_config::RagConfig) -> RagUsageSummary {
    RagUsageSummary {
        input_tokens: 0,
        output_tokens: 0,
        embedding_tokens,
        estimated_cost_usd: estimate_cost_usd(0, 0, embedding_tokens, cfg),
    }
}

pub(crate) fn estimate_fallback_usage(
    state: &AppState,
    req: &LlmRequest,
    output_text: &str,
) -> LlmUsage {
    let bpe = state.rag_tokenizer.as_ref();
    let input_tokens = (bpe.encode_ordinary(&req.system_prompt).len()
        + bpe.encode_ordinary(&req.user_prompt).len()) as u64;
    let output_tokens = bpe.encode_ordinary(output_text).len() as u64;
    LlmUsage {
        input_tokens,
        output_tokens,
    }
}

fn sse_json<T: Serialize>(event_name: &str, payload: &T) -> Event {
    let json = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    Event::default().event(event_name).data(json)
}

#[allow(clippy::too_many_arguments)]
async fn emit_stream_error(
    state: &AppState,
    tenant_ctx: &TenantContext,
    tx: &mpsc::Sender<Result<Event, Infallible>>,
    request_id: &str,
    retrieval_mode: SearchMode,
    assembled: &AssembledContext,
    embedding_tokens: u64,
    started: Instant,
    internal_reason: &str,
) {
    tracing::warn!(
        target: "rag",
        tenant_id = %tenant_ctx.tenant_id(),
        request_id,
        reason = internal_reason,
        "rag stream failed"
    );
    let _ = tx
        .send(Ok(sse_json(
            "error",
            &StreamErrorPayload {
                code: "LLM_UNAVAILABLE",
                message: "The AI provider is temporarily unavailable.",
                request_id,
            },
        )))
        .await;
    let _ = tx
        .send(Ok(sse_json(
            "message_end",
            &MessageEndPayload {
                finish_reason: "error",
            },
        )))
        .await;

    let duration_ms = started.elapsed().as_millis() as u64;
    let usage = zero_llm_usage(embedding_tokens, &state.config.rag);
    record_usage_best_effort(
        state,
        tenant_ctx,
        &UsageWrite {
            request_id,
            operation: RagOperation::Stream,
            outcome: RagOutcome::Failed,
            usage: &usage,
            duration_ms,
        },
    )
    .await;
    log_rag_completed(
        tenant_ctx.tenant_id(),
        request_id,
        RagOperation::Stream,
        RagOutcome::Failed,
        retrieval_mode,
        assembled.sources.len(),
        assembled.context_tokens,
        0,
        0,
        &usage,
        None,
        duration_ms,
    );
}

#[allow(clippy::too_many_arguments)]
async fn finish_cancelled(
    state: &AppState,
    tenant_ctx: &TenantContext,
    request_id: &str,
    retrieval_mode: SearchMode,
    assembled: &AssembledContext,
    llm_req: &LlmRequest,
    accumulated: &str,
    embedding_tokens: u64,
    ttft_ms: Option<u64>,
    started: Instant,
) {
    let llm_usage = estimate_fallback_usage(state, llm_req, accumulated);
    let cost = estimate_cost_usd(
        llm_usage.input_tokens,
        llm_usage.output_tokens,
        embedding_tokens,
        &state.config.rag,
    );
    let usage = RagUsageSummary {
        input_tokens: llm_usage.input_tokens,
        output_tokens: llm_usage.output_tokens,
        embedding_tokens,
        estimated_cost_usd: cost,
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    record_usage_best_effort(
        state,
        tenant_ctx,
        &UsageWrite {
            request_id,
            operation: RagOperation::Stream,
            outcome: RagOutcome::Cancelled,
            usage: &usage,
            duration_ms,
        },
    )
    .await;
    log_rag_completed(
        tenant_ctx.tenant_id(),
        request_id,
        RagOperation::Stream,
        RagOutcome::Cancelled,
        retrieval_mode,
        assembled.sources.len(),
        assembled.context_tokens,
        0,
        0,
        &usage,
        ttft_ms,
        duration_ms,
    );
}

pub(crate) struct UsageWrite<'a> {
    pub request_id: &'a str,
    pub operation: RagOperation,
    pub outcome: RagOutcome,
    pub usage: &'a RagUsageSummary,
    pub duration_ms: u64,
}

/// Persists one append-only `usage_records` row in its own micro-scoped
/// `begin_tenant_tx`. On failure, emits a structured `error!` log with safe
/// numeric/ID fields only (ADR-009 R6, T1 mitigation) so usage remains
/// alertable/recoverable without breaking a completed user response.
pub(crate) async fn record_usage_best_effort(
    state: &AppState,
    ctx: &TenantContext,
    w: &UsageWrite<'_>,
) {
    let provider = state.llm.provider_name().to_owned();
    let model = state.llm.model().to_owned();
    let op = w.operation.as_str();
    let outcome = w.outcome.as_str();
    let duration_secs = w.duration_ms as f64 / 1000.0;

    metrics::counter!(
        "ai_llm_requests_total",
        "provider" => provider.clone(),
        "model" => model.clone(),
        "operation" => op,
        "outcome" => outcome,
    )
    .increment(1);
    metrics::histogram!(
        "ai_llm_duration_seconds",
        "provider" => provider.clone(),
        "model" => model.clone(),
        "operation" => op,
    )
    .record(duration_secs);
    if w.operation == RagOperation::Stream {
        metrics::histogram!("rag_stream_duration_seconds", "outcome" => outcome)
            .record(duration_secs);
    }
    if w.usage.input_tokens > 0 {
        metrics::counter!(
            "ai_tokens_total",
            "provider" => provider.clone(),
            "model" => model.clone(),
            "direction" => "input",
        )
        .increment(w.usage.input_tokens);
    }
    if w.usage.output_tokens > 0 {
        metrics::counter!(
            "ai_tokens_total",
            "provider" => provider.clone(),
            "model" => model.clone(),
            "direction" => "output",
        )
        .increment(w.usage.output_tokens);
    }
    if w.usage.embedding_tokens > 0 {
        metrics::counter!(
            "ai_tokens_total",
            "provider" => provider.clone(),
            "model" => model.clone(),
            "direction" => "embedding",
        )
        .increment(w.usage.embedding_tokens);
    }
    if w.usage.estimated_cost_usd > 0.0 {
        metrics::gauge!(
            "ai_estimated_cost_usd_total",
            "provider" => provider,
            "model" => model,
        )
        .increment(w.usage.estimated_cost_usd);
    }

    let cost_str = format_cost_numeric(w.usage.estimated_cost_usd);
    let rec = NewUsageRecord {
        tenant_id: ctx.tenant_id(),
        actor_user_id: Some(ctx.user_id()),
        request_id: w.request_id,
        operation: w.operation,
        provider: state.llm.provider_name(),
        model: state.llm.model(),
        prompt_version: PROMPT_VERSION,
        outcome: w.outcome,
        input_tokens: i32::try_from(w.usage.input_tokens).unwrap_or(i32::MAX),
        output_tokens: i32::try_from(w.usage.output_tokens).unwrap_or(i32::MAX),
        embedding_tokens: i32::try_from(w.usage.embedding_tokens).unwrap_or(i32::MAX),
        estimated_cost_usd: &cost_str,
        duration_ms: i32::try_from(w.duration_ms).unwrap_or(i32::MAX),
    };

    let result: Result<(), AppError> = async {
        let acquire_started = Instant::now();
        let mut tx = begin_tenant_tx(&state.db, ctx).await?;
        metrics::histogram!("db_pool_acquire_duration_seconds", "operation" => "usage_write")
            .record(acquire_started.elapsed().as_secs_f64());
        usage_repo::insert(&mut tx, &rec).await?;
        tx.commit().await?;
        Ok(())
    }
    .await;

    if let Err(e) = result {
        tracing::error!(
            target: "usage",
            tenant_id = %ctx.tenant_id(),
            actor_user_id = %ctx.user_id(),
            request_id = w.request_id,
            operation = w.operation.as_str(),
            provider = state.llm.provider_name(),
            model = state.llm.model(),
            prompt_version = PROMPT_VERSION,
            outcome = w.outcome.as_str(),
            input_tokens = w.usage.input_tokens,
            output_tokens = w.usage.output_tokens,
            embedding_tokens = w.usage.embedding_tokens,
            estimated_cost_usd = w.usage.estimated_cost_usd,
            duration_ms = w.duration_ms,
            error = %e,
            "failed to persist usage_records row"
        );
    }
}

fn record_citation_metrics(
    operation: RagOperation,
    source_count: usize,
    verified_count: usize,
    dropped_count: usize,
    claim_report: &ClaimVerificationReport,
) {
    let op = operation.as_str();
    if verified_count > 0 {
        metrics::counter!("rag_citations_verified_total", "operation" => op)
            .increment(verified_count as u64);
    }
    if dropped_count > 0 {
        metrics::counter!("rag_citations_dropped_total", "operation" => op)
            .increment(dropped_count as u64);
    }
    if source_count > 0 && verified_count == 0 {
        metrics::counter!("rag_uncited_answers_total", "operation" => op).increment(1);
    }
    if claim_report.uncited_numeric_claims > 0 {
        metrics::counter!("rag_claim_verification_uncited_total", "operation" => op)
            .increment(claim_report.uncited_numeric_claims as u64);
    }
    if claim_report.unsupported_numeric_claims > 0 {
        metrics::counter!("rag_claim_verification_unsupported_total", "operation" => op)
            .increment(claim_report.unsupported_numeric_claims as u64);
    }
}

#[allow(clippy::too_many_arguments)]
fn log_rag_completed(
    tenant_id: Uuid,
    request_id: &str,
    operation: RagOperation,
    outcome: RagOutcome,
    retrieval_mode: SearchMode,
    source_count: usize,
    context_tokens: usize,
    verified_citations: usize,
    dropped_citations: usize,
    usage: &RagUsageSummary,
    ttft_ms: Option<u64>,
    total_ms: u64,
) {
    tracing::info!(
        target: "rag",
        %tenant_id,
        request_id,
        operation = operation.as_str(),
        outcome = outcome.as_str(),
        prompt_version = PROMPT_VERSION,
        retrieval_mode = retrieval_mode.as_str(),
        source_count,
        context_tokens,
        verified_citations,
        dropped_citations,
        input_tokens = usage.input_tokens,
        output_tokens = usage.output_tokens,
        embedding_tokens = usage.embedding_tokens,
        estimated_cost_usd = usage.estimated_cost_usd,
        ttft_ms,
        total_ms,
        "rag request completed"
    );
}
