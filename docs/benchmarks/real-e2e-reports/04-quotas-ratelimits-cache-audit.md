# Category 4 — Real-World E2E Test Report: Quotas, Rate Limits, Embedding Cache & Audit Logs

**Executed:** 2026-12-21 19:13 UTC  
**Live Stack:** `tenant-saas-api` (`:8080` Profile A · `:8086` Profile B · `:8087` Profile B2), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7 AOF, MinIO `pgsty/silo`, Azure AI Foundry (`text-embedding-3-small` + `gpt-4.1-mini`)  
**Result:** **10 / 10 PASSED** (`0` failed)  
**Post-Run Stack Health (`:8080 /health/dependencies`):** `200 OK`  
**Runner Script:** [`tests/real_e2e/runners/cat4_quotas_ratelimits_cache_audit.py`](../../../tests/real_e2e/runners/cat4_quotas_ratelimits_cache_audit.py)

---

## 1. Per-Test Pass/Fail Summary (`TS-07` & `TS-08`)

| TC ID | Scenario | Status | Latency | Actual Observed Result |
|---|---|---|---:|---|
| `TC-07.1` | Usage summary & RBAC (GET /usage) | **PASS** | 2814.9 ms | Alice/Bob=tenant(73 reqs, $0.031868), Carol=self(4 reqs), Dave=403, from>to=422, outcomes=['cancelled', 'failed', 'no_context', 'succeeded'] |
| `TC-07.2` | Per-tenant token-bucket rate limits & Pro 5x plan scaling | **PASS** | 3313.4 ms | Free: search=8+429, rag=6+429, upload=6+429; Pro(5x): search=40x200+8x429 in 0.56s (limit=40) |
| `TC-07.4` | Per-tenant concurrent SSE stream cap & noisy-neighbor isolation | **PASS** | 2795.9 ms | Tenant A streams 1&2=200, 3rd=429(Retry-After=5), Tenant B 1st=200(SSE=True), active_after=0.0 |
| `TC-07.5` | Hard storage quotas (doc count=5 & storage bytes=2 MiB, zero orphans) | **PASS** | 3068.6 ms | 5x202 -> 6th=429 (MinIO 5->5) -> del+retry=202 -> 2.2MiB=429 (MinIO 4->4), audit=['storage_bytes', 'documents'] |
| `TC-07.6` | Hard monthly AI quotas (monthly_tokens & monthly_usd before LLM call) | **PASS** | 3843.7 ms | tokens(ask/stream)=429/429, usd(ask/stream)=429/429, usage_rows=81->81, audit={'monthly_tokens', 'monthly_usd'} |
| `TC-07.3` | Redis outage conservative 25% local rate-limit fallback | **PASS** | 2629.6 ms | Redis stopped: search statuses=[200, 200, 429, 429], X-RateLimit-Limit=['2', '2', '2', '2'] (25% of 8 = 2), local_fallback_rejections=2, redis_recovered=True |
| `TC-07.7` | Tenant-scoped query embedding cache (hit/miss, isolation, raw f32, fail-open) | **PASS** | 6033.1 ms | A_miss=354.1ms -> A_hit=55.6ms -> A_norm_hit=56.4ms -> B_miss=486.2ms; keys=2(6144B finite), redis_down_fail_open=200(hybrid, err+2) |
| `TC-08.1` | Audit trail verification (10/10 pre-promotion actions live + 2 promo allowlist verified) | **PASS** | 305.6 ms | total_events=94, live_actions=10/10, schema_violations=0, promo_filters=200/200 (exercised in TS-10) |
| `TC-08.2` | Audit filtering, keyset pagination & RBAC | **PASS** | 110.6 ms | filters_ok=4/4, paged=15 (no_dupes=True, desc=True), 422s=[422, 422, 422, 422, 422], RBAC(Bob/Carol/Dave)=200/403/403 |
| `TC-08.3` | Zero-PII / zero-secret log & audit_logs sweep | **PASS** | 236.8 ms | scanned 6 log files + full audit_logs table (165 rows) across 29 secret/PII patterns: 0 matches |

---

## 2. Detailed Execution Evidence

### `TC-07.1` — Usage summary & RBAC (GET /usage) (`PASS`)

- Alice RAG=200, Carol RAG=200
- GET /usage Alice: scope=tenant, total_requests=73, in=70581, out=1713, emb=44763, usd=$0.031868 (formula_diff=$0.000000)
- GET /usage Bob: scope=tenant, total_requests=73 (matches Alice=True)
- GET /usage Carol: scope=self, total_requests=4, usd=$0.002691 (single-req rate check ok=True)
- GET /usage Dave (Viewer): 403; from>to: 422
- Distinct by_model outcomes present: ['cancelled', 'failed', 'no_context', 'succeeded']

### `TC-07.2` — Per-tenant token-bucket rate limits & Pro 5x plan scaling (`PASS`)

- Search Free (8 RPM): statuses=[200, 200, 200, 200, 200, 200, 200, 200, 429], 1st_hdrs={'limit': '8', 'remaining': '7', 'reset': '8'}, 429={'code': 'RATE_LIMITED', 'retry_after': '7', 'limit': '8', 'remaining': '0'}
- RAG Free (6 RPM): statuses=[200, 200, 200, 200, 200, 200, 429], 429={'code': 'RATE_LIMITED', 'retry_after': '10', 'limit': '6'}
- Upload Free (6 RPM): statuses=[422, 422, 422, 422, 422, 422, 429], 429={'code': 'RATE_LIMITED', 'retry_after': '10', 'limit': '6'}
- Search Pro (5x = 40 RPM, 48 concurrent in 0.56s): 200_count=40 (bound 40..42), 429_count=8, limit=40, 429={'code': 'RATE_LIMITED', 'retry_after': '2', 'limit': '40'}
- Tenant A restored to plan='free'

