# Implementation Details: Task 12 — `provision_dedicated_schema()`
> **Dedicated Schema Redesign — Phase 5**  
> **Superseded note (2026-12-16, Migration `013`):** The standalone `provision-schema` CLI (`src/bin/provision.rs`) and `provision_service::provision_dedicated_schema()` / `rollback_provision()` wrappers were retired in favor of the unified `promote-tenant` CLI (`promotion_service.rs`), which handles both empty and populated tenants safely with advisory locks, zero-data-loss rollback, and audit logging. `provision_service.rs` now serves as the low-level DDL/index helper module (`provision_schema_ddl`, `build_gin_index`, `build_hnsw_index`), and the SQL `provision_dedicated_schema(uuid, text)` function refuses non-empty tenants (`SQLSTATE 55000`). See [`docs/runbooks/tenant-promotion.md`](../runbooks/tenant-promotion.md).

---

## 1. Overview

Task 12 delivers the `provision_dedicated_schema()` machinery: everything needed to allocate a fresh dedicated PostgreSQL schema for a promoted tenant.  It is intentionally separate from the 5-phase promotion protocol (Task 13); provisioning creates the schema, while promotion copies the data.

### Design decision recap (§6, Decision #2)
> **Rust async function called from the promotion CLI using a separate `DB_OWNER_URL`.**  
> `app_runtime` has no DDL permissions; provisioning runs with owner-level credentials.

---

## 2. Files Produced

| File | Purpose |
|---|---|
| [`apps/tenant-saas/migrations/009_provision_dedicated_schema_fn.sql`](../apps/tenant-saas/migrations/009_provision_dedicated_schema_fn.sql) | Installs the `provision_dedicated_schema(uuid, text)` SQL function and its validator helper |
| [`apps/tenant-saas/src/services/provision_service.rs`](../apps/tenant-saas/src/services/provision_service.rs) | Rust async public API: `provision_dedicated_schema`, `rollback_provision`, `get_tenant_provision_state`, `schema_exists`, `hnsw_index_exists` |
| [`apps/tenant-saas/src/bin/provision.rs`](../apps/tenant-saas/src/bin/provision.rs) | `provision-schema` operator CLI binary (3 modes: provision, rollback, status) |
| [`apps/tenant-saas/src/services/mod.rs`](../apps/tenant-saas/src/services/mod.rs) | Added `pub mod provision_service;` |
| [`apps/tenant-saas/Cargo.toml`](../apps/tenant-saas/Cargo.toml) | Added `[[bin]] name = "provision-schema"` |

---

## 3. The Two-Phase Protocol

> [!IMPORTANT]
> `CREATE INDEX CONCURRENTLY` cannot run inside a transaction block (PostgreSQL constraint).
> This is why provisioning is split into Phase A (transactional) and Phase B (non-transactional).

```mermaid
flowchart TD
    START([provision_dedicated_schema called]) --> VALIDATE[Rust: ValidatedSchema::from_db\nrejects bad schema names]
    VALIDATE --> A["Phase A — BEGIN tenant-scoped transaction\nCALL provision_dedicated_schema(tenant_id, schema_name)\n0. set_config('app.current_tenant_id', tenant_id, true)\n1. CREATE SCHEMA IF NOT EXISTS\n2. REVOKE ALL / GRANT USAGE\n3. CREATE TABLE … (all constraints + FK)\n4. ENABLE RLS + 4 policies\n5. REVOKE PUBLIC / GRANT SELECT,INSERT,DELETE to app_runtime\n6. CREATE INDEX document_chunks_tsv_idx (GIN)\n7. UPDATE tenants SET promotion_fenced = true\n8. UPDATE tenants SET dedicated_schema = name\nCOMMIT"]
    A --> B["Phase B — no transaction\nCREATE INDEX CONCURRENTLY document_chunks_embedding_hnsw_idx\nUSING hnsw WITH (m = 24, ef_construction = 128)\nON tenant_x.document_chunks"]
    B --> C["Phase C — tenant-scoped transaction\nUPDATE tenants SET promotion_fenced = false\nWHERE id = $1 AND dedicated_schema = $2"]
    C --> DONE([Done ✓])

    A -->|error| ROLLBACK[rollback_provision:\nSET dedicated_schema = NULL\nSET promotion_fenced = false]
    B -->|error| FENCED[Tenant remains fenced\nRetry or rollback_provision]
```

### Phase A — Transactional DDL

Calls the SQL function `provision_dedicated_schema(uuid, text)` (migration 009) inside a Rust `BEGIN` / `COMMIT`.  The function:

- Validates schema name with `validate_dedicated_schema_name()` (second Rust-side guard)
- Guards against double-promotion (raises `unique_violation` for a different schema)
- Creates all DDL with `IF NOT EXISTS` guards — **idempotent**
- Sets `promotion_fenced = true` *and* writes `dedicated_schema` atomically in the same transaction, so the schema is never visible to `app_runtime` while DDL is still in-flight

### Phase B — Non-Transactional HNSW Build

