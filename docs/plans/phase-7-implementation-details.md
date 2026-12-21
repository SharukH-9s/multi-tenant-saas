# Phase 7 Implementation Details — Production Hardening

> **ADR:** `docs/adr/ADR-010-production-hardening.md`  
> **Plan:** `phase7_implementation_plan.md` (`T0`–`T10`)  
> **Design reference:** `multi_tenant_ai_saas_system_design.md` §8.11, §13.6, §14–§20, §23–§24.

---

## Summary of Delivered Capabilities

| Task | Deliverable | Key Files |
|---|---|---|
| **T0** | ADR-010 & typed Phase 7 configuration + `AppError::QuotaExceeded` (`429 RATE_LIMITED`) | `docs/adr/ADR-010-production-hardening.md`, `crates/common-config/src/lib.rs`, `crates/common-errors/src/lib.rs`, `.env.example` |
| **T1** | `RequestContext.plan` (0 extra DB queries), per-tenant Redis Lua rate limiter with 25% conservative local fallback on Redis outage, `X-RateLimit-*` headers, and per-tenant SSE concurrency cap (`TenantStreamSlots`) | `apps/tenant-saas/src/domain/quota.rs`, `repositories/membership_repo.rs`, `auth/{request_context,tenant_resolver}.rs`, `services/{rate_limiter,stream_slots}.rs`, `handlers/{documents,search,rag}.rs` |
| **T2** | Pure plan quota evaluation (`max_documents`, `max_storage_bytes`, `max_monthly_tokens`, `max_monthly_usd`) and live SQL enforcement in `document_service::upload` and `rag_service::{ask, ask_stream}` | `apps/tenant-saas/src/domain/quota.rs`, `repositories/{document_repo,usage_repo}.rs`, `services/{document_service,rag_service}.rs`, `tests/integration/rate_limit_quota.rs` |
| **T3** | Append-only `audit_logs` migration (`012_audit_logs.sql`, RLS `ENABLE` no-`FORCE`, `SELECT/INSERT` only), `Permission::AuditView`, pure allowlisted `domain/audit.rs`, `GET /api/v1/tenants/{tenant_id}/audit-logs`, service audit hooks, and CI privilege checks | `apps/tenant-saas/migrations/012_audit_logs.sql`, `crates/common-auth/src/permission.rs`, `domain/audit.rs`, `repositories/audit_repo.rs`, `services/audit_service.rs`, `handlers/audit.rs`, `.github/workflows/ci.yml`, `tests/integration/audit.rs`, `tests/security/cross_tenant_audit.rs` |
| **T4** | Tenant-scoped, fail-open Redis query embedding cache (`emb:v1:{tenant_id}:{model}:{sha256}`) storing validated little-endian `f32` vectors and zero raw query text (other caches explicitly deferred per ADR-010 L10) | `apps/tenant-saas/src/services/embedding_cache.rs`, `app_state.rs`, `services/search_service.rs`, `tests/integration/embedding_cache.rs` |
| **T5** | OpenTelemetry OTLP HTTP trace export (`init_telemetry` / `TelemetryGuard`), Prometheus `/metrics` endpoint with optional `METRICS_AUTH_TOKEN` bearer auth, worker optional scrape server (`WORKER_METRICS_PORT`), and strictly low-cardinality API/DB/ingestion/AI/cache instrumentation | `crates/common-telemetry/src/lib.rs`, `apps/tenant-saas/src/{middleware,routes,handlers/metrics,main,bin/worker}.rs`, `tests/integration/telemetry.rs` |
| **T6** | Optional `observability` Docker Compose profile (`otel-collector`, `prometheus`, `grafana`), 12 baseline Prometheus alert rules, and 7 auto-provisioned Grafana dashboards | `infra/docker-compose.yml`, `infra/observability/otel-collector.yaml`, `infra/observability/prometheus/{prometheus.yml,alerts.yml}`, `infra/observability/grafana/**` |
| **T7** | True graceful shutdown for `tenant-saas-api`: `/health/ready` → `503 {"status":"draining"}`, readiness drain window, `axum::serve(...).with_graceful_shutdown(...)`, SSE grace cancellation (`message_end(shutdown)`), OTel flush, and clean DB pool close | `apps/tenant-saas/src/{app_state,handlers/health,services/rag_service,routes,main}.rs`, `tests/integration/graceful_shutdown.rs` |
| **T8** | Failure-injection integration suite (Redis/Postgres/S3 outages, provider `429`/timeout, crashed worker lease sweep recovery) and Task 14b adversarial promotion security suite | `tests/integration/failure_injection.rs`, `tests/security/promotion_adversarial.rs` |
| **T9** | Backup, restore, and disaster recovery runbook + live-verified automated restore drill covering all 15 migrations (`001`–`015`), `public` and Option B.1 dedicated schemas, RLS, privilege denials, and HNSW/GIN indexes | `docs/runbooks/backup-and-restore.md`, `scripts/backup-restore-drill.{ps1,sh}` |
| **T10** | Full Phase 7 `k6` load suite, measured hardening benchmark report, Audit API reference, and workspace verification | `tests/performance/rag_load.js`, `docs/benchmarks/phase7-hardening.md`, `docs/api/audit.md`, `multi_tenant_ai_saas_system_design.md` |
