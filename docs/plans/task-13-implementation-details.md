# Implementation Details: Task 13 — 5-Phase Tenant Promotion Protocol
> **Dedicated Schema Redesign — Phase 5 (Hardened in Migrations `013`–`015`, 2026-12-16)**  
> Covers: DDL-only migration (`010` + `013` hardening), single-tenant physical `CHECK` constraint, `tenants_dedicated_schema_unique`, column-level `tenants` grants, post-copy concurrent GIN+HNSW build (Phase 1b), lock-free catch-up pass (Phase 1c), two-statement MVCC-safe advisory-lock write fence, zero-data-loss reverse-sync rollback, document-level cleanup parity, `--fence`/`--unfence`/`--reindex-public` (`REINDEX CONCURRENTLY` before `VACUUM`), and the sole `promote-tenant` operator CLI. See [`docs/runbooks/tenant-promotion.md`](../runbooks/tenant-promotion.md).

---

## 1. Overview

Task 13 delivers the 5-phase live promotion protocol that migrates an existing tenant's chunks from `public.document_chunks` into its own `tenant_<suffix>.document_chunks` schema with **zero search downtime**, **zero lost writes or deletes**, and **instant zero-data-loss rollback**.

### Architecture Principles
- **Flat, linear service API** — 4 public async functions in `promotion_service.rs` (`promote_tenant`, `rollback_promotion`, `cleanup_public_chunks`, `get_promotion_status`) mirroring `provision_service.rs`, with no new database tables or background daemons.
- **PostgreSQL advisory-lock write fence** — `pg_advisory_xact_lock_shared` in chunk writers paired with `pg_advisory_xact_lock` in promotion cutover drains in-flight writes automatically without polling and releases locks cleanly on crash/rollback.
- **Exact `id`-based delta sync** — resolves Open Decision #5 (clock skew) cleanly via `NOT EXISTS` prune + insert inside the locked cutover transaction, immune to NTP drift, MVCC start-vs-commit ordering, soft-deletes, and document re-ingestion.
- **Operator CLI with `DB_OWNER_URL`** — `promote-tenant` runs all phases including deferred Phase 5 cleanup (`--cleanup`), keeping `tenant-saas-worker` untouched and `app_runtime` strictly least-privileged.

---

## 2. Files Produced & Updated

| File | Purpose |
|---|---|
| [`apps/tenant-saas/migrations/010_provision_schema_ddl_only.sql`](../apps/tenant-saas/migrations/010_provision_schema_ddl_only.sql) | Extracts `provision_dedicated_schema_ddl(uuid, text)` (Steps 0–6 only, leaving `public.tenants` untouched) and updates `provision_dedicated_schema` to delegate to it |
| [`apps/tenant-saas/src/domain/chunk.rs`](../apps/tenant-saas/src/domain/chunk.rs) | Pure `promotion_lock_key(Uuid) -> i64` and `ValidatedSchema::default_for_tenant(Uuid)` |
| [`apps/tenant-saas/src/repositories/tenant_repo.rs`](../apps/tenant-saas/src/repositories/tenant_repo.rs) | `ChunkWriteTarget` (`Ready(ChunkTarget) \| Fenced`) and `acquire_chunk_write_target(&mut tx, tenant_id)` |
| [`apps/tenant-saas/src/services/ingestion_service.rs`](../apps/tenant-saas/src/services/ingestion_service.rs) | `persist()` acquires shared write fence and defers cleanly (`Stop::Unavailable`) if `promotion_fenced = true` |
| [`apps/tenant-saas/src/services/document_service.rs`](../apps/tenant-saas/src/services/document_service.rs) | `delete()` acquires shared write fence first (preserving lock order D4), returns `503` if fenced, and deletes from freshly resolved target |
| [`apps/tenant-saas/src/services/provision_service.rs`](../apps/tenant-saas/src/services/provision_service.rs) | Exposes `provision_schema_ddl`, `build_hnsw_index`, `begin_owner_tenant_tx`; checks `pg_index.indisvalid` and auto-drops `INVALID` HNSW leftovers before rebuilding |
| [`apps/tenant-saas/src/services/promotion_service.rs`](../apps/tenant-saas/src/services/promotion_service.rs) | Complete 5-phase promotion, verification, rollback, and Phase 5 deferred cleanup service |
| [`apps/tenant-saas/src/services/mod.rs`](../apps/tenant-saas/src/services/mod.rs) | Exports `pub mod promotion_service;` |
| [`apps/tenant-saas/src/bin/promote.rs`](../apps/tenant-saas/src/bin/promote.rs) | `promote-tenant` operator CLI (default promote, `--status`, `--rollback`, `--cleanup [--dry-run]`) |
| [`apps/tenant-saas/Cargo.toml`](../apps/tenant-saas/Cargo.toml) | Registered `[[bin]] name = "promote-tenant"` |
| [`tests/integration/promotion.rs`](../tests/integration/promotion.rs) | 6 end-to-end integration tests covering all phases, real advisory-lock drain, soft-delete pruning, write fence, rollback, cleanup guards, and lock timeout |

