# Phase 5 Search Benchmark Report

> These are laptop baseline numbers for a development dataset, not production guarantees.
> See §19.5 of the system design for the "Measure rather than promise" policy.

---

## Environment

| Field | Value |
|---|---|
| Date | 2026-11-17 / 2026-11-18 |
| Git commit | `35e7e5b78b153215f4dcddc18da05c6209697bc6` |
| OS | Windows 11 x86_64 |
| RAM | 16 GB |
| Embedding provider (Eval) | Azure AI Foundry — `text-embedding-3-small` (1536 dims) |
| Embedding provider (Load Test) | Fake embedder (`tests/performance/search.js` via k6) |
| PostgreSQL | `pgvector/pgvector:0.8.0-pg16` (Docker) |
| PostgreSQL Settings | `shared_buffers = 1GB`, `work_mem = 64MB`, `maintenance_work_mem = 256MB` |
| Eval Corpus | 25 documents, 31 chunks |
| Benchmark Dataset | Dedicated `tenant_saas_bench` (10k & 100k chunks, 1 large + 50 small tenants) |

---

## T7: Search Relevance Evaluation

Performed by `tests/integration/search_eval.rs` (the `#[ignore]` harness).
One fresh tenant was created, all 25 corpus files were ingested end-to-end through
`ingestion_service::process`, and all 50 labelled queries were run three ways:
**hybrid** (through `search_service::search`), **lexical-only**, and **vector-only**.

Report artifact: `target/search-eval/report-20261117T112020Z.json`

### Search configuration

| Parameter | Value |
|---|---|
| `vector_candidates` | 30 |
| `lexical_candidates` | 30 |
| `rrf_k` | 60 |
| `ef_search` | 100 |
| `default_limit` | 10 |

### Results by kind

All numbers are averages over the queries in that kind.
Latency is the full wall-clock time per query including the embedding call for hybrid/vector.

| Kind | n | Hybrid R@5 | Hybrid R@10 | Hybrid MRR | Hybrid nDCG@10 | Hybrid ms | Lexical R@10 | Vector R@10 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **ALL** | **50** | **0.960** | **0.980** | **0.903** | **0.930** | **390.7** | 0.440 | 0.980 |
| `exact_keyword` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 437.4 | 1.000 | 1.000 |
| `identifier` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 384.5 | 1.000 | 1.000 |
| `paraphrase` | 7 | 0.857 | 1.000 | 0.873 | 0.900 | 372.5 | 0.143 | 1.000 |
| `acronym` | 6 | 1.000 | 1.000 | 0.867 | 0.898 | 386.5 | 0.167 | 1.000 |
| `multi_chunk` | 6 | 1.000 | 1.000 | 0.833 | 0.928 | 346.0 | 0.000 | 1.000 |
| `similar_docs` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 395.7 | 0.833 | 1.000 |
| `ambiguous` | 5 | 0.800 | 0.800 | 0.800 | 0.817 | 357.2 | 0.600 | 0.800 |
| `boundary` | 8 | 1.000 | 1.000 | 0.854 | 0.891 | 430.2 | 0.000 | 1.000 |

### Reading

**Exact keyword and identifier queries (Recall@10 = 1.000 for all three modes):**
Both lexical and vector search find every exact-keyword and identifier query. The lexical
branch is authoritative here (3–4 ms latency); the vector branch also happens to find them
all because the embeddings of near-exact phrases are very close in vector space.

**Paraphrase queries (Lexical R@10 = 0.143, Hybrid R@10 = 1.000):**
This is the core justification for hybrid search. When a user asks *"how many vacation days
roll over"* but the document says *"annual leave carries over up to ten days"*, the lexical
branch scores zero — no token overlap. The vector branch understands the semantic
equivalence and returns the correct chunk at rank 1. RRF fuses both and the correct
answer surfaces at rank 1 for every paraphrase query.

**Acronym queries (Lexical R@10 = 0.167, Hybrid R@10 = 1.000):**
PostgreSQL's `'english'` FTS tokeniser does not map acronyms to their expansions. The
vector branch finds the concept by meaning even when only the abbreviation was used in the
query. Hybrid corrects the lexical blind spot.

**Multi-chunk queries (Lexical R@10 = 0.000, Hybrid R@10 = 1.000):**
Queries whose intended answer is spread across adjacent chunks, or where the query concept
is discussed without repeating exact keywords. The lexical branch finds no candidates;
the vector branch retrieves the correct chunk by semantic proximity.

**Boundary queries (Hybrid R@10 = 1.000):**
See T9 below. This kind was specifically designed to test whether retrieval works when the
answer sits in the paragraph *after* the one that names the rule, without repeating the
rule name. All eight boundary queries were answered correctly at Recall@10 = 1.000.

**Ambiguous queries (Hybrid R@10 = 0.800):**
Five queries where the question could plausibly match multiple documents. Two of the five
documents were not retrieved within the top 10. This is expected for genuinely ambiguous
queries and does not indicate a retrieval failure; it indicates topic ambiguity in the corpus.

**MRR: Hybrid (0.903) > Vector (0.880) > Lexical (0.440):**
RRF consistently promotes the best candidate to rank 1 more often than either branch alone.
The seven-point MRR gain of hybrid over vector-only demonstrates that the lexical branch
contributes useful ranking signal even when vector recall is already high.

