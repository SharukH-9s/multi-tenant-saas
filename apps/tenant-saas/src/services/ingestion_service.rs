//! The ingestion pipeline: claim, download, parse, chunk, embed, and persist.
//!
//! Follows the micro-scoped transaction pattern (plan §7.3.1, ADR-007):
//! 1. Short tx: claim.
//! 2. No tx: S3 download, parser, chunker, embedder.
//! 3. Short tx: persist chunks and update document status.
//!
//! Layout: [`process`] claims the job, runs [`run_pipeline`], and turns the
//! result into a [`ProcessOutcome`]. Each pipeline stage is its own small
//! function that returns `Result<_, Stop>`, so the stages read top to bottom
//! with `?` and failure handling lives in exactly one place.
//!
//! No log line ever contains document text, file names, or object keys.

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bytes::Bytes;
use chrono::{DateTime, Utc};
use common_database::{begin_system_tenant_tx, Tx};
use common_errors::AppError;
use common_messaging::IngestionEvent;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;
use tracing::{info, warn};

use crate::{
    ai::{embed_in_batches, BatchEmbedOutcome, EmbeddingError},
    app_state::AppState,
    domain::{
        ingestion::{retry_delay, FailureCode, FailureKind},
        rag::{estimate_cost_usd, format_cost_numeric, RagOperation, RagOutcome},
    },
    ingestion::{
        chunker::{Chunk, ChunkError, Chunker, ChunkerConfig, EMBEDDING_VERSION},
        parser::{parse, ParseError, ParseLimits, ParsedDocument},
        pdf_parser::{BuiltinPdfParser, PdfParseBackendError, PdfParser},
    },
    repositories::{
        chunk_repo::NewChunk,
        ingestion_repo::{self, ClaimResult, ClaimedJob},
        tenant_repo,
        usage_repo::{self, NewUsageRecord},
    },
    services::check_monthly_ai_quota_in_tx,
};

pub struct IngestionDeps {
    pub state: AppState,
    pub chunker: Arc<Chunker>,
    pub parse_slots: Arc<Semaphore>,
    pub worker_id: String,
}

