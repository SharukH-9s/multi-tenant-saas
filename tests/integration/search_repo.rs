//! Phase 5 T3: the four search statements against a real database with RLS.
//! Each test ingests a real document through the Phase 4 pipeline (fake
//! embedder), then calls the repository under `begin_tenant_tx`.

use axum::http::StatusCode;
use common_auth::{TenantContext, TenantRole};
use common_config::SearchConfig;
use common_database::{begin_tenant_tx, Tx};
use common_errors::AppError;
use common_messaging::IngestionEvent;
use tenant_saas::{
    domain::chunk::ChunkTarget,
    repositories::search_repo,
    services::ingestion_service::{self, ProcessOutcome},
};
use uuid::Uuid;

use crate::ingestion_support::{fixture, Fixture};

const TEXT: &[u8] =
    b"Zephyrquartz maintenance manual. The annual leave policy allows twenty days. \
Contractors submit invoices monthly. SKU-4471 is the replacement valve.";

/// The shared chunk target used by all unpromoted test tenants.
const SHARED_TARGET: &ChunkTarget = &ChunkTarget::Shared;

async fn ingested() -> Option<Fixture> {
    let f = fixture("manual.txt", TEXT).await?;
    let out = ingestion_service::process(&f.deps, &f.event).await;
    assert!(matches!(out, ProcessOutcome::Succeeded { .. }), "{out:?}");
    Some(f)
}

fn ctx(tenant_id: Uuid) -> TenantContext {
    TenantContext::from_verified_membership(tenant_id, Uuid::new_v4(), TenantRole::Member)
}

async fn tx_for(f: &Fixture, tenant_id: Uuid) -> Tx {
    begin_tenant_tx(&f.app.state.db, &ctx(tenant_id))
        .await
        .unwrap()
}

async fn embed(f: &Fixture, text: &str) -> Vec<f32> {
    f.app
        .state
        .embedder
        .embed(&[text.to_string()])
        .await
        .unwrap()
        .remove(0)
}

async fn chunk_id(f: &Fixture) -> (Uuid, String) {
    sqlx::query_as("SELECT id, content FROM document_chunks WHERE document_id = $1 LIMIT 1")
        .bind(f.document_id)
        .fetch_one(f.app.owner())
        .await
        .unwrap()
}

/// Uploads and ingests an additional single-chunk document into the same
/// tenant, returning `(document_id, chunk_id)`.
async fn ingest_extra(f: &Fixture, filename: &str, content: &[u8]) -> (Uuid, Uuid) {
    let (status, body) = f
        .app
        .upload_file(f.tenant_id, &f.token, filename, content, Some(filename))
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    let document_id: Uuid = body["id"].as_str().unwrap().parse().unwrap();
    let (job_id,): (Uuid,) =
        sqlx::query_as("SELECT id FROM ingestion_jobs WHERE tenant_id = $1 AND document_id = $2")
            .bind(f.tenant_id)
            .bind(document_id)
            .fetch_one(f.app.owner())
            .await
            .unwrap();
    let out = ingestion_service::process(
        &f.deps,
        &IngestionEvent::new(job_id, f.tenant_id, document_id),
    )
    .await;
    assert!(matches!(out, ProcessOutcome::Succeeded { .. }), "{out:?}");
    let (cid,): (Uuid,) =
        sqlx::query_as("SELECT id FROM document_chunks WHERE document_id = $1 LIMIT 1")
            .bind(document_id)
            .fetch_one(f.app.owner())
            .await
            .unwrap();
    (document_id, cid)
}

#[tokio::test]
async fn apply_settings_enables_relaxed_order_iterative_scan() {
    let Some(f) = ingested().await else { return };
    let mut tx = tx_for(&f, f.tenant_id).await;
    let v = embed(&f, "anything").await;
    search_repo::apply_settings(&mut tx, &SearchConfig::default())
        .await
        .unwrap();
    search_repo::vector_candidates(&mut tx, SHARED_TARGET, f.tenant_id, &v, None, 5)
        .await
        .unwrap();
    let shown: String = sqlx::query_scalar("SHOW hnsw.iterative_scan")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(shown, "relaxed_order");

    let plan_cache_mode: String = sqlx::query_scalar("SHOW plan_cache_mode")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(plan_cache_mode, "force_custom_plan");
}

