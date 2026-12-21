//! Benchmark runner for Phase 5 search validation (ADR-008, Option B.1).
//!
//! Calls the **real** production `search_repo` functions (including
//! `plan_cache_mode = 'force_custom_plan'`, `hnsw.iterative_scan = 'relaxed_order'`,
//! bound `LIMIT`, `.persistent(target.is_shared())`, ranked-OR `lexical_candidates_parsed`,
//! and `hydrate_parsed` with/without `ts_headline`) so benchmark results match
//! production SQL exactly.
//!
//! Validates:
//!   1. Index sizes on `public` and dedicated schema (if present).
//!   2. ANN Recall@30 on Representative (in-distribution) query vectors.
//!   3. `EXPLAIN (ANALYZE, BUFFERS)` for production vector & ranked-OR lexical SQL.
//!   4. Component & end-to-end 4-statement SQL latency (P50/P95/P99):
//!      - Vector branch
//!      - Ranked-OR lexical branch (short keyword vs 8–12 word natural-language queries)
//!      - Hydration WITH `ts_headline` (Search API) vs WITHOUT `ts_headline` (RAG)
//!      - Full 4-statement transaction (shared vs dedicated).

use std::collections::HashSet;
use std::f64;
use std::time::Instant;

use common_auth::{TenantContext, TenantRole};
use common_config::SearchConfig;
use common_database::begin_tenant_tx;
use sqlx::postgres::PgPoolOptions;
use tenant_saas::{
    domain::{
        chunk::{ChunkTarget, ValidatedSchema},
        search::{build_ranked_or_query, rrf},
    },
    repositories::search_repo,
};
use uuid::Uuid;

const DIM: usize = 1536;

struct Rng {
    s: [u64; 4],
}

impl Rng {
    fn new(seed: u64) -> Self {
        let mut x = seed;
        let mut next = || {
            x = x.wrapping_add(0x9e3779b97f4a7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
            z ^ (z >> 31)
        };
        Self {
            s: [next(), next(), next(), next()],
        }
    }

    fn next_u64(&mut self) -> u64 {
        let result = self.s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = self.s[1] << 17;
        self.s[2] ^= self.s[0];
        self.s[3] ^= self.s[1];
        self.s[1] ^= self.s[2];
        self.s[0] ^= self.s[3];
        self.s[2] ^= t;
        self.s[3] = self.s[3].rotate_left(45);
        result
    }

    fn next_f64(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    fn next_normal(&mut self) -> f64 {
        let u1 = self.next_f64().max(1e-15);
        let u2 = self.next_f64();
        (-2.0 * u1.ln()).sqrt() * (2.0 * f64::consts::PI * u2).cos()
    }
}

fn parse_vector(s: &str) -> Vec<f32> {
    s.trim_matches(|c| c == '[' || c == ']')
        .split(',')
        .filter_map(|x| x.trim().parse::<f32>().ok())
        .collect()
}

fn perturbed_vec(base: &[f32], sigma: f64, rng: &mut Rng) -> Vec<f32> {
    let raw: Vec<f64> = base
        .iter()
        .map(|&c| c as f64 + sigma * rng.next_normal())
        .collect();
    let norm = raw.iter().map(|x| x * x).sum::<f64>().sqrt().max(1e-12);
    raw.iter().map(|x| (x / norm) as f32).collect()
}

fn pct(sorted_ms: &[f64], p: f64) -> f64 {
    if sorted_ms.is_empty() {
        return 0.0;
    }
    let idx = ((sorted_ms.len() as f64 - 1.0) * p).round() as usize;
    sorted_ms[idx.min(sorted_ms.len() - 1)]
}

fn print_dist(label: &str, mut samples: Vec<f64>) {
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let avg = if samples.is_empty() {
        0.0
    } else {
        samples.iter().sum::<f64>() / samples.len() as f64
    };
    println!(
        "  {label:<44} => P50={:6.2} ms | P95={:6.2} ms | P99={:6.2} ms | Avg={:6.2} ms (n={})",
        pct(&samples, 0.50),
        pct(&samples, 0.95),
        pct(&samples, 0.99),
        avg,
        samples.len()
    );
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let _ = dotenvy::dotenv();

    let args: Vec<String> = std::env::args().collect();
    let get_arg = |flag: &str, default: &str| -> String {
        args.windows(2)
            .find(|w| w[0] == flag)
            .map(|w| w[1].clone())
            .unwrap_or_else(|| default.to_string())
    };
    let has_flag = |flag: &str| -> bool { args.iter().any(|a| a == flag) };

    let large_tenant: Uuid =
        get_arg("--large-tenant", "deadbeef-0000-0000-0000-00000000002a").parse()?;
    let large_user: Uuid =
        get_arg("--large-user", "deadface-0000-0000-0000-00000000002a").parse()?;
    let small_tenant: Uuid =
        get_arg("--small-tenant", "cafebabe-0000-0001-0000-00000000002a").parse()?;
    let dedicated_arg = get_arg("--dedicated-schema", "");
    let seed: u64 = get_arg("--seed", "12345").parse()?;
    let sql_runs: usize = get_arg("--sql-runs", "100").parse()?;
    let num_queries: usize = get_arg("--num-queries", "30").parse()?;
    let ef_search: usize = get_arg("--ef-search", "100").parse()?;
    let skip_recall = has_flag("--skip-recall");
    let skip_explain = has_flag("--skip-explain");

    let owner_url = std::env::var("DATABASE_BENCH_URL").unwrap_or_else(|_| {
        std::env::var("DATABASE_MIGRATION_URL")
            .expect("DATABASE_BENCH_URL or DATABASE_MIGRATION_URL is required")
            .replace("/tenant_saas", "/tenant_saas_bench")
    });
    let runtime_url = std::env::var("DATABASE_BENCH_RUNTIME_URL").unwrap_or_else(|_| {
        std::env::var("DATABASE_URL")
            .expect("DATABASE_BENCH_RUNTIME_URL or DATABASE_URL is required")
            .replace("/tenant_saas", "/tenant_saas_bench")
    });

    println!("Connecting to bench DB (owner + runtime)...");
    let owner_pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&owner_url)
        .await?;
    let runtime_pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&runtime_url)
        .await?;

