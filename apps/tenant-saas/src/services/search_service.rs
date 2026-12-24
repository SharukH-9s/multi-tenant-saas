//! Hybrid search: embed the query, then one short tenant transaction that runs
//! the vector and lexical branches, fuses them with RRF and hydrates the rows
//! (ADR-008 S2, S3). Logs never contain the query text (L14).

use std::{collections::HashMap, time::Duration, time::Instant};

use common_auth::Permission;
use common_database::begin_tenant_tx;
use common_errors::AppError;
use uuid::Uuid;

use crate::{
    ai::validate_vectors,
    app_state::AppState,
    auth::request_context::RequestContext,
    domain::search::{build_ranked_or_query, rrf_all, select_balanced_fused, SearchQuery},
    repositories::search_repo,
    services::embedding_cache::CacheLookup,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchMode {
    Hybrid,
    LexicalOnly,
}

impl SearchMode {
    pub fn as_str(self) -> &'static str {
        match self {
            SearchMode::Hybrid => "hybrid",
            SearchMode::LexicalOnly => "lexical_only",
        }
    }
}

/// Internal result. Phase 6 RAG reuses it, so it keeps the full `content`;
/// the HTTP layer exposes only `snippet` (S10).
#[derive(Debug, Clone)]
pub struct SearchHit {
    pub chunk_id: Uuid,
    pub document_id: Uuid,
    pub chunk_index: i32,
    pub document_title: String,
    pub content: String,
    pub snippet: String,
    pub page_start: Option<u32>,
    pub page_end: Option<u32>,
    pub heading: Option<String>,
    pub heading_path: Vec<String>,
    pub element_type: Option<String>,
    pub source_type: Option<String>,
    pub embedding_version: String,
    pub score: f64,
    pub vector_rank: Option<usize>,
    pub lexical_rank: Option<usize>,
}

#[derive(Debug, Clone)]
pub struct SearchOutcome {
    pub mode: SearchMode,
    pub hits: Vec<SearchHit>,
    /// Provider-reported embedding prompt tokens for this query, when available.
    pub embedding_tokens: Option<u64>,
}

/// Optional execution controls for [`search_with_options`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchOptions {
    /// When `false`, skips PostgreSQL `ts_headline()` CPU work during hydration
    /// (used by Phase 6 RAG, which consumes full chunk `content` only).
    pub include_snippets: bool,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            include_snippets: true,
        }
    }
}

/// Runs the hybrid search pipeline with snippets enabled (HTTP Search API).
pub async fn search(
    state: &AppState,
    ctx: &RequestContext,
    q: SearchQuery,
) -> Result<SearchOutcome, AppError> {
    search_with_options(state, ctx, q, SearchOptions::default()).await
}