#[tokio::test]
async fn relaxed_is_never_a_working_iterative_scan_value() {
    let Some(f) = ingested().await else { return };
    let mut tx = tx_for(&f, f.tenant_id).await;
    let v = embed(&f, "anything").await;
    let set = sqlx::query("SELECT set_config('hnsw.iterative_scan', 'relaxed', true)")
        .execute(&mut *tx)
        .await;
    if set.is_err() {
        return; // library already loaded on this connection: value rejected
    }
    let _ = search_repo::vector_candidates(&mut tx, SHARED_TARGET, f.tenant_id, &v, None, 5).await;
    let shown: Result<String, _> = sqlx::query_scalar("SHOW hnsw.iterative_scan")
        .fetch_one(&mut *tx)
        .await;
    if let Ok(s) = shown {
        assert_ne!(s, "relaxed");
    }
}

#[tokio::test]
async fn vector_search_with_own_vector_ranks_that_chunk_first() {
    let Some(f) = ingested().await else { return };
    let (id, content) = chunk_id(&f).await;
    let v = embed(&f, &content).await;
    let mut tx = tx_for(&f, f.tenant_id).await;
    let out = search_repo::vector_candidates(&mut tx, SHARED_TARGET, f.tenant_id, &v, None, 5)
        .await
        .unwrap();
    assert_eq!(out[0].chunk_id, id);
    assert_eq!(out[0].rank, 1);
}

#[tokio::test]
async fn lexical_search_finds_word_and_returns_nothing_for_missing_word() {
    let Some(f) = ingested().await else { return };
    let (id, _) = chunk_id(&f).await;
    let mut tx = tx_for(&f, f.tenant_id).await;
    let hit = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "zephyrquartz",
        None,
        5,
    )
    .await
    .unwrap();
    assert_eq!(hit[0].chunk_id, id);
    let ident =
        search_repo::lexical_candidates(&mut tx, SHARED_TARGET, f.tenant_id, "SKU-4471", None, 5)
            .await
            .unwrap();
    assert_eq!(ident.len(), 1);
    let none = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "nonexistentwordxyz",
        None,
        5,
    )
    .await
    .unwrap();
    assert!(none.is_empty());
}

#[tokio::test]
async fn stop_words_and_odd_syntax_never_error() {
    let Some(f) = ingested().await else { return };
    let mut tx = tx_for(&f, f.tenant_id).await;
    let stop =
        search_repo::lexical_candidates(&mut tx, SHARED_TARGET, f.tenant_id, "the and of", None, 5)
            .await
            .unwrap();
    assert!(stop.is_empty());
    for q in [
        "\"annual leave\" -sick",
        "\"unbalanced quote",
        "OR",
        "a & | ! (",
        "\u{27}",
    ] {
        search_repo::lexical_candidates(&mut tx, SHARED_TARGET, f.tenant_id, q, None, 5)
            .await
            .unwrap_or_else(|e| panic!("query {q:?} failed: {e:?}"));
    }
}

#[tokio::test]
async fn document_filter_limits_both_branches_and_does_not_leak() {
    let Some(a) = ingested().await else { return };
    let Some(b) = ingested().await else { return };
    let v = embed(&a, "anything").await;
    let mut tx = tx_for(&a, a.tenant_id).await;

    let own = [a.document_id];
    let lex = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        a.tenant_id,
        "zephyrquartz",
        Some(&own),
        5,
    )
    .await
    .unwrap();
    let vec =
        search_repo::vector_candidates(&mut tx, SHARED_TARGET, a.tenant_id, &v, Some(&own), 5)
            .await
            .unwrap();
    assert_eq!(lex.len(), 1);
    assert_eq!(vec.len(), 1);

    // Another tenant's document id: nothing, and no error.
    let foreign = [b.document_id];
    let lex = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        a.tenant_id,
        "zephyrquartz",
        Some(&foreign),
        5,
    )
    .await
    .unwrap();
    let vec =
        search_repo::vector_candidates(&mut tx, SHARED_TARGET, a.tenant_id, &v, Some(&foreign), 5)
            .await
            .unwrap();
    assert!(lex.is_empty() && vec.is_empty());
}

#[tokio::test]
async fn rls_blocks_other_tenant_even_with_explicit_tenant_id() {
    let Some(a) = ingested().await else { return };
    let Some(b) = ingested().await else { return };
    let mut tx = tx_for(&b, b.tenant_id).await;
    let out = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        a.tenant_id,
        "zephyrquartz",
        None,
        5,
    )
    .await
    .unwrap();
    assert!(out.is_empty());
}

