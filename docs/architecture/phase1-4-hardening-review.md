# Phases 1–4 Hardening Implementation Review & Production Readiness Assessment

> **Plan Reference:** `phase1_4_audit_and_upgrade_plan.md` (Bite 1 + Bite 2 implemented; Bite 3 recorded in [phase1-4-p2-future-improvements.md](./phase1-4-p2-future-improvements.md))  
> **Migration:** `apps/tenant-saas/migrations/016_harden_phase1_to_4.sql`  
> **Date:** 2026-12-18

---

## 1. Why the Total LOC Exceeded Initial Estimates

A naive `git diff --stat` on the repository shows `116 files changed, +11,867 / -3,098`, which looks much larger than the Phases 1–4 plan for two reasons:

1. **Prior uncommitted Phase 5–7 diffs in the working tree:** Files such as `promotion_service.rs`, `provision_service.rs`, `search_repo.rs`, `rag_service.rs`, `rate_limiter.rs`, `common-config/src/lib.rs`, `bench_search.rs`, `bench_promotion.rs`, and `docs/benchmarks/phase5-search.md` already had uncommitted changes before this hardening work began.
2. **Tests, SQL, and documentation account for ~half of the Phases 1–4 additions:** Over ~1,300 lines of new unit, integration, and security tests, plus the 289-line migration (`016_harden_phase1_to_4.sql`), Bite 3 backlog doc, runbooks, ADRs, and CI checks.

---

## 2. What Needed More Work Than Anticipated

### 2.1 Self-Re-Exec PDF Isolation & `lopdf` Pre-Flight Guards (Task 8)
- **Files:** `apps/tenant-saas/src/ingestion/parser.rs`, `apps/tenant-saas/src/ingestion/normalize.rs`, `apps/tenant-saas/src/bin/worker.rs`, `apps/tenant-saas/src/services/ingestion_service.rs`
- **Plan expectation:** ~70 lines for `--internal-parse-pdf` plus basic `lopdf` caps.
- **Actual complexity:**
  - `lopdf 0.34.0` and `pdf-extract 0.7.12` have no built-in decompression caps, page-tree cycle guards, or `/XObject` `/Do` recursion limits. Safe pre-flighting required writing `preflight_pdf_streams` (bounded `ZlibDecoder` stream read), `validate_pages_node` (`/Kids` cycle & early page count), `validate_parent_chain` (`/Parent` cycle), `ensure_inherited_mediabox`, and `check_xobject_do_graph` (Form XObject cycle + DAG visit limit).
  - `parse_pdf_isolated` and `run_pdf_subprocess_main` needed binary length/limit framing on `stdin`, a concurrent `stdin` writer task (to prevent pipe deadlocks on multi-MB PDFs), `stdout` sentinel framing (`__ANTIGRAVITY_PDF_BEGIN__` / `END`) to isolate `pdf-extract`'s raw stdout output, `std::panic::catch_unwind`, and Unix `RLIMIT_AS` / `RLIMIT_CPU` setup.
  - Verifying these guards required building synthetic PDFs in tests (`build_minimal_pdf`, 2 MiB `FlateDecode` bomb, `/Parent` cycle, `/XObject` `/Do` cycle, missing `/MediaBox` on page 2, and `ToUnicode` ligatures).

### 2.2 Streaming Multipart Upload, RAII Cleanup & Route Timeouts (Task 4)
- **Files:** `apps/tenant-saas/src/services/document_service.rs`, `apps/tenant-saas/src/handlers/documents.rs`, `apps/tenant-saas/src/middleware.rs`, `apps/tenant-saas/src/routes.rs`, `crates/common-storage/src/*`
- **Actual complexity:**
  - Replacing `Vec<Bytes>` buffering with `UploadStreamWriter` + `StagedUpload` required explicit ownership/lifecycle handling (`abort_writer` helper to satisfy `UploadValidator::finish(self)`, `disarm()` for both `Created` and ambiguous `tx.commit()` failures, and `discard()` on rollbacks/duplicates).
  - Replacing Tower's outer `TimeoutLayer(30s)` required custom `RouteTimeouts` (`30s` standard / `120s` upload) inside `record_http_metrics` so `MatchedPath` and `RequestId` remain intact on `408 REQUEST_TIMEOUT`.
  - Adding realistic integration coverage required custom `FileStorage` mocks (`SlowBeginStorage`, `InternalErrorStorage`).

