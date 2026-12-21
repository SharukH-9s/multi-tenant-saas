# ADR-010: Production Hardening — Rate Limits, Quotas, Audit Trail, Embedding Cache, Observability & Graceful Shutdown

**Status**: Accepted  
**Date**: 2026-12-15  
**Deciders**: Platform Engineering  
**Phase**: 7 — Production Hardening  

---

## Context

Phases 1–6 delivered the full multi-tenant product surface (identity & RBAC, document uploads with orphan reconciliation, outbox/Redis Streams ingestion worker, hybrid search with Option B.1 dedicated-schema promotion, and grounded RAG with SSE streaming and append-only usage tracking).

Before operating the platform under multi-tenant production traffic, seven operational gaps remained:
1. Rate limiting covered only `/auth/*`; expensive tenant routes (`/documents`, `/search`, `/rag/*`) had no per-tenant throttling.
2. Concurrent SSE streaming was bounded only by a node-global semaphore (`RAG_MAX_CONCURRENT_STREAMS = 64`), leaving a noisy-neighbor starvation vector.
3. Tenant plan tiers (`free`, `pro`, `enterprise`) existed in `tenants.plan` without enforcing document count, storage bytes, or monthly AI token/spend caps.
4. No immutable, tenant-isolated `audit_logs` table or query API existed.
5. `tenant-saas-api` lacked graceful shutdown, readiness drain (`503`), and active SSE drain/cancellation.
6. Telemetry emitted structured JSON logs only — no OpenTelemetry trace export, no Prometheus `/metrics`, and no local dashboards or alert rules.
7. Backup/restore procedures, failure-injection coverage, adversarial promotion security tests (Task 14b), and full RAG `k6` load benchmarks were not yet codified.

All locked Phase 1–6 decisions remain intact: modular monolith (`ADR-001`), Rust/Axum/Tokio/SQLx/Redis/S3 (`ADR-002`), dual tenant isolation (`ADR-003`, `ADR-008`), centralized `TenantContext` construction (`auth::tenant_resolver`), micro-scoped transactions (`§7.3.1`), pure `domain/`/`ai/`/`ingestion/` modules, append-only `SELECT, INSERT`-only runtime grants (`ADR-009`), and zero PII/secrets in logs, traces, metrics, audit metadata, or Redis keys.

---

## Decisions

### H1: Multi-Scope Per-Tenant Rate Limiting with Conservative Local Fallback (§15)
- `RequestContext` carries `plan: TenantPlan` directly from `membership_repo::load_access` (0 extra database queries).
- `RateLimiter` adds per-tenant token buckets keyed as `rl:v1:{class}:tenant:{tenant_id}` across three endpoint classes:
  - `upload` (`POST /documents`, `POST /documents/{id}/retry`)
  - `search` (`POST /search`)
  - `rag` (`POST /rag/ask`, `POST /rag/ask/stream`)
