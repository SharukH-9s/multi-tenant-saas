# Phase 7: Production Hardening Implementation Plan

> **Source of truth:** `multi_tenant_ai_saas_system_design.md` §8.11, §13.6, §14–§20, §23 (Phase 7), §24.  
> **Builds on:** Phases 1–6 (all complete; Phase 6 + ranked-OR lexical search = commit `da49c66`).  
> **Post-Phase-7 Hardening Sync (2026-12-16):** Following the Phase 5 hardening pass (migrations `013`–`015`), `audit_logs` `tenant.promotion_rolled_back` metadata now records `{schema_name, restored_rows, pruned_rows}`, `tests/security/promotion_adversarial.rs` + CI verify column-level `tenants` grants, `tenants_dedicated_schema_unique`, `PARALLEL SAFE` RLS helpers (`014`), and `lexical_search_chunks` definer lock-down (`015`), and `scripts/backup-restore-drill.ps1` was re-verified cleanly across all 15 migrations (`001`–`015`).  
> **Budget:** Weeks 8–9 (10 self-contained tasks `T0`–`T10`, ordered so every milestone compiles and passes CI).

---

## 0. Goal and Exit Criteria

Phase 7 hardens the platform for multi-tenant production workloads: protecting shared infrastructure and AI spend from noisy neighbors, recording an immutable tenant audit trail, emitting OpenTelemetry traces and Prometheus metrics with dashboards and alerts, wiring true graceful shutdown in the API, verifying disaster recovery via an actual restore drill, and proving resilience under failure injection and `k6` load.

| Exit criterion (design §23) | Proof |
|---|---|
| Per-tenant rate limiting & quotas enforce fairness and spend caps | `tests/integration/rate_limit_quota.rs`: Tenant A hitting `429 RATE_LIMITED` (via RPM burst, per-tenant SSE stream cap, or storage/monthly AI quota) never throttles Tenant B; Redis outage falls back to a per-tenant conservative 25% in-process token bucket on AI/upload routes while `/auth/*` stays fail-open |
| Append-only audit trail is tenant-isolated and tamper-resistant | `tests/integration/audit.rs` + `tests/security/cross_tenant_audit.rs` + CI privilege check: `app_runtime` has `SELECT, INSERT` only (`UPDATE`/`DELETE` denied), RLS enforced, `Owner`/`Admin` only (`Member`/`Viewer` → `403`), zero secrets/PII in metadata |
| Caching respects strict tenant isolation with zero staleness risk | `tests/integration/embedding_cache.rs`: tenant-scoped query embedding cache (`emb:v1:{tenant_id}:...`) hits on repeat queries, isolates Tenant A from Tenant B, fails open when Redis is down, and stores zero raw query text. Retrieval/usage/answer caching explicitly deferred (see §6) |
| Operational signals are visible | `common-telemetry` exports OTLP traces + low-cardinality Prometheus `/metrics`; `infra/observability/` provides Compose profile (`otel-collector`, `prometheus`, `grafana`), 7 provisioned dashboards (§18.3), and baseline alert rules (§18.4) |
| Graceful shutdown drains in-flight HTTP & SSE cleanly | `tests/integration/graceful_shutdown.rs`: shutdown signal flips `/health/ready` → `503`, drains active requests within grace window, closes SSE streams cleanly, flushes OTel spans, and closes DB pool |
| Critical failure scenarios and adversarial security cases pass | `tests/integration/failure_injection.rs` + `tests/security/promotion_adversarial.rs` (Task 14b): Redis outage/restart, Postgres interruption, S3 failure, provider `429`/timeout, worker crash/lease recovery, and dedicated-schema promotion security checks |
| Backup & restore procedure is documented and drill-verified | `docs/runbooks/backup-and-restore.md` + automated restore drill verifying `pg_dump` → clean DB restore preserves roles, RLS, `pgvector` HNSW indexes, dedicated schemas, and live search/RAG |
| Load and hardening baselines are measured | `tests/performance/rag_load.js` (`k6`) + `docs/benchmarks/phase7-hardening.md` recording P50/P95/P99, throughput, error rate, and rate-limit behavior across read, upload, search, and RAG paths |

