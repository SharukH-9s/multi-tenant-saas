# Phase 5 Hardening & Cleanup Plan (Keeping Option B.1)

> **Scope:** Fix every correctness bug, privilege gap, over-engineered leftover, and runtime/operational inefficiency identified in the Phase 5 review while keeping Option B.1 dedicated schemas intact.
> **Baseline:** Migration `012_audit_logs.sql`, Phase 7 complete, Option B.1 retained.

---

## Summary of Decisions

| # | Decision | Rationale |
|---|---|---|
| **D1** | **Keep Option B.1** and document the Partial HNSW vs `LIST` Partitioning vs Option B.1 trade-off in ADR-008 | Avoids rewriting an already-benchmarked subsystem; Option B.1's zero-lock-on-shared-table cutover genuinely beats `LIST` partitioning's `DEFAULT`-partition `ATTACH` lock when retrofitting an unpartitioned table. |
| **D2** | **Retire `provision-schema` CLI**; make `promote-tenant` the sole operator CLI | `provision-schema` immediately routes an existing tenant to an empty table and duplicates 300+ lines of CLI/rollback logic without advisory locks or audit logs. `promote-tenant` handles both empty and populated tenants safely. |
| **D3** | **Keep `promotion_fenced` column** as an emergency manual write-fence exposed via `promote-tenant --fence` / `--unfence` | Forward-only schema discipline; gives operators an explicit audited emergency brake (`promotion.rs`, `promotion_adversarial.rs`). Clarify comments/docs that live cutover uses `pg_advisory_xact_lock`, not `promotion_fenced`. |
| **D4** | **Return empty results for pure-negation lexical queries** (e.g., `"-sick"` or `"the and -sick"`) | A negation with no positive lexemes forces a full-table scan (`tsv_content @@ '!sick'`). Standard search semantics require at least one positive term. |
| **D5** | **Keep optional `--schema-name` on `promote-tenant`**, backed by DB-level uniqueness + foreign-row guard | Preserves 63-byte identifier tests and custom naming while structurally preventing cross-tenant collisions. |
| **D6** | **Add opt-in `--reindex-public` flag to `promote-tenant --cleanup`** | Lets operators optionally trigger `REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx` + `VACUUM public.document_chunks` (REINDEX first — see Workstream 5) right after Phase 5 batch deletes instead of doing it manually, while keeping the default cleanup fast and low-impact. |

---

## Workstream 1 — Database Hardening (`013_harden_dedicated_schema.sql`)

**New file:** [013_harden_dedicated_schema.sql](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/migrations/013_harden_dedicated_schema.sql) (forward-only, runs as `db_owner`).

### 1.1 Unique Partial Index on `tenants.dedicated_schema`
Replace the redundant non-unique partial index on `(id)` (already the PK) with a **unique** partial index on `(dedicated_schema)`:

```sql
DROP INDEX IF EXISTS public.tenants_dedicated_schema_idx;

CREATE UNIQUE INDEX tenants_dedicated_schema_unique
    ON public.tenants (dedicated_schema)
    WHERE dedicated_schema IS NOT NULL;
```

- Because `CREATE UNIQUE INDEX` scans the table directly (bypassing `FORCE RLS`), PostgreSQL enforces global uniqueness across all tenants even though `db_owner` sees only one tenant per `app.current_tenant_id` session.

