# Phases 1–4 Future Improvements (Bite 3 / P2 Backlog)

> **Status:** Deferred (documented after Phases 1–4 audit; Bite 1 + Bite 2 prioritized first)  
> **Baseline:** Migration `015_lexical_search_gin_fn.sql` (post-Phase 5/6/7 hardening)  
> **Companion P2 doc:** [rag-p2-future-improvements.md](rag-p2-future-improvements.md)

During the deep audit of Phases 1–4 (Foundation, Identity & Tenancy, Document Management, and Reliable Ingestion), findings were separated into:

- **Bite 1 (Immediate Bug & Security Hotfixes):** Broken behavior, panics, security bypasses, and crash loops fixed immediately.
- **Bite 2 (Core Phase 3–4 Reliability Upgrades):** Streaming uploads, 120s upload timeout, storage quota lock, least-privilege reconciler, worker graceful drain, Redis `NOGROUP` self-healing, ingestion AI usage/quota metering + per-batch retry, and isolated PDF parsing.
- **Bite 3 (This P2 Backlog):** High-scale performance optimizations, tight millisecond concurrency races, and production Kubernetes/observability polish. These are deliberately deferred so the codebase stays lean and modular until scale, compliance, or deployment topology justifies the extra code.

---

## 1. Performance & Throughput at Scale

### 1.1 Chunker `O(M²)` Fast-Path, Streaming `max_chunks` & Timeout
- **Relevant files:** [chunker.rs](../../apps/tenant-saas/src/ingestion/chunker.rs), [ingestion_service.rs](../../apps/tenant-saas/src/services/ingestion_service.rs)
- **Why deferred today:** For typical documents (10–200 prose paragraphs), `tiktoken-rs` finishes in tens of milliseconds.
- **What happens at scale:**
  - `chunk_section_run` and `overlap()` rebuild the candidate string and re-run `bpe.encode_ordinary` on every piece added (`O(M²)` on short-line CSV/log/bullet files).
  - `pieces_for_sections` tokenizes the entire section run (up to 5M chars) before checking `max_chunks`, and `chunk_document` runs in `spawn_blocking` without a timeout.
- **Trigger criteria:** Ingestion `chunk` step P95 exceeds `500 ms` on large documents, or tenants regularly upload dense short-line files (logs, spreadsheets, bulleted specs).
- **Planned integration:**
  1. Maintain a running piece token sum and call exact `bpe.encode_ordinary(&candidate)` only when `sum_tokens + piece.tokens + 4 >= target_tokens`.
  2. Emit chunks incrementally per paragraph so `max_chunks` aborts immediately instead of tokenizing all 5M chars up front, and return `(String, usize)` from `hard_split` so `emit()` skips duplicate tokenization.
  3. Wrap `chunk_document` in `tokio::time::timeout(Duration::from_secs(cfg.parse_timeout_secs), ...)`.

### 1.2 Document Listing Static Queries & Covering Quota/Status Indexes
- **Relevant files:** [document_repo.rs](../../apps/tenant-saas/src/repositories/document_repo.rs), [003_documents.sql](../../apps/tenant-saas/migrations/003_documents.sql)
- **Why deferred today:** Below ~1,000 live documents per tenant, PostgreSQL scans `documents_tenant_created_idx` and heap pages in `< 2 ms`.
- **What happens at scale:**
  - `list_page` uses nullable `OR` predicates (`$1::timestamptz IS NULL OR (created_at, id) < ($1, $2)`), which defeats B-tree range seek once PostgreSQL switches to a generic plan (after 5 executions), turning deep pagination into `O(page × limit)`.
  - `documents_tenant_status_idx` is `(tenant_id, status)` without `(created_at DESC, id DESC)`, forcing a sort or full tenant scan on status-filtered pagination.
  - `storage_totals()` visits heap pages for every live document in the tenant on every upload.