---

## 1. Locked Decisions (Do Not Reopen)

| # | Decision | Source | Impact on Phase 7 |
|---|---|---|---|
| L1 | Modular monolith (`tenant-saas-api` + `tenant-saas-worker`), no microservices | ADR-001 | Rate limits, quotas, audit, embedding cache, and metrics live in existing crates/processes |
| L2 | Rust + Axum + Tokio + SQLx + Redis + S3/MinIO | ADR-002 | Reuse existing `redis` `ConnectionManager`, `CircuitBreaker`, `tracing` ecosystem |
| L3 | Strict dual tenant isolation (RLS + explicit `tenant_id` filter) | ADR-003, ADR-008 | Applies identically to `audit_logs`, quota queries, and Redis keys |
| L4 | `TenantContext` constructed only by `auth::tenant_resolver` | Phase 2 D7, CI guard | Carry `plan: TenantPlan` on `RequestContext` directly from `membership_repo::load_access` (0 extra DB queries) |
| L5 | Micro-scoped DB transactions (§7.3.1): never hold DB tx across network I/O | ADR-007, ADR-008, ADR-009 | Rate-limit Redis checks, embedding cache lookups, and quota checks complete cleanly outside long-running I/O |
| L6 | Pure `domain/`, `ai/`, `ingestion/` modules never touch `sqlx` | CI grep guard | `domain/quota.rs` and `domain/audit.rs` stay 100% pure and unit-testable |
| L7 | Zero sensitive data in logs, traces, metrics, audit metadata, or Redis keys | §14.4, ADR-009 | No raw queries, prompts, chunk text, filenames, emails, tokens, object keys, or high-cardinality IDs in Prometheus labels |
| L8 | Append-only tables (`usage_records`, `audit_logs`) grant `SELECT, INSERT` only to `app_runtime`, `ENABLE ROW LEVEL SECURITY` (no `FORCE`) | ADR-009 R6, CI check | `012_audit_logs.sql` follows the exact same privilege/RLS model as `011_usage_records.sql` |
| L9 | Standard safe JSON error envelope (`AppError`) | Phase 1, `common-errors` | Both rate-limit and quota rejections return HTTP `429` with `error.code = "RATE_LIMITED"` (with a clear, safe quota-specific message for quota rejections) |
| L10 | **Deferred caching scope (agreed before Phase 7)** | §17, ADR-004, ADR-008 L15 | **Only** tenant-scoped query embedding caching is built in Phase 7. **Retrieval caching, usage summary caching, membership/routing caching, and exact/semantic RAG answer caching are deferred** until real-PDF workload testing and OTel metrics prove hit rates and bottlenecks (see §6) |

---

## 2. Baseline Audit (Real Gaps Identified After Phase 6)

