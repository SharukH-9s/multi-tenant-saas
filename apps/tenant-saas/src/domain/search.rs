//! Search request validation and Reciprocal Rank Fusion. Pure: no I/O.
//!
//! ADR-008 S8: fusion runs in Rust so ties and ordering are deterministic and
//! unit-testable without a database.

use std::collections::{HashMap, HashSet, VecDeque};

use common_config::SearchConfig;
use common_errors::AppError;
use uuid::Uuid;

const MAX_DOCUMENT_IDS: usize = 100;

/// A validated search request.
#[derive(Debug, Clone, PartialEq)]
pub struct SearchQuery {
    pub text: String,
    pub limit: usize,
    /// `None` means no document filter.
    pub document_ids: Option<Vec<Uuid>>,
}

impl SearchQuery {
    /// Trims the text, rejects empty or over-long text (counted in chars) and
    /// rejects a limit outside `1..=max_limit` instead of clamping it. An empty
    /// `document_ids` list means no filter; more than 100 is rejected;
    /// duplicates are removed (first occurrence kept).
    pub fn parse(
        text: &str,
        limit: Option<usize>,
        document_ids: Option<Vec<Uuid>>,
        cfg: &SearchConfig,
    ) -> Result<Self, AppError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::Validation("query must not be empty".into()));
        }
        if text.chars().count() > cfg.query_max_chars {
            return Err(AppError::Validation(format!(
                "query must be at most {} characters",
                cfg.query_max_chars
            )));
        }

        let limit = limit.unwrap_or(cfg.default_limit);
        if limit == 0 || limit > cfg.max_limit {
            return Err(AppError::Validation(format!(
                "limit must be between 1 and {}",
                cfg.max_limit
            )));
        }

        let document_ids = match document_ids {
            None => None,
            Some(ids) if ids.is_empty() => None,
            Some(ids) if ids.len() > MAX_DOCUMENT_IDS => {
                return Err(AppError::Validation(format!(
                    "document_ids must contain at most {MAX_DOCUMENT_IDS} ids"
                )));
            }
            Some(ids) => {
                let mut seen = HashSet::new();
                Some(ids.into_iter().filter(|id| seen.insert(*id)).collect())
            }
        };

        Ok(Self {
            text: text.to_string(),
            limit,
            document_ids,
        })
    }
}

/// A chunk's position in one branch's result list. `rank` is 1-based.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Candidate {
    pub chunk_id: Uuid,
    pub document_id: Uuid,
    pub rank: usize,
}

/// A chunk after fusion.
#[derive(Debug, Clone, PartialEq)]
pub struct Fused {
    pub chunk_id: Uuid,
    pub document_id: Uuid,
    pub score: f64,
    pub vector_rank: Option<usize>,
    pub lexical_rank: Option<usize>,
}

impl Fused {
    fn empty(chunk_id: Uuid, document_id: Uuid) -> Self {
        Self {
            chunk_id,
            document_id,
            score: 0.0,
            vector_rank: None,
            lexical_rank: None,
        }
    }

    fn best_rank(&self) -> usize {
        match (self.vector_rank, self.lexical_rank) {
            (Some(v), Some(l)) => v.min(l),
            (Some(r), None) | (None, Some(r)) => r,
            (None, None) => usize::MAX,
        }
    }
}

/// Reciprocal Rank Fusion over all candidates without truncation:
/// `score = sum(1 / (k + rank))` over the branches a chunk appears in.
/// Order: score desc, best single rank asc, chunk_id asc.
/// If a chunk repeats inside one list, its best rank is used once.
pub fn rrf_all(vector: &[Candidate], lexical: &[Candidate], k: u32) -> Vec<Fused> {
    let mut by_chunk: HashMap<Uuid, Fused> = HashMap::new();

    for c in vector {
        let e = by_chunk
            .entry(c.chunk_id)
            .or_insert_with(|| Fused::empty(c.chunk_id, c.document_id));
        e.vector_rank = Some(e.vector_rank.map_or(c.rank, |r| r.min(c.rank)));
    }
    for c in lexical {
        let e = by_chunk
            .entry(c.chunk_id)
            .or_insert_with(|| Fused::empty(c.chunk_id, c.document_id));
        e.lexical_rank = Some(e.lexical_rank.map_or(c.rank, |r| r.min(c.rank)));
    }

    let k = f64::from(k);
    let mut out: Vec<Fused> = by_chunk
        .into_values()
        .map(|mut f| {
            f.score = [f.vector_rank, f.lexical_rank]
                .into_iter()
                .flatten()
                .map(|r| 1.0 / (k + r as f64))
                .sum();
            f
        })
        .collect();

    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.best_rank().cmp(&b.best_rank()))
            .then(a.chunk_id.cmp(&b.chunk_id))
    });
    out
}

