//! Search queries over `document_chunks` (Phase 5, ADR-008).
//!
//! Every function runs on a transaction from `begin_tenant_tx`, so RLS applies,
//! and also binds `tenant_id` explicitly (L3). The four statements are:
//! settings, vector candidates, lexical candidates, hydrate.
//!
//! # Dynamic table routing (Task 11)
//!
//! All queries that touch `document_chunks` accept a `target: &ChunkTarget`
//! argument — the validated enum representing either `Shared`
//! (`public.document_chunks`) or `Dedicated(ValidatedSchema)`
//! (`tenant_<id>.document_chunks`).
//!
//! The table identifier is extracted via `target.table()` directly at the SQL
//! construction site. Because `ChunkTarget` guarantees a valid identifier at
//! compile- and construction-time, SQL injection is structurally prevented.
//!
//! `hydrate` always joins `public.documents` explicitly, because the `documents`
//! table is never moved to a dedicated schema — the FK in
//! `tenant_<id>.document_chunks` points back to `public.documents`.

use std::collections::HashSet;

use common_config::SearchConfig;
use common_database::Tx;
use common_errors::AppError;
use uuid::Uuid;

use super::{chunk_repo::vector_literal, db_error::map_db_error};
use crate::domain::{chunk::ChunkTarget, search::Candidate};