impl IngestionDeps {
    pub fn new(state: AppState, worker_id: String) -> Self {
        let parse_concurrency = if state.pdf_parser.parser_name() == "docling" {
            state.config.ingestion.docling_max_concurrency.max(1)
        } else {
            (state.config.ingestion.worker_concurrency / 2).max(1)
        };
        let parse_slots = Arc::new(Semaphore::new(parse_concurrency));

        let bpe = Arc::new(
            crate::ingestion::chunker::tokenizer_for_model(&state.config.ingestion.embedding_model)
                .expect("valid tokenizer for embedding model"),
        );
        let chunker_cfg = ChunkerConfig {
            target_tokens: state.config.ingestion.chunk_target_tokens,
            overlap_tokens: state.config.ingestion.chunk_overlap_tokens,
            max_chunks: state.config.ingestion.max_chunks_per_doc,
        };
        let chunker = Arc::new(Chunker::new(bpe, chunker_cfg));

        Self {
            state,
            chunker,
            parse_slots,
            worker_id,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProcessOutcome {
    Succeeded { chunks: usize },
    RetryScheduled { at: DateTime<Utc> },
    Failed { code: FailureCode },
    Cancelled,
    Skipped,
    Superseded,
    Poison,
    Unavailable,
}

impl ProcessOutcome {
    /// Whether the Redis Streams delivery should be acknowledged (D7 policy).
    pub fn should_ack(&self) -> bool {
        match self {
            Self::Succeeded { .. }
            | Self::RetryScheduled { .. }
            | Self::Failed { .. }
            | Self::Cancelled
            | Self::Skipped
            | Self::Superseded
            | Self::Poison => true,
            Self::Unavailable => false,
        }
    }
}

/// Why a pipeline stage stopped. Stages return this as the `Err` side so that
/// `process` is the only place that decides what each stop means.
enum Stop {
    /// The document cannot be ingested. `detail` is fixed text we wrote, never
    /// document content, a file name or an object key. `retry_after` is the
    /// provider's own back-off hint, if it sent one.
    Failed {
        code: FailureCode,
        detail: String,
        retry_after: Option<Duration>,
    },
    /// Another worker took over the job, or the document was deleted.
    Superseded,
    /// The database is unreachable. The job is left for redelivery or the sweeper.
    Unavailable,
}

fn failed(code: FailureCode, detail: impl Into<String>) -> Stop {
    Stop::Failed {
        code,
        detail: detail.into(),
        retry_after: None,
    }
}

fn log_step(step: &str, started: Instant) {
    info!(
        step,
        duration_ms = started.elapsed().as_millis() as u64,
        "step completed"
    );
}

/// Executes the ingestion pipeline for an event.
#[tracing::instrument(
    skip(deps),
    fields(
        job_id = %event.job_id,
        tenant_id = %event.tenant_id,
        document_id = %event.document_id,
        attempt
    )
)]
pub async fn process(deps: &IngestionDeps, event: &IngestionEvent) -> ProcessOutcome {
    let started = Instant::now();
    let outcome = run(deps, event).await;
    let elapsed = started.elapsed();
    let outcome_label = match &outcome {
        ProcessOutcome::Succeeded { chunks } => {
            metrics::counter!("ingestion_chunks_created_total").increment(*chunks as u64);
            "succeeded"
        }
        ProcessOutcome::RetryScheduled { .. } => "retry_scheduled",
        ProcessOutcome::Failed { .. } => "failed",
        ProcessOutcome::Cancelled => "cancelled",
        ProcessOutcome::Skipped => "skipped",
        ProcessOutcome::Superseded => "superseded",
        ProcessOutcome::Poison => "poison",
        ProcessOutcome::Unavailable => "unavailable",
    };
    metrics::counter!("ingestion_jobs_processed_total", "outcome" => outcome_label).increment(1);
    metrics::histogram!("ingestion_job_duration_seconds", "outcome" => outcome_label)
        .record(elapsed.as_secs_f64());
    info!(
        outcome = ?outcome,
        duration_ms = elapsed.as_millis() as u64,
        "ingestion job processed"
    );
    outcome
}

async fn run(deps: &IngestionDeps, event: &IngestionEvent) -> ProcessOutcome {
    let claimed = match claim(deps, event).await {
        Ok(claimed) => claimed,
        Err(outcome) => return outcome,
    };

    match run_pipeline(deps, &claimed).await {
        Ok(chunks) => ProcessOutcome::Succeeded { chunks },
        Err(Stop::Failed {
            code,
            detail,
            retry_after,
        }) => record_failure(deps, &claimed, code, &detail, retry_after).await,
        Err(Stop::Superseded) => ProcessOutcome::Superseded,
        Err(Stop::Unavailable) => ProcessOutcome::Unavailable,
    }
}

/// Download, parse, chunk, embed, persist. Returns the chunk count.
async fn run_pipeline(deps: &IngestionDeps, claimed: &ClaimedJob) -> Result<usize, Stop> {
    let bytes = download(deps, claimed).await?;
    let document = parse_document(deps, claimed, bytes).await?;
    let parser_name = document.parser_name.clone();
    let parser_version = document.parser_version.clone();
    let chunks = chunk_document(deps, document).await?;
    let embedded = embed(deps, claimed, &chunks).await?;
    persist(
        deps,
        claimed,
        &chunks,
        &embedded,
        &parser_name,
        &parser_version,
    )
    .await?;
    Ok(chunks.len())
}

// ---------------------------------------------------------------------------
// Step 1: claim (short tx A)
// ---------------------------------------------------------------------------

/// `Err` carries the final outcome when there is nothing to process.
async fn claim(deps: &IngestionDeps, event: &IngestionEvent) -> Result<ClaimedJob, ProcessOutcome> {
    let started = Instant::now();
    let mut tx = begin_system_tenant_tx(&deps.state.db, event.tenant_id)
        .await
        .map_err(|e| {
            warn!(error = %e, "cannot open system tenant tx for claim");
            ProcessOutcome::Unavailable
        })?;

    let result = ingestion_repo::claim(
        &mut tx,
        event.job_id,
        event.document_id,
        &deps.worker_id,
        deps.state.config.ingestion.job_lease_secs,
    )
    .await;

    // Commit when the claim changed something (claimed, or cancelled because the
    // document is gone). Roll back otherwise.
    let (commit, outcome) = match result {
        Ok(ClaimResult::Claimed(claimed)) => {
            tracing::Span::current().record("attempt", claimed.attempts);
            (true, Ok(claimed))
        }
        Ok(ClaimResult::DocumentGone) => (true, Err(ProcessOutcome::Cancelled)),
        Ok(ClaimResult::NotClaimable) => (false, Err(ProcessOutcome::Skipped)),
        Ok(ClaimResult::Mismatch) => {
            warn!("cross-tenant mismatch in ingestion event");
            (false, Err(ProcessOutcome::Poison))
        }
        Err(e) => {
            warn!(error = %e, "claim query failed");
            (false, Err(ProcessOutcome::Unavailable))
        }
    };

    if commit {
        tx.commit().await.map_err(|e| {
            warn!(error = %e, "failed to commit claim transaction");
            ProcessOutcome::Unavailable
        })?;
    } else {
        let _ = tx.rollback().await;
    }

    log_step("claim", started);
    outcome
}

// ---------------------------------------------------------------------------
// Step 2: download and verify (no tx)
// ---------------------------------------------------------------------------

async fn download(deps: &IngestionDeps, claimed: &ClaimedJob) -> Result<Bytes, Stop> {
    let started = Instant::now();

    if claimed.size_bytes < 0
        || claimed.size_bytes as u64 > deps.state.config.storage.max_upload_bytes
    {
        return Err(failed(
            FailureCode::DocumentTooLarge,
            "document exceeds max upload size",
        ));
    }

    let bytes = deps
        .state
        .storage
        .get(&claimed.object_key)
        .await
        .map_err(|e| match e {
            common_storage::StorageError::NotFound => {
                failed(FailureCode::ObjectMissing, "storage object not found")
            }
            _ => failed(
                FailureCode::StorageUnavailable,
                "storage backend unavailable",
            ),
        })?;

    if bytes.len() as i64 != claimed.size_bytes {
        return Err(failed(FailureCode::ObjectCorrupt, "object size mismatch"));
    }
    let hash: String = Sha256::digest(&bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    if hash != claimed.content_hash {
        return Err(failed(FailureCode::ObjectCorrupt, "content hash mismatch"));
    }

    log_step("download", started);
    Ok(bytes)
}

// ---------------------------------------------------------------------------
// Step 3: parse (spawn_blocking, bounded by `parse_slots` and a timeout)
// ---------------------------------------------------------------------------

async fn parse_document(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    bytes: Bytes,
) -> Result<ParsedDocument, Stop> {
    let started = Instant::now();
    let cfg = &deps.state.config.ingestion;
    let is_docling =
        claimed.mime_type == "application/pdf" && deps.state.pdf_parser.parser_name() == "docling";
    let parse_timeout = if is_docling {
        Duration::from_secs(cfg.docling_timeout_secs.max(cfg.parse_timeout_secs))
    } else {
        Duration::from_secs(cfg.parse_timeout_secs)
    };

    let permit = tokio::time::timeout(parse_timeout, deps.parse_slots.clone().acquire_owned())
        .await
        .map_err(|_| {
            failed(
                FailureCode::ParseTimeout,
                "timed out waiting for parse slot",
            )
        })?
        .map_err(|_| Stop::Unavailable)?;

    let limits = ParseLimits {
        max_pdf_pages: cfg.max_pdf_pages,
        max_chars: cfg.max_extracted_chars,
    };

    if claimed.mime_type == "application/pdf" {
        let _permit = permit;
        let backend = deps.state.pdf_parser.parser_name();
        if is_docling && deps.state.docling_breaker.is_open() {
            metrics::counter!(
                "ingestion_parse_requests_total",
                "backend" => backend,
                "outcome" => "circuit_open",
            )
            .increment(1);
            if cfg.docling_fallback_to_builtin {
                warn!("docling circuit breaker open; falling back to builtin pdf parser");
                return run_builtin_pdf_fallback(
                    &bytes,
                    &limits,
                    Duration::from_secs(cfg.parse_timeout_secs),
                    started,
                )
                .await;
            }
            return Err(Stop::Failed {
                code: FailureCode::ParserUnavailable,
                detail: "docling circuit breaker open".into(),
                retry_after: Some(Duration::from_secs(15)),
            });
        }

        let parse_res = parse_pdf_with_lease_heartbeat(
            deps,
            claimed,
            deps.state.pdf_parser.as_ref(),
            &bytes,
            &limits,
            parse_timeout,
        )
        .await?;

        let elapsed = started.elapsed();
        metrics::histogram!(
            "ingestion_parse_duration_seconds",
            "backend" => backend,
        )
        .record(elapsed.as_secs_f64());

        match parse_res {
            Ok(doc) => {
                if is_docling {
                    deps.state.docling_breaker.record_success();
                }
                metrics::counter!(
                    "ingestion_parse_requests_total",
                    "backend" => backend,
                    "outcome" => "succeeded",
                )
                .increment(1);
                log_step("parse", started);
                return Ok(doc);
            }
            Err(PdfParseBackendError::Unavailable(why)) => {
                if is_docling {
                    deps.state.docling_breaker.record_failure();
                }
                metrics::counter!(
                    "ingestion_parse_requests_total",
                    "backend" => backend,
                    "outcome" => "unavailable",
                )
                .increment(1);
                warn!(error = %why, backend, "pdf parser unavailable");
                if is_docling && cfg.docling_fallback_to_builtin {
                    warn!("falling back to builtin pdf parser after docling unavailability");
                    return run_builtin_pdf_fallback(
                        &bytes,
                        &limits,
                        Duration::from_secs(cfg.parse_timeout_secs),
                        started,
                    )
                    .await;
                }
                return Err(failed(
                    FailureCode::ParserUnavailable,
                    "document parser unavailable",
                ));
            }
            Err(PdfParseBackendError::Timeout) => {
                if is_docling {
                    deps.state.docling_breaker.record_failure();
                }
                metrics::counter!(
                    "ingestion_parse_requests_total",
                    "backend" => backend,
                    "outcome" => "timeout",
                )
                .increment(1);
                return Err(failed(FailureCode::ParseTimeout, "parse timed out"));
            }
            Err(PdfParseBackendError::Parse(pe)) => {
                if is_docling {
                    deps.state.docling_breaker.record_success();
                }
                metrics::counter!(
                    "ingestion_parse_requests_total",
                    "backend" => backend,
                    "outcome" => "parse_error",
                )
                .increment(1);
                return Err(parse_failure(pe));
            }
            Err(PdfParseBackendError::Subprocess(why)) => {
                metrics::counter!(
                    "ingestion_parse_requests_total",
                    "backend" => backend,
                    "outcome" => "subprocess_error",
                )
                .increment(1);
                warn!(error = %why, "isolated pdf parser error");
                return Err(failed(
                    FailureCode::ParseFailed,
                    "corrupt document: pdf parse error",
                ));
            }
        }
    }

    let mime = claimed.mime_type.clone();
    let handle = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        parse(&bytes, &mime, &limits)
    });
    let document = match tokio::time::timeout(parse_timeout, handle).await {
        Err(_) => {
            metrics::counter!(
                "ingestion_parse_requests_total",
                "backend" => "builtin",
                "outcome" => "timeout",
            )
            .increment(1);
            return Err(failed(FailureCode::ParseTimeout, "parse timed out"));
        }
        Ok(Err(join)) if join.is_panic() => {
            return Err(failed(FailureCode::ParseFailed, "parser panic"));
        }
        Ok(Err(_)) => return Err(failed(FailureCode::Internal, "parser task cancelled")),
        Ok(Ok(result)) => result.map_err(parse_failure)?,
    };

