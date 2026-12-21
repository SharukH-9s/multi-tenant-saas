# ADR-008: Hybrid Search Architecture and Reciprocal Rank Fusion

**Status**: Accepted  
**Date**: 2026-11-15  
**Deciders**: Platform Engineering  
**Phase**: 5 — Hybrid Search  

---

## Context

Phase 5 implements hybrid search over ingested document chunks (`multi_tenant_ai_saas_system_design.md` §11, §9.1, §9.2, §13.5, §17, §19.5, §23). A member of an organization submits a query and receives the most relevant chunks from that tenant's documents. Each result carries a plain-text snippet and a stable citation key.

Retrieval combines:
1. **Semantic vector ranking** via pgvector HNSW index scans with iterative search (`<=>` cosine distance).
2. **Lexical keyword ranking** via PostgreSQL Full-Text Search (FTS) using 2-stage adaptive ranked-OR `websearch_to_tsquery` (Stage 1 strict-AND via GIN + `ts_rank_cd` → Stage 2 ranked-OR fallback via `ts_rank(..., 32)`, executed by `public.lexical_search_chunks` in migration `015`).
3. **Reciprocal Rank Fusion (RRF)** merging candidate rankings deterministically.

This architecture builds on locked decisions L1–L16 established in Phases 1–4:
- Modular monolith running in the API process with Rust, Axum, Tokio, and SQLx (L1, L2).
- Shared PostgreSQL schema with strict tenant isolation enforced by Row Level Security (RLS) and explicit `tenant_id` query filters under `begin_tenant_tx` (L3, L4, L12).
- Micro-scoped transactions: no database transaction is held open across external network I/O (L5).
- Candidate limits: starting defaults of 30 vector + 30 lexical candidates, RRF $k = 60$, and top 10 limit (L7).
- Fixed 1536-dimensional embeddings with `vector(1536)` (L9).
- Application state manages the embedder; fake embedder has no semantic meaning (L10).
- Atomic chunk replacement on reprocess; liveness determined by `documents.deleted_at IS NULL` (L11).
- Standard API error envelope with 503 on dependency failures (L13).
- Zero sensitive data in logs: query text and snippets are never logged (L14).
- Semantic caching deferred to future phases (L15), and per-tenant rate limits/quotas deferred to Phase 7 (L16).

---

## Decisions

### S1: Monolithic Component Layout (One Endpoint, One Service, One Repository)

Search is integrated directly into the existing `tenant-saas` API application rather than as a separate service or crate (L1). The feature consists of a single endpoint `POST /api/v1/tenants/{tenant_id}/search`, a domain validation and fusion module (`domain::search`), an application service (`services::search_service`), and a data access repository (`repositories::search_repo`).  
*Rejected:* A dedicated search microservice or standalone search crate, which would add operational and build overhead without necessity.

### S2: Two-Phase Execution: Embed First, Then Micro-Scoped Transaction

The query text is embedded via `state.embedder` before any database connection is acquired (L5). Query embedding is bounded by a timeout (`SEARCH_EMBED_TIMEOUT_MS`, default 3000 ms). Once the vector is ready, a single short transaction (`begin_tenant_tx`) executes four sequential statements: applying session search settings, querying vector candidates, querying lexical candidates, and hydrating the fused results.  
*Rejected:* Embedding inside the database transaction (risks connection pool exhaustion), or consolidating all candidate and RRF logic into a single monolithic SQL statement (hinders testing, debugging, and `EXPLAIN` visibility per branch).

### S3: Graceful Degradation to Lexical-Only on Embedder Failure

If the external embedding provider times out, returns an error, or produces a vector with invalid dimensions, search does not fail the entire request. The service falls back to lexical-only candidate retrieval, returns HTTP 200 with `"mode": "lexical_only"`, and logs a `warn` event containing the error class (never the query text, L14). Database failures continue to return HTTP 503.  
*Rejected:* Failing the entire search request on provider downtime; keyword search remains functional and provides partial service.

### S4: Candidate Queries Isolated to `document_chunks`; Liveness Checked at Hydration

