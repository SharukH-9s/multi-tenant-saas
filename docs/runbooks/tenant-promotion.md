# Runbook: Option B.1 Dedicated-Schema Tenant Promotion

> **Covers:** `promote-tenant` operator CLI — live 5-phase promotion, status inspection, emergency write-fencing (`--fence` / `--unfence`), zero-data-loss `--rollback`, and Phase 5 `--cleanup [--dry-run | --reindex-public]`.
> **Security invariant:** Always run as a one-shot operator task with `DB_OWNER_URL` (`db_owner` role). Never embed in `tenant-saas-api` or `tenant-saas-worker`.

---

## 1. When to Promote a Tenant

Promote a tenant out of `public.document_chunks` into its own `tenant_<uuid>.document_chunks` schema when:
- The tenant reaches **≥ 50,000 chunks** (or P95 search latency exceeds 100 ms in the 20k–50k transition zone), **or**
- Many medium-large tenants (e.g., 10k–50k chunks each) dilute selectivity in the global shared HNSW graph.

Check tenant chunk counts as `db_owner`:
```sql
SELECT tenant_id, count(*) AS chunks
  FROM public.document_chunks
 GROUP BY tenant_id
 ORDER BY chunks DESC
 LIMIT 20;
```

---

## 2. Step-by-Step Live Promotion (Zero Search Downtime)

### Step 1 — Inspect current state
```sh
DB_OWNER_URL="postgres://db_owner:<pwd>@<host>:5432/tenant_saas" \
cargo run --release --bin promote-tenant -- \
    --tenant-id <TENANT_UUID> --status
```

### Step 2 — Run Phases 0–4 (`promote-tenant`)
```sh
DB_OWNER_URL="postgres://db_owner:<pwd>@<host>:5432/tenant_saas" \
cargo run --release --bin promote-tenant -- \
    --tenant-id <TENANT_UUID> [--schema-name tenant_<custom>] [--batch-size 5000] [--lock-timeout-secs 30]
```

What happens automatically:
- **Phase 0:** Creates schema (ownership-tagged), single-tenant table (`CHECK (tenant_id = '<uuid>')`), RLS policies, and `app_runtime` grants — **without** touching `public.tenants` or building GIN yet.
- **Phase 1:** Copies chunks in keyset-paginated batches (`5,000` rows/tx) into the GIN-free dedicated heap.
- **Phase 1b:** Builds GIN (`tsv_content`) and HNSW (`m = 24, ef_construction = 128`) concurrently outside a transaction (self-heals any `INVALID` index on retry).
- **Phase 1c:** Runs a lock-free catch-up delta pass to absorb writes accumulated during the HNSW build into the dedicated indexes before taking any lock.
- **Phase 2 & 3:** Acquires `pg_advisory_xact_lock(tenant_key)` (draining in-flight writers cleanly), reconciles the tiny remaining delta (`WHERE d.tenant_id = $1`), verifies `count(public) == count(dedicated)`, atomically flips `tenants.dedicated_schema`, and records `tenant.promoted` in `audit_logs`.
- **Phase 4:** Confirms both GIN and HNSW indexes are valid while leaving `public.document_chunks` rows intact for the 24-hour observation window.

Safe to retry after any interruption (e.g. network drop or `/dev/shm` failure): every phase is idempotent.

### Step 3 — Observe for 24 Hours
Monitor Prometheus / Grafana (`search` P95 latency, `5xx` rate, ingestion throughput) and confirm status exits `0`:
```sh
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --status
```

---

## 3. Emergency Procedures

### Zero-Data-Loss Rollback (`--rollback`)
Reverts traffic back to `public.document_chunks` **without losing post-cutover uploads, re-ingests, or soft-deletes**:
```sh
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --rollback [--batch-size 5000] [--lock-timeout-secs 30]
```
- Runs a lock-free reverse pre-copy (`dedicated → public`), then acquires `pg_advisory_xact_lock`, prunes stale rows in `public`, copies any remaining delta back from `dedicated`, verifies exact parity, clears `dedicated_schema = NULL, promotion_fenced = false`, and records `tenant.promotion_rolled_back` in `audit_logs`.
- Never drops the dedicated schema automatically.

### Emergency Manual Write-Fence (`--fence` / `--unfence`)
Pause all chunk writes (`ingestion_service::persist` defers with `Unavailable`, `DELETE /documents/:id` returns `503`) while keeping search read traffic live:
```sh
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --fence
# ... perform maintenance ...
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --unfence
```
Both commands acquire `pg_advisory_xact_lock` first so in-flight writers drain cleanly.

---

## 4. Phase 5 — Deferred Public Cleanup (After 24h Observation)

### Dry-Run First (Verifies All Safety Preconditions)
```sh
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --cleanup --dry-run
```
Preconditions enforced before deleting a single row:
1. Tenant is actively promoted (`dedicated_schema IS NOT NULL`) and unfenced (`promotion_fenced = false`).
2. Dedicated schema exists with valid GIN **and** HNSW indexes (`indisvalid = true`).
3. Zero live (`documents.deleted_at IS NULL`) chunks in `public.document_chunks` are uncovered in the dedicated schema (tolerates both post-cutover soft-deletes and post-cutover re-ingestions).

### Run Batched Cleanup (+ Optional Shared HNSW Reclaim)
```sh
# Fast batched delete only (5,000 rows/tx, 100 ms pause between batches):
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --cleanup --batch-size 5000 --pause-ms 100

# Or also run REINDEX INDEX CONCURRENTLY + VACUUM on public.document_chunks_embedding_hnsw_idx:
DB_OWNER_URL="..." promote-tenant --tenant-id <TENANT_UUID> --cleanup --reindex-public
```
If you omit `--reindex-public`, schedule `REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx; VACUUM public.document_chunks;` (REINDEX first so pgvector does not waste minutes vacuuming dead vectors in the doomed bloated HNSW graph!) during a low-traffic window (see [search-indexes.md](search-indexes.md)) so dead HNSW graph entries are reclaimed from shared RAM and disk.

---

## 5. Failure Codes & Recovery

| Conflict Code | Cause | Resolution |
|---|---|---|
| `SCHEMA_ALREADY_CLAIMED` | Target schema name is already owned by another tenant (`tenants_dedicated_schema_unique` / schema owner tag) | Omit `--schema-name` to use the tenant's deterministic `tenant_<uuid>` name. |
| `ALREADY_PROMOTED` | Tenant already has a different `dedicated_schema` registered | Inspect `--status`; `--rollback` first if migrating to a new schema name. |
| `PROVISION_INCOMPLETE` | `dedicated_schema` is set while `promotion_fenced = true` | Inspect `--status`, then run `--unfence` (if indexes are valid) or `--rollback`. |
| `PROMOTION_LOCK_TIMEOUT` | In-flight chunk writers did not finish within `--lock-timeout-secs` | Retry with a larger `--lock-timeout-secs` or during lower write activity. |
| `CLEANUP_PARITY_MISMATCH` | Live document chunks in `public` are missing from the dedicated table | Do **not** force-delete; inspect the missing document IDs and re-ingest or `--rollback`. |