    metrics::histogram!(
        "ingestion_parse_duration_seconds",
        "backend" => "builtin",
    )
    .record(started.elapsed().as_secs_f64());
    metrics::counter!(
        "ingestion_parse_requests_total",
        "backend" => "builtin",
        "outcome" => "succeeded",
    )
    .increment(1);
    log_step("parse", started);
    Ok(document)
}

async fn run_builtin_pdf_fallback(
    bytes: &[u8],
    limits: &ParseLimits,
    timeout: Duration,
    started: Instant,
) -> Result<ParsedDocument, Stop> {
    let fallback_started = Instant::now();
    let res = BuiltinPdfParser.parse_pdf(bytes, limits, timeout).await;
    metrics::histogram!(
        "ingestion_parse_duration_seconds",
        "backend" => "builtin_fallback",
    )
    .record(fallback_started.elapsed().as_secs_f64());
    match res {
        Ok(doc) => {
            metrics::counter!(
                "ingestion_parse_requests_total",
                "backend" => "builtin_fallback",
                "outcome" => "succeeded",
            )
            .increment(1);
            log_step("parse", started);
            Ok(doc)
        }
        Err(PdfParseBackendError::Timeout) => {
            Err(failed(FailureCode::ParseTimeout, "parse timed out"))
        }
        Err(PdfParseBackendError::Parse(pe)) => Err(parse_failure(pe)),
        Err(PdfParseBackendError::Unavailable(_)) => Err(failed(
            FailureCode::ParserUnavailable,
            "document parser unavailable",
        )),
        Err(PdfParseBackendError::Subprocess(why)) => {
            warn!(error = %why, "isolated fallback pdf parser error");
            Err(failed(
                FailureCode::ParseFailed,
                "corrupt document: pdf parse error",
            ))
        }
    }
}