- **Trigger criteria:** Any tenant exceeds `5,000` live documents or `GET /documents` / upload tx P95 exceeds `25 ms`.
- **Planned integration:**
  1. Split `document_repo::list_page` into 4 static queries matching `(cursor.is_some(), status.is_some())` with explicit `tenant_id = $1`.
  2. Add a forward-only migration replacing `documents_tenant_status_idx` with `(tenant_id, status, created_at DESC, id DESC) WHERE deleted_at IS NULL`, and adding a covering index `CREATE INDEX documents_tenant_quota_idx ON public.documents (tenant_id) INCLUDE (size_bytes) WHERE deleted_at IS NULL` so `storage_totals()` runs as an Index-Only Scan.

### 1.3 Outbox Redis Pipelining, Fenced Release & Lock-Safe Purge
- **Relevant files:** [streams.rs](../../crates/common-messaging/src/streams.rs), [outbox_publisher.rs](../../apps/tenant-saas/src/workers/outbox_publisher.rs), [outbox_repo.rs](../../apps/tenant-saas/src/repositories/outbox_repo.rs), [004_ingestion.sql](../../apps/tenant-saas/migrations/004_ingestion.sql)
- **Why deferred today:** On local/low-RTT Redis (<1 ms) and single-replica workers, sequential `XADD` of 50 events finishes in <50 ms.
- **What happens at scale:**
  - `publish_batch` awaits `XADD` one row at a time (capped at `1 / RTT`), which can exceed `outbox_claim_secs = 30s` under high Redis latency.
  - `outbox_repo::release` lacks a `claimed_until` fence, so a slow expired replica can clear another replica's active claim.
  - `dead_letter` returning `?` mid-loop skips `mark_published` for rows already `XADD`ed earlier in the batch; during a Redis outage, `claim_batch` + `release` generates dead tuples every 5s.
  - `outbox_repo::purge_published` runs `DELETE ... WHERE id IN (SELECT ... LIMIT $2)` without `ORDER BY ... FOR UPDATE SKIP LOCKED`, risking `40P01` deadlocks across multiple worker replicas, and dead-lettered rows are never pruned.
- **Trigger criteria:** Deploying `> 1` worker replica in production, running over higher-RTT managed Redis, or sustaining `> 50` uploads/sec bursts.
- **Planned integration:**
  1. Add `StreamClient::publish_batch` using `redis::pipe()` (1 RTT per batch).
  2. Return `claimed_until` from `claim_batch` and fence `release` with `AND claimed_until = $2`; always run `mark_published` for already-sent rows before returning errors.
  3. Add jittered backoff and probe `streams.health().await` before `claim_batch` during Redis outages.
  4. Add `ORDER BY published_at LIMIT $2 FOR UPDATE SKIP LOCKED` to `purge_published` plus an `outbox_dead_lettered_idx` index for 30-day dead-letter retention.

### 1.4 Background Per-Job Lease Heartbeat
- **Relevant files:** [ingestion_service.rs](../../apps/tenant-saas/src/services/ingestion_service.rs), [common-config/src/lib.rs](../../crates/common-config/src/lib.rs)
- **Why deferred today:** Default `JOB_LEASE_SECS = 300s` comfortably exceeds `PARSE_TIMEOUT_SECS = 60s` plus download/chunk time for typical documents, and per-batch `extend_lease` works cleanly for small/medium docs.
- **What happens at scale:**
  - `extend_lease` only runs between embedding batches — never during slow S3 downloads, `parse_slots` wait, parsing, or chunking — and `IngestionConfig::validate()` does not enforce `job_lease_secs > parse_timeout_secs + margin`.
  - For a 2,000-chunk document, per-batch renewal opens ~63 separate DB transactions (~189 round-trips) needlessly.
- **Trigger criteria:** Operators tune `JOB_LEASE_SECS < 180s`, large documents (`> 500` chunks) become common, or slow downloads/parses begin triggering premature lease expiry.
- **Planned integration:**
  1. Spawn a per-job background lease-renewal task (cancelled via drop guard when `run_pipeline` exits) ticking every `job_lease_secs / 3` across all stages and flipping an `Arc<AtomicBool>` `lease_lost` flag if `extend_lease` returns `Ok(false)`.
  2. Validate `job_lease_secs >= parse_timeout_secs + 60` in `IngestionConfig::validate()`.

---

## 2. Rare Concurrency & Defense-in-Depth Hardening

