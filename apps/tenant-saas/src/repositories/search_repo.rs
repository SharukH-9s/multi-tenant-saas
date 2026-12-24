//! Search queries over `document_chunks` (Phase 5, ADR-008).
//!
//! Every function runs on a transaction from `begin_tenant_tx`, so RLS applies,
//! and also binds `tenant_id` explicitly (L3). The four statements are:
//! settings, vector candidates, lexical candidates, hydrate.
//!
//! # Dynamic table routing & SQLx prepared-statement cache
//!
//! All queries that touch `document_chunks` accept a `target: &ChunkTarget`
//! argument (`Shared` → `public.document_chunks` or `Dedicated(ValidatedSchema)`
//! → `tenant_<id>.document_chunks`).
//!
//! - `ChunkTarget::Shared` keeps SQLx prepared-statement caching (`persistent(true)`).
//! - `ChunkTarget::Dedicated(_)` disables per-connection statement caching
//!   (`persistent(false)`) so serving dozens of dedicated schemas on a shared
//!   pool never thrashes SQLx's 100-statement cache or bloats backend memory.
//!
//! `hydrate` always joins `public.documents` explicitly, because `documents`
//! is never moved to a dedicated schema.

use common_config::SearchConfig;
use common_database::Tx;
use common_errors::AppError;
use uuid::Uuid;

use super::{chunk_repo::vector_literal, db_error::map_db_error};
use crate::domain::{
    chunk::ChunkTarget,
    search::{build_ranked_or_query, Candidate, RankedOrQuery},
};

/// A hydrated search result row. `content` is the full chunk text, kept for
/// Phase 6 RAG; the HTTP layer exposes only `snippet` (S10).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct HitRow {
    pub id: Uuid,
    pub document_id: Uuid,
    pub chunk_index: i32,
    pub content: String,
    pub metadata: serde_json::Value,
    pub embedding_version: String,
    pub title: String,
    pub snippet: String,
}

/// Sets `hnsw.ef_search`, `hnsw.iterative_scan`, `statement_timeout`, and
/// `plan_cache_mode` for this transaction only (S7).
///
/// * The valid iterative-scan values are `off`, `strict_order` and
///   `relaxed_order`; `relaxed` is silently ignored (F1).
/// * `plan_cache_mode = 'force_custom_plan'` prevents PostgreSQL from switching
///   pooled prepared statements to a generic plan after 5 executions, which
///   would misestimate skewed `tenant_id` cardinality and bound `LIMIT $n`
///   values and abandon HNSW scans.
pub async fn apply_settings(tx: &mut Tx, cfg: &SearchConfig) -> Result<(), AppError> {
    sqlx::query(
        "SELECT set_config('hnsw.ef_search', $1, true), \
                set_config('hnsw.iterative_scan', 'relaxed_order', true), \
                set_config('statement_timeout', $2, true), \
                set_config('plan_cache_mode', 'force_custom_plan', true)",
    )
    .bind(cfg.ef_search.to_string())
    .bind(cfg.statement_timeout_ms.to_string())
    .execute(&mut **tx)
    .await
    .map_err(map_db_error)?;
    Ok(())
}