1. **Rate limiting is auth-only today.** `RateLimiter` (`apps/tenant-saas/src/services/rate_limiter.rs`) is wired only on `/auth/register`, `/auth/login`, and `/auth/refresh`. `/documents`, `/search`, `/rag/ask`, and `/rag/ask/stream` have zero per-tenant throttling.
2. **Global SSE stream cap has a noisy-neighbor gap.** `RAG_MAX_CONCURRENT_STREAMS = 64` in `apps/tenant-saas/src/app_state.rs` is node-global; a single tenant opening 64 concurrent streams starves every other tenant on the node.
3. **No tenant quotas yet.** `tenants.plan` (`free`, `pro`, `enterprise`) already exists in `002_identity.sql`, and `usage_records` tracks tokens/cost in `011_usage_records.sql`, but nothing enforces document count, stored bytes, or monthly AI token/USD limits.
4. **No `audit_logs` table or endpoint.** `Permission::AuditView`, migration `012_audit_logs.sql`, audit recording hooks, and `GET /api/v1/tenants/{tenant_id}/audit-logs` are not yet built.
5. **API graceful shutdown is incomplete.** `tenant-saas-worker` (`apps/tenant-saas/src/bin/worker.rs`) handles `Ctrl+C`/`SIGTERM` via `CancellationToken`, **but `tenant-saas-api` (`apps/tenant-saas/src/main.rs`) currently calls bare `axum::serve(...).await?`** with no `.with_graceful_shutdown(...)`, no readiness drain (`503` on `/health/ready`), no SSE drain deadline, and no `db.close()`.
6. **Observability is logs-only.** `crates/common-telemetry` only installs `tracing_subscriber::fmt().json()`. No OTLP trace exporter, no Prometheus `/metrics`, and no Grafana/Prometheus Compose profile or alert rules exist.
7. **Backup/restore runbook, failure-injection tests, Task 14b promotion adversarial tests, and RAG `k6` load tests** are not yet written.

---

## 3. Architectural Decisions for Phase 7 (Recorded in `ADR-010`)

```mermaid
flowchart LR
    C[Client] --> MW["HTTP Middleware\nrequest_id + OTel span + metrics"]
    MW --> RL["Per-Tenant Rate Limiter\nRedis Lua + Local Fallback"]
    RL --> Q["Quota Gate\ndocs / bytes / monthly tokens"]
    Q --> EC["Query Embedding Cache\nemb:v1:{tenant}:{model}:{sha256}\n(fail-open Redis)"]
    EC -->|miss| EMB["EmbeddingProvider"]
    EC -->|hit| DB["PostgreSQL\nRLS + Shared / Dedicated"]
    EMB --> DB
    DB --> LLM["LlmProvider\nPer-Tenant + Global SSE Caps"]
    LLM --> AUD["Append-Only Persistence\nusage_records + audit_logs"]
```

### H1. Multi-Scope Per-Tenant Rate Limiting with Conservative Local Fallback (§15)
- Extend `RateLimiter` to support per-tenant buckets keyed as `rl:v1:{class}:tenant:{tenant_id}` across three endpoint classes:
  - `upload` (`POST /documents`, `POST /documents/{id}/retry`)
  - `search` (`POST /search`)
  - `rag` (`POST /rag/ask`, `POST /rag/ask/stream`)