### 2.1 Refresh-Token Family Serialization (`refresh` vs. `logout` / Reuse)
- **Relevant files:** [auth_service.rs](../../apps/tenant-saas/src/services/auth_service.rs), [refresh_token_repo.rs](../../apps/tenant-saas/src/repositories/refresh_token_repo.rs)
- **Why deferred today:** Requires exact millisecond overlap between `POST /auth/refresh` and `POST /auth/logout` (or reuse replay) on the same token family.
- **Trigger criteria:** Security audit / SOC 2 review requiring strict linearizability of session revocation under concurrent refresh traffic.
- **Planned integration:** Serialize `refresh`, reuse-detection `revoke_family`, and `logout` inside one transaction via `SELECT pg_advisory_xact_lock(hashtext('refresh_family'), hashtext($1::text))` after resolving `family_id`, ensuring revocation never misses a concurrently inserted child token under PostgreSQL `READ COMMITTED`.

### 2.2 Disabled-User Enforcement on `AuthUser`-Only Routes & `MAX_OWNED_TENANTS` Lock
- **Relevant files:** [extractors.rs](../../apps/tenant-saas/src/auth/extractors.rs), [tenant_service.rs](../../apps/tenant-saas/src/services/tenant_service.rs), [membership_service.rs](../../apps/tenant-saas/src/services/membership_service.rs)
- **Why deferred today:** `TenantCtx` and `GET /auth/me` already deny disabled users immediately, and access JWTs expire in 15 minutes.
- **Gap:** The 5 `AuthUser`-only endpoints (`POST /tenants`, `GET /tenants`, `GET /invitations`, `POST /invitations/{id}/accept`, `POST /auth/logout`) verify the JWT statelessly without checking `users.status == 'active'`, and concurrent `POST /tenants` requests can race `count_owned()` past the `10`-tenant abuse cap.
- **Trigger criteria:** Account-suspension workflows go live for production customers, or strict immediate-revocation SLAs apply to non-tenant endpoints.
- **Planned integration:** Check `users.status == 'active'` inside the user-scoped tx for those 4 mutating/read endpoints (using `SELECT status FROM users WHERE id = $1 FOR UPDATE` in `create_tenant`, which simultaneously serializes `MAX_OWNED_TENANTS`).

### 2.3 Argon2 Semaphore Permit Lifecycle & Queue Timeout
- **Relevant files:** [password.rs](../../crates/common-auth/src/password.rs)
- **Why deferred today:** Auth routes are already rate-limited per IP and per `(IP, email)` before Argon2 runs.
- **Gap:** `run_blocking` holds `_permit` in the async task rather than inside the `spawn_blocking` closure, so aborted client connections during a Redis fail-open flood could release permits early while blocking threads keep consuming ~19 MiB RAM each, and `acquire()` has no queue timeout.
- **Trigger criteria:** High public auth traffic or DDoS resilience testing against `/login` and `/register`.
- **Planned integration:** Acquire with `tokio::time::timeout(Duration::from_secs(5), self.permits.clone().acquire_owned())` (shedding load fast with `429`/`503`) and move the `OwnedSemaphorePermit` into the `spawn_blocking` closure.

### 2.4 Atomic Dual-Bucket Auth Rate-Limiter Script & `LazyLock` Caching
- **Relevant files:** [rate_limiter.rs](../../apps/tenant-saas/src/services/rate_limiter.rs)
- **Why deferred today:** Minor impact unless many users share a corporate NAT IP while one account is targeted.
- **Gap:** `AUTH_TOKEN_BUCKET_SCRIPT` deducts a token from the `ip` bucket before checking `ip_email` (so rejected email spam still drains the shared IP bucket), uses deprecated `HMSET`, and reconstructs `Script::new(...)` per call.
- **Trigger criteria:** High-volume shared-NAT login traffic or Redis CPU optimization.
- **Planned integration:** Compute refilled token levels for both keys before persisting decrements via `HSET`, and hoist both Lua `Script` objects into `static LazyLock<Script>`.

