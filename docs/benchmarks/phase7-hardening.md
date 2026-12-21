# Phase 7 Production Hardening Benchmark & Verification Report

> These are single-host local baseline numbers measured with the offline fake embedder and fake LLM so latency reflects pure platform overhead (Axum middleware, JWT + `tenant_resolver` RLS, Redis rate-limiting, query embedding cache, quota aggregates, pgvector + FTS hybrid retrieval, SSE framing, and append-only `usage_records` / `audit_logs` persistence). Per `multi_tenant_ai_saas_system_design.md` §19.5, these are measured baselines, not production guarantees.

---

## 1. Environment & Dataset

| Field | Value |
|---|---|
| Date | 2026-12-15 |
| Binary | `target/release/tenant-saas-api.exe` (Rust `1.99.1`, `--release`) |
| OS | Windows x86_64 |
| PostgreSQL | `pgvector/pgvector:0.8.0-pg16` (Docker Compose, `DATABASE_MAX_CONNECTIONS=30`) |
| Redis | `redis:7-alpine` (Docker Compose, AOF enabled) |
| Object Storage | `pgsty/silo` (MinIO-compatible S3 API, private bucket `tenant-documents`) |
| AI Providers | `EMBEDDING_PROVIDER=fake`, `LLM_PROVIDER=fake` (`CACHE_EMBEDDING_ENABLED=true`) |
| Load Generator | `k6` running `tests/performance/rag_load.js` (`32` max VUs, `20s` steady state) |
| Seeded Corpus | Primary Enterprise tenant: `5` ready documents (`10` chunks with 1536-d vectors & FTS); Secondary Free tenant (`RL_TENANT_ID`): `60` search RPM cap |
| Summary Export | `tests/performance/phase7-summary.json` |

---

## 2. `k6` Multi-Scenario Load Results (`tests/performance/rag_load.js`)

- **Total HTTP requests:** `29,801` (`1,479.2 req/s` aggregate across 32 concurrent VUs)
- **k6 assertions passed:** `36,589 / 36,589` (**100.00%**)
- **Unexpected error rate (excluding expected `429` burst probe):** **0.00%** (`0 / 26,446`)
- **All 7 k6 SLO thresholds:** **PASS**

| Workload / Metric | VUs | Requests | Avg (ms) | P50 (ms) | P90 (ms) | P95 (ms) | P99 (ms) | Max (ms) | Threshold |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---|
| Health (`/health/ready`) | 10* | 5,591 | 2.39 | 1.95 | 3.90 | 3.90 | 6.30 | 68.05 | `p(95) < 50ms` ✅ |
| Tenant / Docs / Audit Reads | 10* | 16,770 | 10.95 | 10.28 | 14.62 | 16.14 | 24.31 | 81.76 | `p(95) < 200ms` ✅ |
| Hybrid Search (`POST /search`) | 10 | 3,055 | 66.88 | 64.82 | 75.21 | 84.88 | 110.56 | 148.90 | `p(95) < 300ms` ✅ |
| RAG Ask (`POST /rag/ask`, grounded) | 6† | 447 | 135.64 | 124.39 | 172.33 | 194.77 | 253.65 | 281.87 | `p(95) < 400ms` ✅ |
| RAG SSE Stream (`POST /rag/ask/stream`, grounded) | 6† | 446 | 133.26 | 123.65 | 170.06 | 176.78 | 230.05 | 253.75 | `p(95) < 400ms` ✅ |
| Multipart Upload (`POST /documents`, S3 + quota + audit) | 2 | 138 | 191.13 | 182.65 | 266.30 | 298.64 | 389.16 | 411.78 | `p(95) < 500ms` ✅ |
| **All HTTP requests (aggregate)** | **32** | **29,801** | **19.28** | **9.76** | **63.17** | **71.94** | **148.82** | **411.78** | — |

*\* `health_and_reads` (10 VUs) loops across `/health/ready`, `GET /tenants/{id}`, `GET /documents`, and `GET /audit-logs` (`5,590` each).*  
*† `rag_ask_and_sse` (6 VUs) alternates between `/rag/ask` and `/rag/ask/stream`.*

---

## 3. Hardening Signals Observed on Live `/metrics` Post-Run

Immediately after the 20 s load run, scraping `GET /metrics` confirmed exact agreement between k6 client counts and low-cardinality Prometheus instrumentation:

| Prometheus Metric | Observed Value | Significance |
|---|---:|---|
| `rate_limit_rejections_total{class="search",outcome="redis"}` | `3,355` | Exact 1:1 match with k6 `p7_rate_limit_429_hits = 3,355`; Free burst tenant throttled cleanly while Enterprise tenant stayed at `0.00%` error rate |
| `embedding_cache_requests_total{result="hit"}` | `3,941` | **99.82% cache hit rate** (`3,941` hits / `7` misses across `3,055` searches + `893` RAG calls), reducing embedding tokens to `6` |
| `ai_llm_requests_total{operation="rag_ask",outcome="succeeded"}` | `447` | 100% grounded RAG completions |
| `ai_llm_requests_total{operation="rag_stream",outcome="succeeded"}` | `446` | 100% grounded SSE streams (`ai_llm_ttft_seconds_count = 446`) |
| `ai_tokens_total{direction="input" / "output"}` | `208,596` / `12,502` | Full token accounting persisted to `usage_records` and exported without tenant-ID labels |
| `db_pool_connections_idle` / `db_pool_connections_size` | `30` / `30` | Zero leaked database connections under 32-VU mixed read/write/stream concurrency |

---

## 4. Additional Hardening Verification Artifacts

| Check | Command | Result |
|---|---|---|
| Prometheus alert & config syntax | `promtool check rules alerts.yml` & `promtool check config prometheus.yml` (`prom/prometheus:v3.2.1`) | **PASS** (`12` alert rules valid, scrape config valid) |
| Observability Compose profile | `docker compose -f infra/docker-compose.yml --profile observability config --quiet` | **PASS** (default profile stays 4 core services; `--profile observability` adds `otel-collector`, `prometheus`, `grafana`) |
| Backup & Restore Drill | `scripts/backup-restore-drill.ps1` | **PASS** (`pg_dump` 227 ms / 88.9 KiB, `pg_restore` 10.9 s, 7/7 post-restore assertions across `public` + Option B.1 `tenant_drill_b`) |
| Graceful API Shutdown | `cargo test --test integration graceful_shutdown` | **PASS** (`/health/ready` → `503 draining`, in-flight `/rag/ask` drained `200`, hanging SSE closed with `message_end(shutdown)`, DB pool closed) |
| Failure Injection & Adversarial Security | `cargo test --test integration failure_injection` + `cargo test --test security` | **PASS** (5/5 failure injection, 62/62 security including `cross_tenant_audit` & Task 14b `promotion_adversarial`) |
