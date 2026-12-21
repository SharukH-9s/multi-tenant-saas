# Category 5 — Real-World E2E Test Report: Multi-Tenant Security Isolation & Option B.1 Live Schema Promotion

**Executed:** 2026-12-21 19:22 UTC  
**Live Stack:** `tenant-saas-api` (`:8080` + `:8085` 4-conn pool stress), `tenant-saas-worker` (`:9091`), `promote-tenant` CLI (`db_owner`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO, Azure AI Foundry  
**Result:** **9 / 9 PASSED** (`0` failed)  
**Post-Run Topology:** Tenant A (`northstar`, `A1..A9`) promoted in dedicated schema with `0` rows in `public.document_chunks`; Tenant B (`helios`, `B1..B2`) on `public.document_chunks` (ready for Category 6 DR drill)  
**Post-Run Stack Health (`:8080 /health/dependencies`):** `200 OK`  
**Runner Script:** [`tests/real_e2e/runners/cat5_security_and_promotion.py`](../../../tests/real_e2e/runners/cat5_security_and_promotion.py)

---

## 1. Per-Test Pass/Fail Summary (`TS-09` & `TS-10`)

| TC ID | Scenario | Status | Latency | Actual Observed Result |
|---|---|---|---:|---|
| `TC-09.1` | Cross-tenant API attack matrix (17 routes -> identical 404 concealment) | **PASS** | 71.0 ms | 17/17 routes returned identical 404 NOT_FOUND envelope (ghost=404/NOT_FOUND) |
| `TC-09.2` | Dual-role multi-tenant user isolation (Dave: Owner in B, Viewer in A) | **PASS** | 810.4 ms | Tenant B (Owner): up=202, del=204, audit=200, usage=200; Tenant A (Viewer): up/del/usage/audit=403, search=200 (10 A-only hits), leaks=0, foreign_docs=0 |
| `TC-09.3` | Connection-pool reuse stress (DATABASE_MAX_CONNECTIONS=4, 100 concurrent reqs) | **PASS** | 4747.3 ms | 100/100 interleaved A/B requests (80 search + 12 docs + 8 RAG): 200_count=100, cross_tenant_leaks=0 |
| `TC-09.4` | Direct PostgreSQL RLS fail-closed check as app_runtime | **PASS** | 1353.5 ms | All 5 tenant tables + lexical_search_chunks() failed closed (0 rows / denied) with unset & bogus tenant GUC |
| `TC-10.1` | Live 5-phase Option B.1 promotion under active read/write traffic | **PASS** | 2713.3 ms | promote rc=0, --status rc=0, schema=tenant_b7145aae31c24f1fa5365f8856d07b97|false, bg_reads(search=4, rag=1, errs=0), cutover_doc=ready, audit_promoted=5 |
| `TC-10.2` | Post-promotion Search/RAG, dedicated EXPLAIN, cross-schema guard & A9.pdf ingestion | **PASS** | 6191.7 ms | A1_RAG=True, EXPLAIN_ded=True, cross_schema_fn=0, A9 chunks(ded=4, pub=0), A9_RAG=True (cits=2), B_shared_RAG=True |
| `TC-10.3` | Emergency --fence / --unfence write pause with live reads | **PASS** | 2284.4 ms | --fence rc=0 (status_rc=1, DELETE=503, Search=200); --unfence rc=0 (status_rc=0, DELETE=204) |
| `TC-10.4` | Zero-data-loss --rollback (reverse-syncs post-cutover A9 to public) | **PASS** | 2213.0 ms | --rollback rc=0, tenants=NULL|false, A9 public_chunks=4 (== dedicated 4), schema_preserved=t, A9_RAG=True, audit_rollback=5 |
| `TC-10.5` | Idempotent re-promote, Phase 5 --cleanup --dry-run & --reindex-public | **PASS** | 3821.9 ms | repromo=0, dry-run kept 87/87, cleanup+reindex: pub_A=0, ded_A=87, pub_B=9, A_RAG=True, B_search=True, audit_actions=12/12 |

---

## 2. Detailed Execution Evidence

### `TC-09.1` — Cross-tenant API attack matrix (17 routes -> identical 404 concealment) (`PASS`)

- Ghost nonexistent tenant baseline: HTTP 404 code=NOT_FOUND msg='The requested resource was not found.'
- Routes tested (17): GET /tenants/{B}, PATCH /tenants/{B}, GET /tenants/{B}/members, PATCH /tenants/{B}/members/{eve}, DELETE /tenants/{B}/members/{eve}, POST /tenants/{B}/invitations, GET /tenants/{B}/documents, POST /tenants/{B}/documents, GET /tenants/{B}/documents/{B1}, GET /tenants/{B}/documents/{B1}/status, POST /tenants/{B}/documents/{B1}/retry, DELETE /tenants/{B}/documents/{B1}, POST /tenants/{B}/search, POST /tenants/{B}/rag/ask, POST /tenants/{B}/rag/ask/stream, GET /tenants/{B}/usage, GET /tenants/{B}/audit-logs
- Envelope mismatches: NONE (0)

### `TC-09.2` — Dual-role multi-tenant user isolation (Dave: Owner in B, Viewer in A) (`PASS`)

- Dave in Tenant B (Owner): upload=202, delete=204, audit=200, usage=200
- Dave in Tenant A (Viewer): upload=403, delete=403, usage=403, audit=403
- Dave searching Tenant A for Helios-only secrets: HTTP 200, results=10, all_owned_by_tenant_A=True, B-only secret leaks=[]

### `TC-09.3` — Connection-pool reuse stress (DATABASE_MAX_CONNECTIONS=4, 100 concurrent reqs) (`PASS`)

- Temporary API instance on :8085 with DATABASE_MAX_CONNECTIONS=4, 12 concurrent worker threads
- Breakdown: 40 A-search + 40 B-search + 6 A-docs + 6 B-docs + 4 A-RAG + 4 B-RAG = 100 total
- HTTP 200 count: 100/100; non-200s: []
- Cross-tenant canary/marker leaks detected: ZERO (0)

### `TC-09.4` — Direct PostgreSQL RLS fail-closed check as app_runtime (`PASS`)

- public.documents: unset=0, bogus_uuid=0
- public.document_chunks: unset=0, bogus_uuid=0
- public.ingestion_jobs: unset=0, bogus_uuid=0
- public.usage_records: unset=0, bogus_uuid=0
- public.audit_logs: unset=0, bogus_uuid=0
- public.lexical_search_chunks(): unset=0, mismatched_guc=0

### `TC-10.1` — Live 5-phase Option B.1 promotion under active read/write traffic (`PASS`)

- promote-tenant rc=0; stdout: {"timestamp":"2026-12-21T19:22:42.565528Z","level":"WARN","fields":{"message":"valid dedicated index already exists, skipping","schema_name":"tenant_b7145aae31c24f1fa5365f8856d07b97","index_name":"document_chunks_embedding_hnsw_idx","kind":"HNSW"},"target":"tenant_saas::services::provision_service"} | {"timestamp":"2026-12-21T19:22:42.565565Z","level":"INFO","fields":{"message":"Phase 1c: running lock-free catch-up delta pass","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","schema_name":"tenant_b7145aae31c24f1fa5365f8856d07b97"},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:42.598217Z","level":"INFO","fields":{"message":"Phase 2 & 3: acquiring write fence for delta sync and cutover","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","schema_name":"tenant_b7145aae31c24f1fa5365f8856d07b97"},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:42.658980Z","level":"INFO","fields":{"message":"Phase 4: promotion verified ✓ (public.document_chunks preserved for observation window)","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","schema_name":"tenant_b7145aae31c24f1fa5365f8856d07b97","pre_copy_rows":0,"pre_copy_batches":1,"catchup_pruned":4,"catchup_inserted":0,"delta_pruned":0,"delta_inserted":0,"public_chunks":83,"dedicated_chunks":83,"phase0_ddl_ms":104,"phase1_pre_copy_ms":14,"phase1b_gin_ms":1,"phase1b_hnsw_ms":2,"phase1c_catchup_ms":32,"phase2_3_cutover_ms":58,"total_ms":221},"target":"tenant_saas::services::promotion_service"}
- promote-tenant --status rc=0; stdout: 
- tenants.dedicated_schema|promotion_fenced: tenant_b7145aae31c24f1fa5365f8856d07b97|false
- Background traffic during cutover: search_ok=4, rag_ok=1, errors=[], concurrent_upload_status=ready
- Dedicated schema indexes: ["document_chunks_embedding_hnsw_idx:true:CREATE INDEX document_chunks_embedding_hnsw_idx ON tenant_b7145aae31c24f1fa5365f8856d07b97.document_chunks USING hnsw (embedding vector_cosine_ops) WITH (m='24', ef_construction='128')", 'document_chunks_pkey:true:CREATE UNIQUE INDEX document_chunks_pkey ON tenant_b7145aae31c24f1fa5365f8856d07b97.document_chunks USING btree (id)', 'document_chunks_position_unique:true:CREATE UNIQUE INDEX document_chunks_position_unique ON tenant_b7145aae31c24f1fa5365f8856d07b97.document_chunks USING btree (tenant_id, document_id, chunk_index)', 'document_chunks_tsv_idx:true:CREATE INDEX document_chunks_tsv_idx ON tenant_b7145aae31c24f1fa5365f8856d07b97.document_chunks USING gin (tsv_content)']
- tenant.promoted audit metadata: {'chunk_count': 83, 'schema_name': 'tenant_b7145aae31c24f1fa5365f8856d07b97'}

### `TC-10.2` — Post-promotion Search/RAG, dedicated EXPLAIN, cross-schema guard & A9.pdf ingestion (`PASS`)

- A1 post-promotion RAG: ok=True
- Dedicated schema EXPLAIN: ->  Index Scan using document_chunks_position_unique on document_chunks document_chunks_1  (cost=0.14..50.75 rows=92 width=18) | Index Cond: (tenant_id = $0) | ->  Index Scan using document_chunks_embedding_hnsw_idx on document_chunks  (cost=372.69..441.84 rows=92 width=34)
- Cross-schema lexical_search_chunks(Tenant B -> tenant_b7145aae31c24f1fa5365f8856d07b97): 0 rows
- A9 (cbcdfbdb-0a7d-468c-94d0-3cc6e300c67a) chunk placement: dedicated=4, public=0
- A9 RAG answer: Northstar's Tier-0 PostgreSQL clusters have a Recovery Point Objective (RPO) target of fifteen (15) minutes and a Recovery Time Objective (RTO) target of forty-five (45) minutes for full database restoration and traffic cutover [S1]. All logical pg_dump archiv
- Tenant B shared-schema RAG: ok=True

### `TC-10.3` — Emergency --fence / --unfence write pause with live reads (`PASS`)

- --fence: rc=0, --status rc=1, DB promotion_fenced=t
- While fenced: DELETE /documents/{id} -> HTTP 503 (SERVICE_UNAVAILABLE); POST /search -> HTTP 200
- --unfence: rc=0, --status rc=0, DB promotion_fenced=f
- After unfence: DELETE /documents/{id} -> HTTP 204

### `TC-10.4` — Zero-data-loss --rollback (reverse-syncs post-cutover A9 to public) (`PASS`)

- promote-tenant --rollback rc=0; stdout: {"timestamp":"2026-12-21T19:22:53.371890Z","level":"INFO","fields":{"message":"rollback_promotion: starting zero-data-loss rollback to public","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97"},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:53.456549Z","level":"INFO","fields":{"message":"batched keyset copy progress","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","phase":"rollback pre-copy","batch":1,"scanned_rows":87,"inserted_rows":4},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:53.503409Z","level":"INFO","fields":{"message":"rollback_promotion: tenant reverted to public.document_chunks ✓","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","previous_schema":"Some(\"tenant_b7145aae31c24f1fa5365f8856d07b97\")","pre_copied_rows":4,"pruned_public_rows":0,"restored_rows":4,"duration_ms":131},"target":"tenant_saas::services::promotion_service"}
- tenants.dedicated_schema|promotion_fenced: NULL|false
- A9 post-cutover chunks reverse-synced to public.document_chunks: 4 (exact match to dedicated 4)
- Dedicated schema tenant_b7145aae31c24f1fa5365f8856d07b97 preserved (not dropped): t
- Post-rollback A9 RAG answer: Northstar's Tier-0 PostgreSQL clusters have a Recovery Point Objective (RPO) target of fifteen (15) minutes and a Recovery Time Objective (RTO) target of forty-five (45) minutes for full database restoration and traffic cutover [S1].   All 
- tenant.promotion_rolled_back audit events: 5

### `TC-10.5` — Idempotent re-promote, Phase 5 --cleanup --dry-run & --reindex-public (`PASS`)

- Re-promote rc=0; --cleanup --dry-run rc=0 (public_A unchanged: 87->87)
- --cleanup --reindex-public rc=0; stdout: {"timestamp":"2026-12-21T19:22:56.752879Z","level":"INFO","fields":{"message":"Phase 5 cleanup complete ✓","tenant_id":"b7145aae-31c2-4f1f-a536-5f8856d07b97","schema_name":"tenant_b7145aae31c24f1fa5365f8856d07b97","deleted_rows":87,"batches":1,"remaining_public_rows":0,"duration_ms":178},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:56.752997Z","level":"INFO","fields":{"message":"reclaim_public_index: running REINDEX INDEX CONCURRENTLY public.document_chunks_embedding_hnsw_idx"},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:56.885732Z","level":"INFO","fields":{"message":"reclaim_public_index: running VACUUM public.document_chunks","reindex_ms":132},"target":"tenant_saas::services::promotion_service"} | {"timestamp":"2026-12-21T19:22:56.970545Z","level":"INFO","fields":{"message":"reclaim_public_index: complete ✓","reindex_ms":132,"vacuum_ms":84,"total_ms":217},"target":"tenant_saas::services::promotion_service"}
- Post-cleanup counts: public_A=0, dedicated_A=87, public_B=9 (unchanged from 9)
- Final --status rc=0; Tenant A dedicated RAG ok=True; Tenant B shared search ok=True
- All 12/12 Tenant A audit_logs actions now verified live: ['document.deleted', 'document.retried', 'document.uploaded', 'member.invited', 'member.joined', 'member.removed', 'member.role_changed', 'quota.exceeded', 'tenant.created', 'tenant.promoted', 'tenant.promotion_rolled_back', 'tenant.updated']