/// Runs `parser.parse_pdf(...)` while periodically extending the job lease
/// every `job_lease_secs / 3`. If `extend_lease` returns `Ok(false)` (e.g.
/// document deleted or lease taken over), aborts parsing and returns `Superseded`.
async fn parse_pdf_with_lease_heartbeat(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    parser: &dyn PdfParser,
    bytes: &[u8],
    limits: &ParseLimits,
    timeout: Duration,
) -> Result<Result<ParsedDocument, PdfParseBackendError>, Stop> {
    let lease_secs = deps.state.config.ingestion.job_lease_secs;
    let interval_secs = (lease_secs / 3).max(5);
    let db = deps.state.db.clone();
    let tenant_id = claimed.tenant_id;
    let job_id = claimed.job_id;
    let lease_token = claimed.lease_token;

    let heartbeat_fut = async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(interval_secs));
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        ticker.tick().await; // skip immediate t=0 tick
        loop {
            ticker.tick().await;
            if matches!(
                ingestion_repo::extend_lease(&db, tenant_id, job_id, lease_token, lease_secs).await,
                Ok(false)
            ) {
                return;
            }
        }
    };

    tokio::select! {
        res = parser.parse_pdf(bytes, limits, timeout) => Ok(res),
        _ = heartbeat_fut => Err(Stop::Superseded),
    }
}