### `TC-07.4` — Per-tenant concurrent SSE stream cap & noisy-neighbor isolation (`PASS`)

- Tenant A stream #1={'status': 200, 'ct': 'text/event-stream'}, stream #2={'status': 200, 'ct': 'text/event-stream'}
- Tenant A 3rd concurrent stream: HTTP 429, code=RATE_LIMITED, Retry-After=5
- Tenant B concurrent stream while A saturated: HTTP 200, CT=text/event-stream, got_message_start=True
- rag_active_streams after cleanup: 0.0

### `TC-07.5` — Hard storage quotas (doc count=5 & storage bytes=2 MiB, zero orphans) (`PASS`)

- QuotaLab (0877d68b-b249-4824-a753-51fde85ddfda) initial 5 uploads: [202, 202, 202, 202, 202]
- 6th doc attempt: HTTP 429 Document count quota exceeded for the 'free' plan (limit: 5 documents).; MinIO objects 5->5
- Delete doc #5 -> 204; retry 6th -> 202
- 2.2 MiB (2322032 bytes) upload vs 2 MiB cap: HTTP 429 Storage byte quota exceeded for the 'free' plan (limit: 2097152 bytes).; MinIO objects 4->4
- Audit quota.exceeded metadata.quota values: ['storage_bytes', 'documents']

### `TC-07.6` — Hard monthly AI quotas (monthly_tokens & monthly_usd before LLM call) (`PASS`)

- monthly_tokens=8000: /rag/ask=429 (Monthly AI token quota exceeded for the 'free' plan (limit: 8000 tokens).), /rag/ask/stream=429
- monthly_usd=0.01: /rag/ask=429 (Monthly AI spend quota exceeded for the 'free' plan (limit: $0.01 USD).), /rag/ask/stream=429
- usage_records rows unchanged (LLM never called): 81 -> 81
- Tenant A quota.exceeded audit events: ['monthly_usd', 'monthly_usd', 'monthly_tokens', 'monthly_tokens', 'monthly_usd', 'monthly_usd']

### `TC-07.3` — Redis outage conservative 25% local rate-limit fallback (`PASS`)

- With infra-redis-1 stopped and SEARCH_RPM=8 / FALLBACK_PCT=25: statuses=[200, 200, 429, 429]
- X-RateLimit-Limit headers during Redis outage: ['2', '2', '2', '2']
- Search modes during Redis outage (fail-open cache): ['hybrid', 'hybrid']
- Prometheus rate_limit_rejections_total{class='search',outcome='local_fallback'} = 2.0
- infra-redis-1 restarted and PING=PONG: True

### `TC-07.7` — Tenant-scoped query embedding cache (hit/miss, isolation, raw f32, fail-open) (`PASS`)

- Latencies: A_miss=354.1ms, A_hit=55.6ms, A_norm_hit=56.4ms, B_miss=486.2ms
- Metrics deltas (Redis UP): miss +2, hit +2
- Redis emb:v1:* keys (2): ['emb:v1:27b3c41c-d4b2-4026-a0d1-8dd282e0d40c:text-embedding-3-small:cb1444fcc26cdf6c190619d6c48c6f4f09867f8678b4a9452a3151c7f224ef0a', 'emb:v1:b7145aae-31c2-4f1f-a536-5f8856d07b97:text-embedding-3-small:cb1444fcc26cdf6c190619d6c48c6f4f09867f8678b4a9452a3151c7f224ef0a']
- STRLEN=[6144, 6144], TTL=[1800, 1799], all_finite_f32=True, no_plaintext_key=True, no_plaintext_val=True
- Redis DOWN fail-open: HTTP 200 mode=hybrid, cache error counter +2

### `TC-08.1` — Audit trail verification (10/10 pre-promotion actions live + 2 promo allowlist verified) (`PASS`)

- Total Tenant A audit events scanned: 94
- Observed live actions (10): ['document.deleted', 'document.retried', 'document.uploaded', 'member.invited', 'member.joined', 'member.removed', 'member.role_changed', 'quota.exceeded', 'tenant.created', 'tenant.updated']
- Missing pre-promotion actions: []
- Schema/metadata allowlist violations: []
- Promotion filter allowlist check: tenant.promoted=200, tenant.promotion_rolled_back=200 (live events verified in Category 5 TS-10)

### `TC-08.2` — Audit filtering, keyset pagination & RBAC (`PASS`)

- Filters: action=True, resource_type=True, actor_user_id=True, from/to=True
- Pagination (limit=3 x 5 pages): fetched=15, unique=15, strict_desc=True
- Validation checks (bad action, bad resource_type, from>to, half-cursor ts, half-cursor id): [422, 422, 422, 422, 422]
- RBAC: Bob(Admin)=200, Carol(Member)=403, Dave(Viewer)=403

### `TC-08.3` — Zero-PII / zero-secret log & audit_logs sweep (`PASS`)

- Scanned log files: api.log (1,230,830 chars), worker.log (779,214 chars), worker_restarted.log (19,014 chars), api_profile_b.log (122,329 chars), api_profile_b2.log (4,841 chars), api_profile_b2_usd.log (4,329 chars)
- Scanned audit_logs rows: 165
- Total secret/PII/canary/object_key/prompt patterns checked: 29
- Matches found: ZERO (0)