### 2.3 Ingestion Embedding Metering, Quotas & Partial-Batch Accounting (Task 7)
- **Files:** `apps/tenant-saas/src/ai/embedding.rs`, `apps/tenant-saas/src/ai/openai.rs`, `apps/tenant-saas/src/services/ingestion_service.rs`, `apps/tenant-saas/src/services/document_service.rs`
- **Actual complexity:**
  - Switching `embed_in_batches` to `&[&str]`, token-budgeted batching (`100_000` est. tokens/batch), and 3× per-batch transient retry required `BatchEmbedOutcome` (`Complete` / `Stopped`) and `BatchEmbedError { error, prompt_tokens_spent }` so partial usage is still recorded on mid-job failure or lease loss (`record_partial_usage_best_effort`).
  - Existing integration and security tests (`usage.rs`, `cross_tenant_rag.rs`, `ingestion_pipeline.rs`, `ingestion_retry.rs`) had assertions assuming ingestion created zero `usage_records` rows, made 1 embed attempt per failure, and stored untagged `text-embedding-3-small` instead of `fake:text-embedding-3-small`.

### 2.4 Worker `JoinSet` Drain & Supervisor Cancellation (Task 6)
- **Files:** `apps/tenant-saas/src/workers/ingestion_consumer.rs`, `apps/tenant-saas/src/workers/supervisor.rs`, `crates/common-messaging/src/streams.rs`
- **Actual complexity:**
  - Ensuring zero dropped in-flight jobs on shutdown required a `JoinSet<()>` in `ingestion_consumer::run` with `biased; tokio::select!` around `streams.reclaim` and `streams.read`, plus an inner abort-on-drop `JoinSet` in `supervise_with_delay` so `tasks.abort_all()` cleanly aborts supervised child loops if `SHUTDOWN_GRACE_SECS` expires.

---

## 3. Additions Beyond the Literal Plan Text

These small additions were not explicitly detailed line-by-line in the plan, but were required for correctness or real end-to-end test execution:

1. **`resolve_pdf_worker_exe()` & `is_worker_process()`** (`parser.rs`, `ingestion_service.rs`):
   - The plan specified `std::env::current_exe()`, which under `cargo test` points to the test runner binary (`integration-*.exe` / `tenant_saas-*.exe`) rather than `tenant-saas-worker`. Resolving the sibling `tenant-saas-worker` binary lets tests execute the real `--internal-parse-pdf` subprocess, while `is_worker_process()` keeps production strict.
2. **Test isolation & URI-log adjustments**:
   - `RECONCILE_GLOBAL` mutex in `tests/integration/orphans.rs` and synthetic orphan cleanup in `tests/integration/documents.rs` so parallel test suites do not claim each other's `storage_orphans` rows.
   - Stripping `/api/v1/{secret_key}` from captured `TraceLayer` logs in `tests/security/cross_tenant_documents.rs`, because unifying `documents.id == object_key` UUID made `object_key` (`tenants/{tenant_id}/documents/{id}`) match the HTTP request URI suffix.
   - Splitting `viewer_rejected_before_consuming_upload_rate_limit` into its own `1 rpm` `TestApp` in `tests/integration/documents.rs` so RBAC-before-rate-limit verification stays isolated from the `415`/`422` validation matrix.

---

## 4. Did We Close 100% of Critical & High Bugs? (Tests vs. Real Life)