fn parse_failure(e: ParseError) -> Stop {
    match e {
        ParseError::Unsupported => failed(
            FailureCode::UnsupportedFormat,
            "unsupported document format",
        ),
        ParseError::TooLarge => failed(
            FailureCode::DocumentTooLarge,
            "document text exceeds character limit",
        ),
        ParseError::TooManyPages => failed(
            FailureCode::DocumentTooLarge,
            "pdf exceeds maximum page count",
        ),
        ParseError::Empty => failed(FailureCode::DocumentEmpty, "document text is empty"),
        ParseError::Corrupt(why) => {
            failed(FailureCode::ParseFailed, format!("corrupt document: {why}"))
        }
    }
}

// ---------------------------------------------------------------------------
// Step 4: chunk (spawn_blocking)
// ---------------------------------------------------------------------------

async fn chunk_document(
    deps: &IngestionDeps,
    document: ParsedDocument,
) -> Result<Vec<Chunk>, Stop> {
    let started = Instant::now();
    let chunker = deps.chunker.clone();

    let chunks = match tokio::task::spawn_blocking(move || chunker.chunk(&document)).await {
        Ok(Ok(chunks)) => chunks,
        Ok(Err(ChunkError::Empty)) => {
            return Err(failed(
                FailureCode::DocumentEmpty,
                "document produced zero chunks",
            ))
        }
        Ok(Err(ChunkError::TooMany)) => {
            return Err(failed(
                FailureCode::DocumentTooLarge,
                "document exceeds maximum chunk count",
            ))
        }
        Err(join) if join.is_panic() => return Err(failed(FailureCode::Internal, "chunker panic")),
        Err(_) => return Err(failed(FailureCode::Internal, "chunker task error")),
    };

    log_step("chunk", started);
    Ok(chunks)
}

// ---------------------------------------------------------------------------
// Step 5: embed (no tx, lease extended after every batch)
// ---------------------------------------------------------------------------

struct EmbedStageResult {
    vectors: Vec<Vec<f32>>,
    prompt_tokens: u64,
    duration_ms: u64,
}

async fn check_pre_embed_quota(deps: &IngestionDeps, claimed: &ClaimedJob) -> Result<(), Stop> {
    let mut tx = begin_system_tenant_tx(&deps.state.db, claimed.tenant_id)
        .await
        .map_err(|e| {
            warn!(error = %e, "database unavailable for pre-embed quota check");
            Stop::Unavailable
        })?;

    let plan = match tenant_repo::get_plan_in_tx(&mut tx, claimed.tenant_id).await {
        Ok(p) => p,
        Err(AppError::NotFound) => {
            let _ = tx.rollback().await;
            return Err(Stop::Superseded);
        }
        Err(e) => {
            warn!(error = %e, "database error reading tenant plan for quota");
            let _ = tx.rollback().await;
            return Err(Stop::Unavailable);
        }
    };

    let quota_res = match check_monthly_ai_quota_in_tx(
        &mut tx,
        claimed.tenant_id,
        plan,
        &deps.state.config.quota,
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            warn!(error = %e, "database error reading monthly usage totals");
            let _ = tx.rollback().await;
            return Err(Stop::Unavailable);
        }
    };

    tx.commit().await.map_err(|e| {
        warn!(error = %e, "commit failed on pre-embed quota read");
        Stop::Unavailable
    })?;

    quota_res.map_err(|(_, message)| failed(FailureCode::QuotaExceeded, message))
}