### 1.2 Column-Level `INSERT` / `UPDATE` Grants on `public.tenants`
Match `users` in [002_identity.sql](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/migrations/002_identity.sql#L150-L153) so `app_runtime` can **never** set or mutate `dedicated_schema` or `promotion_fenced`:

```sql
REVOKE INSERT, UPDATE ON public.tenants FROM app_runtime;
GRANT INSERT (id, name, slug, plan, status) ON public.tenants TO app_runtime;
GRANT UPDATE (name, slug, plan, status, updated_at) ON public.tenants TO app_runtime;
```

- Verify `tenant_repo::insert` (writes `id, name, slug`) and `tenant_repo::update` (writes `name, slug, plan, status`, trigger writes `updated_at`) continue working unchanged.

### 1.3 Harden `provision_dedicated_schema_ddl` & `provision_dedicated_schema`
Update both PL/pgSQL functions via `CREATE OR REPLACE FUNCTION` (re-applying `REVOKE ALL ... FROM PUBLIC`):

1. **`provision_dedicated_schema_ddl(p_tenant_id uuid, p_schema_name text)`**:
   - **Foreign-tenant ownership guard:** If `to_regclass(format('%I.document_chunks', p_schema_name))` already exists and `EXISTS (SELECT 1 FROM %I.document_chunks WHERE tenant_id <> p_tenant_id)`, raise `SQLSTATE '23505'` (`unique_violation`) immediately before mutating anything.
   - **Defer GIN index creation:** Remove Step 6 (`CREATE INDEX document_chunks_tsv_idx`) from `provision_dedicated_schema_ddl` so Phase 1 bulk pre-copy inserts into a GIN-free heap (~1 s bulk build in Phase 1b instead of ~43 s incremental maintenance during Phase 1).
2. **`provision_dedicated_schema(p_tenant_id uuid, p_schema_name text)`** (retained in SQL solely for empty-tenant SQL provisioning such as [backup-restore-drill.ps1](file:///e:/projects/anti/portfolio-engine/scripts/backup-restore-drill.ps1#L122) / `.sh`):
   - **Non-empty tenant guard:** Before creating/flipping, check `IF EXISTS (SELECT 1 FROM public.document_chunks WHERE tenant_id = p_tenant_id)` and raise `SQLSTATE '55000'` (`object_not_in_prerequisite_state`) instructing the caller to use `promote-tenant`.
   - Create `document_chunks_tsv_idx` (instant on empty table) before registering `dedicated_schema` + `promotion_fenced = true`.

---

## Workstream 2 — Promotion Protocol Correctness, Performance & Consolidation

### 2.1 Fix Cross-Tenant Prune Guard & Uniqueness Error Mapping
**File:** [promotion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/promotion_service.rs)

- In `phase_2_and_3_fence_delta_flip`, add explicit `d.tenant_id = $1` to `prune_sql`:
  ```sql
  DELETE FROM {schema}.document_chunks d
   WHERE d.tenant_id = $1
     AND NOT EXISTS (
         SELECT 1
           FROM public.document_chunks p
          WHERE p.id = d.id
            AND p.tenant_id = $1
     )
  ```
- Map SQLSTATE `23505` on `tenants_dedicated_schema_unique` (during Phase 3 `UPDATE public.tenants`) to `AppError::Conflict { code: "SCHEMA_ALREADY_CLAIMED", ... }`, and map `provision_dedicated_schema_ddl`'s foreign-row `23505` to the same conflict code in [provision_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/provision_service.rs#L512-L540).

### 2.2 Fix Phase 5 Cleanup Parity Check for Post-Cutover Re-Ingestions
**File:** [promotion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/promotion_service.rs#L1018-L1044)

Replace chunk-UUID-only matching in `count_missing_live_chunks` so documents legitimately re-ingested during the 24h observation window (receiving new chunk UUIDs in `dedicated`) do not deadlock `--cleanup`, while partial or full chunk corruption in `dedicated` is still caught:

```sql
SELECT count(*)
  FROM public.document_chunks p
  JOIN public.documents doc
    ON doc.tenant_id = p.tenant_id AND doc.id = p.document_id
 WHERE p.tenant_id = $1
   AND doc.deleted_at IS NULL
   AND NOT EXISTS (
       SELECT 1
         FROM {schema}.document_chunks d
        WHERE d.tenant_id = $1
          AND d.id = p.id
   )
   AND NOT (
       doc.status = 'ready'
       AND doc.chunk_count > 0
       AND (
           SELECT count(*)
             FROM {schema}.document_chunks d2
            WHERE d2.tenant_id = $1
              AND d2.document_id = doc.id
       ) = doc.chunk_count
   )
```

### 2.3 Make `rollback_promotion` Truly Zero-Data-Loss
**File:** [promotion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/promotion_service.rs#L292-L354)

Previously, `--rollback` only set `dedicated_schema = NULL`, silently losing every document uploaded or re-ingested after cutover. Upgrade `rollback_promotion` to reverse-sync cleanly and return a `RollbackReport`:

1. **Pre-flight (outside exclusive lock):** Read current `dedicated_schema`. If `Some(schema)` and `schema_exists(schema)`:
   - Run a **lock-free batched pre-copy** (`{schema}.document_chunks` → `public.document_chunks`, keyset-paginated by `(document_id, chunk_index)`, `ON CONFLICT DO NOTHING`) so even large post-cutover write volumes (or post-cleanup rollbacks) do not bloat the exclusive lock window.
2. **Locked cutover tx:** `set_lock_timeout` → `pg_advisory_xact_lock(tenant_id)` → `SELECT dedicated_schema FROM public.tenants WHERE id = $1 FOR UPDATE`.
   - If `Some(schema)` and `schema_exists(schema)`:
     - Prune stale rows in `public.document_chunks` where `tenant_id = $1` and `NOT EXISTS (SELECT 1 FROM {schema}.document_chunks d WHERE d.id = p.id AND d.tenant_id = $1)` (removes docs soft-deleted or old chunks from docs re-ingested while on dedicated).
     - Delta-insert remaining rows from `{schema}.document_chunks` → `public.document_chunks` where `d.tenant_id = $1` and `NOT EXISTS (SELECT 1 FROM public.document_chunks p WHERE p.id = d.id AND p.tenant_id = $1)`.
     - Verify exact parity: `count(public) == count(dedicated)`.
   - `UPDATE public.tenants SET dedicated_schema = NULL, promotion_fenced = false WHERE id = $1`.
   - Append `AuditAction::TenantPromotionRolledBack` with structured metadata (`schema_name`, `restored_rows`, `pruned_rows` — update `AuditMetadata::tenant_promotion_rolled_back` in [audit.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/audit.rs#L249-L251)).
   - Commit. Never drops the dedicated schema.

### 2.4 Promotion Speed & Write-Freeze Reduction (Post-Copy GIN + Lock-Free Phase 1c)
**Files:** [provision_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/provision_service.rs), [promotion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/promotion_service.rs)

1. **Phase 1b builds both GIN and HNSW concurrently *after* Phase 1 pre-copy:**
   - Generalize `hnsw_index_state` / `phase_b_hnsw_index` in `provision_service.rs` into a shared `index_state(owner_pool, schema, index_name)` helper.
   - Add `build_gin_index(owner_pool, schema)` (`CREATE INDEX CONCURRENTLY IF NOT EXISTS document_chunks_tsv_idx ON {schema}.document_chunks USING gin (tsv_content)`, auto-dropping any `INVALID` leftover) and `gin_index_exists(owner_pool, schema)`.
   - Phase 1b runs `build_gin_index` (~1 s bulk build) followed by `build_hnsw_index` (`m=24, ef_construction=128`).
   - Update `get_promotion_status`, `cleanup_public_chunks` precondition 2, and Phase 4 verification to require **both** `gin_index_valid` and `hnsw_index_valid`.
2. **Add lock-free Phase 1c catch-up pass before Phase 2+3:**
   - Immediately after Phase 1b finishes (and before taking `pg_advisory_xact_lock`), run a short lock-free catch-up transaction:
     - Prune rows in `{schema}.document_chunks` (`WHERE d.tenant_id = $1`) missing from `public.document_chunks`.
     - Insert rows from `public.document_chunks` missing from `{schema}.document_chunks` (`ON CONFLICT DO NOTHING`) in batches of `opts.copy_batch_size` (absorbing the entire 282 s HNSW-build write backlog into the HNSW/GIN graphs with zero write blocking).
   - Phase 2+3 now locks for only the milliseconds of traffic written during Phase 1c (~50–100 ms instead of 1.5–80+ s).
   - Extend `PromotionReport` with `phase1b_gin_ms`, `phase1c_catchup_ms`, `catchup_pruned_rows`, `catchup_inserted_rows` and print them in [promote.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/promote.rs).
   - Print explicit post-cleanup guidance in `promote-tenant --cleanup` output reminding the operator to run `REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx; VACUUM public.document_chunks;` to reclaim shared HNSW RAM/disk.
   - **Opt-in `--reindex-public` flag on `promote-tenant --cleanup`:** When passed (mutually exclusive with `--dry-run`, only valid with `--cleanup`), runs `promotion_service::reclaim_public_index(owner_pool)` outside any transaction block (`REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx` **first**, followed by `VACUUM public.document_chunks` — see Workstream 5) and reports timings in the CLI summary.
   - **Manual emergency fence modes (`--fence` / `--unfence`) on `promote-tenant`:** Expose `promotion_service::set_promotion_fence(owner_pool, tenant_id, fenced, opts)` acquiring the exclusive per-tenant advisory lock (`pg_advisory_xact_lock`) before setting `tenants.promotion_fenced = $2` so emergency fencing drains in-flight writers cleanly. Mutually exclusive with `--status`, `--rollback`, and `--cleanup`.

### 2.5 Retire `provision-schema` CLI & Clean Up Dead/Duplicate Code
**Files:**
- **Delete** [provision.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/provision.rs) and remove `[[bin]] name = "provision-schema"` from [apps/tenant-saas/Cargo.toml](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/Cargo.toml#L18-L20).
- **Trim [provision_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/provision_service.rs):** Remove `provision_dedicated_schema()` and `rollback_provision()`, leaving only the clean low-level helpers (`provision_schema_ddl`, `build_gin_index`, `build_hnsw_index`, `gin_index_exists`, `hnsw_index_exists`, `schema_exists`, `get_tenant_provision_state`, `begin_owner_tenant_tx`).
- **Remove dead `tenant_repo::get_dedicated_schema()`** from [tenant_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/tenant_repo.rs#L267-L281) (inline the 3-line read in [bench_promotion.rs](file:///e:/projects/anti/portfolio-engine/tests/performance/bench_promotion.rs#L514) and update the stale doc comment in [chunk.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/chunk.rs#L97)).
- **Keep `acquire_chunk_write_target` as 2 separate SQL statements** in [tenant_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/tenant_repo.rs#L228-L256) (reverted from single-CTE optimization after live 95k `bench_promotion` caught a PostgreSQL `READ COMMITTED` single-statement MVCC snapshot race where a writer waiting on `pg_advisory_xact_lock_shared` woke up with a pre-cutover snapshot; covered by deterministic regression test `acquire_chunk_write_target_observes_post_cutover_schema_after_waiting`).
- **Update test callers** of removed `provision_service::provision_dedicated_schema` / `rollback_provision`:
  - [tests/integration/provision_dedicated_schema.rs](file:///e:/projects/anti/portfolio-engine/tests/integration/provision_dedicated_schema.rs) (migrate to `promotion_service::promote_tenant` / `rollback_promotion`, plus add explicit test for the SQL `provision_dedicated_schema()` non-empty guard).
  - [tests/integration/rag.rs](file:///e:/projects/anti/portfolio-engine/tests/integration/rag.rs#L108) → `promotion_service::promote_tenant`.
  - [tests/security/cross_tenant_rag.rs](file:///e:/projects/anti/portfolio-engine/tests/security/cross_tenant_rag.rs#L256-L278) → `promotion_service::promote_tenant`.
  - [tests/integration/search_schema.rs](file:///e:/projects/anti/portfolio-engine/tests/integration/search_schema.rs#L82-L93) → assert `tenants_dedicated_schema_unique` (instead of dropped `tenants_dedicated_schema_idx`) + uniqueness enforcement across two tenants.

---

## Workstream 3 — Hybrid Search & RAG Retrieval Fixes + Hot-Path Optimizations

### 3.1 Move & Harden `RankedOrQuery` in `domain/search.rs`
**Files:** [domain/search.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/search.rs), [search_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/search_repo.rs)

1. Move `RankedOrQuery` and `build_ranked_or_query(&str) -> RankedOrQuery` from `search_repo.rs` into pure `domain/search.rs` (zero SQLx, directly unit-tested with `domain::search`).
2. **Fix embedded quote handling:** Only enter quoted-phrase mode when `"` starts a token (`current.is_empty()` or `current == "-"`). Any mid-word `"` (e.g., `12" pipe 6" valve`) is stripped rather than toggling `in_quotes`, preventing accidental phrase-swallowing or pairing of inch marks inside `websearch_to_tsquery`.
3. **Eliminate pure-negation full-table scans:**
   - In `lexical_candidates`: if `parsed.pos_or.is_empty()`, return `Ok(Vec::new())` immediately (even if `parsed.neg.is_some()`).
   - In the `(None, Some(neg))` and `(Some(ids), Some(neg))` SQL branches, add `AND numnode(q_or) > 0` so a stop-word-only positive part + negation (e.g., `"the and -sick"`) never degrades to `''::tsquery && '!sick' = '!sick'`.
4. **Compute `RankedOrQuery` once per search** in `search_service.rs` and pass `&RankedOrQuery` into both `search_repo::lexical_candidates` and `search_repo::hydrate`.
5. **Length-normalize `ts_rank`:** Change `ts_rank(c.tsv_content, q_or)` to `ts_rank(c.tsv_content, q_or, 32)` (rank / (rank + 1), bounded `[0, 1)`) so verbose chunks don't unfairly dominate concise exact matches, and verify against `search_eval` in Workstream 4.

### 3.2 Skip `ts_headline` for RAG & Skip `hydrate()` on Empty Results
**Files:** [search_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/search_service.rs), [search_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/search_repo.rs), [rag_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/rag_service.rs)

- Add `SearchOptions { pub include_snippets: bool }` (with `Default` = `true`) and `search_service::search_with_options(state, ctx, q, opts)` while keeping `search_service::search(state, ctx, q)` calling `search_with_options(..., SearchOptions::default())` for full backwards compatibility.
- In `search_service::search_with_options`:
  - Short-circuit when `ids.is_empty()`: skip calling `search_repo::hydrate()` altogether.
  - Pass `opts.include_snippets` to `search_repo::hydrate()`.
- In `search_repo::hydrate`:
  - When `include_snippets == false`, select `''::text AS snippet` instead of invoking `ts_headline(...)` (eliminates PostgreSQL CPU re-tokenization on up to 20 chunks per RAG request).
- Update `rag_service::retrieve_and_assemble` ([rag_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/rag_service.rs#L852)) to call `search_with_options(..., SearchOptions { include_snippets: false })`.

### 3.3 Fix SQLx Prepared-Statement Cache Churn & Bind `LIMIT`
**Files:** [search_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/search_repo.rs), [chunk_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/chunk_repo.rs)

- Bind `LIMIT $n` as a normal `i64` parameter in `vector_candidates` and `lexical_candidates` (safe now that `apply_settings()` enforces `plan_cache_mode = 'force_custom_plan'` on every search tx — verify with `EXPLAIN` & `k6` in Workstream 4).
- Add `.persistent(target.is_shared())` on all SQLx queries in `search_repo.rs` and `chunk_repo.rs`:
  - `ChunkTarget::Shared` keeps prepared-statement caching (`persistent(true)`).
  - `ChunkTarget::Dedicated(_)` skips SQLx's per-connection 100-statement cache (`persistent(false)`), preventing `PREPARE`/`DEALLOCATE` thrashing and Postgres backend memory blowup when serving >12–15 dedicated schemas on one pool.

---

## Workstream 4 — Eval Bug Fix, Benchmarks, CI Guards & Documentation

### 4.1 Fix `ndcg_at` Double-Counting Bug in `search_eval.rs`
**File:** [tests/integration/search_eval.rs](file:///e:/projects/anti/portfolio-engine/tests/integration/search_eval.rs#L35-L80)

- Currently, if two labels for a `multi_chunk` query match the same chunk at position `0`, `ndcg_at` sums two rank-0 discounts (`dcg > ideal`), producing the impossible `1.075` in [phase5-search.md](file:///e:/projects/anti/portfolio-engine/docs/benchmarks/phase5-search.md#L116).
- Fix `ndcg_at` to aggregate matched labels by **distinct chunk position** (keeping the highest grade per chunk position) and compute `ideal` over the distinct relevant chunks in the corpus (so `0.0 <= nDCG@10 <= 1.0` holds mathematically).
- Add a unit test in `search_eval::metric_tests` asserting that two labels on the same chunk at position `0` produce `nDCG@10 == 1.0` (never `> 1.0`).

### 4.2 Re-Benchmark Ranked-OR at 100k & New Promotion Pipeline
**Files:** [tests/performance/bench_search.rs](file:///e:/projects/anti/portfolio-engine/tests/performance/bench_search.rs), [tests/performance/search.js](file:///e:/projects/anti/portfolio-engine/tests/performance/search.js), [tests/performance/bench_promotion.rs](file:///e:/projects/anti/portfolio-engine/tests/performance/bench_promotion.rs), [docs/benchmarks/phase5-search.md](file:///e:/projects/anti/portfolio-engine/docs/benchmarks/phase5-search.md)

1. Update `bench_search.rs` to call the **real** `search_repo::apply_settings` / `vector_candidates` / `lexical_candidates` / `hydrate` (eliminating drift between benchmark SQL and production SQL) and include realistic 8–12 word natural-language RAG queries alongside keyword/identifier queries.
2. Add natural-language multi-word queries to `tests/performance/search.js` (`k6`).
3. Run:
   - `EVAL_MODE=smoke cargo test --test integration search_eval -- --ignored --nocapture` (and real-provider eval if `EMBEDDING_API_KEY` is configured).
   - `bench_search` + `k6` at 100k chunks on `tenant_saas_bench` (if local Docker Postgres is running) to measure ranked-OR latency and confirm `LIMIT $n` + `force_custom_plan` still uses HNSW.
     - **Contingency rule:** If ranked-OR 10-word natural-language P95 exceeds 200 ms at 100k chunks, stop and apply a targeted mitigation (e.g., `btree_gin (tenant_id, tsv_content)` on `public` and/or capping OR query terms / two-stage AND-then-OR fallback) before closing Workstream 4.
   - `bench_promotion` at 95k chunks to record before/after improvements (Phase 1 bulk copy without GIN + Phase 1c cutover write-freeze drop from 1,474 ms → ~60–100 ms).
4. Update [docs/benchmarks/phase5-search.md](file:///e:/projects/anti/portfolio-engine/docs/benchmarks/phase5-search.md) with corrected nDCG@10 numbers and post-fix 100k + promotion measurements.

### 4.3 Close T10 CI Guards & Missing Runbooks / Docs
**Files:**
- [.github/workflows/ci.yml](file:///e:/projects/anti/portfolio-engine/.github/workflows/ci.yml):
  1. Add grep guard rejecting `hnsw.iterative_scan` paired with `'relaxed'` (without `_order`) under `apps/`.
  2. Add `EVAL_MODE=smoke cargo test --test integration search_eval -- --ignored` step.
  3. Update RLS/privilege sanity step to assert:
     - `tenants_dedicated_schema_unique` exists on `public.tenants`.
     - `app_runtime` is denied `UPDATE public.tenants SET dedicated_schema = 'tenant_evil'` and `UPDATE public.tenants SET promotion_fenced = true`.
     - `app_runtime` is denied `EXECUTE` on `provision_dedicated_schema`, `provision_dedicated_schema_ddl`, and `validate_dedicated_schema_name`.
- **Docs to add / update:**
  - [docs/adr/ADR-008-hybrid-search.md](file:///e:/projects/anti/portfolio-engine/docs/adr/ADR-008-hybrid-search.md): Add Option B.1 addendum covering `force_custom_plan`, the Partial HNSW vs `LIST` Partitioning (`DEFAULT`-partition `ATTACH` lock) vs Option B.1 trade-off table, and the `013` hardening invariants.
  - Create `docs/architecture/search.md`: end-to-end search & dedicated-schema routing diagram, S4 liveness, S6 ranked-OR, S7 settings, F1/F5 notes.
  - Create `docs/runbooks/search-indexes.md` (referenced by `006_search.sql`): `REINDEX INDEX CONCURRENTLY`, `ef_search` tuning, `/dev/shm` sizing for parallel HNSW builds, and `lexical_only` degradation triage.
  - Create `docs/runbooks/tenant-promotion.md` (design §26 #13): end-to-end `promote-tenant` runbook (Phases 0–5, zero-data-loss `--rollback`, `--cleanup --dry-run`, post-cleanup `VACUUM` + `REINDEX CONCURRENTLY` on `public.document_chunks`).
  - Update [docs/task-12-implementation-details.md](file:///e:/projects/anti/portfolio-engine/docs/task-12-implementation-details.md), [docs/task-13-implementation-details.md](file:///e:/projects/anti/portfolio-engine/docs/task-13-implementation-details.md), and [multi_tenant_ai_saas_system_design.md](file:///e:/projects/anti/portfolio-engine/multi_tenant_ai_saas_system_design.md#L2581-L2594) to remove `provision-schema` and reflect the unified `promote-tenant` operator workflow.

---

## Verification Plan

### Automated Tests (New + Updated)
| Suite | New / Updated Assertions |
|---|---|
| `domain::search` unit tests | `12" pipe 6" valve` embedded quotes; pure-negation `"-sick"`; stop-word + negation `"the and -sick"`; deduplication. |
| `tests/integration/search_schema.rs` | `tenants_dedicated_schema_unique` exists; two tenants claiming the same `dedicated_schema` fails with `23505`. |
| `tests/security/promotion_adversarial.rs` | `app_runtime` denied `UPDATE` and `INSERT` on `tenants.dedicated_schema` and `tenants.promotion_fenced`; Tenant B promoting with Tenant A's schema name fails without touching a single row of Tenant A's chunks. |
| `tests/integration/promotion.rs` | Post-cutover upload + re-ingest + soft-delete followed by `rollback_promotion` restores **exact** parity in `public` (zero lost writes!); post-cutover re-ingest followed by `cleanup_public_chunks` succeeds (no deadlock!), while deleting a chunk from `dedicated` still triggers `CLEANUP_PARITY_MISMATCH`; Phase 1c catch-up + Phase 1b GIN+HNSW verified. |
| `tests/integration/provision_dedicated_schema.rs` | SQL `provision_dedicated_schema()` rejects a non-empty tenant (`55000`); `promote-tenant` works cleanly on empty tenants. |
| `tests/integration/search_repo.rs` | Pure negation `"-sick"` and stop-word + negation `"the and -sick"` return `[]`; `hydrate(..., include_snippets: false)` returns empty snippet; `LIMIT` bound parameter works under `force_custom_plan`. |
| `tests/integration/search.rs` & `rag.rs` | Empty search short-circuits hydration; RAG retrieval skips `ts_headline` and still cites accurately on both shared and dedicated schemas. |
| `tests/integration/search_eval.rs` | Unit test: duplicate-chunk multi-label query yields `nDCG@10 == 1.0` (never `> 1.0`); `EVAL_MODE=smoke` passes. |

### Final Gates
1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3. All CI grep guards (`from_verified_membership`, `object_key`, `begin_system_tenant_tx`, pure-module `sqlx`, `iterative_scan.*'relaxed'`)
4. `sqlx migrate run` on fresh DB + existing DB (`012` → `015`)
5. Full `cargo test --workspace` + `EVAL_MODE=smoke` eval + real-provider `search_eval` + `scripts/backup-restore-drill.ps1`
6. 100k `bench_search`, `k6`, `--cleanup --reindex-public`, and 95k `bench_promotion` rerun against `tenant_saas_bench`

---

## Workstream 5 — Post-Benchmark Contingency & Production Findings (Executed)

Running the full 100k benchmark battery triggered the Workstream 4.2 contingency rule (`> 200 ms` 10-word ranked-OR) and surfaced **four high-impact PostgreSQL 16 + pgvector findings**, all resolved and re-verified:

1. **Migration `014_parallel_safe_rls_helpers.sql` (`PARALLEL SAFE` RLS helpers):**
   - `public.app_tenant_id()` and `public.app_user_id()` defaulted to `PARALLEL UNSAFE` (`proparallel = 'u'`), disabling PostgreSQL parallel scans (`Gather` / `Gather Merge`) on every RLS-protected table.
   - Marked both `PARALLEL SAFE` (safe because `current_setting` is `PARALLEL SAFE` and PostgreSQL propagates transaction-local GUCs to parallel workers); verified by `tests/security/rls_policies.rs::parallel_safe_rls_helpers_preserve_isolation_in_parallel_workers` and CI.
2. **Migration `015_lexical_search_gin_fn.sql` + 2-Stage Adaptive Lexical (`public.lexical_search_chunks`):**
   - **Root cause A:** Single-pass `ts_rank(q_or, 32) + ts_rank_cd(q_and)` evaluated `ts_rank_cd` on 95k non-AND rows (~500 ms wasted per 10-word query; 707–938 ms P50/P95).
   - **Root cause B:** In PostgreSQL 16, `ts_match_vq` (`@@`) has `proleakproof = false`, so PostgreSQL's RLS security barrier silently refused to use `document_chunks_tsv_idx` (GIN) for `app_runtime`, forcing even `"SKU-1000"` into a 46.4 ms full `Seq Scan`.
   - **Fix:** Narrow `SECURITY DEFINER` function `public.lexical_search_chunks(...)` (modeled on `002_identity.sql::tenant_member_directory`, fail-closed on `app_tenant_id()` + schema ownership, returning only chunk UUIDs) executing Stage 1 strict-AND via GIN + `ts_rank_cd` → Stage 2 ranked-OR fallback via `ts_rank(..., 32)` in a single roundtrip and 1 static `.persistent(true)` call across all schemas.
   - **Verified impact:** `"SKU-1000"` dropped **46.4 ms → 0.36 ms (130× faster)**; 10-word NL lexical dropped **707–938 ms → 53.1–63.9 ms (Shared)** and **595–699 ms → 52.4–60.8 ms (Dedicated)**; real-provider `search_eval` (`openai / text-embedding-3-small`) improved to **Hybrid R@5=1.000, R@10=1.000, MRR=0.944, nDCG@10=0.957**. Covered by adversarial test `cross_tenant_search::lexical_search_chunks_fn_fails_closed_across_tenants_and_schemas` and CI definer lock-down check.
3. **Two-Statement Advisory Lock MVCC Invariant (`tenant_repo::acquire_chunk_write_target`):**
   - Live 95k `bench_promotion` caught a single-statement `READ COMMITTED` MVCC race in the combined CTE (`WITH _lock AS MATERIALIZED (...) SELECT ... FROM tenants`): a writer blocked on `pg_advisory_xact_lock_shared` took its snapshot *before* blocking and wrote 1 chunk to `public` after cutover (safely caught by Phase 5 `CLEANUP_PARITY_MISMATCH`).
   - Reverted to two separate SQL statements (lock first, then fresh snapshot read) and added deterministic regression test `promotion::acquire_chunk_write_target_observes_post_cutover_schema_after_waiting`. Re-run of 95k `bench_promotion`: **930/930 writes preserved (0 lost), 3,514 live searches (0 errors), Phase 2+3 cutover pause dropped 1,474 ms → 472 ms (3.1× faster), GIN index shrank 11.41 → 6.02 MiB (-47%)**.
4. **`REINDEX INDEX CONCURRENTLY`-First Order in `reclaim_public_index` (`--reindex-public`):**
   - Running `VACUUM` *before* `REINDEX` caused pgvector's HNSW `ambulkdelete` to spend >330 s (unfinished) repairing 97k dead nodes in the doomed 783 MB HNSW index.
   - Swapping to **`REINDEX INDEX CONCURRENTLY` first, then `VACUUM`** completed in **46.04 s** total (`12.47 s` REINDEX + `33.58 s` VACUUM), reclaiming `public.document_chunks_embedding_hnsw_idx` from **783 MB → 39 MB (-95.0%)**.