/// Nearest chunks by cosine distance. The CTE is MATERIALIZED and re-sorted so
/// the order is deterministic when distances tie (F2).
///
/// Unfiltered vs `document_id`-filtered shapes are kept as separate statements
/// (no optional `($n::uuid[] IS NULL OR ...)` predicate), while `LIMIT` is
/// bound as a normal parameter (safe under `plan_cache_mode = 'force_custom_plan'`).
pub async fn vector_candidates(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    query_vec: &[f32],
    doc_filter: Option<&[Uuid]>,
    n: i64,
) -> Result<Vec<Candidate>, AppError> {
    let chunk_table = target.table();
    let persist = target.is_shared();
    let limit = n.max(0);
    let vec_lit = vector_literal(query_vec);
    let rows: Vec<(Uuid, Uuid)> = match doc_filter {
        None => {
            let sql = format!(
                "WITH nearest AS MATERIALIZED ( \
                     SELECT id, document_id, embedding <=> $2::vector AS distance \
                       FROM {chunk_table} \
                      WHERE tenant_id = $1 \
                      ORDER BY embedding <=> $2::vector \
                      LIMIT $3 \
                 ) \
                 SELECT id, document_id FROM nearest ORDER BY distance, id"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .persistent(persist)
                .bind(tenant_id)
                .bind(vec_lit)
                .bind(limit)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
        Some(ids) => {
            let sql = format!(
                "WITH nearest AS MATERIALIZED ( \
                     SELECT id, document_id, embedding <=> $2::vector AS distance \
                       FROM {chunk_table} \
                      WHERE tenant_id = $1 \
                        AND document_id = ANY($3) \
                      ORDER BY embedding <=> $2::vector \
                      LIMIT $4 \
                 ) \
                 SELECT id, document_id FROM nearest ORDER BY distance, id"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .persistent(persist)
                .bind(tenant_id)
                .bind(vec_lit)
                .bind(ids)
                .bind(limit)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
    };
    Ok(to_candidates(rows))
}

/// Full-text matches using ranked-OR semantics (not BM25, L6).
///
/// Convenience wrapper that parses `query` with [`build_ranked_or_query`] and
/// delegates to [`lexical_candidates_parsed`]. Callers that also invoke
/// [`hydrate_parsed`] should parse once via [`build_ranked_or_query`].
pub async fn lexical_candidates(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    query: &str,
    doc_filter: Option<&[Uuid]>,
    n: i64,
) -> Result<Vec<Candidate>, AppError> {
    let parsed = build_ranked_or_query(query);
    lexical_candidates_parsed(tx, target, tenant_id, &parsed, doc_filter, n).await
}

/// Full-text matches using 2-stage adaptive ranked-OR semantics (not BM25, L6).
///
/// Delegates to `public.lexical_search_chunks(...)` (migration `015`), a narrow
/// `SECURITY DEFINER` helper modeled on `002_identity.sql::tenant_member_directory`
/// that enforces fail-closed `app_tenant_id()` and schema-ownership checks while
/// allowing PostgreSQL 16 to push `tsv_content @@ tsquery` into
/// `document_chunks_tsv_idx` (GIN) — working around PostgreSQL's
/// `ts_match_vq` (`proleakproof = false`) RLS security-barrier limitation.
///
/// Inside a single database roundtrip:
/// - **Stage 1 (Strict-AND via GIN + `ts_rank_cd`):** Matches chunks containing
///   every positive term/phrase and ranks them by cover-density proximity.
///   Single-term/phrase queries (`pos_or == pos_and`) and selective multi-word
///   queries that already fill `n` slots finish here in one GIN lookup (~1–2 ms).
/// - **Stage 2 (Ranked-OR fallback via `ts_rank(..., 32)`):** Runs only when
///   Stage 1 returns fewer than `n` rows and `pos_or != pos_and`. Ranks partial
///   matches by length-normalized distinct-term coverage (`[0, 1)`) without
///   re-evaluating `ts_rank_cd` across tens of thousands of non-AND rows —
///   delivering ~15–20× lower latency on 100k-chunk natural-language queries
///   while preserving strict `all-terms-close > all-terms-spread > partial`
///   ordering.
/// - Pure-negation queries (empty `pos_or` or stop-word-only `pos_or` where
///   `numnode(q_*) = 0`) return `[]` rather than scanning the full table.
pub async fn lexical_candidates_parsed(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    parsed: &RankedOrQuery,
    doc_filter: Option<&[Uuid]>,
    n: i64,
) -> Result<Vec<Candidate>, AppError> {
    let limit = i32::try_from(n.max(0)).unwrap_or(i32::MAX);
    // Pure negation (e.g. "-sick") or empty positive text must never scan every row.
    if parsed.pos_or.is_empty() || limit == 0 {
        return Ok(Vec::new());
    }

    // Join the <= 30 ranked UUIDs from public.lexical_search_chunks against
    // {chunk_table} on (tenant_id, id) to attach document_id in one roundtrip
    // while keeping dynamic schema routing off SQLx's prepared-statement cache
    // for dedicated schemas.
    let chunk_table = target.table();
    let persist = target.is_shared();
    let sql = format!(
        "WITH ranked AS ( \
             SELECT u AS id, ord \
               FROM public.lexical_search_chunks($1, $2, $3, $4, $5, $6, $7) \
                    WITH ORDINALITY AS x(u, ord) \
         ) \
         SELECT r.id, c.document_id \
           FROM ranked r \
           JOIN {chunk_table} c ON c.tenant_id = $2 AND c.id = r.id \
          ORDER BY r.ord"
    );
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
        .persistent(persist)
        .bind(target.schema())
        .bind(tenant_id)
        .bind(&parsed.pos_or)
        .bind(&parsed.pos_and)
        .bind(parsed.neg.as_deref())
        .bind(doc_filter)
        .bind(limit)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db_error)?;

    Ok(to_candidates(rows))
}

/// Loads the rows for the fused chunk ids with `ts_headline` snippets enabled.
/// Chunks of soft-deleted documents are dropped here (S4).
pub async fn hydrate(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    chunk_ids: &[Uuid],
    query: &str,
) -> Result<Vec<HitRow>, AppError> {
    let parsed = build_ranked_or_query(query);
    hydrate_parsed(tx, target, tenant_id, chunk_ids, &parsed, true).await
}

/// Loads hydrated chunk rows using a pre-parsed [`RankedOrQuery`].
///
/// When `include_snippets` is `false` (used by Phase 6 RAG retrieval), skips
/// PostgreSQL `ts_headline()` CPU re-tokenization entirely and returns an empty
/// snippet string. Short-circuits with 0 DB roundtrips when `chunk_ids` is empty.
pub async fn hydrate_parsed(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    chunk_ids: &[Uuid],
    parsed: &RankedOrQuery,
    include_snippets: bool,
) -> Result<Vec<HitRow>, AppError> {
    if chunk_ids.is_empty() {
        return Ok(Vec::new());
    }

    let chunk_table = target.table();
    let persist = target.is_shared();

    if include_snippets {
        let sql = format!(
            "SELECT c.id, c.document_id, c.chunk_index, c.content, c.metadata, \
                    c.embedding_version, d.title, \
                    ts_headline('english', c.content, websearch_to_tsquery('english', $3), \
                        'StartSel=\"\", StopSel=\"\", MaxFragments=2, MinWords=10, MaxWords=35, \
                         FragmentDelimiter=\" \u{2026} \"') AS snippet \
               FROM {chunk_table} c \
               JOIN public.documents d ON d.tenant_id = c.tenant_id AND d.id = c.document_id \
              WHERE c.tenant_id = $1 AND c.id = ANY($2) AND d.deleted_at IS NULL"
        );
        sqlx::query_as::<_, HitRow>(sqlx::AssertSqlSafe(sql.as_str()))
            .persistent(persist)
            .bind(tenant_id)
            .bind(chunk_ids)
            .bind(&parsed.pos_or)
            .fetch_all(&mut **tx)
            .await
            .map_err(map_db_error)
    } else {
        let sql = format!(
            "SELECT c.id, c.document_id, c.chunk_index, c.content, c.metadata, \
                    c.embedding_version, d.title, \
                    ''::text AS snippet \
               FROM {chunk_table} c \
               JOIN public.documents d ON d.tenant_id = c.tenant_id AND d.id = c.document_id \
              WHERE c.tenant_id = $1 AND c.id = ANY($2) AND d.deleted_at IS NULL"
        );
        sqlx::query_as::<_, HitRow>(sqlx::AssertSqlSafe(sql.as_str()))
            .persistent(persist)
            .bind(tenant_id)
            .bind(chunk_ids)
            .fetch_all(&mut **tx)
            .await
            .map_err(map_db_error)
    }
}

fn to_candidates(rows: Vec<(Uuid, Uuid)>) -> Vec<Candidate> {
    rows.into_iter()
        .enumerate()
        .map(|(i, (chunk_id, document_id))| Candidate {
            chunk_id,
            document_id,
            rank: i + 1,
        })
        .collect()
}
