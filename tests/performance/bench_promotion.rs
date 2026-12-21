//! Live promotion performance benchmark (Phase 5, Task 13).
//!
//! Measures the real operational characteristics of the 5-phase promotion
//! protocol on `tenant_saas_bench` under concurrent search reads and chunk
//! writes (without calling any external embedding API):
//!
//! 1. Phase 0 DDL time
//! 2. Phase 1 batched pre-copy wall time & rows/sec
//! 3. Phase 1b HNSW CONCURRENTLY (`m=24, ef_construction=128`) build time & index size
//! 4. Phase 2+3 write-fence cutover pause duration (ms) — exact `NOT EXISTS` delta sync + flip
//! 5. Live concurrent hybrid search: 0 errors, before-vs-after P50/P95/P99 latency drop
//! 6. Live concurrent writes: 0 lost writes, max writer wait across cutover, exact post-cutover routing
//! 7. Phase 5 deferred batched cleanup wall time & rows/sec (while search stays live)
//!
//! Usage:
//!   cargo run --release -p integration-tests --bin bench_promotion
//!
//! Environment:
//!   DATABASE_BENCH_URL          db_owner DSN for `tenant_saas_bench`
//!   DATABASE_BENCH_RUNTIME_URL  app_runtime DSN for `tenant_saas_bench`

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use common_auth::{TenantContext, TenantRole};
use common_config::SearchConfig;
use common_database::begin_tenant_tx;
use serde_json::json;
use sqlx::{postgres::PgPoolOptions, PgPool};
use tenant_saas::{
    domain::{
        chunk::{ChunkTarget, ValidatedSchema},
        search::rrf,
    },
    repositories::{
        chunk_repo::{self, NewChunk},
        search_repo,
        tenant_repo::{self, ChunkWriteTarget},
    },
    services::promotion_service::{self, PromotionOptions},
};
use uuid::Uuid;

const SEED: u64 = 42;
const LEXICAL_QUERY: &str = "compliance retention policy";

#[derive(Default)]
struct SearchStats {
    shared_ms: Vec<f64>,
    dedicated_ms: Vec<f64>,
    cleanup_ms: Vec<f64>,
    errors: u64,
    empty_hits: u64,
}

#[derive(Default)]
struct WriteStats {
    shared_writes: Vec<Uuid>,
    dedicated_writes: Vec<Uuid>,
    latencies_ms: Vec<f64>,
    fenced_skips: u64,
    errors: u64,
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() as f64 - 1.0) * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn parse_vector_text(raw: &str) -> Vec<f32> {
    raw.trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .map(|s| s.trim().parse::<f32>().expect("valid vector float"))
        .collect()
}

