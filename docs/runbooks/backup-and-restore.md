# Backup, Restore & Disaster Recovery Runbook

> **Applies to:** `tenant-saas-api`, `tenant-saas-worker`, PostgreSQL 16 + `pgvector >= 0.8.0` (including Option B.1 `tenant_<id>` dedicated schemas), S3/MinIO object storage, and Redis.  
> **Source of truth:** `multi_tenant_ai_saas_system_design.md` §20.6, `docs/adr/ADR-010-production-hardening.md` (H9).  
> **Rule:** *A backup is not verified until a restore into a clean database has been tested.*

---

## 1. Recovery Objectives (RPO / RTO Targets)

| Tier / Plan | Target RPO | Target RTO | Backup Mechanism |
|---|---|---|---|
| **Free** | 24 hours | 4 hours | Daily encrypted logical snapshot (`pg_dump --format=custom`) + daily S3 bucket versioning |
| **Pro** | 15 minutes | 1 hour | Continuous WAL archiving / PITR + daily base backup + versioned object storage |
| **Enterprise** | 5 minutes | 30 minutes | Continuous WAL archiving / PITR (cross-AZ/region) + S3 cross-region replication (CRR) + quarterly restore drills |

> Targets above represent architectural policy baselines for production deployment; actual measured timings depend on database size and HNSW index rebuild capacity.

---

## 2. Component Persistence & Backup Strategy

### 2.1 PostgreSQL (System of Record)
PostgreSQL holds all durable state: `public` schema tables (`users`, `tenants`, `memberships`, `refresh_tokens`, `documents`, `document_chunks`, `ingestion_jobs`, `outbox_events`, `storage_orphans`, `usage_records`, `audit_logs`) **plus** every Option B.1 dedicated chunk schema (`tenant_<suffix>.document_chunks`).

1. **Roles (Cluster-Global):**
   - `pg_dump` does **not** dump cluster-level roles (`db_owner`, `app_runtime`).
   - Back up roles separately via `pg_dumpall --roles-only` **or** bootstrap a fresh cluster with `infra/postgres/init/00_roles.sql` before running `pg_restore`.
   - Always verify both `db_owner` and `app_runtime` remain `NOSUPERUSER NOBYPASSRLS NOCREATEROLE`.
2. **Logical Snapshots (All Schemas — `public` + Option B.1 `tenant_*`):**
   - **Never** pass `--schema=public` when backing up production: doing so would silently omit every promoted tenant's `tenant_<id>.document_chunks` table!
   - Always dump the entire database with PostgreSQL's custom format:
     ```bash
     pg_dump -U postgres -d tenant_saas --format=custom --file="tenant_saas_$(date -u +%Y%m%dT%H%M%SZ).dump"
     ```
   - Custom format preserves:
     - All `public` and `tenant_<suffix>` schemas and tables
     - Ownership (`db_owner`), column-level `REVOKE`/`GRANT` rules (`users.password_hash`, append-only `usage_records` and `audit_logs`, locked-down `SECURITY DEFINER` and provisioning functions)
     - Row-Level Security (`ENABLE` vs `FORCE` policies on both shared and dedicated tables)
     - `pgvector` HNSW indexes and FTS GIN indexes (rebuilt automatically during `pg_restore`).
3. **Point-in-Time Recovery (PITR / WAL Archiving — Production):**
   - Enable `wal_level = replica`, `archive_mode = on`, and continuous WAL shipping (e.g., managed RDS/Cloud SQL PITR or `pgBackRest` pushing base backups + WAL segments to an encrypted, Object-Lock-enabled S3 bucket).
   - Emit `pg_backup_last_success_timestamp_seconds` on backup completion so the `MissingDatabaseBackup` Prometheus alert (`infra/observability/prometheus/alerts.yml`) fires if a backup window is missed.

### 2.2 Object Storage (S3 / MinIO)
- Enable **bucket versioning** and **server-side encryption (SSE-KMS / SSE-S3)** on `OBJECT_STORAGE_BUCKET` (`tenant-documents`).
- Keep anonymous/public access disabled (`BlockPublicAcls`, `IgnorePublicAcls`, `BlockPublicPolicy`, `RestrictPublicBuckets`).
- Retain noncurrent object versions for at least 30 days (matching PITR retention) so a point-in-time PostgreSQL restore can still read objects that were deleted after the recovery target timestamp.
- After any PITR restore, run the built-in orphan reconciler to reconcile objects uploaded after the PITR cutoff:
  ```bash
  tenant-saas-api reconcile-orphans
  ```

### 2.3 Redis (Ephemeral — Not a Source of Truth)
- Redis holds **no authoritative data**:
  - Ingestion work lives durably in `public.outbox_events` and `public.ingestion_jobs`.
  - Per-tenant rate-limit buckets (`rl:v1:*`) warm naturally on traffic; during a Redis restart/outage, expensive routes fall back automatically to the in-process conservative 25% limiter (`ADR-010 H1`) while `/auth/*` stays fail-open.
  - Query embeddings (`emb:v1:*`) fail open transparently to `EmbeddingProvider` and repopulate on repeat queries.