---

## 3. Protocol Flow

```mermaid
flowchart TD
    START(["promote-tenant --tenant-id UUID"]) --> PRE["Pre-flight Check\nValidate schema name & check tenants row"]
    PRE -->|"already promoted (same schema)"| IDEM(["Return already_promoted = true"])
    PRE --> P0["Phase 0 — Provision DDL Only\nprovision_dedicated_schema_ddl()\n(dedicated_schema stays NULL)"]
    P0 --> P1["Phase 1 — Online Batched Pre-Copy\nKeyset pagination on (document_id, chunk_index)\n5,000 rows/tx, 11 explicit cols, ON CONFLICT DO NOTHING"]
    P1 --> P1B["Phase 1b — Build GIN + HNSW Concurrently\nSelf-heal invalid indexes; GIN + HNSW (m=24, ef=128)"]
    P1B --> P1C["Phase 1c — Lock-Free Catch-Up Delta\nPrune + batched insert of HNSW-build write backlog"]
    P1C --> P23["Phase 2 & 3 — Atomic Cutover Tx\n1. set_config('lock_timeout', ...)\n2. pg_advisory_xact_lock(tenant_key)\n3. Lock tenants row FOR UPDATE\n4. Prune deleted/replaced ids (WHERE d.tenant_id = $1)\n5. Insert remaining tiny delta from public\n6. Verify count(public) == count(dedicated)\n7. UPDATE tenants SET dedicated_schema, promotion_fenced=false\n8. Append tenant.promoted audit log\nCOMMIT"]
    P23 --> P4["Phase 4 — Verify & Observe (24h)\nVerify valid GIN + HNSW; public rows stay intact"]
    P4 -->|"issue observed"| RB["--rollback (Zero Data Loss)\nLock-free reverse pre-copy dedicated→public\nAdvisory lock + prune/delta + parity + SET dedicated_schema=NULL"]
    P4 -->|"healthy after 24h"| P5["Phase 5 — --cleanup [--dry-run | --reindex-public]\nVerify promoted, unfenced, valid GIN+HNSW, 0 missing live chunks\nBatched DELETE 5k rows/tx; optional REINDEX CONCURRENTLY → VACUUM"]
```

---

## 4. Deadlock-Free Lock Order (Extends Plan D4)

Every transaction that participates in the write fence acquires the per-tenant advisory lock **first**, before any row lock:

| Path | Lock Order |
|---|---|
| `ingestion_service::persist` | `advisory_lock_shared(tenant)` → `documents` → `ingestion_jobs` → `document_chunks` |
| `document_service::delete` | `advisory_lock_shared(tenant)` → `documents` → `document_chunks` |
| `promotion_service` (Phase 2+3) | `advisory_lock_exclusive(tenant)` → `tenants` → `<schema>.document_chunks` |
| `promotion_service` (Rollback) | `advisory_lock_exclusive(tenant)` → `tenants` |
| `promotion_service` (Phase 5 batch) | `advisory_lock_shared(tenant)` → `public.document_chunks` |
| `search_service::search` | None (read-only; zero contention) |