#[tokio::test]
async fn hydrate_returns_plain_snippet_and_drops_deleted_documents() {
    let Some(f) = ingested().await else { return };
    let (id, _) = chunk_id(&f).await;
    let mut tx = tx_for(&f, f.tenant_id).await;
    let rows = search_repo::hydrate(&mut tx, SHARED_TARGET, f.tenant_id, &[id], "annual leave")
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].snippet.contains('<'), "{}", rows[0].snippet);
    assert!(rows[0].snippet.to_lowercase().contains("annual leave"));
    drop(tx);

    sqlx::query("UPDATE documents SET status = 'deleting', deleted_at = now() WHERE id = $1")
        .bind(f.document_id)
        .execute(f.app.owner())
        .await
        .unwrap();
    let mut tx = tx_for(&f, f.tenant_id).await;
    let rows = search_repo::hydrate(&mut tx, SHARED_TARGET, f.tenant_id, &[id], "annual leave")
        .await
        .unwrap();
    assert!(rows.is_empty());
}

#[tokio::test]
async fn statement_timeout_maps_to_service_unavailable() {
    let Some(f) = ingested().await else { return };
    let mut tx = tx_for(&f, f.tenant_id).await;
    sqlx::query("SELECT set_config('statement_timeout', '1', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    let err = sqlx::query("SELECT pg_sleep(1)")
        .execute(&mut *tx)
        .await
        .unwrap_err();
    let mapped = tenant_saas::repositories::db_error::classify_sqlx_error(err);
    assert!(matches!(mapped, AppError::ExternalService(_)), "{mapped:?}");
}

#[tokio::test]
async fn lexical_ranked_or_matches_partial_queries_and_ranks_fuller_closer_matches_first() {
    let Some(f) = ingested().await else { return };

    let (_, exact_close) = ingest_extra(
        &f,
        "exact_close.txt",
        b"The annual leave policy allows twenty five days each year.",
    )
    .await;
    let spread_text = format!(
        "Annual budget summary. {} Employees may leave early. {} See the security policy.",
        "Neutral filler words here. ".repeat(25),
        "More neutral filler words. ".repeat(25),
    );
    let (_, all_spread) = ingest_extra(&f, "all_spread.txt", spread_text.as_bytes()).await;
    let (_, two_terms) = ingest_extra(
        &f,
        "two_terms.txt",
        b"Annual leave accrues monthly for full-time staff.",
    )
    .await;
    let (_, one_repeated) = ingest_extra(
        &f,
        "one_repeated.txt",
        b"Policy policy policy policy policy policy policy policy policy policy overview.",
    )
    .await;

    let mut tx = tx_for(&f, f.tenant_id).await;

    // Ranked OR ordering: all terms close > all terms spread > 2 of 3 terms > 1 term repeated 10x.
    let hits = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "annual leave policy",
        None,
        10,
    )
    .await
    .unwrap();
    let pos = |id: Uuid| {
        hits.iter()
            .position(|c| c.chunk_id == id)
            .unwrap_or_else(|| panic!("expected chunk {id} in {hits:?}"))
    };
    assert!(pos(exact_close) < pos(all_spread), "{hits:?}");
    assert!(pos(all_spread) < pos(two_terms), "{hits:?}");
    assert!(pos(two_terms) < pos(one_repeated), "{hits:?}");

    // Natural-language question with terms absent from the corpus ("many", "vacation", "roll")
    // still matches chunks containing the overlapping terms ("annual", "leave", "days").
    let partial = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "How many vacation annual leave days roll over?",
        None,
        10,
    )
    .await
    .unwrap();
    let ids: Vec<Uuid> = partial.iter().map(|c| c.chunk_id).collect();
    assert!(ids.contains(&exact_close), "{partial:?}");
    assert!(ids.contains(&two_terms), "{partial:?}");
}