### Code & Database Level: Yes
Every **Critical** and **High** bug targeted in the Phases 1–4 audit is closed in code, SQL grants/RLS, and automated tests:
- **Privilege Escalation & Auth/Tenancy:** Self-service `PATCH /tenants/{id}` cannot touch `plan` or `status='deleted'` (blocked in DTO, service, and PostgreSQL column `GRANT UPDATE`); `PATCH /members` cannot bypass `invited -> active`; concurrent Owner demotions/removals serialize without `40P01` deadlocks; `GET /members` works cleanly; `XFF` parses right-to-left across multi-header chains and unwraps IPv4-mapped IPv6; `owner_pool` (`db_owner`) is completely absent from long-running API and worker processes.
- **Upload & Storage Integrity:** Streaming uploads bound RAM and tolerate slow clients (`120s` upload timeout); `storage_quota` advisory locks prevent concurrent quota races; ambiguous `tx.commit()` failures record `storage_orphans` instead of deleting live S3 objects; `DELETE` cancels active ingestion jobs immediately and keeps `deleting` on S3 errors; Pass 1 dead-letters at 10 attempts and checks `is_object_key_live`; Pass 2 finalizes stuck deletions via `app_runtime`.
- **Worker Reliability & AI Cost Protection:** In-flight deliveries drain on shutdown; Redis `NOGROUP` auto-heals; worker startup does not block on Redis; monthly AI quotas gate uploads, retries, and worker embedding (`usage_records` + `embedding_breaker` + per-batch retries); malformed/bomb PDFs are blocked by `lopdf` pre-flight caps and isolated in `--internal-parse-pdf`.

### Real-Life Production Caveats to Keep in Mind
Passing the workspace test suite (`629+` tests across crates, `204` integration, `66` security, and `scripts/backup-restore-drill.ps1`) proves the code and PostgreSQL invariants, **subject to these real-world operational conditions**:

1. **Linux vs. Windows PDF `rlimit` Enforcement:** `RLIMIT_AS` (512 MiB) and `RLIMIT_CPU` inside `parse_pdf_isolated` are gated by `#[cfg(unix)]`. In Windows local development, only `.env_clear()`, timeout, and `.kill_on_drop(true)` apply; full OS memory/CPU caps require running `tenant-saas-worker` in Linux containers (as built by `apps/tenant-saas/Dockerfile`).
2. **Fake Embedder & Local MinIO vs. Live Cloud Providers:** The automated suite runs with `EMBEDDING_PROVIDER=fake` and local MinIO (`OBJECT_STORAGE_BACKEND=s3`). While `OpenAiEmbedder` HTTP `408`/`425`/`429`, truncated JSON, Azure `api-key`, and `dimensions` are tested against local Axum mock servers, live OpenAI/Azure endpoints should still be smoke-tested in staging with real credentials.
3. **Pass 3 (`--deep`) & S3 Lifecycle Rules Must Be Scheduled:** Pass 3 is a one-shot CLI (`tenant-saas-api reconcile-orphans --deep`). If an API pod is `SIGKILL`ed mid-upload before `storage_orphans` is written, orphaned S3 objects or incomplete multipart uploads will only be cleaned up if the nightly `--deep` CronJob and the S3 `AbortIncompleteMultipartUpload` lifecycle rule (documented in `docs/runbooks/orphan-cleanup.md`) are deployed.
4. **Deployment Configuration Hygiene:** PostgreSQL column restrictions only protect production if `DATABASE_URL` connects as `app_runtime` (never `db_owner`/`postgres`), and `TRUSTED_PROXY_HOPS` must match your actual reverse-proxy/CDN hop count (default `0` ignores `X-Forwarded-For`).
5. **Bite 3 Scope Remains Deferred:** Scale/ops enhancements (chunker `O(M²)` fast-path, `list_page` covering indexes, Redis `pipe()` outbox batching, dedicated worker `/health` & `/metrics` HTTP server) are intentionally deferred in `docs/architecture/phase1-4-p2-future-improvements.md` with explicit triggers; they are scale optimizations, not Critical/High correctness or security gaps.