- Plan multipliers resolve from `RequestContext.plan` (`free` = 1×, `pro` = 5×, `enterprise` = 20×; configurable via `common-config`).
- **Degraded-Redis policy (§15):**
  - Auth endpoints (`/auth/register`, `/auth/login`, `/auth/refresh`) keep **fail-open** (ADR-004: never lock users out during a Redis outage).
  - Expensive tenant endpoints (`upload`, `search`, `rag`) switch to a **per-tenant conservative in-process token bucket** (25% of that tenant's configured limit, keyed by `(class, tenant_id)` in a bounded LRU/eviction map so memory stays `O(active_tenants)`) when Redis is unreachable or its circuit breaker is open — preventing unbounded LLM/storage bills across API replicas without hard-failing every request.
- Responses include `X-RateLimit-Limit`, `X-RateLimit-Remaining`, `X-RateLimit-Reset` on checked routes, and `Retry-After` on `429 RATE_LIMITED`.

### H2. Per-Tenant Concurrent SSE Stream Cap
- Add a lightweight `TenantStreamSlots` guard in `AppState` (keyed by `tenant_id`, default `RAG_MAX_STREAMS_PER_TENANT = 4`, plan-scaled) acquired **before** the global `RAG_MAX_CONCURRENT_STREAMS = 64` semaphore and released via RAII `Drop` (even on client disconnect or panic).
- Saturation returns `429 RATE_LIMITED` with `Retry-After: 5` before HTTP `200` SSE headers are sent.

### H3. Hard Tenant Quotas (Storage + Monthly AI Budget)
- Pure domain module `apps/tenant-saas/src/domain/quota.rs` defining `TenantPlan`, `PlanLimits`, and `QuotaDecision` (zero `sqlx` imports):
  - `max_documents` (e.g. `free: 50`, `pro: 2_000`, `enterprise: 50_000`)
  - `max_storage_bytes` (e.g. `free: 100 MiB`, `pro: 5 GiB`, `enterprise: 100 GiB`)
  - `max_monthly_tokens` (sum of `input_tokens + output_tokens + embedding_tokens` in current UTC calendar month from `usage_records`; e.g. `free: 250_000`, `pro: 10_000_000`, `enterprise: 100_000_000`)
  - `max_monthly_usd` (optional spend ceiling; `0.0` = disabled)
- All limits are overrideable via `QuotaConfig` env vars (so integration tests can test exact boundaries without inserting thousands of rows).
- Storage quota is enforced inside `document_service` before committing an upload (with exact-bytes check against `SUM(size_bytes)` / `COUNT(*)` over live `documents WHERE deleted_at IS NULL`).
- AI token/USD quota is enforced inside `rag_service` (short read transaction before LLM call; `no_context` short-circuits still consume 0 LLM tokens).
- Exceeding any quota returns `AppError::QuotaExceeded` → HTTP `429` with `error.code = "RATE_LIMITED"` and a safe message stating which quota was reached (e.g., document count, storage bytes, or monthly AI token/spend cap; never leaking internal counts of other tenants).

### H4. Append-Only `audit_logs` (`012_audit_logs.sql`) & `GET /audit-logs` (§8.11, §13.6)
- Migration `012_audit_logs.sql`:
  - Columns: `id uuid PK`, `tenant_id uuid NOT NULL`, `actor_user_id uuid`, `action text NOT NULL`, `resource_type text NOT NULL`, `resource_id text`, `request_id text`, `source_ip text`, `metadata jsonb NOT NULL DEFAULT '{}'`, `created_at timestamptz NOT NULL DEFAULT now()`.
  - Indexes: `(tenant_id, created_at DESC, id DESC)` for cursor pagination and `(tenant_id, action, created_at DESC)` for filtered views.
  - Privileges: `REVOKE ALL FROM PUBLIC; GRANT SELECT, INSERT ON audit_logs TO app_runtime;` (append-only, CI-enforced `UPDATE`/`DELETE` denial).
  - RLS: `ENABLE ROW LEVEL SECURITY` (no `FORCE`) with `SELECT` and `INSERT` policies bound to `app_tenant_id()`.
- Pure domain module `apps/tenant-saas/src/domain/audit.rs` defining closed `AuditAction` / `AuditResourceType` enums and allowlisted metadata builders (structurally preventing passwords, tokens, raw filenames, prompts, or chunk text from entering `metadata`).
- New `Permission::AuditView` in `common-auth` granted only to `Owner` and `Admin` (`Member`/`Viewer` → `403`).
- Audited actions (written inside the mutating `begin_tenant_tx` so mutations and their audit rows commit atomically; best-effort short tx for pre-tx rejections like `quota.exceeded`):
  - `tenant.created`, `tenant.updated` (settings/plan/status)
  - `member.invited`, `member.joined`, `member.role_changed`, `member.removed`
  - `document.uploaded`, `document.deleted`, `document.retried`
  - `quota.exceeded`
  - `tenant.promoted`, `tenant.promotion_rolled_back`
- Endpoint: `GET /api/v1/tenants/{tenant_id}/audit-logs?action=&resource_type=&actor_user_id=&from=&to=&after_created_at=&after_id=&limit=` (cursor-paginated, default `limit = 50`, max `100`).

### H5. Zero-Staleness Query Embedding Cache Only (§17)
- Implement `EmbeddingCache` in `apps/tenant-saas/src/services/embedding_cache.rs` (wrapping Redis `ConnectionManager` + `CircuitBreaker`, `REDIS_TIMEOUT_MS = 100`):
  - Key: `emb:v1:{tenant_id}:{model}:{sha256_hex(collapse_ws_lower(query))}` — tenant-scoped to eliminate cross-tenant timing side channels; raw query text never leaves memory.
  - Value: raw little-endian `f32` byte buffer (`dim * 4` bytes = 6 KiB for 1536 dims), validated on read (`len == dim * 4` + all finite) before use.
  - TTL: configurable `CACHE_EMBEDDING_TTL_SECS` (default `1800` = 30 min), toggleable via `CACHE_EMBEDDING_ENABLED` (default `true` when Redis is configured, `false` when `EMBEDDING_PROVIDER=fake` unless explicitly enabled in cache tests).
  - Fail-open: any Redis error, timeout, or corrupt payload logs `WARN`, trips the cache circuit breaker, and falls through transparently to `state.embedder`.
  - Records `embedding_cache_requests_total{result="hit|miss|error"}` metric.
- **Explicitly deferred (not in Phase 7):** Retrieval/search result caching, usage summary caching, membership/routing caching, and exact/semantic RAG answer caching — to be evaluated only after real-PDF testing produces measured hit rates and latency attribution (§6).

### H6. OpenTelemetry Traces & Low-Cardinality Prometheus Metrics (§18)
- Expand `crates/common-telemetry`:
  - `init_telemetry(cfg: &TelemetryConfig) -> TelemetryGuard`: installs structured JSON logging + optional `tracing-opentelemetry` OTLP trace layer when `OTEL_EXPORTER_OTLP_ENDPOINT` is set; `TelemetryGuard::shutdown()` flushes pending spans on exit.
  - Prometheus recorder (`metrics` + `metrics-exporter-prometheus`) exposing **`GET /metrics` on the existing API router (`APP_PORT`, default `8080`)**, gated by an optional `METRICS_AUTH_TOKEN` bearer token (open in local dev when unset; requires `Authorization: Bearer <token>` when set). The worker exposes its own scrape endpoint on an optional `WORKER_METRICS_PORT` when configured.
- **Core metric inventory (§18.2 — strictly low-cardinality labels only: `route`, `method`, `status_class`, `operation`, `provider`, `model`, `outcome`, `class`, `result`):**
  - **API:** `http_requests_total`, `http_request_duration_seconds`, `http_in_flight_requests`, `rate_limit_rejections_total`, `quota_rejections_total`, `rag_active_streams`, `rag_stream_duration_seconds`.
  - **DB pool:** `db_pool_connections_size`, `db_pool_connections_idle`, `db_pool_acquire_duration_seconds` (sampled periodically + on query paths).
  - **Ingestion & Worker:** `outbox_pending_events`, `outbox_oldest_event_age_seconds`, `ingestion_jobs_processed_total`, `ingestion_job_duration_seconds`, `ingestion_chunks_created_total`.
  - **AI & Cache:** `ai_embed_requests_total`, `ai_embed_duration_seconds`, `ai_llm_requests_total`, `ai_llm_ttft_seconds`, `ai_llm_duration_seconds`, `ai_tokens_total{direction}`, `ai_estimated_cost_usd_total`, `ai_search_fallback_total`, `circuit_breaker_open{dependency}`, `embedding_cache_requests_total{result}`.
- Never attach `tenant_id`, `user_id`, `document_id`, `request_id`, or query strings as Prometheus metric labels (those belong only in structured logs/OTel spans with privacy hygiene).

### H7. Local Observability Profile, Dashboards & Alerts (§18.3, §18.4, §20.1)
- Add an optional `profiles: ["observability"]` section to `infra/docker-compose.yml` (default `docker compose up` remains unchanged and lightweight):
  - `otel-collector` (`otel/opentelemetry-collector-contrib`)
  - `prometheus` (scrapes API/worker `/metrics` + evaluates alert rules)
  - `grafana` (auto-provisions Prometheus datasource + all 7 dashboards from `infra/observability/grafana/dashboards/`)
- Alert rules in `infra/observability/prometheus/alerts.yml` covering §18.4 (5xx rate, P95 latency, DB pool saturation, outbox lag, ingestion failure rate, AI provider error rate, circuit breaker open, missing DB backup), with placeholder SLO thresholds clearly marked to be calibrated after baseline observation.

### H8. True Graceful Shutdown for `tenant-saas-api` (§16.5)
- Add `shutting_down: Arc<AtomicBool>` and `shutdown_token: CancellationToken` to `AppState`.
- Update `handlers::health::readiness` to return `503 {"status": "draining"}` immediately once `shutting_down` is `true` (`/health/live` stays `200` while draining).
- Wire `axum::serve(...).with_graceful_shutdown(...)` in `apps/tenant-saas/src/main.rs`:
  1. Catch `Ctrl+C` / `SIGTERM`.
  2. Flip `shutting_down = true` and wait `SHUTDOWN_READINESS_DRAIN_SECS` (default `0` in dev, `5` in prod) for load balancers to deregister.
  3. Stop accepting new TCP connections and allow in-flight requests + active SSE streams up to `SHUTDOWN_GRACE_SECS` (default `15` s) to finish; cancel remaining SSE streams via `shutdown_token` when the grace deadline expires.
  4. Flush OTel telemetry (`telemetry_guard.shutdown()`) and call `db.close().await`.

### H9. Backup, Restore & Disaster Recovery Runbook + Verified Restore Drill (§20.6)
- Write `docs/runbooks/backup-and-restore.md`:
  - PostgreSQL logical (`pg_dump --format=custom`) and PITR/WAL archiving guidance, explicitly handling **both `public` and Option B.1 `tenant_<id>` dedicated schemas** + `db_owner`/`app_runtime` roles and RLS policies.
  - S3/MinIO bucket versioning & replication expectations.
  - Redis recovery stance (ephemeral: outbox & Postgres are source of truth; rate limits and embedding cache warm back naturally).
  - Documented RPO/RTO targets per tier and restore verification checklist.
- Add `scripts/backup-restore-drill.ps1` (and `.sh` for CI/Linux) + an ignored/CI-runnable drill that dumps a seeded database (containing shared + dedicated tenant chunks, `usage_records`, and `audit_logs`), restores into a brand-new database, and asserts row counts, RLS enforcement, `app_runtime` privilege denials, HNSW/GIN indexes, and a live hybrid search query.

### H10. Security, Failure-Injection & `k6` Load Verification (§19.3–§19.5, Task 14b)
- **Security & Task 14b:** Expand `tests/security/` with:
  - `cross_tenant_audit.rs` (RLS isolation, `UPDATE`/`DELETE` denied, `Member`/`Viewer` 403, zero-PII metadata, no-GUC isolation)
  - `promotion_adversarial.rs` (Task 14b: forged/invalid `dedicated_schema` names rejected, `app_runtime` denied `EXECUTE` on `provision_dedicated_schema`, cross-tenant isolation during active promotion and after rollback)
  - Tenant isolation tests for rate limits, quotas, per-tenant SSE caps, and embedding cache keys.
- **Failure-injection (`tests/integration/failure_injection.rs`):**
  - Redis outage during auth (fail-open), during search/RAG/upload (local fallback limiter + embedding cache fail-open + outbox durability until Redis returns)
  - PostgreSQL pool exhaustion/outage (`503`)
  - Object storage failure during upload (clean rollback, no DB orphan)
  - Provider `429`/timeout (search lexical-only fallback + RAG retry & circuit breaker)
  - Worker crash / expired lease recovery
  - Graceful API shutdown with in-flight HTTP request and active SSE stream.
- **Performance (`tests/performance/rag_load.js` + `docs/benchmarks/phase7-hardening.md`):**
  - `k6` scenarios covering health, tenant read, document list, upload, hybrid search, RAG ask/stream TTFT (fake provider for pure platform overhead + optional real-provider sample), and rate-limit enforcement under concurrency — reporting P50/P95/P99, throughput, error rate, and hardware/dataset metadata.

---

## 4. Ordered Task Breakdown (`T0`–`T10`)

| Task | Scope | Key Files Created / Updated | Verification |
|---|---|---|---|
| **T0** | ADR-010 & Config Foundations | `docs/adr/ADR-010-production-hardening.md`, `crates/common-config/src/lib.rs` (`QuotaConfig`, `RateLimitConfig`, `CacheConfig`, `TelemetryConfig`, `ShutdownConfig`), `crates/common-errors/src/lib.rs` (`AppError::QuotaExceeded`), `.env.example` | `cargo test -p common-config -p common-errors` |
| **T1** | `RequestContext.plan` + Per-Tenant Rate Limiting & SSE Cap | `apps/tenant-saas/src/repositories/membership_repo.rs`, `auth/{request_context,tenant_resolver}.rs`, `services/rate_limiter.rs` (tenant Lua bucket + conservative local fallback), `services/stream_slots.rs`, `handlers/{documents,search,rag}.rs` | `tests/integration/rate_limit_quota.rs` (tenant isolation, local fallback on dead Redis, headers, per-tenant SSE cap) |
| **T2** | Pure Quotas Domain & Enforcement | `apps/tenant-saas/src/domain/quota.rs`, `repositories/{document_repo,usage_repo}.rs` (quota aggregate queries), `services/{document_service,rag_service}.rs` | Unit tests in `domain/quota.rs` + quota cases in `tests/integration/rate_limit_quota.rs` |
| **T3** | Append-Only `audit_logs` & `GET /audit-logs` | `apps/tenant-saas/migrations/012_audit_logs.sql`, `crates/common-auth/src/permission.rs` (`AuditView`), `domain/audit.rs`, `repositories/audit_repo.rs`, `services/audit_service.rs`, `handlers/audit.rs`, hooks in `tenant`/`member`/`document`/`promotion` services, `.github/workflows/ci.yml` | `tests/integration/audit.rs`, `tests/security/cross_tenant_audit.rs`, CI RLS & `UPDATE`/`DELETE` denial check |
| **T4** | Tenant-Scoped Query Embedding Cache | `apps/tenant-saas/src/services/embedding_cache.rs`, `app_state.rs`, `services/search_service.rs` | Unit tests + `tests/integration/embedding_cache.rs` (hit/miss, tenant isolation, Redis fail-open, zero raw query stored) |
| **T5** | OpenTelemetry Traces & Prometheus `/metrics` | `crates/common-telemetry/Cargo.toml`, `crates/common-telemetry/src/lib.rs`, `apps/tenant-saas/src/{routes,middleware,app_state,main,bin/worker}.rs`, instrumentation in `search_service`, `rag_service`, `ingestion_service`, `outbox_publisher`, `rate_limiter`, `embedding_cache` | `tests/integration/telemetry.rs` (verifies `/metrics` exposition, metric updates, auth gate, zero high-cardinality labels) |
| **T6** | Local Observability Stack, Dashboards & Alerts | `infra/docker-compose.yml` (`observability` profile), `infra/observability/otel-collector.yaml`, `infra/observability/prometheus/{prometheus.yml,alerts.yml}`, `infra/observability/grafana/provisioning/*`, 7 dashboard JSON files | `docker compose --profile observability config` + Prometheus `promtool check rules` validation |
| **T7** | API Graceful Shutdown & Readiness Drain | `apps/tenant-saas/src/{main,app_state,handlers/health,services/rag_service}.rs` | `tests/integration/graceful_shutdown.rs` (draining `/health/ready` → `503`, in-flight HTTP & SSE completion/cancellation) |
| **T8** | Failure-Injection & Promotion Adversarial Security Suites (incl. Task 14b) | `tests/integration/failure_injection.rs`, `tests/security/promotion_adversarial.rs`, `tests/security/main.rs`, `tests/integration/main.rs` | Full `cargo test --test security` + `failure_injection` suite |
| **T9** | Backup & Restore Runbook + Verified Restore Drill | `docs/runbooks/backup-and-restore.md`, `scripts/backup-restore-drill.ps1`, `scripts/backup-restore-drill.sh` | Live drill executed against local Compose Postgres (shared + dedicated schemas) with output recorded |
| **T10** | Phase 7 `k6` Load Suite, Hardening Benchmark & Docs | `tests/performance/rag_load.js`, `docs/benchmarks/phase7-hardening.md`, `docs/api/audit.md`, `docs/phase-7-implementation-details.md`, `multi_tenant_ai_saas_system_design.md` (§23/§24 status update) | Full `k6` run + `cargo fmt --check` + `cargo clippy -- -D warnings` + full `cargo test --workspace` + all CI guards |

---

## 5. CI & Verification Checklist

Before declaring Phase 7 complete:
- [ ] `.github/workflows/ci.yml` verifies `audit_logs` has `relrowsecurity = true`, `relforcerowsecurity = false`, and denies `UPDATE` and `DELETE` to `app_runtime`.
- [ ] All 4 CI grep guards pass (`from_verified_membership`, `object_key`, `begin_system_tenant_tx`, pure-module `sqlx`).
- [ ] `cargo fmt --all --check` and `cargo clippy --workspace --all-targets --all-features -- -D warnings` pass with zero warnings.
- [ ] Full `cargo test --workspace` passes (`EMBEDDING_PROVIDER=fake`, `LLM_PROVIDER=fake`, `OBJECT_STORAGE_BACKEND=s3`, `CI=true`).
- [ ] Backup/restore drill passes end-to-end (shared + dedicated schemas + RLS + search).
- [ ] `k6` load benchmark and Prometheus alert rule syntax check pass and are documented in `docs/benchmarks/phase7-hardening.md`.

---

## 6. Explicitly Deferred Until Real-PDF Testing & Workload Profiling

Per `docs/adr/ADR-008-hybrid-search.md` (L15), `docs/adr/ADR-004-identity-and-rls-for-global-tables.md`, and `multi_tenant_ai_saas_system_design.md` §17, the following caches are **intentionally omitted from Phase 7** and can be added later once real-PDF evaluation and Phase 7 OpenTelemetry/Prometheus telemetry show measurable hit rates and bottlenecks:

1. **Tenant-versioned retrieval / search result caching** (`search:{tenant_id}:v{corpus_ver}:...`) — add only if real-PDF traffic shows high repeated-query ratios and Postgres search latency becomes meaningful relative to LLM generation.
2. **Usage summary caching** (`usage:{tenant_id}:{period}`) — `GET /usage` is low-QPS and already covered by `(tenant_id, created_at DESC)` indexes; add short-TTL caching only if dashboard polling creates DB load.
3. **Tenant / membership / dedicated-schema metadata caching** — indexed lookup is `< 1 ms`, and stale entries risk serving revoked memberships or wrong chunk schemas after promotion; revisit only if DB CPU profiling proves it hot.
4. **Exact or semantic RAG answer caching** — high risk of stale answers after document updates/deletes, `document_ids` filter mismatches, and false-positive semantic matches on private enterprise documents; revisit only for explicitly opt-in FAQ workloads with strict corpus-version invalidation.
5. **Real-PDF ingestion & retrieval tuning** (scanned/OCR PDFs, table extraction, chunk-size/overlap re-evaluation) — will be tested against real PDFs once Phase 7 rate limits, quotas, and observability are in place so every run is protected and measurable.
