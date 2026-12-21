# Phases 1–4 Lean Hardening & Upgrade Implementation Plan

> **Scope:** Close **100% of Critical and High** security, correctness, concurrency, performance, and observability bugs found in the Phases 1–4 audit (especially Phases 3 & 4 and their cross-phase seams with Phases 5–7) with **zero unnecessary architectural sprawl**.
> **Design Guardrails:** **0 new tables**, **0 new Cargo binaries**, **0 Dockerfile binary changes**, **0 `db_owner` credentials in API/worker servers**, and only **2 small forward-only migrations** (`016` and `017`).
> **Baseline:** Migration `015_lexical_search_gin_fn.sql` (post-Phase 5/6/7 hardening).

---

## Summary of Architectural Decisions

| # | Decision | Rationale |
|---|---|---|
| **D1** | **Keep `memberships(status='invited')`** — do **not** add a `tenant_invitations` table yet | No transactional email service exists yet. Blocking `PATCH /members` from flipping `invited → active` + rate-limiting `POST /invitations` closes the forced-activation & spam bugs in ~15 lines without schema churn. |
| **D2** | **Remove `plan` and `status = 'deleted'` from self-service `PATCH /tenants/{id}`** + add DB `CHECK` & revoke `app_runtime` `UPDATE (plan)` | Closes free-to-enterprise quota/rate-limit self-upgrade and prevents uncleaned tenant deletion via `PATCH`. Plan changes belong to operator/billing tooling (`db_owner`). |
| **D3** | **Least-privilege Storage Reconciler:** remove `owner_pool` from `AppState`, `main.rs` (HTTP), and `worker.rs`; keep **Pass 1** in Rust, add **1 tiny `SECURITY DEFINER` pair** for **Pass 2**, and run **Pass 3** via `reconcile-orphans --deep` CLI | Eliminates `db_owner` credentials from both runtime servers while keeping Pass 1 + Pass 2 automatic every 10 min (exact same pattern as `005_ingestion_sweeper.sql`). Avoids splitting Pass 1 logic into PL/pgSQL. |
| **D4** | **Self-re-exec PDF isolation (`tenant-saas-worker --internal-parse-pdf`)** + `lopdf` pre-flight structural guards | Reuses the existing worker binary (`std::env::current_exe()`, `.kill_on_drop(true)`), adding **0 new Cargo binaries / Dockerfile changes** while guaranteeing OS-level kill on hangs (no `parse_slots` permit leak), isolating stack overflows/OOM bombs, stopping silent page truncation, and trapping `pdf-extract` `println!` leaks. |
| **D5** | **Meter ingestion embeddings in existing `usage_records`** (`operation = 'ingestion_embed'`) + enforce monthly AI quota | Reuses Phase 6 `usage_records` and Phase 7 `domain/quota.rs` with a 1-line CHECK widening — closes unbounded free-tier OpenAI embedding spend. |
| **D6** | **Strict dedup preserved** — do **not** auto-replace `failed` docs on re-upload | Predictable semantics; users explicitly `DELETE` and re-upload corrupt/missing documents. |

---

## Architecture After Hardening (Clean Privilege & Isolation Boundaries)

```mermaid
flowchart LR
    Proxy["Reverse Proxy / Client"] -->|"Fixed right-to-left XFF<br/>Route-aware 30s / 120s JSON timeout"| API["tenant-saas-api<br/>(app_runtime ONLY)"]
    API -->|"Single-pass stream<br/>UploadValidator -> ObjectWriter"| S3["S3 / MinIO<br/>(timeouts + abort guard)"]
    API -->|"Quota advisory lock<br/>Strict RBAC & PATCH guards"| PG[("PostgreSQL 16<br/>016 + 017")]
    PG -->|"Pipelined XADD +<br/>Fenced release + Fixed Sweeper"| Redis["Redis Streams<br/>(Auto NOGROUP heal)"]
    Redis -->|"JoinSet drain on SIGTERM<br/>Background lease heartbeat"| Worker["tenant-saas-worker<br/>(app_runtime ONLY)<br/>/health/* + /metrics"]
    Worker -->|"Re-exec child (.kill_on_drop)<br/>--internal-parse-pdf"| PDF["Isolated PDF Child<br/>(lopdf caps + page loop)"]
    Worker -->|"Per-batch retry +<br/>embedding_breaker + usage_records"| OpenAI["Embedding Provider"]
    Cron["Nightly CLI: reconcile-orphans --deep<br/>(db_owner one-shot)"] -->|"Batched object_key index check"| PG
```

---

## Workstream 1 — Phase 1 & 2 Foundation, Identity & Tenancy Fixes

### 1.1 Migration `016_harden_phase1_to_3.sql` (Part A — Identity & Tenancy)
**New file:** `apps/tenant-saas/migrations/016_harden_phase1_to_3.sql` (forward-only, runs as `db_owner`).

1. **Tenant plan constraint & least-privilege grants:**
   ```sql
   ALTER TABLE public.tenants
       ADD CONSTRAINT tenants_plan_check CHECK (plan IN ('free', 'pro', 'enterprise'));

   -- Restrict app_runtime: cannot self-upgrade plan (nor write dedicated_schema/promotion_fenced).
   REVOKE UPDATE ON public.tenants FROM app_runtime;
   GRANT UPDATE (name, slug, status, updated_at) ON public.tenants TO app_runtime;

   -- Close unused UPDATE grant on users (zero runtime callers).
   REVOKE UPDATE ON public.users FROM app_runtime;
   ```