```rust
// CREATE INDEX CONCURRENTLY … runs on the pool directly (auto-commit mode)
// No BEGIN is issued — pool.acquire() without wrapping in a Transaction
sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
    .execute(owner_pool)   // ← not on a Transaction
    .await?;
```

HNSW parameters: **`m = 24`, `ef_construction = 128`** — higher quality than the shared table's `m=16/ef=64`.  At promotion time the table is empty so the index build is instant.

Phase B is **idempotent**: checks `pg_indexes` before executing and skips if the index already exists.

### Phase C — Fence Release

A short tenant-scoped transaction (setting `app.current_tenant_id` as required by `FORCE ROW LEVEL SECURITY` on `public.tenants`) running `UPDATE … SET promotion_fenced = false` with a `WHERE dedicated_schema = $2` safety clause and asserting `rows_affected() == 1`.

---

## 4. SQL Provisioning Function (migration 009)

### `validate_dedicated_schema_name(text)`

Simple PL/pgSQL function. Raises `SQLSTATE 22023 invalid_parameter_value` if the name doesn't match `^tenant_[a-z0-9_]{1,56}$`.  This is the second validation layer (Rust's `ValidatedSchema::from_db` is first).

### `provision_dedicated_schema(uuid, text)`

The main DDL function. Key invariants:

| Guard | Mechanism |
|---|---|
| Schema name injection | `validate_dedicated_schema_name()` + all identifiers via `format!('%I', name)` |
| Tenant must exist | `IF NOT EXISTS (SELECT 1 FROM public.tenants …)` → `no_data_found` |
| No double-promotion to different schema | Checks `dedicated_schema` column → `unique_violation` |
| Idempotency | `CREATE SCHEMA IF NOT EXISTS`, `CREATE TABLE IF NOT EXISTS`, `IF NOT EXISTS` policy checks, `CREATE INDEX IF NOT EXISTS` |

> [!NOTE]
> The RLS policies use `IF NOT EXISTS (SELECT 1 FROM pg_policies …)` guards because `CREATE POLICY IF NOT EXISTS` is only available in PostgreSQL 17+.  The function is compatible with PostgreSQL 14+.

---

## 5. Rust Service API (`provision_service.rs`)

```rust
/// Full 3-phase provisioning.
pub async fn provision_dedicated_schema(
    owner_pool: &PgPool,
    tenant_id: Uuid,
    schema_name: &str,
) -> Result<(), AppError>

/// Roll back a failed provisioning (clears tenants row only).
pub async fn rollback_provision(
    owner_pool: &PgPool,
    tenant_id: Uuid,
) -> Result<(), AppError>

/// Read (dedicated_schema, promotion_fenced) under a tenant-scoped owner tx.
pub async fn get_tenant_provision_state(
    owner_pool: &PgPool,
    tenant_id: Uuid,
) -> Result<Option<(Option<String>, bool)>, AppError>

/// True iff the schema exists in pg_namespace.
pub async fn schema_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError>

/// True iff the HNSW index exists in pg_indexes.
pub async fn hnsw_index_exists(owner_pool: &PgPool, schema_name: &str) -> Result<bool, AppError>
```

### Error mapping from the SQL function

| SQL SQLSTATE | `AppError` variant | Meaning |
|---|---|---|
| `P0002` `no_data_found` | `AppError::NotFound` | Tenant does not exist |
| `23505` `unique_violation` | `AppError::Conflict { code: "ALREADY_PROMOTED" }` | Tenant promoted to a different schema |
| `22023` `invalid_parameter_value` | `AppError::Validation(…)` | Schema name failed DB-level regex |
| Other | `AppError::Internal(…)` | Unexpected DB error |

---

## 6. Operator CLI (`provision-schema` binary)

```sh
# Full provision
DB_OWNER_URL="postgres://db_owner:pwd@localhost/tenant_saas" \
DATABASE_URL="postgres://app_runtime:pwd@localhost/tenant_saas" \
JWT_SECRET="…" \
cargo run --bin provision-schema -- \
    --tenant-id  018f1a2b-3c4d-5e6f-7a8b-9c0d1e2f3a4b \
    --schema-name tenant_018f1a2b3c4d5e6f7a8b9c0d1e2f3a4b

# Roll back
provision-schema --tenant-id <UUID> --rollback

# Status check (exit 0 = fully complete)
provision-schema --tenant-id <UUID> --schema-name <name> --status
```

#### `--status` output

```
── Provisioning Status ──────────────────────────────
  tenant_id        : 018f1a2b-...
  schema_name      : tenant_018f1a2b...
  schema exists    : true
  HNSW index built : true
  dedicated_schema : Some("tenant_018f1a2b...")
  promotion_fenced : false
  status           : ✓ COMPLETE
```

> [!CAUTION]
> The binary must only be run with `DB_OWNER_URL` credentials, **never** embedded in the production API or worker processes.  It is a one-shot operator tool.

---

## 7. Dedicated Table DDL (created by Phase A)