### 2.5 Config Secret `Debug` Redaction & Strict Production Startup Guards
- **Relevant files:** [common-config/src/lib.rs](../../crates/common-config/src/lib.rs), [token.rs](../../crates/common-auth/src/token.rs), [common-database/src/lib.rs](../../crates/common-database/src/lib.rs)
- **Why deferred today:** Secrets are never intentionally formatted via `{:?}` today, and `RagConfig` / `TelemetryConfig` already redact secrets.
- **Trigger criteria:** Before first public cloud production deployment (Phase 8).
- **Planned integration:**
  1. Implement custom redacting `Debug` for `AuthConfig`, `DatabaseConfig`, `RedisConfig`, `StorageConfig`, `IngestionConfig`, and `AppConfig`.
  2. In `AppConfig::validate()`, enforce `acquire_timeout_secs > 0`, trimmed non-placeholder `jwt_secret`, `storage.allow_http == false` (with strict case-insensitive boolean parsing), and `embedding_provider != "fake"` when `app.env == "production"`, plus `checked_add` and an upper bound on `jwt_expiry_secs`.
  3. Configure default `statement_timeout` and `idle_in_transaction_session_timeout` on the runtime pool (`after_connect` or `ALTER ROLE app_runtime`).

### 2.6 `promotion_fenced` Short Deferral & Deterministic SQL Error Classification in Ingestion `persist()`
- **Relevant files:** [ingestion_service.rs](../../apps/tenant-saas/src/services/ingestion_service.rs)
- **Why deferred today:** Live Option B.1 tenant promotion uses millisecond `pg_advisory_xact_lock` cutovers rather than `promotion_fenced`; manual `--fence` is an emergency-only brake.
- **Gap:** If `persist()` hits `ChunkWriteTarget::Fenced` or a deterministic SQL error (`AppError::Database`/`Internal`), returning `Stop::Unavailable` leaves the job leased for `JOB_LEASE_SECS = 300s` and risks failing with `ATTEMPTS_EXHAUSTED` on the final attempt.
- **Trigger criteria:** Frequent use of manual `promote-tenant --fence` or elevated ingestion DB persistence errors.
- **Planned integration:** Check `promotion_fenced` early before `embed()`; on `Fenced` at `persist()`, explicitly release the lease into `retry_scheduled` (e.g., 15s delay without penalizing `attempts`). Map non-`ExternalService` errors in `persist()` to `Stop::Failed { code: FailureCode::Internal, .. }`.

### 2.7 Dedicated `tenant_invitations` Table with Expiring Email Tokens
- **Relevant files:** [002_identity.sql](../../apps/tenant-saas/migrations/002_identity.sql), [membership_service.rs](../../apps/tenant-saas/src/services/membership_service.rs)
- **Why deferred today:** No transactional email provider (SES/Postmark/Resend) is integrated yet; Bite 1 already blocks forced `invited → active` activation and rate-limits `POST /invitations`.
- **Gap:** Storing invitations directly on `memberships(status='invited')` only supports already-registered users and allows a tenant Owner to infer whether an invited email exists by viewing their own tenant's member list or audit log.
- **Trigger criteria:** Adding outbound email delivery so Owners can invite unregistered users via signed expiring links.
- **Planned integration:** Create `tenant_invitations (id, tenant_id, email, role, token_hash, invited_by, expires_at, accepted_at)` with RLS, decoupled from `users` until acceptance.

---

## 3. Operations, Observability & Kubernetes Polish