---

## 5. Operator CLI (`promote-tenant`)

```sh
# 1. Promote a tenant (Phases 0–4; leaves public rows intact for observation)
DB_OWNER_URL="postgres://db_owner:pwd@localhost/tenant_saas" \
cargo run --bin promote-tenant -- \
    --tenant-id 018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b

# 2. Check status (exit 0 = promoted, unfenced, valid HNSW; exit 1 otherwise)
DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
    --tenant-id 018f1a2b-... --status

# 3. Zero-data-loss reverse-sync rollback (never drops the schema)
DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
    --tenant-id 018f1a2b-... --rollback

# 4. Emergency manual write-fence / unfence
DB_OWNER_URL="..." cargo run --bin promote-tenant -- --tenant-id 018f1a2b-... --fence
DB_OWNER_URL="..." cargo run --bin promote-tenant -- --tenant-id 018f1a2b-... --unfence

# 5. Phase 5 deferred batched cleanup (+ optional REINDEX CONCURRENTLY → VACUUM)
DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
    --tenant-id 018f1a2b-... --cleanup --dry-run
DB_OWNER_URL="..." cargo run --bin promote-tenant -- \
    --tenant-id 018f1a2b-... --cleanup [--reindex-public] [--batch-size 5000] [--pause-ms 100]
```

> [!CAUTION]
> `promote-tenant` requires `DB_OWNER_URL` and must only be executed as a one-shot operator tool—never embedded in `tenant-saas-api` or `tenant-saas-worker`.

---

## 6. Verification Results

| Suite | Result |
|---|---|
| `domain::chunk` & `promotion_service` unit tests (`cargo test -p tenant-saas --lib`) | ✅ 14 passed, 0 failed |
| `promote-tenant` CLI arg parsing tests (`cargo test -p tenant-saas --bin promote-tenant`) | ✅ 4 passed, 0 failed |
| `tests/integration/promotion.rs` (lifecycle, concurrent drain, soft-delete prune, re-ingest cleanup tolerance, zero-data-loss rollback, manual `--fence`/`--unfence`, `--reindex-public`, two-statement MVCC cutover race regression) | ✅ 9 passed, 0 failed |
| `tests/integration/provision_dedicated_schema.rs` (empty-tenant promote + SQL `provision_dedicated_schema` non-empty guard `55000`) | ✅ 4 passed, 0 failed |
| `tests/security/promotion_adversarial.rs` (column-level `tenants` grant denials, cross-tenant schema claim blocked, RLS & single-tenant `CHECK`) | ✅ passed, 0 failed |
| `promote-tenant` live CLI E2E (`--status`, `--fence`/`--unfence`, `--rollback`, `--cleanup --reindex-public`: `783 MB → 39 MB` in 46.0 s) | ✅ passed |
| All 5 CI grep guards (`from_verified_membership`, `object_key`, `begin_system_tenant_tx`, pure-module `sqlx`, `iterative_scan.*'relaxed'`) | ✅ 0 violations |
| `cargo fmt --all --check` & `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ 0 errors, 0 warnings |
| Full `cargo test --workspace` (`EMBEDDING_PROVIDER=fake`, `OBJECT_STORAGE_BACKEND=s3`) | ✅ 633 passed, 0 failed |
| Live 95k-chunk promotion benchmark (`bench_promotion`, concurrent reads & writes; see [`docs/benchmarks/phase5-search.md`](../benchmarks/phase5-search.md)) | ✅ 3,514 live searches (0 err), 930/930 writes preserved (0 lost), **472 ms** cutover pause (Phase 1c absorbed 884 rows lock-free), **6.02 MiB** GIN (-47%), 41.9 s Phase 5 cleanup |