Both vector and lexical candidate queries target only the `document_chunks` table, filtered by `tenant_id` and optional `document_ids`. Neither query joins `documents` or filters by `documents.status = 'ready'`. Document liveness is enforced during final row hydration using `JOIN documents d ON d.tenant_id = c.tenant_id AND d.id = c.document_id WHERE d.deleted_at IS NULL`. By L11, chunks exist only after successful ingestion, so during document reprocessing previous chunks remain searchable until atomically replaced.  
*Rejected:* Filtering `status = 'ready'` or joining in candidate queries, which impedes HNSW index traversal and hides documents undergoing background reprocessing.

### S5: Document Scope Filter Applied Pre-Ranking

When callers provide an optional `document_ids` filter, the condition `AND ($n::uuid[] IS NULL OR document_id = ANY($n))` is executed inside both candidate queries before candidate selection and RRF fusion.  
*Rejected:* Filtering post-fusion, which discards ranked results and can return fewer than `limit` matches even when matching chunks exist in the corpus.

### S6: 2-Stage Adaptive Ranked-OR Lexical Retrieval via PostgreSQL FTS (`'english'`)

Lexical search queries a generated stored `tsvector` column (`tsv_content = to_tsvector('english'::regconfig, content)`) indexed with a GIN index (`document_chunks_tsv_idx`). To avoid zero-hit lexical failures on natural-language, paraphrase, multi-chunk, and RAG questions where not every word appears in the same chunk — while staying fast at 100k+ chunks — `domain::search::build_ranked_or_query` (pure, zero SQLx, computed once per request) rewrites user queries into `pos_or`, `pos_and`, and optional `neg`, executed by `public.lexical_search_chunks(...)` (migration `015`) in a single database roundtrip:

- Deduplicated positive terms/phrases are joined with `" OR "` (`q_or`) for broad fallback matching and with `" "` (`q_and`) for strict-AND proximity scoring, while `-excluded` terms/phrases are separated (`q_neg`) and combined via `&&`.
- Quoted phrases (`"..."`) and compound identifiers (`SKU-4471`) stay atomic (avoiding false matches across other SKUs and preserving selective GIN scans). Embedded mid-word quotes (e.g., `12" pipe 6" valve`) are stripped rather than entering phrase mode, and bare `OR` tokens / standalone separator dashes (`"Handbook - Annual Leave"`) are ignored.
- Pure-negation queries (empty `pos_or`, e.g. `"-sick"`, or stop-word-only positives + negation, e.g. `"the and -sick"` guarded by `numnode(q_*) > 0`) return `[]` rather than triggering a full-table scan on `tsv_content @@ '!term'`.
- **2-stage adaptive execution:**
  - **Stage 1 (Strict-AND via GIN + `ts_rank_cd`):** Matches chunks containing all positive clauses, ranked by cover-density proximity (`ts_rank_cd(tsv_content, q_and) DESC, c.id`). Single-term/phrase queries (`pos_or == pos_and`) and selective multi-word queries that already fill `limit` return immediately from GIN (`~0.3–2 ms` at 100k chunks).
  - **Stage 2 (Ranked-OR fallback via `ts_rank(..., 32)`):** Runs only when Stage 1 returns fewer than `limit` rows on a multi-clause query. Excludes Stage 1 IDs and scores remaining partial matches with `ts_rank(tsv_content, q_or, 32)` (length-normalized distinct-term coverage in `[0, 1)`, avoiding expensive `ts_rank_cd` evaluation across tens of thousands of non-AND rows). Neither function is BM25 (L6).