```sql
CREATE TABLE tenant_<suffix>.document_chunks (
    id                uuid         PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id         uuid         NOT NULL,
    document_id       uuid         NOT NULL,
    chunk_index       integer      NOT NULL CHECK (chunk_index >= 0),
    content           text         NOT NULL CHECK (char_length(content) > 0),
    token_count       integer      NOT NULL CHECK (token_count > 0),
    embedding         vector(1536) NOT NULL,
    embedding_model   text         NOT NULL CHECK (…),
    embedding_version text         NOT NULL CHECK (…),
    metadata          jsonb        NOT NULL DEFAULT '{}' CHECK (…),
    tsv_content       tsvector GENERATED ALWAYS AS (to_tsvector('english', content)) STORED,
    created_at        timestamptz  NOT NULL DEFAULT now(),
    CONSTRAINT document_chunks_position_unique UNIQUE (tenant_id, document_id, chunk_index),
    CONSTRAINT document_chunks_document_fk FOREIGN KEY (tenant_id, document_id)
        REFERENCES public.documents (tenant_id, id) ON DELETE CASCADE
);

-- GIN (Phase A, inside transaction — instant on empty table, fixed 23-byte name)
CREATE INDEX document_chunks_tsv_idx ON <schema>.document_chunks USING gin (tsv_content);

-- HNSW (Phase B, CONCURRENTLY — higher quality than shared table, fixed 34-byte name)
CREATE INDEX document_chunks_embedding_hnsw_idx ON <schema>.document_chunks
    USING hnsw (embedding vector_cosine_ops) WITH (m = 24, ef_construction = 128);
```

> [!WARNING]
> The FK references `public.documents`, not the tenant schema.  The join in `search_repo.rs::hydrate()` must always qualify as `JOIN public.documents d …` — this is already implemented in Task 11.

---

## 8. Security Properties

| Property | Implementation |
|---|---|
| **SQL injection** | Schema name validated twice: `ValidatedSchema::from_db` (Rust) + `validate_dedicated_schema_name()` (SQL). All PL/pgSQL DDL uses `format('%I', name)` for identifier quoting. |
| **Privilege escalation** | `provision_dedicated_schema()` is not `SECURITY DEFINER`, pins `SET search_path = pg_catalog, public`, and revokes `EXECUTE` from `PUBLIC`. The caller must hold `db_owner` credentials; `app_runtime` gets `permission denied`. |
| **Chunk immutability** | `app_runtime` is granted `SELECT, INSERT, DELETE` only (no `UPDATE`), matching `public.document_chunks` (migration 004). |
| **Identifier truncation** | Constraint and index names are fixed schema-scoped identifiers (`<= 34` bytes), so even a max-length 63-byte schema name (`tenant_` + 56 chars) never triggers PostgreSQL `NAMEDATALEN` truncation. |
| **RLS** | Four policies mirroring `public.document_chunks` are created atomically in Phase A. `ENABLE ROW LEVEL SECURITY` without `FORCE` — matches the existing pattern. |
| **Idempotency** | Every DDL step uses `IF NOT EXISTS`. Phase B skips if the HNSW index already exists. The `tenants` UPDATE is a no-op when the value is already set. |
| **Rollback safety** | `rollback_provision` only modifies the `tenants` row. Schema DDL is never automatically dropped — protects against accidental data loss. |

---

## 9. Test Results

| Suite | Result |
|---|---|
| `services::provision_service::tests::dedicated_index_names_fit_pg_identifier_limit` | ✅ passed |
| `services::provision_service::tests::invalid_schema_name_is_rejected_before_db` | ✅ passed |
| `services::provision_service::tests::rollback_sql_is_safe_without_db` | ✅ passed |
| `services::provision_service::tests::validated_schema_max_length_roundtrips` | ✅ passed |
| `tests/integration/provision_dedicated_schema.rs` (`provision_full_lifecycle_security_and_e2e_routing`, `provision_max_63_byte_schema_is_not_truncated_and_is_idempotent`, `provision_error_mapping_and_rollback`) | ✅ 3 passed, 0 failed |
| `provision-schema` CLI E2E (`--status` → provision → `--status` → `--rollback` → `--status`) | ✅ passed |
| `cargo fmt --all --check` & `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ 0 errors, 0 warnings |
| Full `cargo test --workspace` (`EMBEDDING_PROVIDER=fake`, `OBJECT_STORAGE_BACKEND=s3`, `CI=true`) | ✅ 519 passed, 0 failed |

> [!NOTE]
> Task 14b will add promotion-specific integration and security tests once Task 13 (`promotion_service.rs`) is implemented.

---

## 10. What's Next

```mermaid
flowchart LR
    T12["Task 12 ✅\nprovision_dedicated_schema()"] --> T13["Task 13\n5-phase promotion\npromotion_service.rs"]
    T13 --> T14b["Task 14b\npromotion + security tests"]
```

Task 13 picks up the provisioned (empty) dedicated schema and runs the data-copy phases (bulk pre-copy, delta sync, atomic flip) using the existing `ChunkTarget::Dedicated` routing from Tasks 10 & 11.