    // Discover dedicated schema if specified or already attached to large_tenant
    let dedicated_schema: Option<String> = if !dedicated_arg.is_empty() {
        Some(dedicated_arg)
    } else {
        let candidate = ValidatedSchema::default_for_tenant(large_tenant)
            .as_str()
            .to_owned();
        let exists: bool =
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = $1)")
                .bind(&candidate)
                .fetch_one(&owner_pool)
                .await?;
        if exists {
            Some(candidate)
        } else {
            let iso: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM pg_namespace WHERE nspname = 'tenant_isolated')",
            )
            .fetch_one(&owner_pool)
            .await?;
            iso.then(|| "tenant_isolated".to_owned())
        }
    };

    let (public_large_cnt,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE tenant_id = $1")
            .bind(large_tenant)
            .fetch_one(&owner_pool)
            .await?;
    let (public_small_cnt,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM public.document_chunks WHERE tenant_id = $1")
            .bind(small_tenant)
            .fetch_one(&owner_pool)
            .await?;
    println!("Large tenant public chunks : {public_large_cnt}");
    println!("Small tenant public chunks : {public_small_cnt}");
    println!("Dedicated schema detected  : {dedicated_schema:?}");

    // -----------------------------------------------------------------------
    // Pre-warm Cache (ignore error if pg_prewarm extension isn't installed)
    // -----------------------------------------------------------------------
    println!("\n=== Pre-warming Relations ===");
    for rel in [
        "public.document_chunks",
        "public.document_chunks_embedding_hnsw_idx",
        "public.document_chunks_tsv_idx",
    ] {
        let _ = sqlx::query("SELECT pg_prewarm($1)")
            .bind(rel)
            .execute(&owner_pool)
            .await;
    }
    if let Some(ref schema) = dedicated_schema {
        for suffix in [
            "document_chunks",
            "document_chunks_embedding_hnsw_idx",
            "document_chunks_tsv_idx",
        ] {
            let rel = format!("{schema}.{suffix}");
            let _ = sqlx::query("SELECT pg_prewarm($1)")
                .bind(&rel)
                .execute(&owner_pool)
                .await;
        }
    }

    // -----------------------------------------------------------------------
    // 1. Relation & Index Sizes
    // -----------------------------------------------------------------------
    println!("\n=== Relation & Index Sizes ===");
    let mut schemas = vec!["public".to_owned()];
    if let Some(ref s) = dedicated_schema {
        schemas.push(s.clone());
    }
    let sizes: Vec<(String, String, i64)> = sqlx::query_as(
        "SELECT n.nspname::text, c.relname::text, pg_relation_size(c.oid)
           FROM pg_class c
           JOIN pg_namespace n ON n.oid = c.relnamespace
          WHERE n.nspname = ANY($1)
            AND c.relname IN (
                'document_chunks',
                'document_chunks_embedding_hnsw_idx',
                'document_chunks_tsv_idx',
                'document_chunks_position_unique',
                'document_chunks_pkey'
            )
          ORDER BY n.nspname, pg_relation_size(c.oid) DESC",
    )
    .bind(&schemas)
    .fetch_all(&owner_pool)
    .await?;
    for (ns, name, size) in &sizes {
        println!(
            "  {ns}.{name:<38}: {:.2} MiB ({size} bytes)",
            *size as f64 / 1_048_576.0
        );
    }

    // -----------------------------------------------------------------------
    // 2. Sample In-Distribution Query Vectors
    // -----------------------------------------------------------------------
    let mut rng = Rng::new(seed);
    let sample_table = if public_large_cnt > 0 {
        "public.document_chunks".to_owned()
    } else if let Some(ref s) = dedicated_schema {
        format!("{s}.document_chunks")
    } else {
        anyhow::bail!("No chunks found for large tenant {large_tenant} in public or dedicated");
    };
    let raw_rows: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT embedding::text FROM {sample_table} WHERE tenant_id = $1 LIMIT $2")
            .as_str(),
    ))
    .bind(large_tenant)
    .bind(num_queries as i64)
    .fetch_all(&owner_pool)
    .await?;
    let query_vecs: Vec<Vec<f32>> = raw_rows
        .into_iter()
        .map(|(s,)| {
            let base = parse_vector(&s);
            assert_eq!(base.len(), DIM);
            perturbed_vec(&base, 0.05, &mut rng)
        })
        .collect();
    println!(
        "\nSampled {} in-distribution query vectors (sigma=0.05).",
        query_vecs.len()
    );

    let search_cfg = SearchConfig {
        ef_search,
        statement_timeout_ms: 30_000,
        ..SearchConfig::default()
    };
    let large_ctx =
        TenantContext::from_verified_membership(large_tenant, large_user, TenantRole::Owner);

    // -----------------------------------------------------------------------
    // 3. ANN Recall (Production `search_repo::vector_candidates` vs Exact)
    // -----------------------------------------------------------------------
    if !skip_recall {
        println!(
            "\n=== Production ANN Recall@30 (Representative Vectors, ef_search={ef_search}) ==="
        );
        let mut targets: Vec<(&str, ChunkTarget)> = Vec::new();
        if public_large_cnt > 0 {
            targets.push(("SHARED (public)", ChunkTarget::Shared));
        }
        if let Some(ref s) = dedicated_schema {
            if let Ok(v) = ValidatedSchema::from_db(s) {
                let (cnt,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
                    format!("SELECT count(*) FROM {s}.document_chunks WHERE tenant_id = $1")
                        .as_str(),
                ))
                .bind(large_tenant)
                .fetch_one(&owner_pool)
                .await?;
                if cnt > 0 {
                    targets.push(("DEDICATED", ChunkTarget::Dedicated(v)));
                }
            }
        }

        for (label, target) in &targets {
            let mut gt_sets = Vec::with_capacity(query_vecs.len());
            for qv in &query_vecs {
                let mut tx = begin_tenant_tx(&runtime_pool, &large_ctx).await?;
                search_repo::apply_settings(&mut tx, &search_cfg).await?;
                // Exact kNN ground-truth scans bypass HNSW and can exceed the 5s
                // production search timeout on cold 100k+ TOAST tables.
                sqlx::query("SET LOCAL statement_timeout = '60s'")
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("SET LOCAL enable_indexscan = off")
                    .execute(&mut *tx)
                    .await?;
                sqlx::query("SET LOCAL enable_bitmapscan = off")
                    .execute(&mut *tx)
                    .await?;
                let cands =
                    search_repo::vector_candidates(&mut tx, target, large_tenant, qv, None, 30)
                        .await?;
                tx.rollback().await?;
                gt_sets.push(
                    cands
                        .into_iter()
                        .map(|c| c.chunk_id)
                        .collect::<HashSet<_>>(),
                );
            }

            let mut recalls = Vec::with_capacity(query_vecs.len());
            let mut lats = Vec::with_capacity(query_vecs.len());
            for (qv, gt) in query_vecs.iter().zip(&gt_sets) {
                let mut tx = begin_tenant_tx(&runtime_pool, &large_ctx).await?;
                search_repo::apply_settings(&mut tx, &search_cfg).await?;
                let t0 = Instant::now();
                let cands =
                    search_repo::vector_candidates(&mut tx, target, large_tenant, qv, None, 30)
                        .await?;
                lats.push(t0.elapsed().as_secs_f64() * 1000.0);
                tx.rollback().await?;
                let got: HashSet<Uuid> = cands.into_iter().map(|c| c.chunk_id).collect();
                recalls.push(gt.intersection(&got).count() as f64 / gt.len().max(1) as f64);
            }
            let avg_recall = recalls.iter().sum::<f64>() / recalls.len().max(1) as f64;
            lats.sort_by(|a, b| a.partial_cmp(b).unwrap());
            println!(
                "  [{label:<16}] Recall@30={avg_recall:.4} | P50={:6.2} ms | P95={:6.2} ms",
                pct(&lats, 0.50),
                pct(&lats, 0.95)
            );
        }
    }

    // -----------------------------------------------------------------------
    // 4. Production Query Plans (`EXPLAIN (ANALYZE, BUFFERS)`)
    // -----------------------------------------------------------------------
    if !skip_explain {
        println!("\n=== Production Query Plans (force_custom_plan + ranked-OR) ===");
        let sample_vec = tenant_saas::repositories::chunk_repo::vector_literal(&query_vecs[0]);
        let nl_query = build_ranked_or_query(
            "what are the compliance retention policy requirements for security audit logs",
        );

        let mut explain_targets: Vec<(&str, String)> = Vec::new();
        if public_large_cnt > 0 {
            explain_targets.push(("public", "public.document_chunks".into()));
        }
        if let Some(ref s) = dedicated_schema {
            explain_targets.push((s.as_str(), format!("{s}.document_chunks")));
        }

        for (name, table) in explain_targets {
            let mut tx = begin_tenant_tx(&runtime_pool, &large_ctx).await?;
            search_repo::apply_settings(&mut tx, &search_cfg).await?;

            // Vector plan
            let v_sql = format!(
                "EXPLAIN (ANALYZE, BUFFERS) \
                 WITH nearest AS MATERIALIZED ( \
                     SELECT id, embedding <=> $2::vector AS distance \
                       FROM {table} \
                      WHERE tenant_id = $1 \
                      ORDER BY embedding <=> $2::vector \
                      LIMIT $3 \
                 ) \
                 SELECT id FROM nearest ORDER BY distance, id"
            );
            let v_plan: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(v_sql.as_str()))
                .bind(large_tenant)
                .bind(&sample_vec)
                .bind(30i64)
                .fetch_all(&mut *tx)
                .await?;
            println!("\n--- [{name}] Vector Candidates (bound LIMIT 30, force_custom_plan) ---");
            for (line,) in v_plan {
                println!("{line}");
            }

            tx.rollback().await?;

            // Lexical queries execute inside `public.lexical_search_chunks`
            // (migration 015, SECURITY DEFINER owned by db_owner) so PostgreSQL
            // can push `tsv_content @@ q` into `document_chunks_tsv_idx` (GIN).
            let mut lex_tx = owner_pool.begin().await?;
            search_repo::apply_settings(&mut lex_tx, &search_cfg).await?;

            // Exact identifier via GIN (SKU-1000)
            let sku_sql = format!(
                "EXPLAIN (ANALYZE, BUFFERS) \
                 SELECT c.id \
                   FROM {table} c, \
                        websearch_to_tsquery('english', $2) AS q_and \
                  WHERE c.tenant_id = $1 \
                    AND c.tsv_content @@ q_and \
                  ORDER BY ts_rank_cd(c.tsv_content, q_and) DESC, c.id \
                  LIMIT $3"
            );
            let sku_plan: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(sku_sql.as_str()))
                .bind(large_tenant)
                .bind("SKU-1000")
                .bind(30i64)
                .fetch_all(&mut *lex_tx)
                .await?;
            println!("\n--- [{name}] Lexical Stage 1: Exact Identifier ('SKU-1000', GIN) ---");
            for (line,) in sku_plan {
                println!("{line}");
            }

            // Stage 1: Strict-AND natural-language lexical plan (GIN + ts_rank_cd)
            let l1_plan: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(sku_sql.as_str()))
                .bind(large_tenant)
                .bind(&nl_query.pos_and)
                .bind(30i64)
                .fetch_all(&mut *lex_tx)
                .await?;
            println!("\n--- [{name}] Lexical Stage 1: Strict-AND (10 words, GIN + ts_rank_cd) ---");
            for (line,) in l1_plan {
                println!("{line}");
            }

            // Stage 2: Ranked-OR fallback natural-language lexical plan (ts_rank only)
            let empty_ids: Vec<Uuid> = Vec::new();
            let l2_sql = format!(
                "EXPLAIN (ANALYZE, BUFFERS) \
                 SELECT c.id \
                   FROM {table} c, \
                        websearch_to_tsquery('english', $2) AS q_or \
                  WHERE c.tenant_id = $1 \
                    AND c.tsv_content @@ q_or \
                    AND NOT (c.id = ANY($3)) \
                  ORDER BY ts_rank(c.tsv_content, q_or, 32) DESC, c.id \
                  LIMIT $4"
            );
            let l2_plan: Vec<(String,)> = sqlx::query_as(sqlx::AssertSqlSafe(l2_sql.as_str()))
                .bind(large_tenant)
                .bind(&nl_query.pos_or)
                .bind(&empty_ids)
                .bind(30i64)
                .fetch_all(&mut *lex_tx)
                .await?;
            println!(
                "\n--- [{name}] Lexical Stage 2: Ranked-OR Fallback (10 words, ts_rank only) ---"
            );
            for (line,) in l2_plan {
                println!("{line}");
            }

            lex_tx.rollback().await?;
        }
    }

    // -----------------------------------------------------------------------
    // 5. Component & Full 4-Statement Latency (Short Keyword vs Natural Language,
    //    and Search-API Snippets vs RAG No-Snippets)
    // -----------------------------------------------------------------------
    let short_queries = [
        "SKU-1000",
        "policy compliance retention",
        "authentication token session",
        "backup recovery incident",
    ];
    let nl_queries = [
        "how does the backup recovery schedule work during an incident",
        "what are the compliance retention policy requirements for security audit logs",
        "explain authentication token session expiration and encryption certificate access rules",
        "when should threshold metric alerts notify engineering about deployment configuration changes",
    ];

    let mut bench_targets: Vec<(&str, ChunkTarget)> = Vec::new();
    if public_large_cnt > 0 {
        bench_targets.push(("SHARED (public)", ChunkTarget::Shared));
    }
    if let Some(ref s) = dedicated_schema {
        if let Ok(v) = ValidatedSchema::from_db(s) {
            let (cnt,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
                format!("SELECT count(*) FROM {s}.document_chunks WHERE tenant_id = $1").as_str(),
            ))
            .bind(large_tenant)
            .fetch_one(&owner_pool)
            .await?;
            if cnt > 0 {
                bench_targets.push(("DEDICATED", ChunkTarget::Dedicated(v)));
            }
        }
    }

    for (label, target) in bench_targets {
        println!("\n=== Latency Breakdown: [{label}] ({sql_runs} runs, ef_search={ef_search}) ===");
        let mut vec_ms = Vec::with_capacity(sql_runs);
        let mut lex_short_ms = Vec::with_capacity(sql_runs);
        let mut lex_nl_ms = Vec::with_capacity(sql_runs);
        let mut hydrate_snip_ms = Vec::with_capacity(sql_runs);
        let mut hydrate_rag_ms = Vec::with_capacity(sql_runs);
        let mut full_short_ms = Vec::with_capacity(sql_runs);
        let mut full_nl_search_ms = Vec::with_capacity(sql_runs);
        let mut full_nl_rag_ms = Vec::with_capacity(sql_runs);

        for i in 0..sql_runs {
            let qv = &query_vecs[i % query_vecs.len()];
            let q_short = build_ranked_or_query(short_queries[i % short_queries.len()]);
            let q_nl = build_ranked_or_query(nl_queries[i % nl_queries.len()]);

            // A. Short keyword full 4-statement search tx (with snippets)
            let t_full = Instant::now();
            let mut tx = begin_tenant_tx(&runtime_pool, &large_ctx).await?;
            search_repo::apply_settings(&mut tx, &search_cfg).await?;

            let t_v = Instant::now();
            let v_cands =
                search_repo::vector_candidates(&mut tx, &target, large_tenant, qv, None, 30)
                    .await?;
            vec_ms.push(t_v.elapsed().as_secs_f64() * 1000.0);

            let t_ls = Instant::now();
            let ls_cands = search_repo::lexical_candidates_parsed(
                &mut tx,
                &target,
                large_tenant,
                &q_short,
                None,
                30,
            )
            .await?;
            lex_short_ms.push(t_ls.elapsed().as_secs_f64() * 1000.0);

            let fused_s = rrf(&v_cands, &ls_cands, search_cfg.rrf_k, 10);
            let ids_s: Vec<Uuid> = fused_s.iter().map(|f| f.chunk_id).collect();
            let _ =
                search_repo::hydrate_parsed(&mut tx, &target, large_tenant, &ids_s, &q_short, true)
                    .await?;
            tx.commit().await?;
            full_short_ms.push(t_full.elapsed().as_secs_f64() * 1000.0);

            // B. Natural-language 10-word full search tx (Search API snippets vs RAG no-snippets)
            let t_nl = Instant::now();
            let mut tx = begin_tenant_tx(&runtime_pool, &large_ctx).await?;
            search_repo::apply_settings(&mut tx, &search_cfg).await?;
            let v_cands =
                search_repo::vector_candidates(&mut tx, &target, large_tenant, qv, None, 30)
                    .await?;

            let t_ln = Instant::now();
            let ln_cands = search_repo::lexical_candidates_parsed(
                &mut tx,
                &target,
                large_tenant,
                &q_nl,
                None,
                30,
            )
            .await?;
            lex_nl_ms.push(t_ln.elapsed().as_secs_f64() * 1000.0);

            let fused_n = rrf(&v_cands, &ln_cands, search_cfg.rrf_k, 10);
            let ids_n: Vec<Uuid> = fused_n.iter().map(|f| f.chunk_id).collect();

            let t_hs = Instant::now();
            let _ =
                search_repo::hydrate_parsed(&mut tx, &target, large_tenant, &ids_n, &q_nl, true)
                    .await?;
            let hs = t_hs.elapsed().as_secs_f64() * 1000.0;
            hydrate_snip_ms.push(hs);
            full_nl_search_ms.push(t_nl.elapsed().as_secs_f64() * 1000.0);

            let t_hr = Instant::now();
            let _ =
                search_repo::hydrate_parsed(&mut tx, &target, large_tenant, &ids_n, &q_nl, false)
                    .await?;
            let hr = t_hr.elapsed().as_secs_f64() * 1000.0;
            hydrate_rag_ms.push(hr);
            // Approximate RAG total by replacing snippet hydrate time with no-snippet hydrate time
            full_nl_rag_ms
                .push((full_nl_search_ms.last().copied().unwrap_or(0.0) - hs + hr).max(0.0));
            tx.commit().await?;
        }

        print_dist("Vector candidates (HNSW)", vec_ms);
        print_dist("Lexical ranked-OR (1-3 words)", lex_short_ms);
        print_dist("Lexical ranked-OR (8-12 word NL)", lex_nl_ms);
        print_dist("Hydrate WITH ts_headline (Search API)", hydrate_snip_ms);
        print_dist("Hydrate WITHOUT ts_headline (RAG)", hydrate_rag_ms);
        print_dist("Full 4-stmt tx (short keyword, Search)", full_short_ms);
        print_dist("Full 4-stmt tx (10-word NL, Search)", full_nl_search_ms);
        print_dist("Full 4-stmt tx (10-word NL, RAG)", full_nl_rag_ms);
    }

    println!("\nBenchmark complete.");
    Ok(())
}