- **PostgreSQL 16 GIN-under-RLS workaround (migration `015`):** Because `pg_catalog.ts_match_vq(tsvector, tsquery)` has `proleakproof = false`, PostgreSQL's RLS security barrier refuses to push `tsv_content @@ q` into `document_chunks_tsv_idx` for `app_runtime`, silently degrading even `"SKU-1000"` to a 46 ms full-table scan at 100k rows. `public.lexical_search_chunks` is a narrow `SECURITY DEFINER` function (same pattern as `002_identity.sql::tenant_member_directory`) that fails closed on `public.app_tenant_id()`, validates schema ownership against `public.tenants.dedicated_schema` / migration-013 schema comment tags, binds `c.tenant_id = $1`, and returns **only chunk UUIDs** (vector search, hydration, and all writes remain direct `app_runtime` RLS queries).  
*Rejected:* Strict-AND-only `websearch_to_tsquery` (0% lexical recall on multi-chunk/boundary queries), single-pass `ts_rank + ts_rank_cd` across all OR rows (707–938 ms at 100k chunks), direct `app_runtime` FTS queries that silently bypass the GIN index under PG 16 RLS, pure-negation full-table scans, `plainto_tsquery` split to OR (breaks `SKU-4471` and phrases), `'simple'` FTS config, and multi-language switching.

### S7: Cosine Vector Search with Explicit Iterative Scan Settings

Vector retrieval uses cosine distance (`<=>` with `vector_cosine_ops`). Within the search transaction, session settings are explicitly applied: `hnsw.ef_search = 100`, `hnsw.iterative_scan = 'relaxed_order'`, and `statement_timeout = 5000ms`. Candidate queries wrap the HNSW scan in a `MATERIALIZED` CTE and explicitly order by distance in the outer query to handle possible non-strict ordering under `relaxed_order` (F1, F2).  
*Rejected:* Inner product distance (`<#>` requires unit normalization), and `'relaxed'` which is an invalid setting that silently disables iterative scans (F1).

### S8: Pure-Function Reciprocal Rank Fusion in Rust

Reciprocal Rank Fusion is executed in application code as a pure, deterministic function:
$$\text{RRF Score}(d) = \sum_{m \in M} \frac{1}{k + r_m(d)}$$
where $k = 60$ and $r_m(d)$ is the 1-based rank within candidate list $m$. Deterministic tie-breaking orders by score descending, best individual branch rank ascending, and `chunk_id` ascending.  
*Rejected:* RRF in SQL, which complicates unit testing, determinism guarantees, and candidate inspections for small candidate sets ($\le 60$ rows).

### S9: Stable Composite Citation Key `(document_id, chunk_index)`

API search results identify chunks with a stable citation key `(document_id, chunk_index)` alongside `embedding_version`. While `chunk_id` is exposed for diagnostic purposes, clients and downstream Phase 6 RAG citations rely on `(document_id, chunk_index)` because `chunk_id` changes whenever a document is reprocessed (L11).  
*Rejected:* Using `chunk_id` as the primary citation reference, which breaks citations upon document re-ingestion.

### S10: Snippets in Response via `ts_headline`, Full Content Kept Internal (Skipped for RAG)

Search API responses return contextual snippets generated by PostgreSQL `ts_headline` with plain-text delimiters (`StartSel="", StopSel=""`), stripping HTML markup (F8). `ts_headline` receives the positive OR query (`q_or`) so snippets center on matched terms even when a chunk matches only a subset of query words. The internal `SearchHit` struct retains full chunk text for consumption by Phase 6 RAG, and `search_service::search_with_options(..., SearchOptions { include_snippets: false })` skips `ts_headline()` CPU re-tokenization entirely for RAG callers (and skips `hydrate()` completely when 0 candidates fuse). Full text, object storage keys, and raw vector embeddings are excluded from the public search DTO.  
*Rejected:* Returning full chunk text in public search responses, or paying `ts_headline` CPU cost on RAG requests that discard snippets.

### S11: Synthetic Evaluation Corpus and Normalized Phrase-Matching Harness

Search relevance is evaluated against a synthetic corpus of 25 short documents and 50 labeled queries across 8 query types (`exact_keyword`, `identifier`, `acronym`, `paraphrase`, `multi_chunk`, `ambiguous`, `similar_docs`, `boundary`). Relevance is determined by normalized phrase containment rather than chunk IDs, allowing labels to survive re-chunking. CI runs an automated smoke test asserting Recall@10 = 1.0 for exact keyword and identifier queries with the fake embedder.  
*Rejected:* Third-party benchmark datasets (licensing/domain mismatch) and chunk-id ground-truth labels.

