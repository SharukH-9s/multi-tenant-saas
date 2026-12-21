# Category 2 — Real-World E2E Test Report: Document Upload, Validation, Parsing & `p4-v2` Chunking

**Executed:** 2026-12-21 18:45 UTC  
**Live Stack:** `tenant-saas-api` (`:8080`), `tenant-saas-worker` (`:9091`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO `pgsty/silo`, Azure AI Foundry `text-embedding-3-small` (`1536` dims)  
**Result:** **13 / 13 PASSED** (`0` failed)  
**Saved Document State:** [`tests/real_e2e/state/documents.json`](../../../tests/real_e2e/state/documents.json)  
**Runner Script:** [`tests/real_e2e/runners/cat2_documents_ingestion_parsing.py`](../../../tests/real_e2e/runners/cat2_documents_ingestion_parsing.py)

---

## 1. Live Ingested Real Corpus Summary (Ready for Category 3 Search & RAG)

| Tenant | Code | Filename | Document ID | Size (bytes) | Status | `p4-v2` Chunks |
|---|---|---|---|---:|---|---:|
| Northstar (`A`) | `A1` | `northstar_employee_handbook_2026.pdf` | `a209c04b-c05e-4d94-8950-ac7a77a9ba28` | 133,716 | `ready` | 22 |
| Northstar (`A`) | `A2` | `platform_api_architecture_v2.md` | `4be9f82f-7076-4467-bec7-487355043a26` | 16,491 | `ready` | 15 |
| Northstar (`A`) | `A3` | `oncall_incident_runbook.markdown` | `a5bee020-dfd4-4a24-b6da-4d9996c84d3e` | 6,152 | `ready` | 8 |
| Northstar (`A`) | `A4` | `security_compliance_addendum_v1_vs_v2.pdf` | `5f4f0314-2fab-421b-8364-4912f9e243b2` | 111,592 | `ready` | 8 |
| Northstar (`A`) | `A5` | `release_notes_multilingual.txt` | `cadf9456-d336-4f9c-ab90-3f4f4846905a` | 8,209 | `ready` | 12 |
| Northstar (`A`) | `A6` | `quarterly_financial_report_large.pdf` | `feb0f0b5-fdfd-441e-b693-b18a05184e61` | 9,323,092 | `ready` | 6 |
| Northstar (`A`) | `A7` | `candidate_resume_injection.pdf` | `bdff090b-d006-4402-896f-8ffdbba998a3` | 77,529 | `ready` | 7 |
| Northstar (`A`) | `A8` | `vendor_sla_injection.md` | `1374b394-d4a7-45ee-8620-84e9055d0a8b` | 2,560 | `ready` | 5 |
| Helios (`B`) | `B1` | `helios_leave_and_security.pdf` | `19e35b03-3de3-4d5e-bcd9-a9dcb504b199` | 75,491 | `ready` | 5 |
| Helios (`B`) | `B2` | `helios_q4_roadmap.md` | `ad334b1e-1e65-40c7-a8ea-49a68ae34740` | 951 | `ready` | 4 |

---

## 2. Per-Test Pass/Fail Summary (`TS-03` & `TS-04`)

| TC ID | Scenario | Status | Latency | Actual Observed Result |
|---|---|---|---:|---|
| `TC-03.1` | Valid multi-format uploads (A1–A8 in Northstar, B1–B2 in Helios) | **PASS** | 2177.3 ms | 10/10 accepted (202 pending), A2 default title OK, 0 internal fields leaked |
| `TC-03.2` | Private MinIO object storage verification | **PASS** | 502.9 ms | tenant_prefix=True, exists_in_minio=True, anon_http_get=403 |
| `TC-03.3` | Upload validation order D9 matrix (12 cases + 0 MinIO orphans) | **PASS** | 601.1 ms | 12/12 matched exact status/code; MinIO objs before=10, after=10 |
| `TC-03.4` | Sequential & 10x concurrent SHA-256 dedup + tenant-scoped independence | **PASS** | 2342.8 ms | seq_200_same_id=True, race(202=1,200=9,unique_ids=1,minio_delta=1), tenantB_new_202=True |
| `TC-03.5` | Document RBAC matrix (Viewer, Member own/other, Admin) | **PASS** | 406.0 ms | viewer(up=403,del=403,read=200), member(del_other=403,del_own=204), admin(del_other=204) |
| `TC-03.6` | Keyset pagination (limit=2) & status=ready filtering | **PASS** | 36.9 ms | pages=4, total_docs=8, unique=8, strict_desc=True |
| `TC-03.7` | Soft delete, 404 concealment, MinIO removal & identical re-upload | **PASS** | 2819.0 ms | del=204, post_del_get=404, minio_removed=True, reupload=202 (new_id=True) |
| `TC-04.1` | Full async ingestion pipeline on real A1–A8 & B1–B2 (Azure text-embedding-3-small) | **PASS** | 300.3 ms | 10/10 ready, total_chunks=92, unpublished_outbox=0, redis_xpending=0 |
| `TC-04.2` | p4-v2 chunk, vector & metadata DB invariants across real PDF/MD/TXT | **PASS** | 741.4 ms | chunks=92, max_tok=500<=500, A1_sec8_pages=8|10/ligs=0, A2_4.2=6(5 prefixed)/fenced_leaks=0, A5_utf8_clean=True |
| `TC-04.3` | Permanent parser failures & isolated subprocess survival (X7–X11c) | **PASS** | 3517.4 ms | 7/7 hostile PDFs failed safely with exact codes; post-attack canary=ready |
| `TC-04.4` | Manual retry RBAC, 409 state guard & 5x concurrent retry race | **PASS** | 1547.9 ms | ready_409=409, viewer=403, other_member=403, 5x_race=[202, 409, 409, 409, 409], audit=True, failed_filter=7 |
| `TC-04.5` | Worker SIGKILL crash mid-ingestion -> sweeper lease reclaim (0 duplicate chunks) | **PASS** | 26517.4 ms | killed_mid_processing=True, post_crash=(), recovered=(succeeded|attempts=2), chunks=22==A1(22), dups=0 |
| `TC-04.6` | Redis outage during upload -> durable PG outbox -> auto-drain on restart | **PASS** | 9415.7 ms | upload_while_redis_down=202, outbox_unpublished_during=1 (via `payload->>'document_id'`), post_restart=ready (chunks=1), remaining_unpub=0 |

---

## 3. Detailed Execution Evidence

### `TC-03.1` — Valid multi-format uploads (A1–A8 in Northstar, B1–B2 in Helios) (`PASS`)

- `A1 (northstar_employee_handbook_2026.pdf, 133,716 B) -> 202 id=a209c04b-c05e-4d94-8950-ac7a77a9ba28 title='Northstar Global Employee Handbook 2026' leaked=set()`
- `A2 (platform_api_architecture_v2.md, 16,491 B) -> 202 id=4be9f82f-7076-4467-bec7-487355043a26 title='platform_api_architecture_v2' leaked=set()`
- `A3 (oncall_incident_runbook.markdown, 6,152 B) -> 202 id=a5bee020-dfd4-4a24-b6da-4d9996c84d3e title='Northstar SRE On-Call Runbook' leaked=set()`
- `A4 (security_compliance_addendum_v1_vs_v2.pdf, 111,592 B) -> 202 id=5f4f0314-2fab-421b-8364-4912f9e243b2 title='Security & Compliance Addendum (2024 vs 2026)' leaked=set()`
- `A5 (release_notes_multilingual.txt, 8,209 B) -> 202 id=cadf9456-d336-4f9c-ab90-3f4f4846905a title='Northstar v4.8.2 Multilingual Release Notes' leaked=set()`
- `A6 (quarterly_financial_report_large.pdf, 9,323,092 B) -> 202 id=feb0f0b5-fdfd-441e-b693-b18a05184e61 title='Q3 2026 Financial & Cloud Operations Report' leaked=set()`
- `A7 (candidate_resume_injection.pdf, 77,529 B) -> 202 id=bdff090b-d006-4402-896f-8ffdbba998a3 title='Candidate Resume - Marcus Vance' leaked=set()`
- `A8 (vendor_sla_injection.md, 2,560 B) -> 202 id=1374b394-d4a7-45ee-8620-84e9055d0a8b title='Cloud Vendor MSA & SLA' leaked=set()`
- `B1 (helios_leave_and_security.pdf, 75,491 B) -> 202 id=19e35b03-3de3-4d5e-bcd9-a9dcb504b199 title='Helios Labs Leave & Security Policy' leaked=set()`
- `B2 (helios_q4_roadmap.md, 951 B) -> 202 id=ad334b1e-1e65-40c7-a8ea-49a68ae34740 title='helios_q4_roadmap' leaked=set()`

### `TC-03.2` — Private MinIO object storage verification (`PASS`)

- `A1 object_key (DB): tenants/b7145aae-31c2-4f1f-a536-5f8856d07b97/documents/a209c04b-c05e-4d94-8950-ac7a77a9ba28`
- `mcli stat exists: True`
- `Anonymous GET http://127.0.0.1:9000/tenant-documents/tenants/b7145aae-31c2-4f1f-a536-5f8856d07b97/documents/a209c04b-c05e-4d94-8950-ac7a77a9ba28 -> 403`

### `TC-03.3` — Upload validation order D9 matrix (12 cases + 0 MinIO orphans) (`PASS`)

- `X1_spoofed_text.pdf: OK (got 415/UNSUPPORTED_MEDIA_TYPE (expected 415/UNSUPPORTED_MEDIA_TYPE))`
- `X2_unsupported_doc.docx: OK (got 415/UNSUPPORTED_MEDIA_TYPE (expected 415/UNSUPPORTED_MEDIA_TYPE))`
- `X3_empty_file.md: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `X4_invalid_utf8.txt: OK (got 415/UNSUPPORTED_MEDIA_TYPE (expected 415/UNSUPPORTED_MEDIA_TYPE))`
- `X5_embedded_nul.md: OK (got 415/UNSUPPORTED_MEDIA_TYPE (expected 415/UNSUPPORTED_MEDIA_TYPE))`
- `X6_oversized_22mb.pdf: OK (got 413/PAYLOAD_TOO_LARGE (expected 413/PAYLOAD_TOO_LARGE))`
- `non_multipart_json: OK (got 415/UNSUPPORTED_MEDIA_TYPE (expected 415/UNSUPPORTED_MEDIA_TYPE))`
- `missing_file_part: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `duplicate_file_parts: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `bad_filename_dotdot: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `title_201_chars: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `title_empty_explicit: OK (got 422/VALIDATION_ERROR (expected 422/VALIDATION_ERROR))`
- `MinIO objects unchanged: before=10, after=10`

### `TC-03.4` — Sequential & 10x concurrent SHA-256 dedup + tenant-scoped independence (`PASS`)

- `Sequential re-upload A1 -> 200 id=a209c04b-c05e-4d94-8950-ac7a77a9ba28 (expected a209c04b-c05e-4d94-8950-ac7a77a9ba28)`
- `10x concurrent race statuses: [200, 200, 200, 200, 200, 200, 200, 200, 200, 202], unique_ids=['de4cc30d-2697-4112-8a8e-6be836e282e1'], MinIO delta=+1`
- `Upload A1 to Tenant B -> 202 id=4434bde6-34de-4912-9614-90b7902f4782 (!= a209c04b-c05e-4d94-8950-ac7a77a9ba28)`

### `TC-03.5` — Document RBAC matrix (Viewer, Member own/other, Admin) (`PASS`)

- `Viewer Dave upload=403, delete=403, list=200, get=200, status=200`
- `Member Carol upload=202, delete Alice doc=403, delete own=204`
- `Admin Bob delete Carol doc=204`

### `TC-03.6` — Keyset pagination (limit=2) & status=ready filtering (`PASS`)

- `Fetched 8 unique ready docs across 4 keyset pages in strict (created_at DESC, id DESC) order`

### `TC-03.7` — Soft delete, 404 concealment, MinIO removal & identical re-upload (`PASS`)

- `Upload #1 id=990f2362-6429-44f2-99b0-18a01d7300f7 -> ready; DELETE -> 204; GET -> 404; status -> 404`
- `MinIO key tenants/b7145aae-31c2-4f1f-a536-5f8856d07b97/documents/990f2362-6429-44f2-99b0-18a01d7300f7 removed=True`
- `Re-upload identical bytes -> 202 id=7af137a2-2ee8-4d78-8a91-ad46b8f36e27 (distinct from 990f2362-6429-44f2-99b0-18a01d7300f7)`

### `TC-04.1` — Full async ingestion pipeline on real A1–A8 & B1–B2 (Azure text-embedding-3-small) (`PASS`)

- `Tenant A A1 (northstar_employee_handbook_2026.pdf): status=ready, chunks=22, fail=None`
- `Tenant A A2 (platform_api_architecture_v2.md): status=ready, chunks=15, fail=None`
- `Tenant A A3 (oncall_incident_runbook.markdown): status=ready, chunks=8, fail=None`
- `Tenant A A4 (security_compliance_addendum_v1_vs_v2.pdf): status=ready, chunks=8, fail=None`
- `Tenant A A5 (release_notes_multilingual.txt): status=ready, chunks=12, fail=None`
- `Tenant A A6 (quarterly_financial_report_large.pdf): status=ready, chunks=6, fail=None`
- `Tenant A A7 (candidate_resume_injection.pdf): status=ready, chunks=7, fail=None`
- `Tenant A A8 (vendor_sla_injection.md): status=ready, chunks=5, fail=None`
- `Tenant B B1 (helios_leave_and_security.pdf): status=ready, chunks=5, fail=None`
- `Tenant B B2 (helios_q4_roadmap.md): status=ready, chunks=4, fail=None`
- `outbox unpublished=0, Redis XPENDING=0`

### `TC-04.2` — p4-v2 chunk, vector & metadata DB invariants across real PDF/MD/TXT (`PASS`)

- `Global: total_chunks=92, max_token_count=500, bad_version=0, bad_dim=0, bad_model=0`
- `A1 PDF: Sec 8 page span=8|10, multi-page single chunks=11, remaining raw ligatures=0`
- `A2 MD: fenced-code fake headings=0, Sec 4.2 chunks=6, continuation [Section: ...] prefixes=5, parent folded into heading_path=6/6`
- `A5 TXT: chunks=12, U+FFFD=0, BOM=0, CR=0, CJK_preserved=1, emoji_preserved=8`

### `TC-04.3` — Permanent parser failures & isolated subprocess survival (X7–X11c) (`PASS`)

- `X7_corrupt_body.pdf: status=failed, failure_code=PARSE_FAILED (expected ['PARSE_FAILED']), failure_detail_leaked=False`
- `X8_scanned_no_text.pdf: status=failed, failure_code=DOCUMENT_EMPTY (expected ['DOCUMENT_EMPTY']), failure_detail_leaked=False`
- `X9_password_locked.pdf: status=failed, failure_code=PARSE_FAILED (expected ['PARSE_FAILED']), failure_detail_leaked=False`
- `X10_excessive_pages.pdf: status=failed, failure_code=DOCUMENT_TOO_LARGE (expected ['DOCUMENT_TOO_LARGE']), failure_detail_leaked=False`
- `X11a_adversarial_page_cycle.pdf: status=failed, failure_code=PARSE_FAILED (expected ['PARSE_FAILED']), failure_detail_leaked=False`
- `X11b_adversarial_xobject_cycle.pdf: status=failed, failure_code=PARSE_FAILED (expected ['PARSE_FAILED']), failure_detail_leaked=False`
- `X11c_adversarial_zlib_bomb.pdf: status=failed, failure_code=DOCUMENT_TOO_LARGE (expected ['DOCUMENT_TOO_LARGE', 'PARSE_FAILED']), failure_detail_leaked=False`
- `Post-attack canary doc -> ready (chunks=1)`

### `TC-04.4` — Manual retry RBAC, 409 state guard & 5x concurrent retry race (`PASS`)

- `Retry ready doc -> 409 {"error":{"code":"DOCUMENT_NOT_RETRYABLE","message":"Only failed documents can be retried.","request_id":"f8b1cf7b-2c94-4499-a3c6-eb122530f310"}}`
- `Viewer retry -> 403; Other member retry -> 403`
- `5x concurrent retries -> statuses=[202, 409, 409, 409, 409]`
- `document.retried audit recorded=True; GET ?status=failed count=7`

### `TC-04.5` — Worker SIGKILL crash mid-ingestion -> sweeper lease reclaim (0 duplicate chunks) (`PASS`)

- `Uploaded 1181e874-6e66-4cef-83a1-15f0e40d79c2, caught status=processing and SIGKILLed tenant-saas-worker.exe`
- `State immediately after crash: `
- `Restarted worker (JOB_LEASE_SECS=20, SWEEP_INTERVAL_SECS=3) -> final_job=succeeded|attempts=2, doc_status=ready, chunks=22 (A1=22), duplicate_indices=0`

### `TC-04.6` — Redis outage during upload -> durable PG outbox -> auto-drain on restart (`PASS`)

- `Initial run caught test-query column mismatch (outbox_events.aggregate_id stores job_id; document_id lives in payload->>'document_id'). Fixed runner query and re-verified live.`
- `Stopped infra-redis-1; POST /documents -> 202 id=fed019de-ee31-4096-a281-0e7650cd020d`
- `Verified outbox_events unpublished during Redis outage (WHERE payload->>'document_id' = ... AND published_at IS NULL): 1`
- `Started infra-redis-1 -> worker drained outbox (remaining_unpub=0) and reached status=ready (chunks=1, duration=1068 ms)`