2. **Fix `memberships_protect_last_owner()` deadlock (`40P01`), cascade delete, and `search_path`:**
   - Replace unordered `PERFORM 1 FROM memberships ... FOR UPDATE` ([002_identity.sql](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/migrations/002_identity.sql#L111-L137)) with:
     ```sql
     CREATE OR REPLACE FUNCTION public.memberships_protect_last_owner() RETURNS trigger
     LANGUAGE plpgsql
     SET search_path = pg_catalog, public
     AS $$
     DECLARE
         other_owners int;
     BEGIN
         IF OLD.role = 'owner' AND OLD.status = 'active'
            AND (TG_OP = 'DELETE' OR NEW.role <> 'owner' OR NEW.status <> 'active') THEN
             -- Allow ON DELETE CASCADE when the parent tenant itself is being hard-deleted.
             IF TG_OP = 'DELETE' AND NOT EXISTS (
                 SELECT 1 FROM public.tenants WHERE id = OLD.tenant_id
             ) THEN
                 RETURN OLD;
             END IF;

             -- Serialize concurrent owner demotions/removals without lock-order inversion (40P01).
             PERFORM pg_advisory_xact_lock(
                 hashtext('memberships_last_owner'),
                 hashtext(OLD.tenant_id::text)
             );

             SELECT count(*) INTO other_owners
               FROM public.memberships
              WHERE tenant_id = OLD.tenant_id
                AND role = 'owner'
                AND status = 'active'
                AND id <> OLD.id;

             IF other_owners = 0 THEN
                 RAISE EXCEPTION 'last active owner' USING ERRCODE = 'P0001', HINT = 'LAST_OWNER';
             END IF;
         END IF;

         RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
     END
     $$;
     ```
   - Also pin `SET search_path = pg_catalog, public` on `public.set_updated_at()`.

### 1.2 Fix Broken `GET /members` & Membership Security Bugs
- **[membership_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/membership_repo.rs#L192-L244):**
  1. Fix `list_members` (`100%` HTTP 500 bug — column name `created_at` + `citext` cast):
     ```sql
     SELECT user_id, email::text AS email, role, status, created_at AS joined_at
       FROM tenant_member_directory()
      ORDER BY created_at
     ```
  2. Add `find_member_for_update` (`SELECT id, user_id, role, status, updated_at FROM memberships WHERE user_id = $1 FOR UPDATE`) and re-verify actor's membership `FOR SHARE` in deterministic `user_id` order (closing Admin-vs-Owner promotion TOCTOU race). Add `AND role <> 'owner'` guard in `update_member` / `delete_member` when actor is `Admin`.
  3. Change `upsert_invited` to `INSERT INTO memberships (tenant_id, user_id, role, status, invited_by) SELECT (SELECT app_tenant_id()), $1, $2, 'invited', $3 ON CONFLICT (tenant_id, user_id) DO NOTHING RETURNING id` — avoids aborting the PG transaction (`25P02`) on duplicate invites.
  4. In `accept_invitation`, add `AND EXISTS (SELECT 1 FROM tenants t WHERE t.id = memberships.tenant_id AND t.status = 'active')` so users cannot join `suspended`/`deleted` tenants.
- **[handlers/members.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/members.rs#L78-L103) & [membership_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/membership_service.rs#L35-L242):**
  1. Validate `PatchMemberRequest.status` against a strict enum (`active` | `suspended` only; bad strings → `422 VALIDATION_ERROR` instead of `500`).
  2. Forbid transitioning `current.status == "invited"` → `"active"` (blocks forced tenant activation without consent; return `409` or `422`).
  3. Fix `Member`/`Viewer` self-leave in `remove_member` ([membership_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/membership_service.rs#L209-L222)): compute `let is_self = target_user_id == ctx.user_id();` *before* `if !is_self { ctx.require(Permission::MembersManage)?; }`.
  4. In [handlers/invitations.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/invitations.rs#L61-L75): validate email via `Email::parse`, rate-limit `POST /invitations` per tenant (reusing `RateLimitClass::Upload` or a dedicated lightweight limit), and apply `DefaultBodyLimit::max(32 * 1024)` to tenant/member/invitation routers.

### 1.3 Fix `X-Forwarded-For`, Tenant `PATCH`, Disabled Users & Auth Races
- **[client_ip.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/auth/client_ip.rs#L57-L112):**
  1. Collect entries across **all** `parts.headers.get_all("x-forwarded-for")` header lines in order (RFC 9110 multi-header safety).
  2. Fix right-to-left off-by-one in `pick_xff_entry`: require `entries.len() >= n` and select `entries[entries.len() - n]`. Update `client_ip` unit tests and [tests/common/mod.rs](file:///e:/projects/anti/portfolio-engine/tests/common/mod.rs#L262).
  3. Unwrap IPv4-mapped IPv6 in `normalize_ip`: `if let Some(v4) = v6.to_ipv4_mapped() { return v4.to_string(); }`.
- **[handlers/tenants.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/tenants.rs#L169-L197), [tenant_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/tenant_service.rs#L43-L163), [tenant_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/tenant_repo.rs#L176-L199):**
  1. Remove `plan` from `PatchTenantRequest` / `TenantPatch` (D2). Validate `status` strictly (`"active"` | `"suspended"` only; reject `"deleted"` and invalid values with `422`).
  2. Add `.map_err(map_db_error)?` to `tenant_repo::update` so slug collisions return `409 SLUG_TAKEN` instead of `500`.
  3. Enforce `users.status == 'active'` inside the user-scoped tx on all `AuthUser`-only endpoints (`create_tenant`, `list_user_tenants`, `list_pending_invitations`, `accept_invitation`). In `create_tenant`, use `SELECT status FROM users WHERE id = $1 FOR UPDATE` — this both verifies active status **and** serializes the `MAX_OWNED_TENANTS` (`10`) check against concurrent `POST /tenants` races!
- **[auth_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/auth_service.rs#L99-L153) & [refresh_token_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/refresh_token_repo.rs#L37-L102):**
  - Serialize `refresh`, reuse-detection `revoke_family`, and `logout` on a single token family inside one transaction using `pg_advisory_xact_lock(hashtext('refresh_family'), hashtext(family_id::text))` after resolving `family_id`, so `logout` / reuse revocation can never miss a concurrently rotated child token.
- **[crates/common-auth/src/password.rs](file:///e:/projects/anti/portfolio-engine/crates/common-auth/src/password.rs#L110-L124):**
  - Acquire with `tokio::time::timeout(Duration::from_secs(5), self.permits.clone().acquire_owned())` (shedding excess load cleanly) and move the owned permit **into** the `spawn_blocking` closure so aborted client requests cannot leak permits and bypass `AUTH_MAX_CONCURRENT_HASHES`.

### 1.4 Foundation Reliability: `CircuitBreaker`, `RateLimiter`, Shutdown & Config Hygiene
- **[circuit_breaker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/circuit_breaker.rs#L34-L95), [handlers/metrics.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/metrics.rs#L23-L56), [rate_limiter.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/rate_limiter.rs#L129-L180,L593-L648):**
  - Upgrade `CircuitBreaker` to a 3-state machine (`Closed`, `Open(monotonic_ms)`, `HalfOpen`) anchored to a `OnceLock<Instant>` monotonic epoch:
    - Add read-only `is_open_snapshot() -> bool` (zero state mutation) for `/metrics` and `/health/dependencies`.
    - Make `allow_request() -> bool` transition `Open → HalfOpen` for **exactly one** probe via atomic CAS (eliminating half-open thundering herd).
  - Fix `AUTH_TOKEN_BUCKET_SCRIPT`: compute refilled tokens for both `ip` and `ip_email` first, reject without decrementing either if either is `< 1.0`, replace deprecated `HMSET` with `HSET`, and cache both Lua `Script` instances in `static LazyLock<Script>`.
- **[routes.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/routes.rs#L52-L169):**
  - Replace `Notify::notify_waiters()` in `serve_with_shutdown` with a `CancellationToken` (fixes lost-wakeup hang when `readiness_drain_secs == 0`), abort `coord` if `axum::serve` exits early, and bound non-SSE HTTP drain with `tokio::time::timeout(grace_duration, ...)` so `db.close()` and OTel flush always run.
  - Validate incoming `x-request-id` (`^[A-Za-z0-9._-]{1,64}$`), replacing malformed client values with a fresh UUID.
  - Run `/health/dependencies` checks in parallel via `tokio::join!`.
- **[crates/common-config/src/lib.rs](file:///e:/projects/anti/portfolio-engine/crates/common-config/src/lib.rs#L13-L95,L927-L929,L1238-L1350) & [crates/common-auth/src/token.rs](file:///e:/projects/anti/portfolio-engine/crates/common-auth/src/token.rs#L114):**
  - Implement redacting `Debug` for `AuthConfig`, `DatabaseConfig`, `RedisConfig`, `StorageConfig`, `IngestionConfig`, and `AppConfig` (matching `RagConfig` / `TelemetryConfig`).
  - Strengthen `AppConfig::validate()`: require `acquire_timeout_secs > 0`, trimmed non-placeholder `jwt_secret` + `!storage.allow_http` + `embedding_provider != "fake"` when `app.env == "production"`, strict case-insensitive boolean parsing for `OBJECT_STORAGE_ALLOW_HTTP`, and `checked_add` + upper bound on `jwt_expiry_secs`.
- **[infra/docker-compose.yml](file:///e:/projects/anti/portfolio-engine/infra/docker-compose.yml#L10,L53-L65):** Change `"5433:5432"` → `"${POSTGRES_HOST_PORT:-5432}:5432"` and add MinIO `mc ilm rule add` for `AbortIncompleteMultipartUpload`.

---

## Workstream 2 — Phase 3 Document Management, Streaming Uploads & Least-Privilege Reconciler

### 2.1 Migration `016_harden_phase1_to_3.sql` (Part B — Documents & Reconciler)
Appended in the same `016_harden_phase1_to_3.sql` migration:

1. **Indexes closing scan & planner gaps:**
   ```sql
   -- Global object_key uniqueness + O(1) live-reference checks for Pass 1 & Pass 3
   CREATE UNIQUE INDEX documents_object_key_uniq
       ON public.documents (object_key);

   -- Status-filtered keyset pagination without memory sort / full tenant scan
   DROP INDEX IF EXISTS public.documents_tenant_status_idx;
   CREATE INDEX documents_tenant_status_created_idx
       ON public.documents (tenant_id, status, created_at DESC, id DESC)
       WHERE deleted_at IS NULL;

   -- Covering index for Index-Only Scan in storage_totals() on every upload
   CREATE INDEX documents_tenant_quota_idx
       ON public.documents (tenant_id) INCLUDE (size_bytes)
       WHERE deleted_at IS NULL;
   ```
2. **Multi-replica claim + dead-letter support on `storage_orphans` (Pass 1 stays 100% in Rust):**
   ```sql
   ALTER TABLE public.storage_orphans
       ADD COLUMN claimed_until    timestamptz,
       ADD COLUMN dead_lettered_at timestamptz;

   DROP INDEX IF EXISTS public.storage_orphans_due_idx;
   CREATE INDEX storage_orphans_due_idx
       ON public.storage_orphans (next_attempt_at)
       WHERE dead_lettered_at IS NULL;
   ```
3. **Column-level `UPDATE` on `documents` for `app_runtime`:**
   ```sql
   REVOKE UPDATE ON public.documents FROM app_runtime;
   GRANT UPDATE (status, failure_code, failure_detail, chunk_count, deleted_at, updated_at)
       ON public.documents TO app_runtime;
   ```
4. **One tiny `SECURITY DEFINER` pair for Pass 2 (mirroring `005_ingestion_sweeper.sql`):**
   ```sql
   -- Returns ONLY stuck-deleting metadata (never document content or live rows).
   CREATE OR REPLACE FUNCTION public.claim_stuck_deleting_documents(
       p_limit        integer,
       p_min_age_secs integer
   )
   RETURNS TABLE (id uuid, tenant_id uuid, object_key text)
   LANGUAGE plpgsql VOLATILE SECURITY DEFINER
   SET search_path = pg_catalog, public
   AS $$
   DECLARE
       v_limit   integer := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 500);
       v_min_age integer := GREATEST(COALESCE(p_min_age_secs, 60), 30);
   BEGIN
       RETURN QUERY
       WITH picked AS (
           SELECT d.id
             FROM public.documents d
            WHERE d.status = 'deleting'
              AND d.deleted_at < now() - make_interval(secs => v_min_age)
              AND d.updated_at < now() - make_interval(secs => v_min_age)
            ORDER BY d.deleted_at
            LIMIT v_limit
              FOR UPDATE SKIP LOCKED
       )
       UPDATE public.documents d
          SET updated_at = now() -- bumps lease so concurrent replicas skip it for v_min_age
         FROM picked
        WHERE d.id = picked.id
       RETURNING d.id, d.tenant_id, d.object_key;
   END
   $$;

   CREATE OR REPLACE FUNCTION public.finalize_deleted_document(p_document_id uuid)
   RETURNS boolean
   LANGUAGE plpgsql VOLATILE SECURITY DEFINER
   SET search_path = pg_catalog, public
   AS $$
   DECLARE
       v_rows integer;
   BEGIN
       UPDATE public.documents
          SET status = 'deleted'
        WHERE id = p_document_id
          AND status = 'deleting';
       GET DIAGNOSTICS v_rows = ROW_COUNT;
       RETURN v_rows > 0;
   END
   $$;

   -- Also a single O(1) helper so Pass 1 never deletes a key still owned by a live doc:
   CREATE OR REPLACE FUNCTION public.is_object_key_live(p_object_key text)
   RETURNS boolean
   LANGUAGE sql STABLE SECURITY DEFINER
   SET search_path = pg_catalog, public
   AS $$
       SELECT EXISTS (
           SELECT 1 FROM public.documents
            WHERE object_key = p_object_key AND deleted_at IS NULL
       );
   $$;

   REVOKE ALL ON FUNCTION public.claim_stuck_deleting_documents(integer, integer),
                          public.finalize_deleted_document(uuid),
                          public.is_object_key_live(text) FROM PUBLIC;
   GRANT EXECUTE ON FUNCTION public.claim_stuck_deleting_documents(integer, integer),
                             public.finalize_deleted_document(uuid),
                             public.is_object_key_live(text) TO app_runtime;
   ```
   *(Notice how `updated_at = now()` inside `claim_stuck_deleting_documents` acts as a zero-new-column multi-replica lease and poison-row backoff!)*

### 2.2 True Single-Pass Streaming Upload, Route Timeouts & RBAC Ordering
- **[routes.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/routes.rs#L75-L93) & [handlers/documents.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/documents.rs#L34-L105,L203-L299,L358-L388):**
  1. **Fix 30s outer timeout killing 120s upload timeout:** Replace blanket outer `TimeoutLayer(30s)` with route-aware timeout middleware (standard routes `30s`, `POST /documents` `120s`, SSE streams governed by `rag` timeouts) emitting a proper JSON `AppError` envelope (`408 REQUEST_TIMEOUT` + `request_id`) **inside** `record_http_metrics` so 408s are metered and properly formatted.
  2. **RBAC before rate-limiting & body parsing:** Check `ctx.require(Permission::DocumentsUpload)?` at the top of `upload_document` and `DocumentsDeleteAny || DocumentsUpload` at the top of `retry_document` *before* `state.rate_limiter.check_tenant(...)` (blocks read-only `Viewer` from draining tenant Upload rate limits or RAM).
  3. **RFC 9110 `Content-Type`:** Check `content_type.split(';').next().unwrap_or("").trim().eq_ignore_ascii_case("multipart/form-data")`.
  4. **Eliminate full-file `Vec<Bytes>` RAM buffering:**
     - Add `upload_slots: Arc<Semaphore>` (default `16`, configurable) on `AppState` to bound concurrent in-flight uploads (`429` + `Retry-After: 5` on saturation).
     - Cap `"title"` multipart part to `4 KiB` (rejecting oversized or duplicate `"title"` parts with `422`).
     - Remove `IncomingUpload.chunks: Vec<Bytes>`. Stream each `field.chunk().await` directly through `UploadValidator::push` → `ObjectWriter::write` inside the multipart loop, aborting the writer immediately on byte 8 for bad magic bytes, on the first NUL/invalid UTF-8 byte, or on `max_upload_bytes` overflow. Peak RAM per upload drops from `20–100 MiB` to `1 × part_size` (`~8 MiB`).
     - If `"title"` appears *after* `"file"` in the multipart body, stream `"file"` first (we already have `object_key`), finish writing, read `"title"`, then open the short DB tx. If `"title"` validation fails after S3 finish, clean up the S3 object (falling back to `record_orphan`).

### 2.3 Upload/Delete Correctness, Quota Lock, Leak Guards & Privacy Fixes
- **[domain/document.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/document.rs#L195,L247-L257):** Reject `\0`, `c.is_control()`, Unicode Bidi overrides (`U+202A..=U+202E`, `U+2066..=U+2069`, `U+200E..=U+200F`), and `U+2028`/`U+2029` in `DocumentTitle::parse` and `OriginalFilename::parse` (`422` instead of Postgres `22021` `500` or Trojan-Source filename spoofing).
- **[document_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/document_service.rs#L86-L267,L367-L460,L591-L597) & [document_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/document_repo.rs#L44-L155,L291-L434):**
  1. Pass `document_id` into `NewDocument.id` and `INSERT INTO documents (id, ...)` so `documents.id` matches `{document_id}` in `object_key`.
  2. **Quota TOCTOU fix:** Inside the short upload tx (after fast-path dedup check, before `storage_totals`), execute `SELECT pg_advisory_xact_lock(hashtext('storage_quota'), hashtext($1::text))` and re-read `tenants.plan` so concurrent uploads cannot exceed `max_documents` or `max_storage_bytes`.
  3. **S3 leak guards on `begin_tenant_tx` & `tx.commit()`:**
     - Move `begin_tenant_tx` inside the cleanup-guarded scope so pool acquisition failure immediately deletes `&key` from S3.
     - On `tx.commit()` error (ambiguous commit!), do **not** blindly delete `&key` from S3 — record `&key` in `storage_orphans` so Pass 1's `is_object_key_live(&key)` check deletes it *only* if the transaction truly rolled back!
  4. **Fix HTTP 503 internal leak (`storage_err_to_app`):** Log sanitized error kind server-side (never raw URL or `object_key`) and return static `AppError::ExternalService("storage".into())`.
  5. **Fix log privacy invariant:** Remove raw `object_key` from `warn!`/`info!` calls in `document_service.rs:231,294` and `storage_reconciler.rs:120,256,259` (log `tenant_id`, `document_id`, or short SHA-256 key prefix).
  6. **Harden `delete()`:**
     - Lock-free pre-check on `uploaded_by` before `mark_deleting` when `!ctx.has(Permission::DocumentsDeleteAny)` (avoids wasted row locks & WAL bloat on unauthorized Member delete attempts).
     - Inside Step 1 tx (strictly after `mark_deleting` — preserves Lock Order D4), cancel active `ingestion_jobs` (`status = 'cancelled'`) immediately so workers stop paying OpenAI on the next batch.
     - Only execute Step 3 (`mark_deleted`) if Step 2 (`state.storage.delete`) returned `Ok(())`; wrap Step 3 entirely in best-effort error handling (`warn!` on error, never return 503 after successful delete).
  7. **Fix `list_page` & handlers:**
     - Split `document_repo::list_page` into 4 static branches `(cursor.is_some(), status.is_some())` with explicit `tenant_id = $1` (eliminates PostgreSQL generic-plan `$1 IS NULL OR` index defeat).
     - Reject partial cursors (`after_created_at.is_some() != after_id.is_some()`) and unknown `status` filters with `422 VALIDATION_ERROR`.
  8. **Fix `storage_orphans` repository (`document_repo.rs:369-434`):**
     - Truncate `err` via `err.chars().take(500).collect::<String>()` in `record_orphan` and `defer_orphan` (fixes SQLSTATE `23514` crash).
     - Log `tracing::error!` + increment `storage_orphan_record_failures_total` whenever `record_orphan` fails (never silent `let _ =`).
     - Replace `due_orphans` with atomic multi-replica `claim_due_orphans(pool, limit, claim_secs)` (`UPDATE storage_orphans SET claimed_until = now() + make_interval(secs => $2) WHERE object_key IN (SELECT object_key FROM storage_orphans WHERE dead_lettered_at IS NULL AND next_attempt_at <= now() AND (claimed_until IS NULL OR claimed_until < now()) ORDER BY next_attempt_at LIMIT $1 FOR UPDATE SKIP LOCKED) RETURNING ...`), and add `dead_letter_orphan` (`SET dead_lettered_at = now(), attempts = attempts + 1, last_error = $2, claimed_until = NULL`) instead of deleting abandoned rows.
- **[crates/common-storage/src/object_store_backend.rs](file:///e:/projects/anti/portfolio-engine/crates/common-storage/src/object_store_backend.rs#L41-L236) & [factory.rs](file:///e:/projects/anti/portfolio-engine/crates/common-storage/src/factory.rs#L21-L52):**
  - Abort multipart upload on `put_part(tail)` error in `ObjectStoreWriter::finish`, plus a cancellation-safe `Drop` guard spawning best-effort `abort()` if dropped unfinished.
  - Guard `part_size.max(1)`; configure `ClientOptions` (`connect_timeout = 5s`, `timeout = 30s`) on `AmazonS3Builder`; change `health()` to a 2s-timed `head("__health__")` (`Ok` or `NotFound` = healthy); require explicit `"memory"` in `factory.rs` (error on unknown backend instead of silent data-losing fallback); stream `list()` as `BoxStream` for batched Pass 3.
- **[storage_reconciler.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/storage_reconciler.rs), [app_state.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/app_state.rs), [main.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/main.rs), [worker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/worker.rs), [routes.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/routes.rs#L164-L166):**
  - **Delete `owner_pool` & `with_owner_pool` from `AppState` entirely.**
  - Split reconciler into:
    - `reconcile_runtime(state: &AppState)` (Pass 1 via `claim_due_orphans` + `is_object_key_live` + per-row error isolation + dead-lettering; Pass 2 via `claim_stuck_deleting_documents` + `finalize_deleted_document` — **100% `app_runtime`**, called by `worker.rs` with startup jitter).
    - `reconcile_with_deep(state: &AppState, owner_pool: &PgPool)` (runs Pass 1 + Pass 2 + streamed Pass 3 batching 500 aged keys per `SELECT object_key FROM documents WHERE object_key = ANY($1) AND deleted_at IS NULL` using `documents_object_key_uniq`, tracking `deep_deleted` and `dead_lettered`).
  - In `main.rs`: parse `reconcile-orphans [--deep]` *before* starting the HTTP server; connect a small `db_owner` pool (`max_connections = 2`) **only** when `--deep` is passed, then close it cleanly and exit.

---

## Workstream 3 — Phase 4A Ingestion Pipeline: UTF-8 Fix, Isolated PDF Parsing, AI Quotas & Resilience

### 3.1 Migration `017_harden_phase4_ingestion.sql`
**New file:** `apps/tenant-saas/migrations/017_harden_phase4_ingestion.sql` (forward-only, runs as `db_owner`).

1. **Widen `usage_records.operation` CHECK constraint** (reuses existing `011_usage_records.sql` table & `monthly_totals` query):
   ```sql
   ALTER TABLE public.usage_records
       DROP CONSTRAINT usage_records_operation_check,
       ADD CONSTRAINT usage_records_operation_check
           CHECK (operation IN ('rag_ask', 'rag_stream', 'ingestion_embed'));
   ```
2. **Fix `sweep_ingestion_jobs(p_batch integer, p_pending_stale_secs integer)`** (closes Rule B zombie requeue loop, adds ordered partial-index CTEs, clamps parameters):
   - Clamp `p_batch := LEAST(GREATEST(COALESCE(p_batch, 500), 1), 1000)` and `p_pending_stale_secs := GREATEST(COALESCE(p_pending_stale_secs, 300), 30)`.
   - **Rule A (self-healing exhaustion):** Fail any non-deleted job with `j.attempts >= j.max_attempts` where `(j.status = 'processing' AND j.locked_until < now()) OR j.status IN ('pending', 'retry_scheduled')`.
   - **Rule B (guarded + ordered):** Add `AND j.attempts < j.max_attempts` and split into 3 separate ordered CTEs hitting each partial index in `004_ingestion.sql` cleanly (`ORDER BY locked_until`, `ORDER BY available_at`, `ORDER BY last_enqueued_at`), each bounded by `p_batch` and `FOR UPDATE OF j, d SKIP LOCKED`.
3. **Outbox dead-letter retention index:**
   ```sql
   CREATE INDEX outbox_dead_lettered_idx
       ON public.outbox_events (dead_lettered_at)
       WHERE dead_lettered_at IS NOT NULL;
   ```

### 3.2 Fix Guaranteed UTF-8 Panic & Self-Re-Exec Isolated PDF Parsing
- **[ingestion/parser.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/parser.rs#L114-L122,L184-L198,L297-L335):**
  1. **Fix byte-8 UTF-8 panic in `plain_numbered_heading`:**
     ```rust
     if trimmed
         .as_bytes()
         .get(..kw.len())
         .is_some_and(|prefix| prefix.eq_ignore_ascii_case(kw.as_bytes()))
     {
         let after_kw = trimmed[kw.len()..].trim_start();
     ```
  2. **Fix CommonMark inline code fence bug:** Reject backticks inside the info string in `fence_marker`.
  3. **Differentiate `ParseError::TooManyPages` vs `ParseError::TooLarge`** for accurate `failure_detail`.
  4. **Pre-flight PDF structural guards (`lopdf`):** Before extracting text:
     - Parse document structure (`lopdf::Document::load_mem(bytes)`), check `doc.get_pages().len() <= limits.max_pdf_pages` **immediately** (eliminates `O(P²)` work).
     - Inspect stream filter chains & enforce a cumulative decompressed byte cap (stops `FlateDecode`/`LZWDecode` OOM bombs).
     - Walk `/Parent` pointers and `/Resources /XObject` `/Do` references with visited-set cycle detection & max depth (`16`) (stops stack-overflow aborts & exponential DAG bombs).
     - Extract page-by-page over explicit sorted page numbers, returning `ParseError::Corrupt` if any page fails (eliminates silent mid-document truncation) and aborting early if cumulative chars exceed `limits.max_chars`.
  5. **Self-re-exec subprocess isolation (D4):**
     - Add a 4-line early dispatch at the very top of [worker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/worker.rs#L20) (before `AppConfig::load()` or DB/Redis init):
       ```rust
       if std::env::args().nth(1).as_deref() == Some("--internal-parse-pdf") {
           return tenant_saas::ingestion::parser::run_pdf_subprocess_main();
       }
       ```
     - `parse_pdf_isolated(bytes, limits, timeout)` spawns `tokio::process::Command::new(std::env::current_exe()?)` with `--internal-parse-pdf`, `.env_clear()` (zero secrets/DB/S3 credentials inherited!), `.kill_on_drop(true)`, Linux `RLIMIT_AS` / `RLIMIT_CPU` / `RLIMIT_STACK` via `pre_exec` (on `#[cfg(unix)]`), pipes PDF bytes to `stdin`, and reads JSON pages framed with a sentinel/dedicated output channel (completely trapping `pdf-extract`'s raw `println!` noise!).
     - In `ingestion_service::parse_document`: bound `parse_slots.acquire_owned()` with a timeout; on `parse_timeout_secs`, dropping the child kills the OS process immediately and **always releases the `parse_slots` permit**.
     - Limit `ParseTimeout` to at most 1 retry (or classify as `Permanent` after 1 retry) so poison PDFs don't waste 5 timeouts.
     - Keep `parser::parse()` working in-process for fast unit tests; add dedicated integration test exercising the real subprocess timeout kill + permit recovery.
- **[ingestion/normalize.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/normalize.rs#L11-L72):**
  - Check raw byte/char budget early in `parse_text`/`parse_markdown` before double-normalizing; remove redundant second `normalize_newlines` + `strip_control_chars`; stream `join_hyphenated` without allocating `4×` `Vec<char>`.
  - Normalize common PDF ligatures (`ﬁ`→`fi`, `ﬂ`→`fl`, `ﬀ`→`ff`, `ﬃ`→`ffi`, `ﬄ`→`ffl`) and strip `\u{00AD}` (soft hyphen) / `\u{200B}` (ZWSP) so PDF lexical search matches accurately.

### 3.3 Chunker Performance (`O(M²)` Fix) & Safety
- **[ingestion/chunker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/chunker.rs#L116-L374) & [ingestion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs#L367-L394):**
  - Replace quadratic `O(M²)` re-tokenization in `chunk_section_run` and `overlap()` with a running piece token sum fast-path (only calling exact `bpe.encode_ordinary` when `sum_tokens + piece.tokens + 4 >= target_tokens`).
  - Emit chunks incrementally per paragraph so `max_chunks` aborts immediately instead of tokenizing 5M chars up front; return `(String, usize)` from `hard_split` to avoid re-tokenizing in `emit()`; fix `section_chunk_index` numbering gap on whitespace-only hard splits.
  - Wrap `chunk_document` in `tokio::time::timeout(Duration::from_secs(cfg.parse_timeout_secs), ...)`.

### 3.4 Ingestion AI Usage Metering, Quota Gate, Per-Batch Retry & Model Hygiene
- **[domain/rag.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/rag.rs), [domain/ingestion.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/ingestion.rs), [ai/embedding.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/embedding.rs#L95-L115), [ai/openai.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/openai.rs#L60-L180), [ingestion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs#L400-L561):**
  1. **Usage Metering & Monthly AI Quota (D5):**
     - Add `RagOperation::IngestionEmbed` (`"ingestion_embed"`) and `FailureCode::QuotaExceeded` (`Permanent` — user retries after quota reset/upgrade).
     - Change `embed_in_batches` to accept `&[&str]` (eliminating full-document `String` clone at `ingestion_service.rs:407`), call `p.embed_with_usage(...)`, and return `BatchEmbedOutput { vectors, prompt_tokens }` (falling back to chunk `token_count` sum when provider omits `usage`).
     - In `document_service::upload` and `retry`: run a fast monthly AI quota pre-check (`usage_repo::monthly_totals` + `check_monthly_ai_quota`) so over-quota tenants fail fast with `429 QUOTA_EXCEEDED` before storing/enqueuing.
     - In `ingestion_service::embed`: check `check_monthly_ai_quota` in a short tx before calling the provider; record actual embedding tokens & estimated USD cost (`RagConfig::embedding_cost_per_1k`) into `usage_records` inside `persist()` (and best-effort on partial-batch failure so failed retries are accounted for).
     - Emit `ai_embed_requests_total` and `ai_embed_duration_seconds` from ingestion too (unblinding Dashboard 05 and `EmbeddingProviderErrorRateElevated`).
  2. **Per-Batch Retry, Token-Budgeted Batching & `embedding_breaker`:**
     - Add `embedding_breaker: CircuitBreaker` to `AppState` (exposed in `/metrics` alongside `llm_breaker`).
     - Add bounded per-batch retry (up to 3 retries with exponential backoff + jitter + `Retry-After` / `x-ratelimit-reset-*` header support) inside `embed_in_batches`, checking the background `lease_lost` flag between retries so a single `429` on batch 63 never throws away 1,984 paid vectors.
     - Cap batches by **both** `embedding_batch` item count and `max_tokens_per_batch` (default `100_000`), validate safe upper bounds in `IngestionConfig::validate()` (`chunk_target_tokens <= 8191`, `embedding_batch <= 2048`), send `"dimensions": self.dim` for `text-embedding-3-*`, classify HTTP `408`/`425` and truncated-JSON responses as `Transient`, send `api-key` header for classic Azure `api_version` endpoints, and preserve sanitized `EmbeddingError` reasons in logs/`failure_detail`.
  3. **Model Hygiene, `promotion_fenced` & Persistence Safety:**
     - Prefix fake provider model name as `fake:<model>`, forbid `EMBEDDING_PROVIDER=fake` in `production`, store `deps.state.embedder.model()`.
     - Check `tenants.promotion_fenced` early before `embed()`; if fenced at `persist()`, release the lease cleanly via `schedule_retry` with a short 15s delay (without consuming a retry attempt) instead of `Stop::Unavailable` (which stranded leases 5 min and risked `ATTEMPTS_EXHAUSTED`).
     - In `persist()`, only map `AppError::ExternalService(_)` to `Stop::Unavailable`; map deterministic DB/internal errors to `Stop::Failed { code: FailureCode::Internal, .. }` so the lease releases immediately with real diagnostics.
     - Add explicit `AND tenant_id = $2` in [chunk_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/chunk_repo.rs#L36-L67) (`delete_for_document`, `count_for_document`).
     - Wrap `storage.get()` in a timeout and move `Sha256::digest` into `spawn_blocking`.

---

## Workstream 4 — Phase 4B Worker Shutdown, Redis Self-Healing, Lease Heartbeat, Outbox & Observability

### 4.1 True Worker Graceful Shutdown & Supervisor Cleanup
- **[workers/ingestion_consumer.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/ingestion_consumer.rs#L45-L159), [workers/supervisor.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/supervisor.rs#L23-L200), [bin/worker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/worker.rs#L88-L94):**
  - Track all spawned delivery tasks in a `tokio::task::JoinSet` inside `ingestion_consumer::run` (reaping completed tasks continuously so the set stays bounded). On `cancel.cancelled()`, stop reading new stream entries, drain all in-flight tasks in the `JoinSet` until empty (bounded by `config.shutdown.grace_secs` in `supervisor::run`), and only then return before `state.db.close()`.
  - In `supervise_with_delay`: run the inner task via an abort-on-drop `JoinSet` so `tasks.abort_all()` genuinely cancels inner loops if grace timeout expires; check `cancel.is_cancelled()` before logging `"exited, restarting"`; downcast and log panic payloads; add capped exponential restart backoff (`1s → 30s`, resetting after 60s uptime); reuse `state.rag_tokenizer` (`Arc<CoreBPE>`) across restarts when models match `cl100k_base`.

### 4.2 Self-Healing Redis `NOGROUP` Recovery & Non-Blocking Startup
- **[crates/common-messaging/src/error.rs](file:///e:/projects/anti/portfolio-engine/crates/common-messaging/src/error.rs#L14-L25), [streams.rs](file:///e:/projects/anti/portfolio-engine/crates/common-messaging/src/streams.rs#L108-L211), [supervisor.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/supervisor.rs#L79-L105):**
  - Add `StreamError::NoGroup(String)` matching `error.code() == Some("NOGROUP")`, and map Redis `LOADING`/`READONLY`/`BUSY`/`CLUSTERDOWN` to `StreamError::Unavailable` (transient `WARN`).
  - On `StreamError::NoGroup` in `StreamClient` (`read`, `reclaim`, `stats`), automatically invoke `ensure_group().await` (`XGROUP CREATE ... 0 MKSTREAM`) and retry once — permanently eliminating deadlocks after Redis restart/flush!
  - Move initial `ensure_group()` out of blocking `supervisor::run` startup into `ingestion_consumer::run` so `sweeper`, `storage_reconciler`, `outbox_publisher`, and `heartbeat` always start immediately even during a Redis outage.

### 4.3 Background Job Lease Heartbeat
- **[ingestion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs#L193-L200,L400-L450) & [crates/common-config/src/lib.rs](file:///e:/projects/anti/portfolio-engine/crates/common-config/src/lib.rs#L217-L222):**
  - Spawn a per-job background lease-renewal task (wrapped in an abort-on-drop guard tied to `run_pipeline`) ticking every `job_lease_secs / 3` across **all** stages (`download`, `parse`, `chunk`, `embed`), setting an `Arc<AtomicBool>` `lease_lost` flag if `extend_lease` returns `Ok(false)`.
  - Eliminates both lease expiration during slow downloads/parses/chunks and 63 redundant `extend_lease` DB transactions on fast 2,000-chunk embeddings.
  - Enforce `job_lease_secs >= parse_timeout_secs + 60` in `IngestionConfig::validate()`.

### 4.4 Outbox Pipelining, Fenced Release & Lock-Safe Purge
- **[crates/common-messaging/src/streams.rs](file:///e:/projects/anti/portfolio-engine/crates/common-messaging/src/streams.rs#L122-L140), [outbox_publisher.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/outbox_publisher.rs#L82-L170), [outbox_repo.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/repositories/outbox_repo.rs#L51-L145):**
  - Add `StreamClient::publish_batch` using `redis::pipe()` (1 RTT per 50-row batch instead of 50 sequential RTTs).
  - Return `claimed_until` from `claim_batch` and fence `outbox_repo::release` with `AND claimed_until = $2` so a slow expired publisher can never unclaim another replica's active rows.
  - Never `?`-abort on `dead_letter` error before calling `mark_published` for already-`XADD`ed rows in the batch.
  - Add jitter to backoff; when Redis is unavailable, probe `streams.health().await` before calling `claim_batch` (eliminating Postgres WAL/dead-tuple churn during Redis outages).
  - Fix `outbox_repo::purge_published` with `ORDER BY published_at LIMIT $2 FOR UPDATE SKIP LOCKED` (prevents multi-replica `40P01` deadlocks) and prune dead-lettered rows older than 30 days.

### 4.5 Worker Health Probes, Metrics & Alert Accuracy
- **[bin/worker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/bin/worker.rs#L16-L86), [supervisor.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/supervisor.rs#L269-L294), [sweeper.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/workers/sweeper.rs#L38-L66), [handlers/metrics.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/handlers/metrics.rs#L19-L44), [infra/observability/prometheus/alerts.yml](file:///e:/projects/anti/portfolio-engine/infra/observability/prometheus/alerts.yml#L48-L61), [.env.example](file:///e:/projects/anti/portfolio-engine/.env.example#L203):**
  - Enable `WORKER_METRICS_PORT=9091` by default in `.env.example` / Compose (fail fast on bind error when explicitly configured), serving `/health/live`, `/health/ready` (checking DB, Redis, and not shutting down), and worker-scoped `/metrics` (omitting API-only `rag_active_streams` and `llm` breaker gauges).
  - Fix `outbox_oldest_event_age_seconds`: only update inside `if let Some((pending, oldest)) = backlog` — **never** overwrite with `0.0` when PostgreSQL is unreachable!
  - Export `ingestion_stream_len`, `ingestion_stream_pending`, `ingestion_jobs_in_flight`, `ingestion_sweeper_jobs_total{action=...}`, `worker_dependency_up{dependency=...}`, `storage_orphans_dead_lettered_total`, `storage_orphan_record_failures_total`, and `db_pool_connections_max`.
  - Fix `PostgresPoolSaturation` in `alerts.yml` to divide active connections by `db_pool_connections_max` (not lazy `db_pool_connections_size`).
  - Bump `BACKGROUND_CONNECTIONS` from `3` to `4` (accounting for `heartbeat_loop`) and add empty-`HOSTNAME` fallback in `worker_id()`.

---

## Consciously Deferred (Not Over-Engineered Now)

These low-impact / premature items from the raw audit are intentionally excluded from this pass to keep the codebase lean and modular:
- **Dedicated `tenant_invitations` table with expiring email tokens** → add when transactional email (SES/Postmark) is wired.
- **Auto-replacing `failed` (`OBJECT_MISSING`/`OBJECT_CORRUPT`) docs on duplicate upload** → keep explicit `DELETE` + re-upload.
- **Absolute `family_expires_at` refresh-token ceiling & refresh-token pruning cron** → low urgency until production user scale grows.
- **Splitting `app_runtime` into separate `api_runtime` and `worker_runtime` Postgres roles** → documented in ADR-007; defer unless compliance requires it.
- **Wrapping every Phase 2 `Path<Uuid>`/`Query` extractor, `Cache-Control: no-store` on `/auth/me`, `XGROUP DELCONSUMER`, CJK sentence splitters, `vector_literal` capacity tweak, and `UploadValidator` zero-copy carry micro-optimization** → nice-to-have polish backlog.

---

## Verification Plan, CI Guards & Docs Sync

### Automated Regression Tests (New & Updated)

| Area | Key Assertions |
|---|---|
| **Phase 1–2** | Owner/Admin `GET /tenants/{id}/members` returns `200 OK`; `XFF` real-proxy `hops=1/2`, multi-header, and IPv4-mapped IPv6 unit + integration tests; `PATCH /tenants/{id}` rejects `plan` mutation, bad `status` (`422`), and slug conflict (`409`); `PATCH /members` rejects `invited → active` and invalid status (`422`); concurrent Owner demotions serialize cleanly (1× `200`, 1× `409 LAST_OWNER`, zero `40P01`); `Member`/`Viewer` self-leave succeeds; disabled user rejected on all 5 `AuthUser` endpoints; suspended tenant invite accept rejected; concurrent `refresh` + `logout` leaves zero valid child tokens; `CircuitBreaker::is_open_snapshot()` never closes open breaker & half-open permits 1 probe; `serve_with_shutdown` with `readiness_drain_secs = 0` exits cleanly. |
| **Phase 3** | Streaming upload rejects bad PDF magic bytes / oversized chunked body without buffering full file, rejects >4 KiB `title` and `\0`/Bidi chars (`422`), and survives past the 30s standard timeout; concurrent uploads at quota cap enforce exact `max_documents` and `max_storage_bytes`; `Viewer` denied upload/retry *before* consuming tenant `Upload` rate limit; `documents.id` matches `object_key` UUID; S3 503 hides URL/bucket/`object_key`; >500-char S3 error records/defers orphan without `23514`; Pass 1 skips live keys & dead-letters at max attempts; Pass 2 runs via `app_runtime` with zero `owner_pool`; Pass 3 `--deep` removes aged unreferenced keys via `documents_object_key_uniq`; `DELETE` cancels active `ingestion_jobs` immediately & keeps `status = 'deleting'` if S3 delete fails; `GET /documents` validates partial cursors & invalid `status` (`422`). |
| **Phase 4A** | `plain_numbered_heading` parses CJK (`"公司员工手册"`) & `"Cafés — Overview"` without panic; self-re-exec `--internal-parse-pdf` kills hung PDF on timeout & releases `parse_slots`; `FlateDecode` bomb & XObject cycle PDF fail cleanly with `PARSE_FAILED` without crashing worker; mid-doc corrupt page fails instead of truncating; PDF ligatures (`ﬁ`/`ﬂ`) match FTS search; ingestion records `usage_records(operation='ingestion_embed')` & enforces monthly AI quota; single batch 429 retries in-place without losing prior batches; `promotion_fenced` parks cleanly in `retry_scheduled`; `Chunker` scales linearly on 10k short lines. |
| **Phase 4B** | Worker graceful shutdown drains an in-flight job to commit & `XACK` before exit; Redis `FLUSHALL` / stream delete mid-run auto-heals via `NOGROUP` → `ensure_group()`; Sweeper Rule B never requeues `attempts >= max_attempts` (tested with batch overflow & lock contention); background lease heartbeat keeps lease alive during slow parse; fenced outbox `release` ignores stale `claimed_until`; worker `/health/live`, `/health/ready`, and `/metrics` verified; `outbox_oldest_event_age_seconds` stays non-zero on DB error. |

### CI & Docs Sync
- **[.github/workflows/ci.yml](file:///e:/projects/anti/portfolio-engine/.github/workflows/ci.yml):** Assert Phase 2 RLS (`tenants`, `memberships`, `users`), `SECURITY DEFINER` lockdown on Phase 2 + Pass 2 functions, `app_runtime` denied `UPDATE (plan)` on `tenants` and immutable columns on `documents`, and `promtool check rules`.
- **Docs:** Update [docs/runbooks/orphan-cleanup.md](file:///e:/projects/anti/portfolio-engine/docs/runbooks/orphan-cleanup.md) (`--deep`, least-privilege Pass 2, log fields), [docs/adr/ADR-006-upload-ordering-deduplication-orphans.md](file:///e:/projects/anti/portfolio-engine/docs/adr/ADR-006-upload-ordering-deduplication-orphans.md), [docs/architecture/ingestion.md](file:///e:/projects/anti/portfolio-engine/docs/architecture/ingestion.md) (`p4-v2`, self-re-exec PDF isolation, lease heartbeat, worker probes), and [README.md](file:///e:/projects/anti/portfolio-engine/README.md).

### Final Gates
1. `cargo fmt --all --check`
2. `cargo clippy --workspace --all-targets --all-features -- -D warnings`
3. `sqlx migrate run` on fresh DB + existing DB (`015` → `017`)
4. Full `cargo test --workspace` (unit, integration, concurrency, failure-injection, security)
5. `promtool check rules infra/observability/prometheus/alerts.yml` + `scripts/backup-restore-drill.ps1`