async fn embed(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    chunks: &[Chunk],
) -> Result<EmbedStageResult, Stop> {
    check_pre_embed_quota(deps, claimed).await?;

    let provider = deps.state.embedder.provider_name();
    let model = deps.state.embedder.model().to_owned();
    if deps.state.embedding_breaker.is_open() {
        metrics::counter!(
            "ai_embed_requests_total",
            "provider" => provider,
            "model" => model,
            "outcome" => "circuit_open",
        )
        .increment(1);
        return Err(Stop::Failed {
            code: FailureCode::EmbeddingUnavailable,
            detail: "embedding circuit breaker open".into(),
            retry_after: Some(Duration::from_secs(15)),
        });
    }

    let started = Instant::now();
    let cfg = &deps.state.config.ingestion;
    let texts: Vec<&str> = chunks.iter().map(|c| c.content.as_str()).collect();

    // Stop only when the lease is definitely gone (`Ok(false)`). A database
    // error here is not a reason to throw away paid-for embeddings: `complete`
    // re-checks the lease token before anything is written.
    let still_ours = |_embedded: usize| async move {
        !matches!(
            ingestion_repo::extend_lease(
                &deps.state.db,
                claimed.tenant_id,
                claimed.job_id,
                claimed.lease_token,
                cfg.job_lease_secs,
            )
            .await,
            Ok(false)
        )
    };

    let res = embed_in_batches(
        deps.state.embedder.as_ref(),
        &texts,
        cfg.embedding_batch,
        still_ours,
    )
    .await;

    let elapsed = started.elapsed();
    let duration_ms = elapsed.as_millis() as u64;
    metrics::histogram!(
        "ai_embed_duration_seconds",
        "provider" => provider,
        "model" => model.clone(),
    )
    .record(elapsed.as_secs_f64());

    match res {
        Ok(BatchEmbedOutcome::Complete(out)) => {
            deps.state.embedding_breaker.record_success();
            metrics::counter!(
                "ai_embed_requests_total",
                "provider" => provider,
                "model" => model,
                "outcome" => "succeeded",
            )
            .increment(1);
            log_step("embed", started);
            Ok(EmbedStageResult {
                vectors: out.vectors,
                prompt_tokens: out.prompt_tokens,
                duration_ms,
            })
        }
        Ok(BatchEmbedOutcome::Stopped { prompt_tokens }) => {
            metrics::counter!(
                "ai_embed_requests_total",
                "provider" => provider,
                "model" => model,
                "outcome" => "superseded",
            )
            .increment(1);
            if prompt_tokens > 0 {
                record_partial_usage_best_effort(
                    deps,
                    claimed,
                    RagOutcome::Cancelled,
                    prompt_tokens,
                    duration_ms,
                )
                .await;
            }
            Err(Stop::Superseded)
        }
        Err(err) => {
            let outcome_label = match &err.error {
                EmbeddingError::Transient { .. } => {
                    deps.state.embedding_breaker.record_failure();
                    "transient_error"
                }
                EmbeddingError::InvalidResponse { .. } => {
                    deps.state.embedding_breaker.record_failure();
                    "invalid_vector"
                }
                EmbeddingError::Permanent { .. } => "permanent_error",
            };
            metrics::counter!(
                "ai_embed_requests_total",
                "provider" => provider,
                "model" => model,
                "outcome" => outcome_label,
            )
            .increment(1);

            if err.prompt_tokens_spent > 0 {
                record_partial_usage_best_effort(
                    deps,
                    claimed,
                    RagOutcome::Failed,
                    err.prompt_tokens_spent,
                    duration_ms,
                )
                .await;
            }

            Err(match err.error {
                EmbeddingError::Transient { retry_after, .. } => Stop::Failed {
                    code: FailureCode::EmbeddingUnavailable,
                    detail: "embedding failed".into(),
                    retry_after,
                },
                EmbeddingError::Permanent { .. } => {
                    failed(FailureCode::EmbeddingRejected, "embedding failed")
                }
                EmbeddingError::InvalidResponse { .. } => {
                    failed(FailureCode::EmbeddingInvalid, "embedding failed")
                }
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Step 6: persist (short tx B)
// ---------------------------------------------------------------------------

async fn persist(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    chunks: &[Chunk],
    embedded: &EmbedStageResult,
    parser_name: &str,
    parser_version: &str,
) -> Result<(), Stop> {
    let started = Instant::now();

    let new_chunks: Vec<NewChunk<'_>> = chunks
        .iter()
        .zip(&embedded.vectors)
        .map(|(chunk, embedding)| {
            let mut meta = serde_json::Map::new();
            meta.insert("page_start".into(), serde_json::json!(chunk.page_start));
            meta.insert("page_end".into(), serde_json::json!(chunk.page_end));
            meta.insert("heading".into(), serde_json::json!(chunk.heading));
            meta.insert("heading_path".into(), serde_json::json!(chunk.heading_path));
            meta.insert(
                "section_chunk_index".into(),
                serde_json::json!(chunk.section_chunk_index),
            );
            meta.insert("element_type".into(), serde_json::json!(chunk.element_type));
            meta.insert("source_type".into(), serde_json::json!(chunk.source_type));
            if !parser_name.is_empty() {
                meta.insert("parser".into(), serde_json::json!(parser_name));
            }
            if !parser_version.is_empty() {
                meta.insert("parser_version".into(), serde_json::json!(parser_version));
            }
            if let Some(figure_id) = &chunk.figure_id {
                meta.insert("figure_id".into(), serde_json::json!(figure_id));
            }
            if let Some(caption) = &chunk.caption {
                meta.insert("caption".into(), serde_json::json!(caption));
            }
            if let Some(bbox) = &chunk.bbox {
                meta.insert("bbox".into(), serde_json::json!(bbox));
            }
            NewChunk {
                index: chunk.index as i32,
                content: &chunk.content,
                token_count: chunk.token_count as i32,
                embedding,
                metadata: serde_json::Value::Object(meta),
            }
        })
        .collect();

    let mut tx = begin_system_tenant_tx(&deps.state.db, claimed.tenant_id)
        .await
        .map_err(|e| {
            warn!(error = %e, "database unavailable for persistence");
            Stop::Unavailable
        })?;

    let chunk_target =
        match tenant_repo::acquire_chunk_write_target(&mut tx, claimed.tenant_id).await {
            Ok(tenant_repo::ChunkWriteTarget::Ready(target)) => target,
            Ok(tenant_repo::ChunkWriteTarget::Fenced) => {
                warn!(
                    tenant_id = %claimed.tenant_id,
                    "tenant is promotion-fenced; deferring chunk persistence"
                );
                let _ = tx.rollback().await;
                return Err(Stop::Unavailable);
            }
            Err(AppError::NotFound) => {
                warn!(
                    tenant_id = %claimed.tenant_id,
                    "tenant no longer exists; ingestion job superseded"
                );
                let _ = tx.rollback().await;
                return Err(Stop::Superseded);
            }
            Err(AppError::Internal(detail)) => {
                warn!(
                    tenant_id = %claimed.tenant_id,
                    error = %detail,
                    "invalid dedicated schema invariant in database"
                );
                let _ = tx.rollback().await;
                return Err(failed(
                    FailureCode::Internal,
                    format!("invalid dedicated schema invariant: {detail}"),
                ));
            }
            Err(e) => {
                warn!(error = %e, "database unavailable for dedicated schema resolution");
                let _ = tx.rollback().await;
                return Err(Stop::Unavailable);
            }
        };

    let model = deps.state.embedder.model();
    let completed = ingestion_repo::complete(
        &mut tx,
        &chunk_target,
        claimed,
        model,
        EMBEDDING_VERSION,
        &new_chunks,
    )
    .await;

    match completed {
        Ok(true) => {}
        Ok(false) => {
            let _ = tx.rollback().await;
            return Err(Stop::Superseded);
        }
        Err(e) => {
            warn!(error = %e, "complete query failed");
            let _ = tx.rollback().await;
            return Err(Stop::Unavailable);
        }
    }

    let (truncated_model, cost_usd) = match insert_embedding_usage_in_tx(
        &mut tx,
        deps,
        claimed,
        RagOutcome::Succeeded,
        embedded.prompt_tokens,
        embedded.duration_ms,
    )
    .await
    {
        Ok(res) => res,
        Err(e) => {
            warn!(error = %e, "ingestion usage_records insert failed");
            let _ = tx.rollback().await;
            return Err(Stop::Unavailable);
        }
    };

    tx.commit().await.map_err(|e| {
        warn!(error = %e, "complete commit failed");
        Stop::Unavailable
    })?;

    emit_embedding_usage_metrics(
        deps.state.embedder.provider_name(),
        &truncated_model,
        embedded.prompt_tokens,
        cost_usd,
    );

    log_step("persist", started);
    Ok(())
}

async fn insert_embedding_usage_in_tx(
    tx: &mut Tx,
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    outcome: RagOutcome,
    prompt_tokens: u64,
    duration_ms: u64,
) -> Result<(String, f64), AppError> {
    let model: String = deps.state.embedder.model().chars().take(200).collect();
    let cost_usd = estimate_cost_usd(0, 0, prompt_tokens, &deps.state.config.rag);
    let cost_str = format_cost_numeric(cost_usd);
    let req_id = format!("job:{}", claimed.job_id);
    let rec = NewUsageRecord {
        tenant_id: claimed.tenant_id,
        actor_user_id: claimed.uploaded_by,
        request_id: &req_id,
        operation: RagOperation::IngestionEmbed,
        provider: deps.state.embedder.provider_name(),
        model: &model,
        prompt_version: EMBEDDING_VERSION,
        outcome,
        input_tokens: 0,
        output_tokens: 0,
        embedding_tokens: i32::try_from(prompt_tokens).unwrap_or(i32::MAX),
        estimated_cost_usd: &cost_str,
        duration_ms: i32::try_from(duration_ms).unwrap_or(i32::MAX),
    };
    usage_repo::insert(tx, &rec).await?;
    Ok((model, cost_usd))
}

fn emit_embedding_usage_metrics(provider: &str, model: &str, tokens: u64, cost_usd: f64) {
    if tokens > 0 {
        metrics::counter!(
            "ai_tokens_total",
            "provider" => provider.to_owned(),
            "model" => model.to_owned(),
            "direction" => "embedding",
        )
        .increment(tokens);
    }
    if cost_usd > 0.0 {
        metrics::gauge!(
            "ai_estimated_cost_usd_total",
            "provider" => provider.to_owned(),
            "model" => model.to_owned(),
        )
        .increment(cost_usd);
    }
}

async fn record_partial_usage_best_effort(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    outcome: RagOutcome,
    prompt_tokens: u64,
    duration_ms: u64,
) {
    let provider = deps.state.embedder.provider_name();
    let model: String = deps.state.embedder.model().chars().take(200).collect();
    let cost_usd = estimate_cost_usd(0, 0, prompt_tokens, &deps.state.config.rag);
    emit_embedding_usage_metrics(provider, &model, prompt_tokens, cost_usd);

    let res: Result<(), AppError> = async {
        let mut tx = begin_system_tenant_tx(&deps.state.db, claimed.tenant_id).await?;
        insert_embedding_usage_in_tx(&mut tx, deps, claimed, outcome, prompt_tokens, duration_ms)
            .await?;
        tx.commit().await?;
        Ok(())
    }
    .await;

    if let Err(e) = res {
        tracing::error!(
            target: "usage",
            tenant_id = %claimed.tenant_id,
            request_id = %format!("job:{}", claimed.job_id),
            operation = RagOperation::IngestionEmbed.as_str(),
            outcome = outcome.as_str(),
            embedding_tokens = prompt_tokens,
            error = %e,
            "failed to persist partial ingestion usage_records row"
        );
    }
}

// ---------------------------------------------------------------------------
// Failure path
// ---------------------------------------------------------------------------

/// Records a failed attempt. A transient failure with attempts left is parked
/// for the sweeper to retry later. Everything else is final, and keeps the
/// original code so the document shows *why* it failed.
async fn record_failure(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    code: FailureCode,
    detail: &str,
    retry_after: Option<Duration>,
) -> ProcessOutcome {
    let max_for_code = if code == FailureCode::ParseTimeout {
        claimed.max_attempts.min(2)
    } else {
        claimed.max_attempts
    };
    let can_retry = code.kind() == FailureKind::Transient && claimed.attempts < max_for_code;
    if can_retry {
        let delay = backoff(deps, claimed.attempts, retry_after);
        park_for_retry(deps, claimed, code, detail, delay).await
    } else {
        mark_failed(deps, claimed, code, detail).await
    }
}

/// `max(exponential backoff with jitter, provider hint)`. The hint is capped at
/// `retry_max_secs` so a provider cannot park a job for days.
fn backoff(deps: &IngestionDeps, attempts: i32, retry_after: Option<Duration>) -> Duration {
    let cfg = &deps.state.config.ingestion;
    let max = Duration::from_secs(cfg.retry_max_secs);
    let own = retry_delay(
        attempts.max(1) as u32,
        Duration::from_secs(cfg.retry_base_secs),
        max,
        rand::random::<f64>(),
    );
    own.max(retry_after.unwrap_or_default().min(max))
}

async fn park_for_retry(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    code: FailureCode,
    detail: &str,
    delay: Duration,
) -> ProcessOutcome {
    let Ok(mut tx) = begin_failure_tx(deps, claimed).await else {
        return ProcessOutcome::Unavailable;
    };
    let result = ingestion_repo::schedule_retry(&mut tx, claimed, code, detail, delay).await;
    match finish_failure_tx(tx, result, "schedule_retry").await {
        Ok(at) => ProcessOutcome::RetryScheduled { at },
        Err(outcome) => outcome,
    }
}

async fn mark_failed(
    deps: &IngestionDeps,
    claimed: &ClaimedJob,
    code: FailureCode,
    detail: &str,
) -> ProcessOutcome {
    let Ok(mut tx) = begin_failure_tx(deps, claimed).await else {
        return ProcessOutcome::Unavailable;
    };
    let result = ingestion_repo::mark_failed(&mut tx, claimed, code, detail)
        .await
        .map(|marked| marked.then_some(()));
    match finish_failure_tx(tx, result, "mark_failed").await {
        Ok(()) => ProcessOutcome::Failed { code },
        Err(outcome) => outcome,
    }
}

async fn begin_failure_tx(deps: &IngestionDeps, claimed: &ClaimedJob) -> Result<Tx, ()> {
    begin_system_tenant_tx(&deps.state.db, claimed.tenant_id)
        .await
        .map_err(|e| warn!(error = %e, "database unavailable for failure marking"))
}

/// Commits when the repo call produced a value. `Ok(None)` means another worker
/// took over (`Superseded`), and an error leaves the job for the sweeper.
async fn finish_failure_tx<T>(
    tx: Tx,
    result: Result<Option<T>, AppError>,
    what: &str,
) -> Result<T, ProcessOutcome> {
    match result {
        Ok(Some(value)) => match tx.commit().await {
            Ok(()) => Ok(value),
            Err(e) => {
                warn!(error = %e, what, "commit failed");
                Err(ProcessOutcome::Unavailable)
            }
        },
        Ok(None) => {
            let _ = tx.rollback().await;
            Err(ProcessOutcome::Superseded)
        }
        Err(e) => {
            warn!(error = %e, what, "query failed");
            let _ = tx.rollback().await;
            Err(ProcessOutcome::Unavailable)
        }
    }
}