/// Runs the hybrid search pipeline for the given request context and options.
///
/// `ctx` is a `RequestContext` (not a bare `TenantContext`) so that
/// `ctx.chunk_target` is available for routing queries to the correct
/// `document_chunks` table (shared or dedicated, see Task 11).
///
/// `RequestContext: Deref<Target = TenantContext>`, so permission checks,
/// `ctx.tenant_id()`, and all `TenantContext` methods work directly.
pub async fn search_with_options(
    state: &AppState,
    ctx: &RequestContext,
    q: SearchQuery,
    opts: SearchOptions,
) -> Result<SearchOutcome, AppError> {
    ctx.require(Permission::DocumentsSearch)?;
    let cfg = &state.config.search;
    let started = Instant::now();
    let parsed_query = build_ranked_or_query(&q.text);

    // 1. Embed outside any transaction (tenant-scoped cache first, fail-open). Any failure degrades to lexical-only (S3).
    let embed_started = Instant::now();
    let (query_vec, embedding_tokens) = embed_query(
        state,
        ctx.tenant_id(),
        &q.text,
        Duration::from_millis(cfg.embed_timeout_ms),
    )
    .await;
    let embed_ms = embed_started.elapsed().as_millis() as u64;
    let mode = if query_vec.is_some() {
        SearchMode::Hybrid
    } else {
        SearchMode::LexicalOnly
    };

    // 2. One short transaction.
    let db_started = Instant::now();
    let tenant_id = ctx.tenant_id();
    let filter = q.document_ids.as_deref();
    let acquire_started = Instant::now();
    let mut tx = begin_tenant_tx(&state.db, ctx).await?;
    metrics::histogram!("db_pool_acquire_duration_seconds", "operation" => "search")
        .record(acquire_started.elapsed().as_secs_f64());
    search_repo::apply_settings(&mut tx, cfg).await?;
    let vector = match &query_vec {
        Some(v) => {
            search_repo::vector_candidates(
                &mut tx,
                &ctx.chunk_target,
                tenant_id,
                v,
                filter,
                cfg.vector_candidates as i64,
            )
            .await?
        }
        None => Vec::new(),
    };
    let lexical = search_repo::lexical_candidates_parsed(
        &mut tx,
        &ctx.chunk_target,
        tenant_id,
        &parsed_query,
        filter,
        cfg.lexical_candidates as i64,
    )
    .await?;

    let fused_all = rrf_all(&vector, &lexical, cfg.rrf_k);
    let fused = select_balanced_fused(fused_all, q.limit, filter);
    let ids: Vec<Uuid> = fused.iter().map(|f| f.chunk_id).collect();
    let rows = if ids.is_empty() {
        Vec::new()
    } else {
        search_repo::hydrate_parsed(
            &mut tx,
            &ctx.chunk_target,
            tenant_id,
            &ids,
            &parsed_query,
            opts.include_snippets,
        )
        .await?
    };
    tx.commit().await?;
    let db_ms = db_started.elapsed().as_millis() as u64;

    // 3. Restore RRF order. A chunk missing from `rows` was deleted since the
    //    candidate queries: drop it silently.
    let mut by_id: HashMap<Uuid, search_repo::HitRow> =
        rows.into_iter().map(|r| (r.id, r)).collect();
    let hits: Vec<SearchHit> = fused
        .into_iter()
        .filter_map(|f| {
            by_id.remove(&f.chunk_id).map(|r| SearchHit {
                chunk_id: r.id,
                document_id: r.document_id,
                chunk_index: r.chunk_index,
                document_title: r.title,
                content: r.content,
                snippet: r.snippet,
                page_start: meta_u32(&r.metadata, "page_start"),
                page_end: meta_u32(&r.metadata, "page_end"),
                heading: r
                    .metadata
                    .get("heading")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                heading_path: meta_string_vec(&r.metadata, "heading_path"),
                element_type: r
                    .metadata
                    .get("element_type")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                source_type: r
                    .metadata
                    .get("source_type")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned),
                embedding_version: r.embedding_version,
                score: f.score,
                vector_rank: f.vector_rank,
                lexical_rank: f.lexical_rank,
            })
        })
        .collect();

    tracing::info!(
        target: "search",
        tenant_id = %tenant_id,
        mode = mode.as_str(),
        query_chars = q.text.chars().count(),
        vector_candidates = vector.len(),
        lexical_candidates = lexical.len(),
        results = hits.len(),
        embed_ms,
        db_ms,
        total_ms = started.elapsed().as_millis() as u64,
        "search completed"
    );

    Ok(SearchOutcome {
        mode,
        hits,
        embedding_tokens,
    })
}

/// Returns the validated query vector and optional token usage, or `(None, None)`
/// after logging the failure class. Checks the tenant-scoped embedding cache first
/// (fail-open on Redis errors). Never logs the query text.
async fn embed_query(
    state: &AppState,
    tenant_id: Uuid,
    text: &str,
    timeout: Duration,
) -> (Option<Vec<f32>>, Option<u64>) {
    let embedder = &state.embedder;
    let model = embedder.model();
    let dim = embedder.dim();

    if let CacheLookup::Hit(vec) = state.embedding_cache.get(tenant_id, model, text, dim).await {
        return (Some(vec), Some(0));
    }

    let provider = state.config.ingestion.embedding_provider.clone();
    let model_owned = model.to_owned();
    let call_started = Instant::now();
    let result =
        tokio::time::timeout(timeout, embedder.embed_with_usage(&[text.to_string()])).await;
    metrics::histogram!(
        "ai_embed_duration_seconds",
        "provider" => provider.clone(),
        "model" => model_owned.clone(),
    )
    .record(call_started.elapsed().as_secs_f64());

    let reason = match result {
        Err(_) => "timeout",
        Ok(Err(_)) => "provider_error",
        Ok(Ok(mut out)) => {
            if validate_vectors(1, dim, &out.vectors).is_ok() {
                if let Some(vec) = out.vectors.pop() {
                    metrics::counter!(
                        "ai_embed_requests_total",
                        "provider" => provider,
                        "model" => model_owned,
                        "outcome" => "succeeded",
                    )
                    .increment(1);
                    state
                        .embedding_cache
                        .put(tenant_id, model, text, &vec)
                        .await;
                    return (Some(vec), out.prompt_tokens);
                }
            }
            "invalid_vector"
        }
    };
    metrics::counter!(
        "ai_embed_requests_total",
        "provider" => provider,
        "model" => model_owned,
        "outcome" => reason,
    )
    .increment(1);
    metrics::counter!("ai_search_fallback_total", "reason" => reason).increment(1);
    tracing::warn!(target: "search", reason, "query embedding failed; using lexical-only search");
    (None, None)
}

fn meta_u32(metadata: &serde_json::Value, key: &str) -> Option<u32> {
    metadata
        .get(key)
        .and_then(|v| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
}

fn meta_string_vec(metadata: &serde_json::Value, key: &str) -> Vec<String> {
    metadata
        .get(key)
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
