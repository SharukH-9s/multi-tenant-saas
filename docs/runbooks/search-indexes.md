# Runbook: Search Indexes & Retrieval Triage

> **Referenced by:** `apps/tenant-saas/migrations/006_search.sql`, `ADR-008`, `docs/benchmarks/phase5-search.md`.

---

## 1. Rebuilding Search Indexes Online (`CONCURRENTLY`)

Never run plain `REINDEX` or `CREATE INDEX` inside a transaction on a populated production table — it takes a `SHARE` lock that blocks ingestion writes and deletes. Always run as `db_owner` outside a transaction block:

```sql
-- Reclaim dead HNSW graph entries on public.document_chunks (e.g., after Phase 5 tenant cleanup).
-- IMPORTANT: Run REINDEX INDEX CONCURRENTLY *before* VACUUM so pgvector's HNSW
-- ambulkdelete does not spend minutes repairing dead nodes inside the bloated
-- HNSW graph that REINDEX is immediately going to drop.
REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx;
VACUUM public.document_chunks;

-- Rebuild GIN full-text index concurrently
REINDEX INDEX CONCURRENTLY public.document_chunks_tsv_idx;
```

Alternatively, `promote-tenant --tenant-id <UUID> --cleanup --reindex-public` runs `REINDEX INDEX CONCURRENTLY` followed by `VACUUM public.document_chunks` automatically after Phase 5 batch deletes.

### Checking & Recovering from an `INVALID` Concurrent Index
If a concurrent build is interrupted (OOM, `/dev/shm` exhaustion, disconnect), PostgreSQL leaves an `INVALID` index that still consumes write overhead but is ignored by queries:

```sql
SELECT n.nspname, c.relname, i.indisvalid
  FROM pg_index i
  JOIN pg_class c     ON c.oid = i.indexrelid
  JOIN pg_namespace n ON n.oid = c.relnamespace
 WHERE NOT i.indisvalid;
```

Drop and rebuild concurrently:
```sql
DROP INDEX CONCURRENTLY IF EXISTS <schema>.<index_name>;
CREATE INDEX CONCURRENTLY document_chunks_embedding_hnsw_idx
    ON <schema>.document_chunks
    USING hnsw (embedding vector_cosine_ops)
    WITH (m = 24, ef_construction = 128); -- (m = 16, ef_construction = 64 on public)
```

Note: `promote-tenant` automatically detects `indisvalid = false` on dedicated GIN and HNSW indexes and drops/rebuilds them on retry.

---

## 2. Container `/dev/shm` Sizing for Parallel HNSW Builds

Parallel HNSW builds (`max_parallel_maintenance_workers > 0`) allocate dynamic shared memory in `/dev/shm` up to `maintenance_work_mem`. Docker defaults `/dev/shm` to `64 MiB`, which causes:

```text
ERROR: could not resize shared memory segment "/PostgreSQL.…" to 1070632512 bytes: No space left on device
```

**Mitigations (pick one):**
1. Mount `/dev/shm` at least as large as `maintenance_work_mem` (`shm_size: 2gb` in Docker Compose / Kubernetes `emptyDir: { medium: Memory, sizeLimit: 2Gi }`).
2. Or disable parallel maintenance workers for the session: `SET max_parallel_maintenance_workers = 0;`.

---

## 3. Tuning `hnsw.ef_search` & Monitoring Recall vs Latency

- Configured via `SEARCH_EF_SEARCH` (default `100`, valid range `vector_candidates..=1000`).
- Applied per-transaction inside `search_repo::apply_settings` alongside `hnsw.iterative_scan = 'relaxed_order'` and `plan_cache_mode = 'force_custom_plan'`.
- Raise `SEARCH_EF_SEARCH` (e.g., `150`–`300`) when ANN recall on large dedicated schemas needs headroom (measured on dedicated `m=24, ef_construction=128`: `ef=100` → ~12 ms, `ef=300` → ~16 ms with `0.985` Recall@30).

---

## 4. Triage: Sudden `mode: "lexical_only"` Storms or Search 503s

1. **High `ai_search_fallback_total` (`mode: "lexical_only"`):**
   - Check `reason` label (`timeout`, `provider_error`, `invalid_vector`).
   - Verify embedding provider status, API key validity, and `SEARCH_EMBED_TIMEOUT_MS` (default `3000`).
   - Check Redis embedding cache hit ratio (`ai_embedding_cache_requests_total`); Redis outages fail open and increase provider call volume.
2. **Search returning `503 SERVICE_UNAVAILABLE` (`statement_timeout` SQLSTATE `57014`):**
   - Inspect slow queries in `pg_stat_activity` and run `EXPLAIN (ANALYZE, BUFFERS)` with `SET LOCAL plan_cache_mode = 'force_custom_plan'`.
   - Confirm the HNSW index is valid (`indisvalid = true`) and warm in `shared_buffers`.
   - Check whether a tenant in `public.document_chunks` has crossed the ~50k-chunk promotion threshold (promote via [tenant-promotion.md](tenant-promotion.md)).
