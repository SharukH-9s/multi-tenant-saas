# Category 6 — Real-World E2E Test Report: Observability, Chaos/Shutdown, DR & Load

**Executed:** 2026-12-21 19:43 UTC  
**Live Stack:** `tenant-saas-api` (`:8080`), `tenant-saas-worker` (`:9091`), Prometheus (`:9090`), Grafana (`:3000`, 7 dashboards), OTel Collector (`:4317/:4318`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO, Azure AI Foundry, `k6`  
**Result:** **7 / 7 PASSED** (`0` failed)  
**Post-Run Stack Health (`:8080 /health/dependencies`):** `200 OK`  
**Runner Script:** [`tests/real_e2e/runners/cat6_observability_chaos_dr_load.py`](../../../tests/real_e2e/runners/cat6_observability_chaos_dr_load.py)

---

## 1. Per-Test Pass/Fail Summary (`TS-11`, `TS-12` & `TS-13`)

| TC ID | Scenario | Status | Latency | Actual Observed Result |
|---|---|---|---:|---|
| `TC-11.1` | Low-cardinality Prometheus scrape & 12 alert rules check | **PASS** | 1097.0 ms | targets={'tenant-saas-api': 'up', 'tenant-saas-worker': 'up'}, rules=12/12 health=ok, high_cardinality_labels=0 |
| `TC-11.2` | 7 Grafana dashboards & live Prometheus data across all 7 domains | **PASS** | 24304.2 ms | dashboards=7/7 loaded (total_panels=24), live_prometheus_domains=7/7 |
| `TC-11.3` | Distributed OpenTelemetry OTLP trace export & correlation | **PASS** | 5040.1 ms | traces_exported=True, http_spans=40, upload_corr=True, sse_corr=True (tokens=47) |
| `TC-12.1` | Graceful API shutdown with active SSE stream (readiness drain -> clean exit 0) | **PASS** | 7315.3 ms | /health/ready=503({"status":"draining"}), /health/live=200, SSE(tokens=800, finish=length), exit_code=0 |
| `TC-12.2` | Dependency outage drills (MinIO down, PG down, LLM circuit breaker open & recovery) | **PASS** | 60230.5 ms | MinIO_down=503(docs 9->9), PG_down(ready=503, api=500, rec=200), LLM_CB(open=1.0, fast_fail=503/0_hits, rec=200/closed=0.0) |
| `TC-12.3` | Live Backup & Restore Drill (official script + live shared & Option B.1 dedicated DB) | **PASS** | 39468.3 ms | drill.ps1 rc=0, live pg_dump/pg_restore rc=0/0 (ded_A=87, pub_B=9), restored_API RAG(A=True, B=True) |
| `TC-13.1` | k6 Search (warm live cache) & Full-Platform RAG/SSE/Upload load verification | **PASS** | 36840.4 ms | search.js(10VUs/15s): 2457 reqs (163.2 rps, err=0.00%, P50=59.9ms, P95=66.7ms); rag_load.js(22VUs/15s): 12117 reqs (798.5 rps, err=0.00%, RAG_P95=203.6ms, SSE_P95=197.1ms) |

---

## 2. Detailed Execution Evidence

### `TC-11.1` — Low-cardinality Prometheus scrape & 12 alert rules check (`PASS`)

- API /metrics: HTTP 200 (13,055 bytes); Worker /metrics: HTTP 200 (2,881 bytes)
- Prometheus targets: {'tenant-saas-api': 'up', 'tenant-saas-worker': 'up'}
- Prometheus alert rules (12): ['EmbeddingProviderErrorRateElevated', 'LlmProviderErrorRateElevated', 'DependencyCircuitBreakerOpen', 'TenantQuotaRejectionsElevated', 'ApiHigh5xxRate', 'ApiHighP95Latency', 'HighRateLimitRejections', 'PostgresPoolSaturation', 'MissingDatabaseBackup', 'OutboxOldestEventLagHigh', 'OutboxBacklogGrowing', 'IngestionFailureRateElevated']; errors=[]
- High-cardinality label scan (('tenant_id=', 'user_id=', 'document_id=', 'request_id=', 'query=')): 0 matches

### `TC-11.2` — 7 Grafana dashboards & live Prometheus data across all 7 domains (`PASS`)

- Grafana dashboards & panel counts: {'tenant-saas-api-health': 4, 'tenant-saas-embeddings-cache': 4, 'tenant-saas-ingestion': 3, 'tenant-saas-postgres-pool': 3, 'tenant-saas-quotas': 3, 'tenant-saas-rag': 4, 'tenant-saas-redis-outbox': 3}
- Live Prometheus series values across all 7 dashboard domains: {'01_api_http': '54', '02_pg_pool': '8', '03_outbox_pending': '0', '04_ingestion': '13', '05_embed_cache': '15', '06_rag_tokens': '1315', '07_breakers': '8'}

### `TC-11.3` — Distributed OpenTelemetry OTLP trace export & correlation (`PASS`)

- OTLP endpoint: http://127.0.0.1:4318 (reqwest-blocking-client OTLP/HTTP export, zero BatchProcessor panics)
- Upload correlation ID 'otel-up-fda196e3' found in otel-collector: True
- SSE stream correlation ID 'otel-sse-fda196e3' found in otel-collector: True (streamed 47 tokens)
- Total OTel http_request trace/span entries received in otel-collector debug exporter: 40

### `TC-12.1` — Graceful API shutdown with active SSE stream (readiness drain -> clean exit 0) (`PASS`)

- During drain window: /health/ready -> HTTP 503 {"status":"draining"}
- During drain window: /health/live -> HTTP 200 {"status":"ok"}
- In-flight SSE stream outcome: {'status': 200, 'tokens': 800, 'finish_reason': 'length', 'error': None}
- Process exit code: 0; 'API graceful shutdown complete' in log: True

### `TC-12.2` — Dependency outage drills (MinIO down, PG down, LLM circuit breaker open & recovery) (`PASS`)

- (a) MinIO stopped: POST /documents -> HTTP 503 (SERVICE_UNAVAILABLE); live docs unchanged 9->9; recovered=True
- (b) PostgreSQL stopped: /health/ready -> HTTP 503, GET /documents -> HTTP 500; post-restart /health/dependencies -> HTTP 200
- (c) LLM upstream 500 x3 -> [503, 503, 503] (upstream_hits=6, circuit_breaker_open={dependency='llm'}=1.0); 4th call fast-failed HTTP 503 (upstream_hits still 6); after 30.5s cooldown -> HTTP 200, breaker=0.0

### `TC-12.3` — Live Backup & Restore Drill (official script + live shared & Option B.1 dedicated DB) (`PASS`)

- scripts/backup-restore-drill.ps1 exit=0; tail: lic + tenant_drill_b) | [PASS] Live hybrid (pgvector + FTS) queries verified on BOTH public and tenant_drill_b | === DRILL PASSED (dump=215ms, restore=9611ms, total=21831ms) === | [6/6] Cleaning up temporary drill databases and dump file...
- Live tenant_saas pg_dump rc=0, pg_restore --exit-on-error rc=0
- Restored DB chunk parity: dedicated Tenant A=87 (expected 87), shared Tenant B=9 (expected 9)
- Live API (:8082) against restored DB: Tenant A (A9 dedicated schema) RAG ok=True; Tenant B (B1 shared schema) RAG ok=True

### `TC-13.1` — k6 Search (warm live cache) & Full-Platform RAG/SSE/Upload load verification (`PASS`)

- Hardware & build: Windows 10, 12 logical CPUs, debug binary
- k6 search.js (warm Redis cache, Tenant A dedicated schema, 87 chunks, 10 VUs x 15s): rc=0, reqs=2457, rate=163.2 req/s, failed=0.00%, P50=59.89 ms, P95=66.66 ms, max=174.00 ms
- k6 rag_load.js (fake AI providers, 22 VUs x 15s across reads/search/RAG/SSE/upload): rc=0, reqs=12117, rate=798.5 req/s, unexpected_err=0.00%, search_P95=89.13 ms, rag_ask_P95=203.61 ms, rag_stream_P95=197.12 ms, upload_P95=305.03 ms