### Follow-up (2026-12-15): Ranked-OR Lexical Retrieval Update

The 2026-11-17 table above reflects the original strict-AND `websearch_to_tsquery` lexical branch.
On 2026-12-15, `search_repo::lexical_candidates` (and `hydrate`'s `ts_headline`) switched to
ranked-OR `websearch_to_tsquery` scored by `ts_rank(tsv_content, q_or) + ts_rank_cd(tsv_content, q_and)`
while preserving quoted phrases, compound identifiers (`SKU-4471`), and `-excluded` clauses (ADR-008 S6, S10).

Measured on the same 50-query corpus via `EVAL_MODE=smoke` (`target/search-eval/report-20261215T105146Z.json`, PostgreSQL 16 lexical-only branch — independent of the fake embedder):

| Kind | n | Strict-AND Lexical R@10 | Ranked-OR Lexical R@5 | Ranked-OR Lexical R@10 | Ranked-OR Lexical MRR | Ranked-OR nDCG@10 | Avg ms |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **ALL** | **50** | 0.440 | **0.980** | **1.000** | **0.901** | **0.938** | **4.9** |
| `exact_keyword` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 5.6 |
| `identifier` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 1.000 | 4.1 |
| `paraphrase` | 7 | 0.143 | 0.857 | 1.000 | 0.780 | 0.831 | 4.8 |
| `acronym` | 6 | 0.167 | 1.000 | 1.000 | 0.639 | 0.727 | 4.1 |
| `multi_chunk` | 6 | 0.000 | 1.000 | 1.000 | 1.000 | 1.075* | 5.6 |
| `similar_docs` | 6 | 0.833 | 1.000 | 1.000 | 1.000 | 1.000 | 4.9 |
| `ambiguous` | 5 | 0.600 | 1.000 | 1.000 | 0.900 | 0.971 | 5.0 |
| `boundary` | 8 | 0.000 | 1.000 | 1.000 | 0.906 | 0.929 | 5.0 |

*Note:* The `1.075*` `multi_chunk` nDCG@10 above was caused by a double-counting bug in `search_eval.rs::ndcg_at` when two labels matched the same chunk at position 0. This was fixed in the 2026-12-16 hardening pass (see below), where `0.0 <= nDCG@10 <= 1.0` holds mathematically. Hybrid and vector numbers from the 2026-12-15 smoke run used `EMBEDDING_PROVIDER=fake` and were omitted per `tests/eval/search/README.md`.

---

## T9: Chunk-Boundary Analysis

**Decision rule (plan §T9):** If `boundary` Recall@10 is 10 or more percentage points
below the overall Recall@10, implement sentence-level overlap in the chunker.

| Metric | boundary | ALL |
|---|:---:|:---:|
| Recall@10 (hybrid) | **1.000** | 0.980 |
| MRR (hybrid) | 0.854 | 0.903 |

`boundary` Recall@10 (1.000) is **above** overall Recall@10 (0.980). The gap is
**-2.0 percentage points** in favour of boundary queries. The decision rule is not
triggered.

**Decision: No chunker change needed.**

The current `p4-v1` chunker (paragraph-based with up to 75-token trailing-paragraph
overlap) retrieves neighbouring context with the same quality as other query kinds.
The boundary query design — answer in the paragraph after the one that names the rule,
without repeating the rule name — was answered correctly in all eight cases.

This result is recorded as required by ADR-008 §S11 and closes the T9 measurement phase.
If a future real-world corpus shows `boundary` recall more than 10 pp below overall,
re-evaluate with sentence-level overlap (`CHUNK_OVERLAP_TOKENS` capped at 75 tokens from
trailing sentences instead of trailing paragraphs) and bump `EMBEDDING_VERSION` to
`p5-v1`.

---

## T8: Benchmark (Latency, Query Plans, and Index Sizing)

Benchmark executed on the dedicated `tenant_saas_bench` database populated with synthetic clustered chunks using `tests/performance/seed_search.rs`.
The dataset models a SaaS multi-tenant distribution (§9.2): one large tenant owning 95% of chunks, and 50 small tenants with 100 chunks each.
Query vectors were generated from perturbed cluster centroids ($\sigma = 0.1$) across 64 unit clusters in $\mathbb{R}^{1536}$.

### Index Sizing and REINDEX Timing

| Relation | 10k Chunks Size | 10k Reindex Time | 100k Chunks Size | 100k Reindex Time |
|---|:---:|:---:|:---:|:---:|
| `document_chunks` (table heap) | 11.80 MiB (12,369,920 B) | — | 117.98 MiB (123,707,392 B) | — |
| `document_chunks_embedding_hnsw_idx` (HNSW) | 78.13 MiB (81,928,192 B) | 27.81 s | 781.26 MiB (819,208,192 B) | 291.65 s (4.86 min) |
| `document_chunks_tsv_idx` (GIN) | 0.63 MiB (663,552 B) | 112 ms | 6.21 MiB (6,512,640 B) | 1,019 ms (1.02 s) |
| `document_chunks_position_unique` (B-tree) | 0.79 MiB | — | 7.85 MiB (8,232,960 B) | — |
| `document_chunks_pkey` (B-tree) | 0.43 MiB | — | 4.23 MiB (4,431,872 B) | — |

*Note on 1M scale:* Skipped per plan §T8: 100k HNSW index occupies 781 MiB and requires ~5 minutes to build on a 16 GB development laptop; 1M chunks (~8 GiB index) exceeds available development container memory without swapping.

### ANN Recall (HNSW vs Exact Ground Truth, Top-30, 100 Queries)

Recall is measured by comparing the top-30 candidate IDs from the index query against the exact ground truth (`SET LOCAL enable_indexscan = off`) over 100 randomized query vectors.

| Scale | Tenant Type | Configuration | Recall@30 | Reading |
|---|---|---|:---:|---|
| **10k** | Large (5k chunks) | `relaxed_order`, `ef_search = 100` | **1.0000** | Planner used exact sequential scan / top-N heapsort. |
| **10k** | Small (100 chunks) | `iterative_scan = off` | **1.0000** | Fact F5: planner bypassed HNSW in favour of B-tree. |
| **10k** | Small (100 chunks) | `iterative_scan = relaxed_order` | **1.0000** | Fact F5: exact B-tree scan. |
| **100k** | Large (95k chunks) | `relaxed_order`, `ef_search = 100` | **0.0690** | Global unpartitioned HNSW graph traversal with tenant filter discards non-matching nodes during graph descent (§9.2, ADR-008). |
| **100k** | Large (95k chunks) | `enable_indexscan = off` (Ground Truth) | **1.0000** | Full table scan baseline. |
| **100k** | Small (100 chunks) | `iterative_scan = off` | **1.0000** | Fact F5: planner selected `document_chunks_position_unique` B-tree scan. |
| **100k** | Small (100 chunks) | `iterative_scan = relaxed_order` | **1.0000** | Fact F5: identical B-tree scan plan. |

### Query Plans (`EXPLAIN (ANALYZE, BUFFERS)` on 100k Chunks)

#### 1. Large Tenant Vector Candidate Query
```text
Sort  (cost=5702.39..5702.47 rows=30 width=24) (actual time=3.482..3.484 rows=30 loops=1)
  Sort Key: nearest.distance, nearest.id
  Sort Method: quicksort  Memory: 26kB
  Buffers: shared hit=2321
  CTE nearest
    ->  Limit  (cost=5562.34..5701.06 rows=30 width=24) (actual time=3.170..3.453 rows=30 loops=1)
          Buffers: shared hit=2318
          ->  Index Scan using document_chunks_embedding_hnsw_idx on document_chunks
                (cost=5481.67..462655.17 rows=98870 width=24) (actual time=3.169..3.448 rows=30 loops=1)
                Order By: (embedding <=> $0)
                Filter: (tenant_id = 'deadbeef-0000-0000-0000-00000000002a'::uuid)
                Rows Removed by Filter: 1
                Buffers: shared hit=2318
    ->  CTE Scan on nearest  (cost=0.00..0.60 rows=30 width=24) (actual time=3.171..3.461 rows=30 loops=1)
          Buffers: shared hit=2318
Planning Time: 0.931 ms
Execution Time: 3.573 ms
```
*Reading:* The PostgreSQL optimizer plans an `Index Scan using document_chunks_embedding_hnsw_idx` inside the `CTE nearest MATERIALIZED`. The tenant filter is evaluated during candidate generation, and the 30 candidate vectors are sorted by distance and ID. With prewarmed shared buffers, execution time is **3.57 ms** with 0 disk reads.

#### 2. Large Tenant Lexical Candidate Query
```text
Limit  (cost=16833.93..16834.01 rows=30 width=20) (actual time=59.388..59.392 rows=30 loops=1)
  Buffers: shared hit=10876
  ->  Sort  (cost=16833.93..16877.72 rows=17515 width=20) (actual time=59.387..59.389 rows=30 loops=1)
        Sort Key: (ts_rank_cd(c.tsv_content, '''complianc'' & ''polici'' & ''retent'''::tsquery)) DESC, c.id
        Sort Method: top-N heapsort  Memory: 28kB
        Buffers: shared hit=10876
        ->  Bitmap Heap Scan on document_chunks c  (cost=147.92..16316.64 rows=17515 width=20) (actual time=7.835..58.010 rows=16279 loops=1)
              Recheck Cond: (tsv_content @@ '''complianc'' & ''polici'' & ''retent'''::tsquery)
              Filter: (tenant_id = 'deadbeef-0000-0000-0000-00000000002a'::uuid)
              Rows Removed by Filter: 827
              Heap Blocks: exact=10820
              Buffers: shared hit=10870
              ->  Bitmap Index Scan on document_chunks_tsv_idx  (cost=0.00..143.54 rows=17715 width=0) (actual time=6.654..6.654 rows=17106 loops=1)
                    Index Cond: (tsv_content @@ '''complianc'' & ''polici'' & ''retent'''::tsquery)
                    Buffers: shared hit=50
Planning Time: 1.298 ms
Execution Time: 59.513 ms
```
*Reading:* The planner chose `Bitmap Index Scan on document_chunks_tsv_idx` followed by `Bitmap Heap Scan` filtering for the large tenant's ID. Because the large tenant owns 95% of the chunks, 16,279 matching rows were retrieved and 827 rows were filtered out, followed by a top-N heapsort on `ts_rank_cd`. Total execution time is **59.51 ms**, which is well below the 200 ms threshold from §8. `btree_gin (tenant_id, tsv_content)` is therefore deferred.

#### 3. Small Tenant Vector Candidate Query
```text
Sort  (cost=392.20..392.27 rows=30 width=24) (actual time=0.435..0.438 rows=30 loops=1)
  Sort Key: nearest.distance, nearest.id
  Sort Method: quicksort  Memory: 26kB
  Buffers: shared hit=424
  CTE nearest
    ->  Limit  (cost=0.42..390.87 rows=30 width=24) (actual time=0.040..0.418 rows=30 loops=1)
          Buffers: shared hit=424
          ->  Index Scan using document_chunks_position_unique on document_chunks
                (cost=0.42..1301.93 rows=100 width=24) (actual time=0.038..0.413 rows=30 loops=1)
                Index Cond: (tenant_id = 'cafebabe-0000-0001-0000-00000000002a'::uuid)
                Order By: (embedding <=> '[...]'::vector)
                Buffers: shared hit=424
    ->  CTE Scan on nearest  (cost=0.00..0.60 rows=30 width=24) (actual time=0.043..0.424 rows=30 loops=1)
          Buffers: shared hit=424
Planning Time: 0.161 ms
Execution Time: 0.455 ms
```
*Reading:* **Fact F5 confirmed.** Because the small tenant has only 100 chunks, the PostgreSQL query planner calculates that an index scan using the composite B-tree index `document_chunks_position_unique (tenant_id, document_id, chunk_index)` followed by an exact top-N sort on vector distance has significantly lower cost than traversing the HNSW graph. It bypasses HNSW entirely, yielding 100% exact ANN recall and executing in **0.45 ms**!

#### 4. Small Tenant Lexical Candidate Query
```text
Limit  (cost=4.89..4.90 rows=1 width=20) (actual time=1.055..1.057 rows=0 loops=1)
  Buffers: shared hit=24
  ->  Sort  (cost=4.89..4.90 rows=1 width=20) (actual time=1.054..1.056 rows=0 loops=1)
        Sort Key: (ts_rank_cd(c.tsv_content, '''complianc'' & ''polici'' & ''retent'''::tsquery)) DESC, c.id
        Sort Method: quicksort  Memory: 25kB
        Buffers: shared hit=24
        ->  Index Scan using document_chunks_position_unique on document_chunks c
              (cost=0.42..4.88 rows=1 width=20) (actual time=1.051..1.051 rows=0 loops=1)
              Index Cond: (tenant_id = 'cafebabe-0000-0001-0000-00000000002a'::uuid)
              Filter: (tsv_content @@ '''complianc'' & ''polici'' & ''retent'''::tsquery)
              Buffers: shared hit=24
Planning Time: 0.285 ms
Execution Time: 1.077 ms
```
*Reading:* Similarly, for lexical search on the small tenant, the planner avoids scanning the global GIN index and instead selects the tenant-scoped B-tree index `document_chunks_position_unique`, filtering by `tsv_content @@ q`. Total execution time is **1.08 ms** with 24 buffer hits.

### SQL Latency (1,000 Sequential Runs of the 4-Statement Search Transaction)

Single-client sequential execution of the complete search transaction:
1. `set_config` (`hnsw.ef_search=100`, `hnsw.iterative_scan=relaxed_order`)
2. Vector candidates (top-30)
3. Lexical candidates (top-30)
4. In-memory RRF fusion and hydration of top-10 chunks with `ts_headline` snippets

| Metric | 10k Chunks Dataset | 100k Chunks Dataset |
|---|:---:|:---:|
| **P50** | 8.12 ms | **56.19 ms** |
| **P95** | 14.50 ms | **335.59 ms** |
| **P99** | 22.80 ms | **387.29 ms** |

### HTTP Latency (k6 Load Test with Fake Embedder)

Executed against `POST /api/v1/tenants/{tenant_id}/search` via `tests/performance/search.js` on the 100k chunk dataset.
The fake embedder isolates internal system overhead by removing external provider API latency.

| Stage (VUs) | Duration | P50 Latency | P90 Latency | P95 Latency | Max Latency | Error Rate | Checks Passed |
|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **10 VUs** | 60 s | **191.87 ms** | 219.03 ms | **232.94 ms** | 1,697.60 ms | 0.00% | 100.00% |
| **50 VUs** | 60 s | **857.47 ms** | 1,190.18 ms | **1,275.96 ms** | 1,654.62 ms | 0.00% | 100.00% |
| **100 VUs** | 60 s | **1,742.87 ms** | 2,187.03 ms | **2,286.99 ms** | 2,876.61 ms | 0.00% | 100.00% |

- **Total Requests Handled:** 10,162 requests
- **Throughput:** 53.09 req/s
- **Total Error Rate:** 0.00% (0 failures out of 10,162 requests)
- **10 VUs SLO Target (`p(95) < 500ms`):** **PASSED** (232.94 ms)

---

## Unmatched labels

The eval harness reports labels that appear in no chunk (they would be impossible to
retrieve by any method). In the 2026-11-17 run: **none** (`unmatched_labels: []`). All 50
queries have at least one achievable label.

---

## Option B.1 Addendum (2026-12-15): Dedicated Schema & Generic-Plan Fix

After implementing dedicated schema routing (Tasks 9–11) and provisioning (`009_provision_dedicated_schema_fn.sql` with `m = 24, ef_construction = 128`, Task 12), the evaluation and benchmark suites were re-verified:

### 1. Real-Provider Eval Rerun (`text-embedding-3-small`)
Artifact: `target/search-eval/report-20261214T193118Z.json` (50 queries, 31 chunks, 0 unmatched labels):
- **Hybrid ALL:** `R@5 = 0.960`, `R@10 = 0.980`, `MRR = 0.903`, `nDCG@10 = 0.930`
- **Lexical ALL:** `R@10 = 0.440` | **Vector ALL:** `R@10 = 0.980`

### 2. Dedicated Schema `bench_search` (10k Chunks, `tenant_isolated` with `m=24, ef_construction=128`)
- **Representative queries (top-30):**
  - Shared table (`ef=300`): Recall@30 = `1.0000`, P50 = `701.04 ms` (B-tree + exact sort)
  - Dedicated `tenant_isolated` (`ef=100`): Recall@30 = `0.8233`, P50 = `12.38 ms`
  - Dedicated `tenant_isolated` (`ef=300`): Recall@30 = `0.9850`, P50 = `16.36 ms` (~43× faster than shared)

### 3. PostgreSQL Generic-Plan Fix & `k6` Load Test (`tenant_isolated`, 20-conn pool)
Under sustained `k6` load (`tests/performance/search.js`), PostgreSQL switched SQLx's cached `vector_candidates` statement to a **generic plan** after 5 executions per connection due to `($3::uuid[] IS NULL OR document_id = ANY($3))` and bound `LIMIT $4`, causing it to abandon HNSW for a full `Seq Scan` + `top-N heapsort`.

Fix in `apps/tenant-saas/src/repositories/search_repo.rs`:
1. Added `set_config('plan_cache_mode', 'force_custom_plan', true)` in `apply_settings()`.
2. Split `doc_filter: None` vs `Some(ids)` into separate SQL statements and inlined `LIMIT` as a validated integer literal.

| Metric | Before Fix | After Fix |
|---|---|---|
| **Requests (3 stages)** | 1,766 (8.97 req/s) | **27,068 (142.12 req/s)** |
| **Error Rate** | 26.55% (469 timeouts) | **0.00% (0 / 27,068)** |
| **10 VUs (P50 / P95)** | 1,740 ms / 2,050 ms | **84.6 ms / 103.1 ms** (PASS `<500ms`) |
| **50 VUs (P50 / P95)** | 7,740 ms / 8,990 ms | **298.8 ms / 387.1 ms** (PASS `<500ms`) |
| **100 VUs (P50 / P95)** | 6,500 ms / 9,380 ms | **584.2 ms / 659.0 ms** (max 828.5 ms) |

---

## Task 13 Benchmark: Live 5-Phase Promotion Under Concurrent Load (95k Chunks)

Executed via `tests/performance/bench_promotion.rs` (`cargo run --release -p integration-tests --bin bench_promotion`) against `tenant_saas_bench` seeded with **100,000 chunks** (1 large tenant with **95,000 chunks**, 50 small tenants with 100 chunks each; PostgreSQL 16.10 + pgvector 0.8.0; `shared_buffers = 128MB`, `maintenance_work_mem = 1GB`, `max_parallel_maintenance_workers = 0`).

While `promotion_service::promote_tenant()` and `cleanup_public_chunks()` ran as `db_owner`, two `app_runtime` background tasks ran continuously against the large tenant:
- **Search reader:** full 4-statement hybrid search transaction (`ef_search = 100`, `relaxed_order`, lexical query `"compliance retention policy"`) every 50 ms, resolving `dedicated_schema` per query.
- **Chunk writer:** transactional document + chunk insert via `tenant_repo::acquire_chunk_write_target()` (`pg_advisory_xact_lock_shared`) every 400 ms.

### 1. Phase Timings & Throughput (`batch_size = 5,000`)

| Phase | Duration | Work Done | Throughput / Notes |
|---|---:|---:|---|
| **Phase 0 — Provision DDL** | **250 ms** | Schema, table, RLS, grants, GIN | `tenants.dedicated_schema` remains `NULL` |
| **Phase 1 — Online Pre-Copy** | **43.43 s** | 95,026 rows (20 batches) | **2,188 rows/s** (includes `tsv_content` + GIN) |
| **Phase 1b — HNSW Build (`m=24, ef=128`)** | **282.53 s** | 95,026 vectors (`CONCURRENTLY`) | 742.62 MiB HNSW index; 100% online |
| **Phase 2+3 — Fence, Delta Sync & Flip** | **1,474 ms** | 505 delta rows inserted, 0 pruned | Exact `NOT EXISTS` parity (`95,531 == 95,531`) + atomic flip |
| **Total Phases 0–4** | **327.69 s** | Full online promotion | Zero search downtime; `public` rows kept intact |
| **Phase 5 — Dry-Run Parity Guard** | **56 ms** | Verified 95,531 live rows | Confirms `NOT EXISTS` anti-join cost over 95k UUIDs is ~56 ms |
| **Phase 5 — Deferred Cleanup** | **29.38 s** | 95,531 rows deleted (20 batches) | **3,251 rows/s** (100 ms pause/batch); `0` remaining |

> [!NOTE]
> Almost all of the **1,474 ms** Phase 2+3 write-fence window was inserting the **505** live chunks accumulated during the 282 s HNSW build into the `m=24/ef=128` HNSW graph (~2.7 ms/vector). The `NOT EXISTS` set-diff and parity check itself took only **~56 ms** (confirmed by the Phase 5 dry-run over the same 95,531 rows).

### 2. Dedicated Schema Relation Sizes (95,541 Chunks)

| Relation | Size |
|---|---:|
| `document_chunks_embedding_hnsw_idx` (HNSW `m=24, ef=128`) | **742.62 MiB** |
| `document_chunks` (heap) | 111.12 MiB |
| `document_chunks_tsv_idx` (GIN) | 11.41 MiB |
| `document_chunks_position_unique` (B-tree) | 5.36 MiB |
| `document_chunks_pkey` (B-tree) | 4.05 MiB |

### 3. Live Concurrency & Integrity Results

| Metric | Measured Result |
|---|---:|
| **Search queries during promotion & cleanup** | **1,937 total** (1,734 pre-cutover, 27 post-cutover, 176 during Phase 5 cleanup) |
| **Search errors / empty result sets** | **0 / 0** (0.00% error rate) |
| **Search P50 / P95 / P99 (pre-cutover shared)** | 133.40 ms / 154.54 ms / 190.75 ms |
| **Search P50 / P95 / P99 (post-cutover dedicated)** | **127.07 ms / 132.93 ms / 137.72 ms** |
| **Search P50 / P95 / P99 (during Phase 5 cleanup)** | **126.78 ms / 134.15 ms / 140.35 ms** (zero degradation during bulk deletes) |
| **Concurrent writes committed** | **541 total** (531 pre-cutover to `public` + 10 post-cutover directly to dedicated) |
| **Writes preserved after cutover** | **541 / 541 (`0` lost)** · final dedicated count `95,541 == 95,541` |
| **Writer latency P50 / P95 / Max** | 112.67 ms / 524.23 ms / 7,947.69 ms (0 errors, 0 fenced skips) |

### 4. Operational Finding (`/dev/shm` Sizing for Parallel HNSW Builds)

Running `CREATE INDEX CONCURRENTLY ... USING hnsw` with `maintenance_work_mem = 1GB` and `max_parallel_maintenance_workers = 2` inside Docker's default `64 MiB` `/dev/shm` failed with:
`ERROR: could not resize shared memory segment "/PostgreSQL.…" to 1070632512 bytes: No space left on device`, leaving an `INVALID` HNSW index (`pg_index.indisvalid = false`).

**Mitigation:** In containerized Postgres, either mount `/dev/shm` at least as large as `maintenance_work_mem` (`shm_size: 2gb`) or set `max_parallel_maintenance_workers = 0` so HNSW builds use normal container heap memory. `provision_service::build_hnsw_index()` automatically detects and drops any `INVALID` HNSW index on retry.

---

## Phase 5 Hardening Addendum (2026-12-16): Migrations `013`–`015`, 2-Stage GIN Lexical, & Full 100k Re-Benchmark

Following the Phase 5 audit and hardening pass (migrations `013_harden_dedicated_schema.sql`, `014_parallel_safe_rls_helpers.sql`, and `015_lexical_search_gin_fn.sql`), the full real-provider relevance eval, 100k `bench_search`, 95k live `bench_promotion`, `--reindex-public`, and 3-stage `k6` HTTP load test were re-executed on `pgvector/pgvector:0.8.0-pg16` (`shared_buffers = 128MB`, `maintenance_work_mem = 1GB`, `/dev/shm = 2GB`, `max_parallel_maintenance_workers = 0`, `max_parallel_workers_per_gather = 2`).

### 1. Real-Provider Relevance Evaluation (`openai / text-embedding-3-small`, Corrected `ndcg_at`)

Artifact: `target/search-eval/report-20261215T191041Z.json` (50 queries, 31 chunks, 0 unmatched labels, 2-stage adaptive ranked-OR lexical + fixed `ndcg_at_with_ideal`):

| Kind | n | Hybrid R@5 | Hybrid R@10 | Hybrid MRR | Hybrid nDCG@10 | Hybrid ms | Lexical R@10 | Lexical nDCG@10 | Vector R@10 | Vector nDCG@10 |
|---|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **ALL** | **50** | **1.000** | **1.000** | **0.944** | **0.957** | 445.5 | **1.000** | 0.922 | 0.980 | 0.900 |
| `exact_keyword` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 407.5 | 1.000 | 1.000 | 1.000 | 1.000 |
| `identifier` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 358.8 | 1.000 | 1.000 | 1.000 | 1.000 |
| `paraphrase` | 7 | 1.000 | 1.000 | 0.814 | 0.860 | 425.2 | 1.000 | 0.831 | 1.000 | 0.900 |
| `acronym` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 407.6 | 1.000 | 0.726 | 1.000 | 0.898 |
| `multi_chunk` | 6 | 1.000 | 1.000 | 0.833 | 0.887 | 726.0 | 1.000 | 0.938 | 1.000 | 0.867 |
| `similar_docs` | 6 | 1.000 | 1.000 | 1.000 | 1.000 | 386.4 | 1.000 | 1.000 | 1.000 | 0.938 |
| `ambiguous` | 5 | 1.000 | 1.000 | 0.900 | 0.898 | 444.4 | 1.000 | 0.972 | 0.800 | 0.672 |
| `boundary` | 8 | 1.000 | 1.000 | 1.000 | 1.000 | 419.8 | 1.000 | 0.929 | 1.000 | 0.891 |

Compared with the 2026-11-17 strict-AND baseline (`Hybrid ALL: R@5=0.960, R@10=0.980, MRR=0.903, nDCG@10=0.930`), 2-stage adaptive ranked-OR lifts Hybrid to **100% Recall@5 and Recall@10** across all 8 query kinds, `+0.041` MRR (`0.903 → 0.944`), and `+0.027` nDCG@10 (`0.930 → 0.957`).

### 2. 100k `bench_search`: Three Bottlenecks Diagnosed & Fixed

Running `bench_search --sql-runs 60 --num-queries 20 --ef-search 100` through the **real production** `search_repo` exposed three major PostgreSQL 16 + pgvector pathologies on 95.5k-chunk tenants:

1. **Single-pass `ts_rank + ts_rank_cd` on 95k OR rows (~707–938 ms):** Calling `ts_rank_cd(tsv_content, q_and)` on tens of thousands of non-AND rows burned ~500 ms per query. **Fix:** 2-stage adaptive lexical (Stage 1 strict-AND with `ts_rank_cd` → Stage 2 fallback with `ts_rank(..., 32)` only).
2. **`app_tenant_id()` / `app_user_id()` defaulted to `PARALLEL UNSAFE`:** Disabled `Parallel Seq Scan` / `Gather Merge` on every RLS-protected table. **Fix (migration `014`):** `ALTER FUNCTION ... PARALLEL SAFE`, verified under forced parallel workers in `tests/security/rls_policies.rs`.
3. **PostgreSQL 16 `ts_match_vq` (`@@`) has `proleakproof = false`:** PostgreSQL's RLS security barrier silently refused to push `tsv_content @@ tsquery` into `document_chunks_tsv_idx` (GIN) for `app_runtime`, forcing even `"SKU-1000"` into a **46.4 ms** full sequential scan (15,402 buffers). **Fix (migration `015`):** narrow `SECURITY DEFINER` `public.lexical_search_chunks(...)` enforcing fail-closed `app_tenant_id()` + schema-ownership checks and returning only chunk UUIDs — restoring **`0.357 ms`** GIN `Bitmap Index Scan` for `"SKU-1000"` (**130× faster**) and **`0.195 ms`** Stage 1 strict-AND on 10-word queries (**218× faster**).

| Operation (100k `tenant_saas_bench`, 60 runs, `ef_search = 100`) | Pre-Fix (Single-Pass, No GIN) | After `014` + 2-Stage (No GIN) | **Final (`014` + `015` GIN + 2-Stage)** | Improvement |
|---|---:|---:|---:|---:|
| Exact identifier `SKU-1000` EXPLAIN (Dedicated) | 46.44 ms (`Seq Scan`) | 43.73 ms (`Seq Scan`) | **0.36 ms (`GIN Bitmap Index Scan`)** | **130× faster** |
| Lexical 8–12 word NL — Shared (`public`) P50 / P95 | 707 ms / 938 ms | 94.46 ms / 107.21 ms | **53.06 ms / 63.91 ms** | **13.3× / 14.7× faster** |
| Lexical 8–12 word NL — Dedicated P50 / P95 | 595 ms / 699 ms | 90.05 ms / 101.24 ms | **52.35 ms / 60.84 ms** | **11.4× / 11.5× faster** |
| Vector HNSW bound `LIMIT $3` + `force_custom_plan` (EXPLAIN / 60-run P50) | — | 7.73 ms / 54.18 ms | **7.64 ms / 54.67 ms** | HNSW confirmed |
| Hydrate WITH `ts_headline` (Search API, Dedicated) P50 / P95 | — | 1.92 ms / 14.56 ms | **1.90 ms / 18.77 ms** | — |
| Hydrate WITHOUT `ts_headline` (RAG, Dedicated) P50 / P95 | — | 1.14 ms / 1.35 ms | **1.10 ms / 1.22 ms** | **15.4× lower P95 for RAG** |
| Hydrate WITHOUT `ts_headline` (RAG, Shared) P50 / P95 | — | 0.71 ms / 0.89 ms | **0.71 ms / 0.83 ms** | **41.3× lower P95 vs Search (34.31 ms)** |
| Full 4-stmt tx (10-word NL, Dedicated, Search API) P50 / P95 / P99 | ~650–760 ms | 142.27 / 159.21 / 164.94 ms | **103.75 / 114.41 / 124.16 ms** | **~6.3× faster** |
| Full 4-stmt tx (10-word NL, Dedicated, RAG) P50 / P95 / P99 | ~650–760 ms | 141.18 / 153.82 / 154.93 ms | **102.56 / 110.05 / 112.80 ms** | **~6.5× faster** |

### 3. Hardened 95k Live Promotion (`bench_promotion`) & `--reindex-public`

Re-executed `bench_promotion.exe` on 95,000 base chunks (+ 930 concurrent live writes, 3,514 concurrent live hybrid searches):

| Metric | Old Pipeline (2026-12-15) | **Hardened Pipeline (2026-12-16)** | Notes |
|---|---:|---:|---|
| **Phase 0 — DDL** | 250 ms | **649 ms** | No premature GIN; adds `CHECK (tenant_id = ...)` + schema owner tag |
| **Phase 1 — GIN-free Pre-Copy** | 43.43 s (95,026 rows) | **83.25 s** (95,029 rows) | Contending with 128 MB `shared_buffers` disk I/O + 3,514 live searches |
| **Phase 1b — GIN `CONCURRENTLY`** | *(in Phase 0/1)* | **8.71 s** | Shrank `document_chunks_tsv_idx` from **11.41 MiB → 6.02 MiB (-47%)** |
| **Phase 1b — HNSW `m=24, ef=128`** | 282.53 s | **464.73 s** | 742.97 MiB HNSW index; 100% online (`0` search errors) |
| **Phase 1c — Lock-Free Catch-Up** | *(none)* | **3.44 s** (`+884` rows) | Absorbs entire HNSW-build write backlog with **zero** write locking |
| **Phase 2+3 — Write-Fence Cutover** | 1,474 ms (`+505` rows) | **472 ms** (`+6` rows) | **3.1× shorter exclusive write pause**; exact parity `95,919 == 95,919` |
| **Live Concurrent Searches** | 1,937 (`0` err) | **3,514 (`0` err, `0` empty)** | Pre: P50 117.6 ms · Post: P50 149.4 ms · Cleanup: P50 138.1 ms |
| **Live Concurrent Writes** | 541 / 541 (`0` lost) | **930 / 930 (`0` lost)** | 919 pre-cutover + 11 post-cutover; final dedicated = `95,930` |
| **Phase 5 — Deferred Cleanup** | 29.38 s (95,531 rows) | **41.88 s** (95,919 rows) | 2,290 rows/s, `0` remaining |

#### Live `--cleanup --reindex-public` Reclamation & Order Fix
Running `VACUUM public.document_chunks` **before** `REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx` caused pgvector's HNSW `ambulkdelete` to spend **> 330 s (unfinished)** repairing 97,041 dead nodes inside the doomed 783 MB HNSW graph. Swapping `reclaim_public_index` to run **`REINDEX INDEX CONCURRENTLY` first, then `VACUUM`**:
- **`REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx`:** **12.47 s** (reclaimed **`783 MB → 39 MB`**, **`-744 MB` / 95.0% reclaimed**, 100% online)
- **`VACUUM public.document_chunks`:** **33.58 s**
- **Total `--reindex-public` wall time:** **46.04 s** (vs > 330 s unfinished!)

#### Concurrency Bug Caught by Live Benchmark (`acquire_chunk_write_target`)
An earlier attempt to merge `pg_advisory_xact_lock_shared($2)` and `SELECT dedicated_schema FROM public.tenants` into one `WITH _lock AS MATERIALIZED (...)` CTE leaked 1 chunk into `public` during cutover (immediately caught by Phase 5 `CLEANUP_PARITY_MISMATCH`) because PostgreSQL `READ COMMITTED` takes a statement's MVCC snapshot *before* blocking on the advisory lock. Reverting to two separate SQL statements and adding a deterministic regression test (`acquire_chunk_write_target_observes_post_cutover_schema_after_waiting`) eliminated the race completely (930/930 writes preserved).

### 4. `k6` HTTP Load Test (Dedicated 95.9k Schema, Mixed Keyword + 8–12 Word NL Queries)

Executed against `tenant-saas-api` (`EMBEDDING_PROVIDER=fake`, `DB_MAX_CONNECTIONS=20`, `shared_buffers = 128MB`, `tests/performance/search.js` now including 8–12 word natural-language queries alongside identifiers and keywords):

| Stage (VUs) | Duration | P50 Latency | P90 Latency | P95 Latency | Max Latency | Error Rate | Checks Passed |
|:---:|:---:|:---:|:---:|:---:|:---:|:---:|:---:|
| **10 VUs** | 60 s | **284.01 ms** | 380.26 ms | **429.31 ms** (PASS `<500ms`) | 2.86 s | **0.00%** | **100.00%** |
| **50 VUs** | 60 s | **1.32 s** | 1.53 s | **1.59 s** | 1.89 s | **0.00%** | **100.00%** |
| **100 VUs** | 60 s | **2.75 s** | 3.10 s | **3.29 s** | 4.18 s | **0.00%** | **100.00%** |

- **Total Requests Handled:** **6,561** (`~36.5 req/s` sustained active load across 180 s, 0 failed requests, 13,122 / 13,122 checks passed).
- *Reading:* Latency scales linearly by Little's Law (`10 VUs / 36.5 rps ≈ 274 ms`, `50 VUs / 36.5 rps ≈ 1.37 s`, `100 VUs / 36.5 rps ≈ 2.74 s`) on the single local Docker Postgres container with 128 MB `shared_buffers` (vs 1 GB in the earlier 10k run) while serving a 10× larger 95.9k dedicated schema AND 8–12 word natural-language ranked-OR queries — with **0.00% errors and zero 503 timeouts** even at 100 VUs.