- After restoring PostgreSQL or restarting an empty Redis instance, starting `tenant-saas-worker` automatically recreates the consumer group (`ensure_group`), sweeps stale/unannounced jobs (`sweep_ingestion_jobs`), and republishes pending `outbox_events`.

---

## 3. Restore Procedure (Clean Target Cluster)

1. **Freeze application writes** (scale `tenant-saas-api` and `tenant-saas-worker` replicas to `0` or enable maintenance mode).
2. **Provision the target PostgreSQL 16 + `pgvector >= 0.8.0` instance** and create the target database:
   ```bash
   psql -U postgres -d postgres -c "CREATE DATABASE tenant_saas;"
   psql -U postgres -d tenant_saas -v ON_ERROR_STOP=1 -f infra/postgres/init/00_roles.sql
   ```
3. **Restore the custom dump** (use `-j <cpus>` on large databases to parallelize index/HNSW builds):
   ```bash
   pg_restore -U postgres -d tenant_saas --exit-on-error tenant_saas_<timestamp>.dump
   ```
   *(For PITR, restore the base backup + replay WAL to `recovery_target_time` via your cloud provider or `pgBackRest --type=time`.)*
4. **Run the Post-Restore Verification Checklist (§4)** before pointing production traffic to the restored instance.
5. **Restart `tenant-saas-worker` and `tenant-saas-api`**, verify `/health/ready` (`200 OK`) and `/health/dependencies` (`200 OK`), and run `tenant-saas-api reconcile-orphans` if restoring to an earlier point in time.

---

## 4. Post-Restore Verification Checklist

Before reopening traffic:
- [ ] **Row-count parity** across `users`, `tenants`, `memberships`, `documents`, `public.document_chunks`, every `tenant_<id>.document_chunks`, `usage_records`, and `audit_logs`.
- [ ] **Role invariants**: `db_owner` and `app_runtime` have `rolsuper = false` and `rolbypassrls = false`.
- [ ] **RLS fail-closed**: querying tenant tables as `app_runtime` with no `app.current_tenant_id` GUC returns `0` rows across both `public` and dedicated schemas.
- [ ] **Cross-tenant isolation**: setting `app.current_tenant_id` to Tenant A returns Tenant A's rows only and `0` rows from Tenant B's dedicated schema.
- [ ] **Privilege denials preserved**: `app_runtime` receives `permission denied` on `UPDATE`/`DELETE` for `audit_logs` and `usage_records`, and on `SELECT password_hash FROM users`.
- [ ] **Indexes valid**: all `HNSW` (`document_chunks_embedding_hnsw_idx` and dedicated `*_hnsw_idx`) and `GIN` (`document_chunks_tsv_idx`) indexes report `pg_index.indisvalid = true`.
- [ ] **Live hybrid search**: executing a vector cosine (`<=>`) + FTS (`tsv_content @@ websearch_to_tsquery`) query as `app_runtime` succeeds on both `public.document_chunks` and a dedicated `tenant_<id>.document_chunks` table.

---

## 5. Automated Restore Drill & Verified Transcript

Run the automated drill locally (Windows/Docker Compose) or in Linux/CI:

```powershell
# Windows (local Docker Compose `infra-postgres-1`)
powershell -ExecutionPolicy Bypass -File scripts/backup-restore-drill.ps1
```

```bash
# Linux / CI
bash scripts/backup-restore-drill.sh
```

### Verified Drill Execution (2026-12-16)

Executed against `infra-postgres-1` (`pgvector/pgvector:0.8.0-pg16`) with all 15 migrations (`001`–`015`, including Phase 5 hardening `013`–`015`), seeded shared-schema Tenant A (`public.document_chunks`), Option B.1 dedicated-schema Tenant B (`tenant_drill_b.document_chunks` + HNSW/GIN indexes), `usage_records`, and `audit_logs`:

```text
=== Phase 7 PostgreSQL Backup & Restore Drill ===
Container: infra-postgres-1
[1/6] Bootstrapping tenant_saas_drill_src and applying migrations...
      Applied 15 migrations.
[2/6] Seeding shared Tenant A and dedicated-schema Tenant B...
[3/6] Running pg_dump --format=custom...
      Dump complete: 101618 bytes in 735 ms.
[4/6] Creating clean target tenant_saas_drill_dst and running pg_restore --exit-on-error...
      Restore complete in 10099 ms.
[5/6] Running post-restore verification checklist...
      [PASS] Row-count parity across public + tenant_drill_b + usage_records + audit_logs (2|2|2|2|2|2)
      [PASS] Roles db_owner & app_runtime remain NOSUPERUSER NOBYPASSRLS
      [PASS] app_runtime with no GUC sees 0 rows across all tenant tables (shared + dedicated)
      [PASS] Tenant A sees only its own shared chunks (2) & audit log (1), and 0 dedicated Tenant B chunks
      [PASS] app_runtime privilege denials preserved (audit_logs, usage_records, users.password_hash)
      [PASS] All 4 HNSW & GIN indexes present and indisvalid = true (public + tenant_drill_b)
      [PASS] Live hybrid (pgvector + FTS) queries verified on BOTH public and tenant_drill_b

=== DRILL PASSED (dump=735ms, restore=10099ms, total=27210ms) ===
[6/6] Cleaning up temporary drill databases and dump file...
```