### S12: Dedicated Benchmark Database and Clustered Synthetic Seeding

Search benchmarks run against an isolated `tenant_saas_bench` database using a dedicated seeding tool (`seed_search`). Seeding models multi-tenant data skew (1 large tenant with hundreds of thousands of chunks, 50 small tenants with 100 chunks each) with Gaussian-clustered vectors. Benchmarks measure index build time, ANN recall (HNSW vs exact scan), execution plans via `EXPLAIN (ANALYZE, BUFFERS)`, transaction latency, and HTTP throughput via k6 at 10k and 100k chunk scales.  
*Rejected:* Benchmarking against dev/test databases (state pollution) or using uniformly random vectors (pathological for HNSW graphs).

### S13: Evidence-Driven Chunker Modification (Boundary Analysis)

The Phase 4 chunker (`p4-v1`) is preserved unless evaluation shows boundary-query Recall@10 is 10 or more percentage points below overall recall. Only if this threshold is crossed will the chunker be updated to construct overlap from trailing sentences rather than full paragraphs, bumping the version to `p5-v1`.  
*Rejected:* Modifying chunker tokenization without quantitative retrieval evidence.

---

## Consequences

### Positive
- Combines lexical precision (exact codes, SKUs, identifiers) and semantic recall (paraphrasing, conceptual matches) with deterministic RRF ranking.
- Strict multi-tenant isolation via dual defense (RLS + explicit `tenant_id` filter).
- Connection pool resilience: query embedding is performed before transaction acquisition, and transactions are micro-scoped.
- High availability: external provider timeouts or outages degrade gracefully to lexical search instead of erroring.
- Safe API surface: snippets are scoped, query text is not logged, and citations remain stable across re-indexing.

### Trade-offs and Risks
- **Cost & Abuse**: Each search request invokes an embedding API call. Per-tenant rate limits and search quotas are deferred to Phase 7 (L16).
- **GIN Index Multitenancy**: PostgreSQL GIN index scans all tenants' postings matching search terms before filtering by tenant. Monitored in T8 benchmarks; a composite `btree_gin (tenant_id, tsv_content)` can be introduced if P95 latency exceeds 200 ms at scale.
- **Statement Timeout Handling**: Search transactions enforce a 5-second `statement_timeout`; SQLSTATE `57014` is classified as 503 Service Unavailable.

---

## Addendum (2026-12-15 / 2026-12-16): Generic-Plan Fix & Option B.1 Dedicated-Schema Scaling

### Planner Generic-Plan Discovery
Under sustained `k6` load, PostgreSQL switched SQLx's cached `vector_candidates` prepared statement to a **generic plan** after 5 executions per connection when using optional filters (`($3::uuid[] IS NULL OR document_id = ANY($3))`) and bound `LIMIT $4`, abandoning HNSW for a full `Seq Scan` + `top-N heapsort` (26.5% timeouts at 8.97 req/s).

**Fix:**
1. `apply_settings()` sets `plan_cache_mode = 'force_custom_plan'` transaction-locally alongside `hnsw.ef_search`, `hnsw.iterative_scan = 'relaxed_order'`, and `statement_timeout`.
2. Unfiltered and `document_id`-filtered queries are kept as separate SQL statements (while `LIMIT` remains safely parameterized under `force_custom_plan`).
3. Dedicated-schema queries set `.persistent(false)` in SQLx (`search_repo` + `chunk_repo`) so serving dozens of promoted schemas on a shared connection pool never thrashes SQLx's 100-statement per-connection cache.

### Scaling Topology Trade-Offs (Why Option B.1 vs Alternatives)