### 3.1 Worker HTTP Probes (`/health/live`, `/health/ready`) & Scoped `/metrics` by Default
- **Relevant files:** [worker.rs](../../apps/tenant-saas/src/bin/worker.rs), [supervisor.rs](../../apps/tenant-saas/src/workers/supervisor.rs), [sweeper.rs](../../apps/tenant-saas/src/workers/sweeper.rs), [metrics.rs](../../apps/tenant-saas/src/handlers/metrics.rs), [alerts.yml](../../infra/observability/prometheus/alerts.yml), [.env.example](../../.env.example)
- **Why deferred today:** Worker metrics already work when `WORKER_METRICS_PORT=9091` is set manually, and Bite 1 already fixes `outbox_oldest_event_age_seconds` zeroing on DB errors.
- **Gaps to close before Kubernetes rollout:**
  1. `WORKER_METRICS_PORT` defaults to `None` (dark by default while `prometheus.yml` scrapes `:9091`), and `worker.rs` exposes `/metrics` only — no `/health/live` or `/health/ready` probes, and silently ignores port bind errors.
  2. `worker.rs` reuses the API `/metrics` handler (emitting spurious `rag_active_streams=0` / `llm` breaker gauges) while omitting Prometheus series for `stream_len`, `stream_pending`, `jobs_in_flight`, `worker_dependency_up`, and `ingestion_sweeper_jobs_total{action=...}` (which blinds `IngestionFailureRateElevated` to Sweeper Rule A crash-loop dead-letters).
  3. `PostgresPoolSaturation` in `alerts.yml` divides by lazy `db_pool_connections_size` (which starts at `1`) instead of `db_pool_connections_max`, causing false-positive saturation alerts on quiet workers.
  4. `BACKGROUND_CONNECTIONS = 3` in `worker.rs` undercounts `heartbeat_loop` (should be `4`), `worker_id()` needs a fallback if sanitized `HOSTNAME` is empty, and `IngestionDeps::new` loads a second `CoreBPE` instead of reusing `state.rag_tokenizer`.
- **Trigger criteria:** Deploying `tenant-saas-worker` to Kubernetes/ECS or enabling the Prometheus alerting stack in production.
- **Planned integration:** Enable worker HTTP probe/metrics port in Compose/prod manifests, mount `/health/live`, `/health/ready`, and a dedicated worker `/metrics` handler, export the missing gauges/counters including `db_pool_connections_max`, and update `PostgresPoolSaturation` in `alerts.yml`.

### 3.2 API Shutdown `CancellationToken` & Non-SSE Hard Drain Deadline
- **Relevant files:** [routes.rs](../../apps/tenant-saas/src/routes.rs)
- **Why deferred today:** In production (`SHUTDOWN_READINESS_DRAIN_SECS >= 5`), `axum::serve` registers its `Notify` waiter well before the drain timer completes.
- **Gap:** When `readiness_drain_secs == 0` (dev default) and `shutdown_trigger` resolves immediately, `Notify::notify_waiters()` can fire before `notified().await` is polled (lost wakeup); `coord.await` hangs if `axum::serve` exits with an error early; and stalled non-SSE HTTP responses have no hard `grace_duration` cutoff before `db.close()`.
- **Trigger criteria:** Observed hangs in fast-shutdown tests or production rolling-deploy timeouts.
- **Planned integration:** Replace `Notify` with a `CancellationToken`, abort `coord` if `axum::serve` returns early, and wrap the post-signal drain in `tokio::time::timeout(grace_duration, ...)`.

### 3.3 Minor Polish Backlog (Low Priority)
Tracked here so nothing from the audit is forgotten; pick up opportunistically when touching the relevant files:
- **Request & Header Hygiene:** Validate incoming `x-request-id` (`^[A-Za-z0-9._-]{1,64}$`); run `/health/dependencies` checks in parallel with `tokio::join!`; add `Cache-Control: no-store` on `/auth/me` and `/members`; constant-time comparison + case-insensitive `"bearer "` check on `METRICS_AUTH_TOKEN`.
- **Error Envelope & Cursor Consistency:** Wrap Phase 2/3 `Path<Uuid>` and `Query<T>` extractors into JSON `AppError` envelopes (matching `ApiJson`); encode `(name, id)` directly in `GET /tenants` cursor instead of sub-selecting `tenants`.
- **Retention & Cleanup:** Add `refresh_tokens (expires_at)` index + periodic purge + optional absolute `family_expires_at` ceiling; best-effort `XGROUP DELCONSUMER` on clean worker shutdown; consider splitting `app_runtime` into separate `api_runtime` and `worker_runtime` roles if strict outbox table isolation is ever required.
- **Micro-Optimizations & Edge Cases:** Stack-array `[u8; 6]` UTF-8 carry validation in `UploadValidator`; Unicode sentence terminators (`。`, `？`, `！`) in `Chunker::split_sentences`; pre-size `vector_literal` to `v.len() * 16 + 2`; auto-replace `failed` (`OBJECT_MISSING`/`OBJECT_CORRUPT`) documents on identical re-upload if UX feedback requests it; add `cargo audit` and `docker build` jobs to CI.