fn l2_normalize(v: &mut [f32]) {
    let norm = v
        .iter()
        .map(|x| (*x as f64) * (*x as f64))
        .sum::<f64>()
        .sqrt()
        .max(1e-12);
    for x in v.iter_mut() {
        *x = (*x as f64 / norm) as f32;
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    let owner_url = std::env::var("DATABASE_BENCH_URL").unwrap_or_else(|_| {
        std::env::var("DATABASE_MIGRATION_URL")
            .expect("DATABASE_BENCH_URL or DATABASE_MIGRATION_URL required")
            .replace("/tenant_saas", "/tenant_saas_bench")
    });
    let runtime_url = std::env::var("DATABASE_BENCH_RUNTIME_URL").unwrap_or_else(|_| {
        std::env::var("DATABASE_URL")
            .expect("DATABASE_BENCH_RUNTIME_URL or DATABASE_URL required")
            .replace("/tenant_saas", "/tenant_saas_bench")
    });

    let owner_pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(Duration::from_secs(15))
        .connect(&owner_url)
        .await?;
    let runtime_pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(Duration::from_secs(15))
        .connect(&runtime_url)
        .await?;

    let large_tenant_id = Uuid::from_u128((0xDEAD_BEEF_u128 << 96) | (SEED as u128));
    let large_user_id = Uuid::from_u128((0xDEAD_FACE_u128 << 96) | (SEED as u128));
    let schema = ValidatedSchema::default_for_tenant(large_tenant_id);
    let schema_name = schema.as_str().to_owned();

    // Ensure clean starting state for large tenant (unpromoted, no leftover schema or prior live-promo docs).
    let opts = PromotionOptions::default();
    let _ = promotion_service::rollback_promotion(&owner_pool, large_tenant_id, &opts).await;
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(&owner_pool)
    .await?;
    sqlx::query("DELETE FROM public.documents WHERE tenant_id = $1 AND object_key LIKE 'bench/live-promo/%'")
        .bind(large_tenant_id)
        .execute(&owner_pool)
        .await?;

    let (initial_public_chunks,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE tenant_id = $1")
            .bind(large_tenant_id)
            .fetch_one(&owner_pool)
            .await?;
    let (total_public_chunks,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks")
            .fetch_one(&owner_pool)
            .await?;

    println!("============================================================");
    println!("  Task 13 — Live 5-Phase Promotion Benchmark");
    println!("============================================================");
    println!("Large Tenant ID      : {large_tenant_id}");
    println!("Target Schema        : {schema_name}");
    println!(
        "Large Tenant Chunks  : {initial_public_chunks} (of {total_public_chunks} total in public)"
    );
    println!("Copy/Cleanup Batch   : {}", opts.copy_batch_size);
    println!("------------------------------------------------------------");

    // Sample a real in-distribution vector from the large tenant for search queries.
    let (vec_text,): (String,) = sqlx::query_as(
        "SELECT embedding::text FROM public.document_chunks WHERE tenant_id = $1 LIMIT 1",
    )
    .bind(large_tenant_id)
    .fetch_one(&owner_pool)
    .await?;
    let mut query_vec = parse_vector_text(&vec_text);
    for (i, v) in query_vec.iter_mut().enumerate() {
        *v += if i % 2 == 0 { 0.01 } else { -0.01 };
    }
    l2_normalize(&mut query_vec);
    let query_vec = Arc::new(query_vec);

    // Flags controlling background load tasks.
    let stop_readers = Arc::new(AtomicBool::new(false));
    let stop_writers = Arc::new(AtomicBool::new(false));
    let in_cleanup_phase = Arc::new(AtomicBool::new(false));

    // ── Spawn live concurrent search reader (app_runtime) ────────────────────
    let reader_handle = tokio::spawn({
        let pool = runtime_pool.clone();
        let stop = stop_readers.clone();
        let in_cleanup = in_cleanup_phase.clone();
        let qvec = query_vec.clone();
        async move {
            let ctx = TenantContext::from_verified_membership(
                large_tenant_id,
                large_user_id,
                TenantRole::Owner,
            );
            let search_cfg = SearchConfig {
                ef_search: 100,
                statement_timeout_ms: 15_000,
                ..SearchConfig::default()
            };
            let mut stats = SearchStats::default();

            while !stop.load(Ordering::Relaxed) {
                let t0 = Instant::now();
                let res = run_one_search(&pool, &ctx, &search_cfg, &qvec).await;
                let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;

                match res {
                    Ok((is_shared, hit_count)) => {
                        if hit_count == 0 {
                            stats.empty_hits += 1;
                        }
                        if in_cleanup.load(Ordering::Relaxed) {
                            stats.cleanup_ms.push(elapsed_ms);
                        } else if is_shared {
                            stats.shared_ms.push(elapsed_ms);
                        } else {
                            stats.dedicated_ms.push(elapsed_ms);
                        }
                    }
                    Err(e) => {
                        eprintln!("  [search error] {e}");
                        stats.errors += 1;
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            stats
        }
    });

    // ── Spawn live concurrent chunk writer (app_runtime, advisory-lock fenced)
    let writer_handle = tokio::spawn({
        let pool = runtime_pool.clone();
        let stop = stop_writers.clone();
        let qvec = query_vec.clone();
        async move {
            let ctx = TenantContext::from_verified_membership(
                large_tenant_id,
                large_user_id,
                TenantRole::Owner,
            );
            let mut stats = WriteStats::default();
            let mut seq = 0u64;

            while !stop.load(Ordering::Relaxed) {
                seq += 1;
                let t0 = Instant::now();
                match run_one_write(&pool, &ctx, &qvec, seq).await {
                    Ok(WriteOutcome::Committed { doc_id, is_shared }) => {
                        let ms = t0.elapsed().as_secs_f64() * 1000.0;
                        stats.latencies_ms.push(ms);
                        if is_shared {
                            stats.shared_writes.push(doc_id);
                        } else {
                            stats.dedicated_writes.push(doc_id);
                        }
                    }
                    Ok(WriteOutcome::Fenced) => {
                        stats.fenced_skips += 1;
                    }
                    Err(e) => {
                        eprintln!("  [write error] {e}");
                        stats.errors += 1;
                    }
                }
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            stats
        }
    });

    // Let baseline readers/writers run briefly before promotion starts.
    tokio::time::sleep(Duration::from_secs(2)).await;

    // ── Run Phases 0 → 4 (promote_tenant) ────────────────────────────────────
    println!("Starting live promote_tenant (Phases 0-4)...");
    let promo_report =
        promotion_service::promote_tenant(&owner_pool, large_tenant_id, &schema_name, &opts)
            .await
            .map_err(|e| anyhow::anyhow!("promote_tenant failed: {e:?}"))?;

    // Keep concurrent readers & writers running for 5s post-cutover to measure
    // steady-state dedicated search latency and direct-to-dedicated writes.
    tokio::time::sleep(Duration::from_secs(5)).await;
    stop_writers.store(true, Ordering::Relaxed);
    let write_stats = writer_handle.await?;

    // Verify zero lost writes across the cutover boundary!
    let all_written_docs: Vec<Uuid> = write_stats
        .shared_writes
        .iter()
        .chain(write_stats.dedicated_writes.iter())
        .copied()
        .collect();
    let (present_in_dedicated,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
        format!(
            "SELECT count(DISTINCT document_id) FROM {schema_name}.document_chunks \
              WHERE tenant_id = $1 AND document_id = ANY($2)"
        )
        .as_str(),
    ))
    .bind(large_tenant_id)
    .bind(&all_written_docs)
    .fetch_one(&owner_pool)
    .await?;

    let (post_dedicated_total,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT count(*) FROM {schema_name}.document_chunks WHERE tenant_id = $1").as_str(),
    ))
    .bind(large_tenant_id)
    .fetch_one(&owner_pool)
    .await?;

    // Measure dedicated relation & index sizes.
    let sizes: Vec<(String, i64)> = sqlx::query_as(
        "SELECT c.relname, pg_relation_size(c.oid)
           FROM pg_class c
           JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = $1
            AND c.relkind IN ('r', 'i')
          ORDER BY pg_relation_size(c.oid) DESC",
    )
    .bind(&schema_name)
    .fetch_all(&owner_pool)
    .await?;

    // ── Run Phase 5 deferred cleanup while searches keep running ─────────────
    in_cleanup_phase.store(true, Ordering::Relaxed);
    let dry_report =
        promotion_service::cleanup_public_chunks(&owner_pool, large_tenant_id, &opts, true).await?;
    println!(
        "Phase 5 dry-run verified: {} public rows ready to delete ({} ms)",
        dry_report.remaining_public_rows, dry_report.duration_ms
    );

    let cleanup_report =
        promotion_service::cleanup_public_chunks(&owner_pool, large_tenant_id, &opts, false)
            .await?;

    // Brief post-cleanup search tail, then stop readers.
    tokio::time::sleep(Duration::from_secs(2)).await;
    stop_readers.store(true, Ordering::Relaxed);
    let mut search_stats = reader_handle.await?;

    // ── Print Benchmark Summary ──────────────────────────────────────────────
    search_stats
        .shared_ms
        .sort_by(|a, b| a.partial_cmp(b).unwrap());
    search_stats
        .dedicated_ms
        .sort_by(|a, b| a.partial_cmp(b).unwrap());
    search_stats
        .cleanup_ms
        .sort_by(|a, b| a.partial_cmp(b).unwrap());

    let mut write_lat = write_stats.latencies_ms.clone();
    write_lat.sort_by(|a, b| a.partial_cmp(b).unwrap());

    let pre_copy_rps = if promo_report.phase1_pre_copy_ms > 0 {
        promo_report.pre_copy_rows as f64 / (promo_report.phase1_pre_copy_ms as f64 / 1000.0)
    } else {
        0.0
    };
    let cleanup_rps = if cleanup_report.duration_ms > 0 {
        cleanup_report.deleted_rows as f64 / (cleanup_report.duration_ms as f64 / 1000.0)
    } else {
        0.0
    };

    println!("\n=== Phase Timings (Phases 0-4) ===");
    println!(
        "  Phase 0 (DDL)                 : {} ms",
        promo_report.phase0_ddl_ms
    );
    println!(
        "  Phase 1 (Pre-Copy, {} batches): {} ms ({} rows, {:.0} rows/s)",
        promo_report.pre_copy_batches,
        promo_report.phase1_pre_copy_ms,
        promo_report.pre_copy_rows,
        pre_copy_rps
    );
    println!(
        "  Phase 1b (GIN CONCURRENTLY)   : {} ms ({:.2} s)",
        promo_report.phase1b_gin_ms,
        promo_report.phase1b_gin_ms as f64 / 1000.0
    );
    println!(
        "  Phase 1b (HNSW m=24/ef=128)   : {} ms ({:.2} s)",
        promo_report.phase1b_hnsw_ms,
        promo_report.phase1b_hnsw_ms as f64 / 1000.0
    );
    println!(
        "  Phase 1c (Lock-Free Catch-Up) : {} ms (inserted={}, pruned={})",
        promo_report.phase1c_catchup_ms,
        promo_report.catchup_inserted_rows,
        promo_report.catchup_pruned_rows
    );
    println!(
        "  Phase 2+3 (Fence/Delta/Flip)  : {} ms (delta_inserted={}, delta_pruned={})",
        promo_report.phase2_3_cutover_ms,
        promo_report.delta_inserted_rows,
        promo_report.delta_pruned_rows
    );
    println!(
        "  Total Phases 0-4              : {} ms ({:.2} s)",
        promo_report.total_ms,
        promo_report.total_ms as f64 / 1000.0
    );
    println!(
        "  Parity at Cutover             : public={} dedicated={}",
        promo_report.public_chunk_count, promo_report.dedicated_chunk_count
    );

    println!("\n=== Dedicated Schema Relation Sizes ===");
    for (name, bytes) in &sizes {
        println!("  {name:<36} : {:.2} MiB", *bytes as f64 / 1_048_576.0);
    }

    println!("\n=== Live Concurrent Search Continuity ===");
    println!(
        "  Pre-cutover (shared)     n={:<4} : P50={:.2} ms | P95={:.2} ms | P99={:.2} ms",
        search_stats.shared_ms.len(),
        percentile(&search_stats.shared_ms, 0.50),
        percentile(&search_stats.shared_ms, 0.95),
        percentile(&search_stats.shared_ms, 0.99),
    );
    println!(
        "  Post-cutover (dedicated) n={:<4} : P50={:.2} ms | P95={:.2} ms | P99={:.2} ms",
        search_stats.dedicated_ms.len(),
        percentile(&search_stats.dedicated_ms, 0.50),
        percentile(&search_stats.dedicated_ms, 0.95),
        percentile(&search_stats.dedicated_ms, 0.99),
    );
    println!(
        "  During Phase 5 cleanup   n={:<4} : P50={:.2} ms | P95={:.2} ms | P99={:.2} ms",
        search_stats.cleanup_ms.len(),
        percentile(&search_stats.cleanup_ms, 0.50),
        percentile(&search_stats.cleanup_ms, 0.95),
        percentile(&search_stats.cleanup_ms, 0.99),
    );
    println!(
        "  Search errors / empty hits       : {} / {}",
        search_stats.errors, search_stats.empty_hits
    );

    println!("\n=== Live Concurrent Writer Integrity ===");
    println!(
        "  Committed writes                 : {} pre-cutover (public) + {} post-cutover (dedicated) = {} total",
        write_stats.shared_writes.len(),
        write_stats.dedicated_writes.len(),
        all_written_docs.len()
    );
    println!(
        "  Present in dedicated after flip  : {} / {} (lost = {})",
        present_in_dedicated,
        all_written_docs.len(),
        all_written_docs.len() as i64 - present_in_dedicated
    );
    println!(
        "  Total dedicated chunks           : {} (expected {})",
        post_dedicated_total,
        initial_public_chunks + all_written_docs.len() as i64
    );
    println!(
        "  Write latency (ms)               : P50={:.2} | P95={:.2} | Max={:.2}",
        percentile(&write_lat, 0.50),
        percentile(&write_lat, 0.95),
        write_lat.last().copied().unwrap_or(0.0),
    );
    println!(
        "  Write errors / fenced skips      : {} / {}",
        write_stats.errors, write_stats.fenced_skips
    );

    println!("\n=== Phase 5 Deferred Cleanup ===");
    println!(
        "  Deleted public rows              : {} ({} batches, {} ms, {:.0} rows/s)",
        cleanup_report.deleted_rows,
        cleanup_report.batches,
        cleanup_report.duration_ms,
        cleanup_rps
    );
    println!(
        "  Remaining public rows            : {}",
        cleanup_report.remaining_public_rows
    );

    // Hard assertions so CI / operators notice any integrity regression immediately.
    anyhow::ensure!(
        search_stats.errors == 0,
        "search errors occurred during promotion"
    );
    anyhow::ensure!(
        search_stats.empty_hits == 0,
        "empty search results during promotion"
    );
    anyhow::ensure!(
        write_stats.errors == 0,
        "write errors occurred during promotion"
    );
    anyhow::ensure!(
        present_in_dedicated == all_written_docs.len() as i64,
        "lost concurrent writes during promotion!"
    );
    anyhow::ensure!(
        post_dedicated_total == initial_public_chunks + all_written_docs.len() as i64,
        "dedicated chunk total mismatch!"
    );
    anyhow::ensure!(
        cleanup_report.remaining_public_rows == 0,
        "public rows left behind after Phase 5 cleanup"
    );

    println!("\nAll integrity assertions PASSED ✓");
    Ok(())
}

async fn run_one_search(
    pool: &PgPool,
    ctx: &TenantContext,
    cfg: &SearchConfig,
    query_vec: &[f32],
) -> anyhow::Result<(bool, usize)> {
    let mut tx = begin_tenant_tx(pool, ctx).await?;

    // Resolve dedicated_schema per request (same lookup as tenant_resolver.rs).
    let raw_schema: Option<String> =
        sqlx::query_scalar("SELECT dedicated_schema FROM public.tenants WHERE id = $1")
            .bind(ctx.tenant_id())
            .fetch_one(&mut *tx)
            .await?;
    let target: ChunkTarget = ChunkTarget::from_db_opt(raw_schema.as_deref())?;
    search_repo::apply_settings(&mut tx, cfg).await?;

    let vec_hits = search_repo::vector_candidates(
        &mut tx,
        &target,
        ctx.tenant_id(),
        query_vec,
        None,
        cfg.vector_candidates as i64,
    )
    .await?;
    let lex_hits = search_repo::lexical_candidates(
        &mut tx,
        &target,
        ctx.tenant_id(),
        LEXICAL_QUERY,
        None,
        cfg.lexical_candidates as i64,
    )
    .await?;
    let fused = rrf(&vec_hits, &lex_hits, cfg.rrf_k, 10);
    let ids: Vec<Uuid> = fused.iter().map(|f| f.chunk_id).collect();
    let hydrated = if ids.is_empty() {
        Vec::new()
    } else {
        search_repo::hydrate(&mut tx, &target, ctx.tenant_id(), &ids, LEXICAL_QUERY).await?
    };

    tx.commit().await?;
    Ok((target.is_shared(), hydrated.len()))
}

enum WriteOutcome {
    Committed { doc_id: Uuid, is_shared: bool },
    Fenced,
}

async fn run_one_write(
    pool: &PgPool,
    ctx: &TenantContext,
    embedding: &[f32],
    seq: u64,
) -> anyhow::Result<WriteOutcome> {
    let mut tx = begin_tenant_tx(pool, ctx).await?;

    let target = match tenant_repo::acquire_chunk_write_target(&mut tx, ctx.tenant_id()).await? {
        ChunkWriteTarget::Ready(t) => t,
        ChunkWriteTarget::Fenced => {
            tx.rollback().await?;
            return Ok(WriteOutcome::Fenced);
        }
    };

    let doc_id = Uuid::new_v4();
    let hash = format!("{:032x}{:032x}", doc_id.as_u128(), seq);
    sqlx::query(
        "INSERT INTO public.documents
             (id, tenant_id, uploaded_by, title, original_filename,
              content_hash, object_key, mime_type, size_bytes, status, chunk_count)
         VALUES ($1, $2, $3, $4, $5, $6, $7, 'text/plain', 256, 'ready', 1)",
    )
    .bind(doc_id)
    .bind(ctx.tenant_id())
    .bind(ctx.user_id())
    .bind(format!("Live Promo Doc {seq}"))
    .bind(format!("live-promo-{seq}.txt"))
    .bind(hash)
    .bind(format!("bench/live-promo/{doc_id}"))
    .execute(&mut *tx)
    .await?;

    let content = format!(
        "Live concurrent compliance retention policy document #{seq} written during tenant promotion."
    );
    let chunk = [NewChunk {
        index: 0,
        content: &content,
        token_count: 14,
        embedding,
        metadata: json!({ "live_seq": seq }),
    }];
    chunk_repo::replace_for_document(
        &mut tx,
        &target,
        ctx.tenant_id(),
        doc_id,
        "text-embedding-3-small",
        "p4-v1",
        &chunk,
    )
    .await?;

    tx.commit().await?;
    Ok(WriteOutcome::Committed {
        doc_id,
        is_shared: target.is_shared(),
    })
}