/// Reciprocal Rank Fusion truncated to `limit`.
pub fn rrf(vector: &[Candidate], lexical: &[Candidate], k: u32, limit: usize) -> Vec<Fused> {
    let mut out = rrf_all(vector, lexical, k);
    out.truncate(limit);
    out
}

/// Pure post-RRF balanced multi-document selection:
///
/// 1. Single filtered document (`filter_doc_ids == Some(ids)` with `ids.len() == 1`):
///    no per-document cap; returns top `limit` in pure RRF order.
/// 2. Multiple filtered documents (`filter_doc_ids == Some(ids)` with `ids.len() >= 2`):
///    round-robin interleaving across documents ordered by each document's best RRF
///    rank (tie-broken by `document_id`), ensuring fair representation inside `limit`
///    and `RAG_MAX_CONTEXT_TOKENS`.
/// 3. Unfiltered workspace search (`filter_doc_ids` is `None` or empty):
///    when 2+ distinct documents appear in `fused`, applies a soft per-document cap
///    of `ceil(limit / 2)` in Pass 1 and backfills remaining slots from skipped
///    candidates in RRF order in Pass 2.
pub fn select_balanced_fused(
    mut fused: Vec<Fused>,
    limit: usize,
    filter_doc_ids: Option<&[Uuid]>,
) -> Vec<Fused> {
    if limit == 0 || fused.is_empty() {
        return Vec::new();
    }

    let filter_len = filter_doc_ids.map_or(0, <[Uuid]>::len);
    if filter_len == 1 {
        fused.truncate(limit);
        return fused;
    }

    if filter_len >= 2 {
        let mut buckets: HashMap<Uuid, VecDeque<Fused>> = HashMap::new();
        let mut first_pos: HashMap<Uuid, usize> = HashMap::new();

        for (idx, item) in fused.into_iter().enumerate() {
            first_pos.entry(item.document_id).or_insert(idx);
            buckets.entry(item.document_id).or_default().push_back(item);
        }

        let mut doc_order: Vec<Uuid> = buckets.keys().copied().collect();
        doc_order.sort_by(|a, b| first_pos[a].cmp(&first_pos[b]).then_with(|| a.cmp(b)));

        let mut out = Vec::with_capacity(limit);
        while out.len() < limit {
            let mut progressed = false;
            for doc_id in &doc_order {
                if out.len() >= limit {
                    break;
                }
                if let Some(item) = buckets.get_mut(doc_id).and_then(VecDeque::pop_front) {
                    out.push(item);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        return out;
    }

    // Unfiltered search: apply soft cap ceil(limit / 2) only when 2+ documents appear.
    let distinct_docs: HashSet<Uuid> = fused.iter().map(|f| f.document_id).collect();
    if distinct_docs.len() <= 1 {
        fused.truncate(limit);
        return fused;
    }

    let cap = limit.div_ceil(2);
    let mut counts: HashMap<Uuid, usize> = HashMap::with_capacity(distinct_docs.len());
    let mut out = Vec::with_capacity(limit);
    let mut skipped = Vec::new();

    for item in fused {
        let count = counts.entry(item.document_id).or_insert(0);
        if out.len() < limit && *count < cap {
            *count += 1;
            out.push(item);
        } else {
            skipped.push(item);
        }
    }

    for item in skipped {
        if out.len() >= limit {
            break;
        }
        out.push(item);
    }

    out
}

/// Rewritten `websearch_to_tsquery` inputs for ranked-OR lexical retrieval.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedOrQuery {
    /// Positive clauses joined with `" OR "` for broad candidate matching,
    /// `ts_rank` scoring, and `ts_headline` snippet extraction.
    pub pos_or: String,
    /// Positive clauses joined with `" "` for `ts_rank_cd` cover-density
    /// proximity boost when all positive clauses appear in the same chunk.
    pub pos_and: String,
    /// `-excluded` terms/phrases joined with `" "`, or `None` if absent.
    pub neg: Option<String>,
}

/// Splits a raw user query into positive clauses (joined with `OR` / space)
/// and `-excluded` clauses, preserving quoted phrases and compound tokens
/// (such as `SKU-4471`) while letting PostgreSQL `websearch_to_tsquery` handle
/// stemming, stop words, and forgiving syntax parsing.
///
/// Only quotes that open a token (`"phrase"` or `-"phrase"`) enter phrase mode;
/// embedded mid-word quotes (such as `12" pipe 6" valve`) are stripped so they
/// neither swallow the rest of the query nor accidentally pair inside
/// `websearch_to_tsquery`.
pub fn build_ranked_or_query(query: &str) -> RankedOrQuery {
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
        // Skip empty quotes (`""` / `-""`).
        if tok == "\"\"" || tok == "-\"\"" {
            return;
        }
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
            if in_quotes {
                in_quotes = false;
                current.push(ch);
            } else if current.is_empty() || current == "-" {
                in_quotes = true;
                current.push(ch);
            }
            // Embedded mid-word quotes (e.g. `12"`) are stripped so they never
            // start a runaway phrase or accidentally pair with a later `"`.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    fn list(ids: &[u128]) -> Vec<Candidate> {
        ids.iter()
            .enumerate()
            .map(|(i, n)| Candidate {
                chunk_id: id(*n),
                document_id: id(100),
                rank: i + 1,
            })
            .collect()
    }

    fn cfg() -> SearchConfig {
        SearchConfig::default()
    }

    #[test]
    fn chunk_in_both_lists_at_rank_one_scores_double_and_wins() {
        let out = rrf(&list(&[1, 2]), &list(&[1, 3]), 60, 10);
        assert_eq!(out[0].chunk_id, id(1));
        assert!((out[0].score - 2.0 / 61.0).abs() < 1e-12);
        assert_eq!(out[0].vector_rank, Some(1));
        assert_eq!(out[0].lexical_rank, Some(1));
    }

    #[test]
    fn equal_scores_break_by_chunk_id() {
        let out = rrf(&list(&[9]), &list(&[5]), 60, 10);
        assert_eq!(out[0].score, out[1].score);
        assert_eq!(out[0].chunk_id, id(5));
        assert_eq!(out[1].chunk_id, id(9));
    }

    #[test]
    fn both_lists_at_rank_two_beat_rank_one_in_one_list() {
        // chunk 7: rank 2 in both = 2/62; chunk 1: rank 1 in one list = 1/61
        let out = rrf(&list(&[1, 7]), &list(&[2, 7]), 60, 10);
        assert_eq!(out[0].chunk_id, id(7));
        assert!((out[0].score - 2.0 / 62.0).abs() < 1e-12);
        assert!((out[1].score - 1.0 / 61.0).abs() < 1e-12);
    }

    #[test]
    fn empty_vector_list_gives_lexical_order() {
        let out = rrf(&[], &list(&[4, 3, 2]), 60, 10);
        let ids: Vec<_> = out.iter().map(|f| f.chunk_id).collect();
        assert_eq!(ids, vec![id(4), id(3), id(2)]);
        assert!(out.iter().all(|f| f.vector_rank.is_none()));
    }

    #[test]
    fn both_empty_gives_empty() {
        assert!(rrf(&[], &[], 60, 10).is_empty());
    }

    #[test]
    fn limit_truncates_after_sorting() {
        let out = rrf(&list(&[1, 2, 3]), &list(&[4, 5]), 60, 2);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].chunk_id, id(1));
        assert_eq!(out[1].chunk_id, id(4));
    }

    #[test]
    fn same_input_gives_identical_output() {
        let v = list(&[1, 2, 3, 4]);
        let l = list(&[4, 3, 9, 1]);
        assert_eq!(rrf(&v, &l, 60, 10), rrf(&v, &l, 60, 10));
    }

    #[test]
    fn duplicate_within_one_list_keeps_best_rank_once() {
        let dup = vec![
            Candidate {
                chunk_id: id(1),
                document_id: id(100),
                rank: 3,
            },
            Candidate {
                chunk_id: id(1),
                document_id: id(100),
                rank: 1,
            },
        ];
        let out = rrf(&dup, &[], 60, 10);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].vector_rank, Some(1));
        assert!((out[0].score - 1.0 / 61.0).abs() < 1e-12);
    }

    fn fused_item(chunk: u128, doc: u128, score: f64) -> Fused {
        Fused {
            chunk_id: id(chunk),
            document_id: id(doc),
            score,
            vector_rank: Some(1),
            lexical_rank: None,
        }
    }

    #[test]
    fn balanced_selection_single_filtered_doc_has_no_cap() {
        let fused: Vec<Fused> = (1..=8)
            .map(|i| fused_item(i, 10, 1.0 / (i as f64)))
            .collect();
        let selected = select_balanced_fused(fused, 8, Some(&[id(10)]));
        let chunk_ids: Vec<Uuid> = selected.iter().map(|f| f.chunk_id).collect();
        assert_eq!(chunk_ids, (1..=8).map(id).collect::<Vec<_>>());
    }

    #[test]
    fn balanced_selection_multi_filtered_docs_round_robins_and_handles_exhaustion() {
        // Doc 10 holds ranks 1..=7; Doc 20 holds ranks 8..=10.
        let mut fused = Vec::new();
        for i in 1..=7u128 {
            fused.push(fused_item(i, 10, 1.0 - (i as f64) * 0.01));
        }
        for i in 8..=10u128 {
            fused.push(fused_item(i, 20, 0.5 - (i as f64) * 0.01));
        }
        let filter = [id(10), id(20)];
        let selected = select_balanced_fused(fused, 8, Some(&filter));
        let pairs: Vec<(u128, u128)> = selected
            .iter()
            .map(|f| (f.chunk_id.as_u128(), f.document_id.as_u128()))
            .collect();
        // Doc 10 has 7 items, Doc 20 has 3 items: [A1, B1, A2, B2, A3, B3, A4, A5]
        assert_eq!(
            pairs,
            vec![
                (1, 10),
                (8, 20),
                (2, 10),
                (9, 20),
                (3, 10),
                (10, 20),
                (4, 10),
                (5, 10),
            ]
        );
    }

    #[test]
    fn balanced_selection_unfiltered_soft_caps_and_backfills() {
        // Case A: Doc 10 has 6 high-ranked chunks, Doc 20 has 5 -> cap ceil(8/2)=4 gives 4 + 4.
        let mut fused = Vec::new();
        for i in 1..=6u128 {
            fused.push(fused_item(i, 10, 1.0 - (i as f64) * 0.01));
        }
        for i in 11..=15u128 {
            fused.push(fused_item(i, 20, 0.5 - (i as f64) * 0.01));
        }
        let selected = select_balanced_fused(fused, 8, None);
        let doc10_count = selected.iter().filter(|f| f.document_id == id(10)).count();
        let doc20_count = selected.iter().filter(|f| f.document_id == id(20)).count();
        assert_eq!(selected.len(), 8);
        assert_eq!(doc10_count, 4);
        assert_eq!(doc20_count, 4);

        // Case B: Doc 10 has 7 chunks, Doc 20 has only 2 chunks -> Pass 1 admits 4+2=6,
        // Pass 2 backfills 2 remaining chunks from Doc 10 to fill limit=8.
        let mut sparse = Vec::new();
        for i in 1..=7u128 {
            sparse.push(fused_item(i, 10, 1.0 - (i as f64) * 0.01));
        }
        for i in 101..=102u128 {
            sparse.push(fused_item(i, 20, 0.4 - (i as f64) * 0.001));
        }
        let backfilled = select_balanced_fused(sparse, 8, Some(&[]));
        assert_eq!(backfilled.len(), 8);
        assert_eq!(
            backfilled
                .iter()
                .filter(|f| f.document_id == id(20))
                .count(),
            2
        );

        // Case C: Only 1 distinct document in candidate pool -> no cap applied.
        let single_pool: Vec<Fused> = (1..=8)
            .map(|i| fused_item(i, 10, 1.0 - (i as f64) * 0.01))
            .collect();
        assert_eq!(select_balanced_fused(single_pool, 8, None).len(), 8);
    }

    #[test]
    fn parse_trims_and_applies_default_limit() {
        let q = SearchQuery::parse("  hello  ", None, None, &cfg()).unwrap();
        assert_eq!(q.text, "hello");
        assert_eq!(q.limit, cfg().default_limit);
        assert_eq!(q.document_ids, None);
    }

    #[test]
    fn parse_rejects_bad_input() {
        let c = cfg();
        let too_long = "a".repeat(c.query_max_chars + 1);
        let many: Vec<Uuid> = (0..101).map(id).collect();
        let cases = vec![
            SearchQuery::parse("  ", None, None, &c),
            SearchQuery::parse(&too_long, None, None, &c),
            SearchQuery::parse("q", Some(0), None, &c),
            SearchQuery::parse("q", Some(c.max_limit + 1), None, &c),
            SearchQuery::parse("q", None, Some(many), &c),
        ];
        for r in cases {
            assert!(matches!(r, Err(AppError::Validation(_))), "{r:?}");
        }
    }

    #[test]
    fn parse_empty_document_ids_means_no_filter_and_dedupes() {
        let c = cfg();
        let q = SearchQuery::parse("q", None, Some(vec![]), &c).unwrap();
        assert_eq!(q.document_ids, None);
        let q = SearchQuery::parse("q", None, Some(vec![id(2), id(1), id(2)]), &c).unwrap();
        assert_eq!(q.document_ids, Some(vec![id(2), id(1)]));
    }

    #[test]
    fn parse_counts_chars_not_bytes() {
        let c = cfg();
        let exact = "é".repeat(c.query_max_chars);
        assert!(SearchQuery::parse(&exact, None, None, &c).is_ok());
        let over = "é".repeat(c.query_max_chars + 1);
        assert!(SearchQuery::parse(&over, None, None, &c).is_err());
    }

    #[test]
    fn ranked_or_joins_natural_language_words_and_deduplicates() {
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
    fn ranked_or_preserves_quoted_phrases_identifiers_and_negations() {
        let q = build_ranked_or_query("\"annual leave\" SKU-4471 -sick -\"paid time\"");
        assert_eq!(q.pos_or, "\"annual leave\" OR SKU-4471");
        assert_eq!(q.pos_and, "\"annual leave\" SKU-4471");
        assert_eq!(q.neg.as_deref(), Some("-sick -\"paid time\""));
    }

    #[test]
    fn ranked_or_skips_standalone_or_and_separator_dashes() {
        let q = build_ranked_or_query("Handbook - Annual OR Leave");
        assert_eq!(q.pos_or, "Handbook OR Annual OR Leave");
        assert_eq!(q.pos_and, "Handbook Annual Leave");
        assert_eq!(q.neg, None);

        let only_or = build_ranked_or_query("OR --- \"\"");
        assert!(only_or.pos_or.is_empty());
        assert!(only_or.pos_and.is_empty());
        assert_eq!(only_or.neg, None);
    }

    #[test]
    fn ranked_or_handles_unbalanced_and_embedded_quotes_safely() {
        let unbal = build_ranked_or_query("foo \"bar baz");
        assert_eq!(unbal.pos_or, "foo OR \"bar baz");
        assert_eq!(unbal.pos_and, "foo \"bar baz");
        assert_eq!(unbal.neg, None);

        // Mid-word inch marks must NOT swallow the remainder of the query into a phrase
        // or leave stray quotes that websearch_to_tsquery would pair together.
        let inch = build_ranked_or_query("12\" pipe 6\" valve");
        assert_eq!(inch.pos_or, "12 OR pipe OR 6 OR valve");
        assert_eq!(inch.pos_and, "12 pipe 6 valve");
        assert_eq!(inch.neg, None);

        let neg_only = build_ranked_or_query("-sick");
        assert!(neg_only.pos_or.is_empty());
        assert!(neg_only.pos_and.is_empty());
        assert_eq!(neg_only.neg.as_deref(), Some("-sick"));
    }
}
