# Category 7 Real-Life E2E Report — Sweeper, Storage Reconciler, `--internal-parse-pdf` & Admin Plan

- **Generated:** 2026-12-27T18:51:47.603944+00:00
- **Summary:** 10 passed, 0 failed (10 total)

| TC | Scenario | Status | Latency (ms) | Observed |
|---|---|---|---:|---|
| TC-14.1 | Sweeper expired-lease reclamation (requeued -> succeeded, 0 dup chunks) | PASS | 4142.3 | doc_status=ready, job=(succeeded|attempts=2), dup_chunks=0 |
| TC-14.2 | Sweeper max-attempts exhausted lease -> job & document marked failed | PASS | 2814.0 | doc_status=failed, job=(failed|attempts=5) |
| TC-14.3 | Sweeper deleted-document expired lease -> job cancelled | PASS | 2531.5 | job_status=cancelled |
| TC-15.1 | Storage reconciler Pass 1: orphan deleted + live-key safety guard preserved live object | PASS | 1417.6 | exit=0, orphan_exists=False, live_exists=True, orphan_rows=0 |
| TC-15.2 | Storage reconciler Pass 2: stuck deleting document finalized & MinIO object removed | PASS | 2150.1 | exit=0, minio_exists=False, db=(deleted|deleted_at=true) |
| TC-15.3 | Storage reconciler Pass 3 (--deep): aged unreferenced MinIO key deleted, live key kept | PASS | 3868.7 | exit=0, deep_orphan_exists=False, live_exists=True |
| TC-16.1 | Direct --internal-parse-pdf subprocess contract (valid PDF -> Ok, corrupt PDF -> Err) | PASS | 27.5 | valid_ok=True (sections=2), corrupt_err=True |
| TC-16.2 | End-to-end Docling-unavailable fallback -> --internal-parse-pdf -> ready & searchable | PASS | 6281.8 | status=ready, chunks=1, fallback_log=True, search_http=200 |
| TC-17.1 | Admin plan endpoint guardrails (401 auth, 400/422 validation, 404 missing/unconfigured) | PASS | 3589.3 | no_hdr=401, bad_hdr=401, bad_plan=422, extra=422, missing_tid=404, unconf=404 |
| TC-17.2 | Admin plan transitions (free -> pro -> enterprise -> free) + atomic audit_logs | PASS | 377.4 | transitions=['200:pro', '200:enterprise', '200:free'], audit_logs(platform_admin tenant.updated)=3 |