/// A hydrated search result row. `content` is the full chunk text, kept for
/// Phase 6; the HTTP layer exposes only `snippet` (S10).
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
///   would misestimate skewed `tenant_id` cardinality and drop HNSW scans.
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
/// and `LIMIT` is inlined as a validated integer literal rather than a bound
/// parameter, avoiding PostgreSQL's generic-plan optional-filter and 10%-table
/// `LIMIT` misestimates that otherwise abandon the HNSW index.
pub async fn vector_candidates(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    query_vec: &[f32],
    doc_filter: Option<&[Uuid]>,
    n: i64,
) -> Result<Vec<Candidate>, AppError> {
    let chunk_table = target.table();
    let limit = n.max(0);
    let vec_lit = vector_literal(query_vec);
    let rows: Vec<(Uuid,)> = match doc_filter {
        None => {
            let sql = format!(
                "WITH nearest AS MATERIALIZED ( \
                     SELECT id, embedding <=> $2::vector AS distance \
                       FROM {chunk_table} \
                      WHERE tenant_id = $1 \
                      ORDER BY embedding <=> $2::vector \
                      LIMIT {limit} \
                 ) \
                 SELECT id FROM nearest ORDER BY distance, id"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(vec_lit)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
        Some(ids) => {
            let sql = format!(
                "WITH nearest AS MATERIALIZED ( \
                     SELECT id, embedding <=> $2::vector AS distance \
                       FROM {chunk_table} \
                      WHERE tenant_id = $1 \
                        AND document_id = ANY($3) \
                      ORDER BY embedding <=> $2::vector \
                      LIMIT {limit} \
                 ) \
                 SELECT id FROM nearest ORDER BY distance, id"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(vec_lit)
                .bind(ids)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
    };
    Ok(to_candidates(rows))
}

/// Full-text matches using ranked-OR semantics (not BM25, L6).
///
/// Positive terms/phrases are joined with `OR` so natural-language and
/// multi-chunk queries still match when not every word appears in the same
/// chunk. Quoted phrases (`"..."`), compound identifiers (`SKU-4471`), and
/// `-excluded` clauses preserve `websearch_to_tsquery` semantics, while
/// `ts_rank` (sublinear distinct-term coverage on the OR query) plus
/// `ts_rank_cd` (cover-density proximity bonus when all positive terms match)
/// rank fuller and closer matches first. A query that reduces to nothing, such
/// as only stop words, returns no rows (F6).
pub async fn lexical_candidates(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    query: &str,
    doc_filter: Option<&[Uuid]>,
    n: i64,
) -> Result<Vec<Candidate>, AppError> {
    let parsed = build_ranked_or_query(query);
    if parsed.pos_or.is_empty() && parsed.neg.is_none() {
        return Ok(Vec::new());
    }

    let chunk_table = target.table();
    let limit = n.max(0);
    let rows: Vec<(Uuid,)> = match (doc_filter, parsed.neg.as_deref()) {
        (None, None) => {
            let sql = format!(
                "SELECT c.id \
                   FROM {chunk_table} c, \
                        websearch_to_tsquery('english', $2) AS q_or, \
                        websearch_to_tsquery('english', $3) AS q_and \
                  WHERE c.tenant_id = $1 \
                    AND c.tsv_content @@ q_or \
                  ORDER BY ts_rank(c.tsv_content, q_or) + ts_rank_cd(c.tsv_content, q_and) DESC, c.id \
                  LIMIT {limit}"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(&parsed.pos_or)
                .bind(&parsed.pos_and)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
        (Some(ids), None) => {
            let sql = format!(
                "SELECT c.id \
                   FROM {chunk_table} c, \
                        websearch_to_tsquery('english', $2) AS q_or, \
                        websearch_to_tsquery('english', $3) AS q_and \
                  WHERE c.tenant_id = $1 \
                    AND c.document_id = ANY($4) \
                    AND c.tsv_content @@ q_or \
                  ORDER BY ts_rank(c.tsv_content, q_or) + ts_rank_cd(c.tsv_content, q_and) DESC, c.id \
                  LIMIT {limit}"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(&parsed.pos_or)
                .bind(&parsed.pos_and)
                .bind(ids)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
        (None, Some(neg)) => {
            let sql = format!(
                "SELECT c.id \
                   FROM {chunk_table} c, \
                        websearch_to_tsquery('english', $2) AS q_or, \
                        websearch_to_tsquery('english', $3) AS q_and, \
                        websearch_to_tsquery('english', $4) AS q_neg \
                  WHERE c.tenant_id = $1 \
                    AND c.tsv_content @@ (q_or && q_neg) \
                  ORDER BY ts_rank(c.tsv_content, q_or) + ts_rank_cd(c.tsv_content, q_and) DESC, c.id \
                  LIMIT {limit}"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(&parsed.pos_or)
                .bind(&parsed.pos_and)
                .bind(neg)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
        (Some(ids), Some(neg)) => {
            let sql = format!(
                "SELECT c.id \
                   FROM {chunk_table} c, \
                        websearch_to_tsquery('english', $2) AS q_or, \
                        websearch_to_tsquery('english', $3) AS q_and, \
                        websearch_to_tsquery('english', $4) AS q_neg \
                  WHERE c.tenant_id = $1 \
                    AND c.document_id = ANY($5) \
                    AND c.tsv_content @@ (q_or && q_neg) \
                  ORDER BY ts_rank(c.tsv_content, q_or) + ts_rank_cd(c.tsv_content, q_and) DESC, c.id \
                  LIMIT {limit}"
            );
            sqlx::query_as(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(tenant_id)
                .bind(&parsed.pos_or)
                .bind(&parsed.pos_and)
                .bind(neg)
                .bind(ids)
                .fetch_all(&mut **tx)
                .await
                .map_err(map_db_error)?
        }
    };
    Ok(to_candidates(rows))
}

/// Loads the rows for the fused chunk ids. Chunks of soft-deleted documents
/// are dropped here (S4), as are chunks deleted since the candidate queries.
/// Row order is not significant: the caller restores RRF order.
///
/// `ts_headline` receives the positive OR query so snippets still center on
/// matching terms when a chunk matches only a subset of the query words.
///
/// `documents` is **always** qualified as `public.documents` — the `documents`
/// table is never promoted to a dedicated schema; the FK in
/// `tenant_<id>.document_chunks` still points there.
pub async fn hydrate(
    tx: &mut Tx,
    target: &ChunkTarget,
    tenant_id: Uuid,
    chunk_ids: &[Uuid],
    query: &str,
) -> Result<Vec<HitRow>, AppError> {
    let chunk_table = target.table();
    let parsed = build_ranked_or_query(query);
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
        .bind(tenant_id)
        .bind(chunk_ids)
        .bind(&parsed.pos_or)
        .fetch_all(&mut **tx)
        .await
        .map_err(map_db_error)
}

/// Rewritten `websearch_to_tsquery` inputs for ranked-OR retrieval.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RankedOrQuery {
    /// Positive clauses joined with `" OR "` for broad candidate matching and
    /// `ts_rank` scoring (as well as `ts_headline` snippet extraction).
    pos_or: String,
    /// Positive clauses joined with `" "` for `ts_rank_cd` cover-density
    /// proximity boost when all positive clauses appear in the same chunk.
    pos_and: String,
    /// `-excluded` terms/phrases joined with `" "`, or `None` if absent.
    neg: Option<String>,
}

/// Splits a raw user query into positive clauses (joined with `OR` / space)
/// and `-excluded` clauses, preserving quoted phrases and compound tokens
/// (such as `SKU-4471`) while letting PostgreSQL `websearch_to_tsquery` handle
/// stemming, stop words, and forgiving syntax parsing.
fn build_ranked_or_query(query: &str) -> RankedOrQuery {
    let mut pos: Vec<String> = Vec::new();
    let mut neg: Vec<String> = Vec::new();
    let mut seen_pos: HashSet<String> = HashSet::new();
    let mut seen_neg: HashSet<String> = HashSet::new();

    let mut current = String::new();
    let mut in_quotes = false;

    let flush = |token: &mut String,
                 pos: &mut Vec<String>,
                 neg: &mut Vec<String>,
                 seen_pos: &mut HashSet<String>,
                 seen_neg: &mut HashSet<String>| {
        if token.is_empty() {
            return;
        }
        let tok = std::mem::take(token);
        // Skip standalone dashes (e.g. "Handbook - Annual Leave") so pasted
        // headings do not accidentally negate the following word.
        if tok.chars().all(|c| c == '-') {
            return;
        }
        // Skip bare `OR` operators since positive clauses are already joined
        // with `OR`.
        if tok.eq_ignore_ascii_case("or") {
            return;
        }
        let key = tok.to_lowercase();
        if tok.starts_with('-') {
            if seen_neg.insert(key) {
                neg.push(tok);
            }
        } else if seen_pos.insert(key) {
            pos.push(tok);
        }
    };

    for ch in query.chars() {
        if ch == '"' {
            in_quotes = !in_quotes;
            current.push(ch);
        } else if ch.is_whitespace() && !in_quotes {
            flush(
                &mut current,
                &mut pos,
                &mut neg,
                &mut seen_pos,
                &mut seen_neg,
            );
        } else {
            current.push(ch);
        }
    }
    flush(
        &mut current,
        &mut pos,
        &mut neg,
        &mut seen_pos,
        &mut seen_neg,
    );

    RankedOrQuery {
        pos_or: pos.join(" OR "),
        pos_and: pos.join(" "),
        neg: (!neg.is_empty()).then(|| neg.join(" ")),
    }
}

fn to_candidates(rows: Vec<(Uuid,)>) -> Vec<Candidate> {
    rows.into_iter()
        .enumerate()
        .map(|(i, (chunk_id,))| Candidate {
            chunk_id,
            rank: i + 1,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_natural_language_words_with_or_and_deduplicates() {
        let q = build_ranked_or_query("How many annual leave days leave?");
        assert_eq!(q.pos_or, "How OR many OR annual OR leave OR days OR leave?");
        assert_eq!(q.pos_and, "How many annual leave days leave?");
        assert_eq!(q.neg, None);

        let dup = build_ranked_or_query("Leave annual LEAVE policy");
        assert_eq!(dup.pos_or, "Leave OR annual OR policy");
        assert_eq!(dup.pos_and, "Leave annual policy");
        assert_eq!(dup.neg, None);
    }

    #[test]
    fn preserves_quoted_phrases_identifiers_and_negations() {
        let q = build_ranked_or_query("\"annual leave\" SKU-4471 -sick -\"paid time\"");
        assert_eq!(q.pos_or, "\"annual leave\" OR SKU-4471");
        assert_eq!(q.pos_and, "\"annual leave\" SKU-4471");
        assert_eq!(q.neg.as_deref(), Some("-sick -\"paid time\""));
    }

    #[test]
    fn skips_standalone_or_and_separator_dashes() {
        let q = build_ranked_or_query("Handbook - Annual OR Leave");
        assert_eq!(q.pos_or, "Handbook OR Annual OR Leave");
        assert_eq!(q.pos_and, "Handbook Annual Leave");
        assert_eq!(q.neg, None);

        let only_or = build_ranked_or_query("OR ---");
        assert!(only_or.pos_or.is_empty());
        assert!(only_or.pos_and.is_empty());
        assert_eq!(only_or.neg, None);
    }

    #[test]
    fn handles_unbalanced_quotes_and_pure_negation_without_corrupting_operators() {
        let unbal = build_ranked_or_query("foo \"bar baz");
        assert_eq!(unbal.pos_or, "foo OR \"bar baz");
        assert_eq!(unbal.pos_and, "foo \"bar baz");
        assert_eq!(unbal.neg, None);

        let neg_only = build_ranked_or_query("-sick");
        assert!(neg_only.pos_or.is_empty());
        assert!(neg_only.pos_and.is_empty());
        assert_eq!(neg_only.neg.as_deref(), Some("-sick"));
    }
}
