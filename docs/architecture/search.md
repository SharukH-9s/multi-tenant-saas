# Hybrid Search & Option B.1 Routing Architecture

> **Source of truth:** [ADR-008](../adr/ADR-008-hybrid-search.md), [API Contract](../api/search.md), [Benchmark Report](../benchmarks/phase5-search.md).

## 1. End-to-End Request Flow

```text
POST /api/v1/tenants/{tenant_id}/search  {query, limit?, document_ids?}
  │
  ├─ AuthUser (JWT) → TenantCtx (tenant_resolver::resolve)
  │    Single begin_user_tx loads membership + tenant status + plan + dedicated_schema
  │    → RequestContext { TenantContext, ChunkTarget (Shared | Dedicated), TenantPlan }
  │
  ├─ Per-tenant rate limit (Redis token bucket) + Permission::DocumentsSearch
  ├─ SearchQuery::parse + build_ranked_or_query (pure domain::search, once per request)
  │
  ├─ Embed query OUTSIDE any DB transaction (timeout: SEARCH_EMBED_TIMEOUT_MS = 3000 ms)
  │    1. Tenant-scoped Redis cache (emb:v1:{tenant_id}:{model}:{sha256}, fail-open)
  │    2. Embedding provider fallback → on timeout/error/bad-dim: mode = lexical_only
  │
  └─ One short begin_tenant_tx(&state.db, ctx):
       1. apply_settings:
            hnsw.ef_search        = SEARCH_EF_SEARCH (default 100)
            hnsw.iterative_scan   = 'relaxed_order'
            statement_timeout     = SEARCH_STATEMENT_TIMEOUT_MS (default 5000 ms)
            plan_cache_mode       = 'force_custom_plan'
       2. vector_candidates   (≤ 30, skipped if lexical_only) — HNSW MATERIALIZED CTE
       3. lexical_candidates  (≤ 30) — `public.lexical_search_chunks` (migration 015):
            Stage 1 strict-AND via GIN + `ts_rank_cd` → Stage 2 ranked-OR fallback via `ts_rank(..., 32)`
       ── Pure Rust RRF (k = 60, deterministic tie-breaking) → top `limit` chunk ids ──
       4. hydrate_parsed (skipped if 0 ids):
            JOIN public.documents d ON d.tenant_id = c.tenant_id AND d.id = c.document_id
            WHERE d.deleted_at IS NULL
            - Search API: computes plain-text `ts_headline` snippet
            - Phase 6 RAG: `include_snippets = false` (skips `ts_headline` CPU work)
     commit
```

## 2. Key Architectural Invariants

- **Dual tenant isolation (L3):** Every query runs inside `begin_tenant_tx` (RLS active, with `PARALLEL SAFE` GUC helpers from migration `014`) **and** binds `tenant_id = $1` explicitly. Dedicated tables additionally enforce `CONSTRAINT document_chunks_single_tenant CHECK (tenant_id = '<uuid>')`. `public.lexical_search_chunks` (migration `015`) enforces the same fail-closed `app_tenant_id()` + schema-ownership checks while unlocking `document_chunks_tsv_idx` (GIN) under PostgreSQL 16 RLS (`ts_match_vq` has `proleakproof = false`) and returns only chunk UUIDs.
- **No `search_path` mutation:** Connections stay pinned to `search_path = public`. `ChunkTarget` resolves to either `"public.document_chunks"` (`Shared`) or `"tenant_<suffix>.document_chunks"` (`Dedicated(ValidatedSchema)`), and `hydrate` always joins `public.documents` explicitly.
- **SQLx statement cache protection:** Shared-table queries keep `.persistent(true)`; dedicated-schema dynamic queries (`vector_candidates`, `hydrate`, `chunk_repo`) set `.persistent(false)` so serving dozens of promoted schemas never thrashes SQLx's 100-statement per-connection cache; `lexical_candidates` calls a single static `.persistent(true)` function across all schemas.
- **Liveness at hydration (S4):** Candidate branches stay single-table index scans over `document_chunks`. Document deletion liveness (`d.deleted_at IS NULL`) is enforced during hydration; `status = 'ready'` is intentionally not required so documents remain searchable while being reprocessed.
- **Iterative scan & planner facts (F1, F2, F5):**
  - **F1:** Valid `hnsw.iterative_scan` values are `off`, `strict_order`, and `relaxed_order`. `'relaxed'` is invalid and silently resets to `off` — enforced by a CI grep guard and integration test.
  - **F2:** Because `relaxed_order` can return rows slightly out of distance order, `vector_candidates` wraps the scan in `WITH nearest AS MATERIALIZED (...)` and re-sorts by `(distance, id)` outside.
  - **F5:** For small tenants (~100 chunks), PostgreSQL intentionally chooses the `(tenant_id, document_id, chunk_index)` B-tree index + exact sort (<1 ms, 1.000 recall) over HNSW.
  - **Generic-plan guard:** `plan_cache_mode = 'force_custom_plan'` plus separate unfiltered vs `document_id = ANY(...)` statements prevent PostgreSQL from switching pooled prepared statements to a generic plan after 5 executions.
- **Ranked-OR lexical safeguards (S6):**
  - Quotes open phrase mode only at token start (`"phrase"` / `-"phrase"`); embedded quotes like `12" pipe` are stripped cleanly.
  - Pure-negation queries (`"-sick"`, `"the and -sick"`) short-circuit to `[]` via Rust `pos_or.is_empty()` and SQL `numnode(q_or) > 0` so PostgreSQL never executes a full-table scan on `tsv_content @@ '!term'`.