#[tokio::test]
async fn lexical_ranked_or_preserves_negations_phrases_and_compound_identifiers() {
    let Some(f) = fixture(
        "valve.txt",
        b"SKU-4471 is a stainless steel valve. Annual leave policy applies.",
    )
    .await
    else {
        return;
    };
    let out = ingestion_service::process(&f.deps, &f.event).await;
    assert!(matches!(out, ProcessOutcome::Succeeded { .. }), "{out:?}");
    let (valve_chunk, _) = chunk_id(&f).await;

    let (_, pump_sick_chunk) = ingest_extra(
        &f,
        "pump.txt",
        b"SKU-5120 is a circulation pump. Annual leave and sick leave rules.",
    )
    .await;
    let (leave_doc, leave_only_chunk) = ingest_extra(
        &f,
        "carryover.txt",
        b"Employees may carry over unused leave into the next quarter.",
    )
    .await;

    let mut tx = tx_for(&f, f.tenant_id).await;

    // Compound identifier stays atomic: SKU-4471 matches only the SKU-4471 chunk, not SKU-5120.
    let sku =
        search_repo::lexical_candidates(&mut tx, SHARED_TARGET, f.tenant_id, "SKU-4471", None, 10)
            .await
            .unwrap();
    let sku_ids: Vec<Uuid> = sku.iter().map(|c| c.chunk_id).collect();
    assert_eq!(sku_ids, vec![valve_chunk]);

    // Ranked OR with `-excluded`: matches chunks with `annual` OR `leave`, excludes `sick`,
    // and ranks the 2-term match strictly above the 1-term match.
    let excl = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "annual leave -sick",
        None,
        10,
    )
    .await
    .unwrap();
    let excl_ids: Vec<Uuid> = excl.iter().map(|c| c.chunk_id).collect();
    assert_eq!(excl_ids, vec![valve_chunk, leave_only_chunk]);
    assert!(!excl_ids.contains(&pump_sick_chunk));

    // Document filter combined with `-excluded` negation.
    let filtered = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "annual leave -sick",
        Some(&[leave_doc]),
        10,
    )
    .await
    .unwrap();
    let filtered_ids: Vec<Uuid> = filtered.iter().map(|c| c.chunk_id).collect();
    assert_eq!(filtered_ids, vec![leave_only_chunk]);

    // Quoted phrase combined with `-excluded`.
    let phrase = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "\"annual leave\" -sick",
        None,
        10,
    )
    .await
    .unwrap();
    let phrase_ids: Vec<Uuid> = phrase.iter().map(|c| c.chunk_id).collect();
    assert_eq!(phrase_ids, vec![valve_chunk]);

    // Standalone separator dash in a pasted title does not exclude the following word.
    let dashed = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "Valve - Annual",
        None,
        10,
    )
    .await
    .unwrap();
    assert_eq!(dashed[0].chunk_id, valve_chunk);

    // Pure negation (and stop-word-only positive + negation) returns [] instead of
    // running a full-table scan on `tsv_content @@ '!sick'`.
    for neg_only in ["-sick", "the and of -sick"] {
        let hits = search_repo::lexical_candidates(
            &mut tx,
            SHARED_TARGET,
            f.tenant_id,
            neg_only,
            None,
            10,
        )
        .await
        .unwrap();
        assert!(
            hits.is_empty(),
            "pure-negation query {neg_only:?} must return [] (got {hits:?})"
        );
    }

    // Embedded inch-mark quotes do not swallow trailing words into a phrase.
    let inch_hits = search_repo::lexical_candidates(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        "12\" valve 6\" steel",
        None,
        10,
    )
    .await
    .unwrap();
    assert_eq!(
        inch_hits.first().map(|c| c.chunk_id),
        Some(valve_chunk),
        "embedded quote query should match valve_chunk: {inch_hits:?}"
    );
}

#[tokio::test]
async fn hydrate_extracts_snippet_around_partial_match_in_long_chunk() {
    let long_body = format!(
        "{}Employees accrue 20 days of annual leave and may roll over up to 10 days. {}",
        "Introductory background boilerplate paragraph without relevant keywords. ".repeat(12),
        "Concluding administrative appendix without matching terminology. ".repeat(12),
    );
    let Some(f) = fixture("long.txt", long_body.as_bytes()).await else {
        return;
    };
    let out = ingestion_service::process(&f.deps, &f.event).await;
    assert!(matches!(out, ProcessOutcome::Succeeded { .. }), "{out:?}");
    let (id, _) = chunk_id(&f).await;

    let mut tx = tx_for(&f, f.tenant_id).await;
    let rows = search_repo::hydrate(
        &mut tx,
        SHARED_TARGET,
        f.tenant_id,
        &[id],
        "How many vacation days roll over?",
    )
    .await
    .unwrap();
    assert_eq!(rows.len(), 1);
    let snippet = rows[0].snippet.to_lowercase();
    assert!(!snippet.contains('<'), "{snippet}");
    assert!(
        snippet.contains("roll") && snippet.contains("days"),
        "expected snippet around partial match, got: {snippet}"
    );

    // RAG path: include_snippets = false skips ts_headline and returns empty snippet
    // while keeping full chunk content intact.
    let parsed = tenant_saas::domain::search::build_ranked_or_query("roll over");
    let no_snip =
        search_repo::hydrate_parsed(&mut tx, SHARED_TARGET, f.tenant_id, &[id], &parsed, false)
            .await
            .unwrap();
    assert_eq!(no_snip.len(), 1);
    assert!(no_snip[0].snippet.is_empty());
    assert!(no_snip[0].content.contains("annual leave"));

    // Empty chunk_ids short-circuits without hitting the DB.
    let empty =
        search_repo::hydrate_parsed(&mut tx, SHARED_TARGET, f.tenant_id, &[], &parsed, true)
            .await
            .unwrap();
    assert!(empty.is_empty());
}