- Plan multipliers scale each class (`free` = 1×, `pro` = 5×, `enterprise` = 20×; configurable via `RateLimitConfig`).
- **Degraded-Redis policy**:
  - `/auth/*` remains **fail-open** (`ADR-004`) so a Redis outage never locks users out.
  - Expensive tenant endpoints (`upload`, `search`, `rag`) switch automatically to a **per-tenant conservative in-process token bucket** (default 25% of that tenant's configured limit, stored in a bounded-capacity map to guarantee `O(active_tenants)` memory) whenever Redis is unreachable or its circuit breaker is open.
- Checked responses emit `X-RateLimit-Limit`, `X-RateLimit-Remaining`, and `X-RateLimit-Reset`; rejections return HTTP `429 RATE_LIMITED` with `Retry-After`.

### H2: Per-Tenant Concurrent SSE Stream Cap
- `TenantStreamSlots` (`services/stream_slots.rs`) enforces a per-tenant concurrent SSE stream limit (`RAG_MAX_STREAMS_PER_TENANT`, default `4`, plan-scaled `1× / 2× / 4×` and clamped to the global cap) acquired **before** the global `RAG_MAX_CONCURRENT_STREAMS` semaphore.
- Permits release automatically via RAII `Drop` (including client disconnect, timeout, or panic). Saturation returns HTTP `429 RATE_LIMITED` with `Retry-After: 5` before HTTP `200` SSE headers are written.

### H3: Pure Quota Domain & Hard Storage / Monthly AI Enforcement
- Pure module `apps/tenant-saas/src/domain/quota.rs` (zero `sqlx`) models `TenantPlan`, `PlanLimits`, and `QuotaDecision` across:
  - `max_documents` (default `free: 50`, `pro: 2_000`, `enterprise: 50_000`)
  - `max_storage_bytes` (default `free: 100 MiB`, `pro: 5 GiB`, `enterprise: 100 GiB`)
  - `max_monthly_tokens` (UTC calendar month sum of `input_tokens + output_tokens + embedding_tokens` from `usage_records`; default `free: 250_000`, `pro: 10_000_000`, `enterprise: 100_000_000`)
  - `max_monthly_usd` (optional spend ceiling; `0.0` disables USD gating)
- Storage quota is enforced inside `document_service::upload` before inserting a new document (deduplicated uploads of an already-stored `content_hash` do not increase stored usage and remain idempotent).
- Monthly AI token/USD quota is checked in a short read transaction inside `rag_service` before any LLM call.
- Rejections return `AppError::QuotaExceeded` → HTTP `429` with `error.code = "RATE_LIMITED"` and a safe quota-specific message.

### H4: Append-Only `audit_logs` & `GET /api/v1/tenants/{tenant_id}/audit-logs` (§8.11, §13.6)
- Migration `012_audit_logs.sql` creates `audit_logs` with `(tenant_id, created_at DESC, id DESC)` and `(tenant_id, action, created_at DESC)` indexes, `GRANT SELECT, INSERT ON audit_logs TO app_runtime` (CI-enforced `UPDATE`/`DELETE` denial), and `ENABLE ROW LEVEL SECURITY` (no `FORCE`) bound to `app_tenant_id()`.
- Pure module `apps/tenant-saas/src/domain/audit.rs` enforces a closed `AuditAction` / `AuditResourceType` vocabulary and typed allowlisted metadata builders so passwords, tokens, raw filenames, prompts, and chunk content cannot enter `metadata`.
- `Permission::AuditView` is granted strictly to `Owner` and `Admin` (`Member`/`Viewer` → `403`).
- Mutations record their audit row inside the mutating transaction for atomic consistency; pre-tx quota rejections and out-of-band operator actions (promotion/rollback) record best-effort audit entries.

### H5: Zero-Staleness Query Embedding Cache Only (§17)
- `EmbeddingCache` (`services/embedding_cache.rs`) caches only query embeddings in Redis under `emb:v1:{tenant_id}:{model}:{sha256_hex(collapse_ws_lower(query))}` using raw little-endian `f32` bytes (`dim * 4`), validated on read (`len == dim * 4` and all finite), with a 100 ms timeout, dedicated circuit breaker, configurable TTL (`CACHE_EMBEDDING_TTL_SECS = 1800`), and strict fail-open semantics.
- Raw query text never leaves memory; scoping by `tenant_id` eliminates cross-tenant timing side channels.
- **Explicitly deferred (L10)**: retrieval/search result caching, usage summary caching, membership/routing metadata caching, and exact/semantic RAG answer caching are intentionally omitted until real-PDF workload profiling and Phase 7 telemetry demonstrate measurable bottlenecks and safe invalidation economics.

### H6: OpenTelemetry Traces & Low-Cardinality Prometheus Metrics (§18)
- `common-telemetry` provides `init_telemetry(&TelemetryConfig) -> TelemetryGuard`, installing structured JSON logs, optional OTLP trace export (`OTEL_EXPORTER_OTLP_ENDPOINT`), and a Prometheus `metrics` recorder.
- `GET /metrics` is exposed on the API router (optionally gated by `METRICS_AUTH_TOKEN`); the worker exposes `/metrics` on `WORKER_METRICS_PORT` when configured.
- Prometheus labels are strictly low-cardinality (`route`, `method`, `status_class`, `operation`, `provider`, `model`, `outcome`, `class`, `result`, `dependency`). Tenant IDs, user IDs, document IDs, and request IDs appear only in structured logs and OTel spans.

### H7: Optional Local Observability Profile, Dashboards & Alerts
- `infra/docker-compose.yml` gains an optional `profiles: ["observability"]` stack (`otel-collector`, `prometheus`, `grafana`) with 7 provisioned dashboards (`§18.3`) and baseline alert rules (`§18.4`, with placeholder SLO thresholds marked for post-baseline calibration). Default `docker compose up` remains lightweight.

### H8: True Graceful Shutdown for `tenant-saas-api` (§16.5)
- `AppState` holds `shutting_down: Arc<AtomicBool>` and `shutdown_token: CancellationToken`.
- On `Ctrl+C` / `SIGTERM`, the API flips `shutting_down = true` (causing `/health/ready` to return `503 {"status": "draining"}` while `/health/live` remains `200`), waits `SHUTDOWN_READINESS_DRAIN_SECS`, stops accepting new connections via `axum::serve(...).with_graceful_shutdown(...)`, allows active HTTP/SSE work up to `SHUTDOWN_GRACE_SECS` before cancelling remaining SSE streams via `shutdown_token`, flushes OTel spans, and closes DB pools cleanly.

### H9–H10: Verified Backup/Restore Drill, Failure Injection, Adversarial Security & `k6` Load Baseline
- Documented backup/restore runbook (`docs/runbooks/backup-and-restore.md`) covering both `public` and Option B.1 `tenant_<id>` schemas, verified via an automated restore drill (`scripts/backup-restore-drill.{ps1,sh}`).
- Expanded integration and security suites (`rate_limit_quota.rs`, `audit.rs`, `cross_tenant_audit.rs`, `embedding_cache.rs`, `telemetry.rs`, `graceful_shutdown.rs`, `failure_injection.rs`, `promotion_adversarial.rs`) and `k6` load suite (`tests/performance/rag_load.js`) with baseline metrics recorded in `docs/benchmarks/phase7-hardening.md`.

---

## Trade-Offs & Revisit Conditions

| Trade-Off | Consequence | Revisit When |
|---|---|---|
| Conservative per-node local fallback (25%) during Redis outage | Across `N` replicas, effective degraded capacity is `N × 25%` of nominal limit, bounded rather than unbounded | Multi-region active-active requires hard global spend caps during Redis partitions (fail closed on paid tiers) |
| Quota check runs via live SQL aggregate on `documents` / `usage_records` | Exact, zero-staleness accounting with single indexed scan per upload/RAG call | Very large tenants (>100k docs or >1M monthly usage rows) cause measurable aggregate latency — introduce transactional counter tables or materialized rollups |
| Query embedding cache only (no search/usage/answer cache) | Zero risk of serving stale/deleted documents or cross-filter answer leaks | Real-PDF telemetry shows repeated identical queries dominating latency/DB CPU |
| `/metrics` served on API port (with optional bearer token) | Zero extra listening ports in simple single-container deployments | Cluster network policy mandates physically separate internal metrics listener port |
| Logical `pg_dump` drill + documented WAL/PITR runbook | Repeatable in local dev and CI without external object-store WAL archiver | Production deployment enables managed PITR (RDS/Cloud SQL/pgBackRest) and adds scheduled automated restore tests |