| Topology | App / SQL Complexity | Future `ALTER TABLE` Migrations | Live Promotion Blast Radius | Physical Isolation | Practical Single-Host Ceiling |
|---|---|---|---|---|---|
| **Partial HNSW Index** (`WHERE tenant_id = '...'`) | Lowest (0 app changes) | Automatic | None (no data move) | HNSW only (~2× RAM & insert cost; shared GIN/heap) | ~10–20 whales |
| **Native `LIST` Partitioning** (`DEFAULT` + whale partitions) | Low (static SQL, no `ChunkTarget`) | Automatic across partitions | **High:** `ATTACH PARTITION` requires deleting whale rows from `DEFAULT` first + brief `ACCESS EXCLUSIVE` on `DEFAULT` (impacts small tenants) | Full (heap + HNSW + GIN) | ~200–500 whales |
| **Option B.1 Dedicated Schemas (chosen)** | Higher (`ChunkTarget`, `RequestContext`, `promote-tenant`) | Manual DDL sync across schemas | **Zero on other tenants:** single-tenant `pg_advisory_xact_lock`, no table lock on `public.document_chunks`, zero-data-loss rollback | Full (heap + `m=24/ef=128` HNSW + GIN) | ~50–100 whales (with `.persistent(false)`) |

**When Option B.1 wins:** When retrofitting an already-unpartitioned `document_chunks` table without a table rewrite, when many medium-to-large tenants dilute a global shared HNSW graph (each tenant too large for B-tree exact sort and too small a share for shared HNSW iterative scan), and when live promotion must impose zero locks on other tenants in `public.document_chunks`.

### Hardened Option B.1 & Search Invariants (`007`–`010`, `013`–`015`)
- **Global schema uniqueness & physical tenant lock (`013`):** `tenants_dedicated_schema_unique` (`UNIQUE (dedicated_schema) WHERE dedicated_schema IS NOT NULL`), schema-comment ownership check (`dedicated_tenant_id=<uuid>`), `d.tenant_id = $1` on all prune/delta queries, and `CONSTRAINT document_chunks_single_tenant CHECK (tenant_id = '<uuid>')` on every dedicated table.
- **Least-privilege runtime role (`013`):** `app_runtime` has column-level `INSERT (id, name, slug, plan, status)` and `UPDATE (name, slug, plan, status, updated_at)` on `public.tenants` (cannot modify `dedicated_schema` or `promotion_fenced`) and is denied `EXECUTE` on all provisioning SQL functions.
- **Parallel-safe RLS helpers (`014`):** `public.app_tenant_id()` and `public.app_user_id()` are marked `PARALLEL SAFE` (`proparallel = 's'`), enabling PostgreSQL parallel scans (`Gather` / `Gather Merge`) on all RLS-protected tables while preserving transaction-local GUC isolation in parallel workers.
- **GIN-enabled 2-stage lexical helper (`015`):** `public.lexical_search_chunks(...)` unlocks `document_chunks_tsv_idx` (GIN) under PostgreSQL 16 RLS, eliminates dynamic SQLx prepared-statement churn for lexical queries across dedicated schemas (1 static `.persistent(true)` call), and cuts 100k exact-identifier lookup from 46 ms → 0.36 ms and 10-word NL ranked-OR from 707–938 ms → 52–64 ms.
- **Two-statement advisory-lock MVCC invariant (`tenant_repo::acquire_chunk_write_target`):** Acquiring `pg_advisory_xact_lock_shared` and reading `tenants.(dedicated_schema, promotion_fenced)` MUST remain two separate SQL statements under `READ COMMITTED` so writers blocked across a cutover take a fresh MVCC snapshot *after* the lock is granted (combining them in a single CTE reads a stale pre-cutover snapshot).
- **Single operator CLI (`promote-tenant`):** Replaces the earlier `provision-schema` CLI. Runs Phase 0 DDL (no premature GIN) → Phase 1 bulk keyset pre-copy → Phase 1b concurrent GIN + HNSW (`m=24, ef_construction=128`) → Phase 1c lock-free catch-up delta → Phase 2+3 atomic advisory-lock cutover → Phase 4 verify → Phase 5 `--cleanup [--dry-run | --reindex-public]` (running `REINDEX INDEX CONCURRENTLY` **before** `VACUUM` so pgvector does not spend minutes vacuuming dead vectors inside the doomed bloated HNSW graph), plus zero-data-loss reverse-sync `--rollback` and emergency manual `--fence` / `--unfence`.
