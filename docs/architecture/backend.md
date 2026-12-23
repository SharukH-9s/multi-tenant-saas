# End-to-End Backend Architecture

This document describes the **implemented** backend architecture of `portfolio-engine` (`apps/tenant-saas` + `crates/common-*`) through Phases 1–8, layout-aware PDF parsing (Docling), selective vision enrichment (`vision-v2`), and grounded RAG (`rag-v4`).

**Pipeline deep dives:**
- [Ingestion & Docling / Vision Pipeline](ingestion.md)
- [Hybrid Search & Option B.1 Routing](search.md)
- [RAG Pipeline (`rag-v4`)](rag.md)

---

## 1. Crate & Binary Topology

```text
crates/
├── common-config       Typed env loading + startup cross-field validation (AppConfig)
├── common-errors       AppError hierarchy, client-safe HTTP status/JSON envelope, AppErrorMarker
├── common-auth         Argon2id semaphore-bounded hashing, JWT issue/verify, RBAC Role/Permission, TenantContext
├── common-telemetry    Structured JSON tracing, OpenTelemetry OTLP exporter, Prometheus exporter
├── common-database     PgPool builder + micro-scoped tx helpers (begin_user_tx, begin_tenant_tx, begin_system_tenant_tx)
├── common-storage      FileStorage trait (S3/MinIO via object_store, local FS, in-memory)
└── common-messaging    IngestionEvent schema + Redis Streams producer/consumer client (NOGROUP auto-heal)

apps/tenant-saas/
├── src/main.rs         tenant-saas-api (HTTP server + dev auto-migrate + reconcile-orphans CLI)
├── src/bin/worker.rs   tenant-saas-worker (supervised outbox, consumer, sweeper, reconciler, --internal-parse-pdf)
└── src/bin/promote.rs  promote-tenant (5-phase live Option B.1 dedicated-schema migration/rollback/cleanup CLI)
```

### Layering Rules inside `apps/tenant-saas/src/`

```text
routes.rs + middleware.rs
   │
   ▼
handlers/        HTTP/JSON/multipart/SSE extraction, rate-limit headers, response mapping (no SQL)
   │
   ▼
services/        Orchestration, micro-scoped transactions, circuit breakers, Redis cache, audit emission
   │
   ├──► domain/      Pure business rules (quotas, search query/RRF, RAG prompts/citations/grounding, audit builders)
   ├──► ai/          DB-free provider traits & HTTP/fake clients (EmbeddingProvider, LlmProvider, VisionProvider)
   ├──► ingestion/   PDF pre-flight, PdfParser (builtin | docling), docling_mapper, figure_filter, normalize, chunker
   └──► repositories/ Parameterized SQLx queries bound to active transactions (zero business logic)
```

- `domain/` and `ai/` contain **zero** Axum or SQLx types.
- Background workers live in `workers/` (`supervisor`, `outbox_publisher`, `ingestion_consumer`, `sweeper`) and invoke `services/`.

---

## 2. Shared Runtime State (`AppState`)

`AppState::new` (`apps/tenant-saas/src/app_state.rs`) constructs every shared dependency once at startup:

- **Database & Auth:** `PgPool` (`app_runtime`), `TokenService`, `PasswordService`.
- **Storage & Rate Limiting:** `Arc<dyn FileStorage>`, Redis-backed `RateLimiter` (auth fail-open; tenant endpoints fall back to conservative local token buckets).
- **AI & Parsing Backends + Circuit Breakers:**
  - `embedder: Arc<dyn EmbeddingProvider>` + `embedding_breaker: CircuitBreaker` + `embedding_cache: Arc<EmbeddingCache>`
  - `llm: Arc<dyn LlmProvider>` + `llm_breaker: CircuitBreaker`
  - `pdf_parser: Arc<dyn PdfParser>` (`builtin` or `docling`) + `docling_breaker: CircuitBreaker`
  - `vision: Option<Arc<dyn VisionProvider>>` (`disabled`, `openai`, or `fake` [non-prod]) + `vision_breaker: CircuitBreaker`
- **Bounded Concurrency & Budgeting:** `upload_slots` (`16`), `rag_stream_slots` (global semaphore), `tenant_stream_slots` (per-plan cap), cached `rag_tokenizer: Arc<CoreBPE>`.
- **Observability & Shutdown:** `metrics_handle`, `shutting_down: Arc<AtomicBool>`, `shutdown_token: CancellationToken`.

---

## 3. HTTP Request Lifecycle, Middleware & Routes

`routes::build_router` wires layers in order from outermost to innermost:

1. `SetRequestIdLayer` / `TraceLayer` (`http_request` span with `method`, `uri`, `request_id`) / `PropagateRequestIdLayer`.
2. `inject_request_id`: rewrites `AppError` JSON bodies with `error.request_id`.
3. `record_http_metrics`: Prometheus request counters and duration histograms.
4. `enforce_route_timeout`: `30 s` standard routes, `120 s` `POST /documents` multipart uploads, `max(30 s, 2 * LLM_TIMEOUT_SECS + 15 s)` for RAG endpoints.

### Route Map

- **Operational:** `GET /health/live`, `GET /health/ready` (`503` when DB down or `shutting_down`), `GET /health/dependencies`, `GET /metrics` (optional bearer `METRICS_AUTH_TOKEN`).
- **Identity (`/api/v1/auth` & `/api/v1/invitations`):** registration, login, refresh rotation with replay family revocation, logout, `/auth/me` (`Cache-Control: no-store`), tenant creation/listing, invitations & memberships.
  - Supports optional browser cookie mode (`X-Auth-Mode: cookie`) with `HttpOnly` refresh cookies (`Path=/api/v1/auth`, `SameSite=Lax`, configurable `Secure`) and strict `Sec-Fetch-Site` / `Origin` CSRF validation on cookie refresh/logout.
- **Tenant-Scoped (`/api/v1/tenants/{tenant_id}/...`):**
  - `documents` (multipart upload, list, get, status, retry, delete)
  - `search` (`POST /search`)
  - `rag` (`POST /rag/ask`, `POST /rag/ask/stream`)
  - `usage` (`GET /usage`)
  - `audit` (`GET /audit-logs`)
  - `members` & `invitations`

---

## 4. Auth, Tenant Isolation & Option B.1 Data Routing

```text
Incoming HTTP Request
  ├─ AuthUser extractor: verifies Bearer JWT -> Principal { user_id }
  └─ TenantCtx extractor (tenant_resolver::resolve):
       Opens one short begin_user_tx(&db, user_id)
       Loads user status + active membership + role + tenant status + plan + dedicated_schema
       Returns RequestContext { TenantContext, ChunkTarget (Shared | Dedicated), TenantPlan }
       Commits & releases connection before handler logic runs
```

- **Defense-in-Depth Isolation:**
  - Long-running `tenant-saas-api` and `tenant-saas-worker` connect as `app_runtime` (no `SUPERUSER`, no `BYPASSRLS`).
  - `begin_tenant_tx` sets `app.current_tenant_id` (and `app.current_user_id`), enabling PostgreSQL Row-Level Security across all tenant tables **plus** explicit `WHERE tenant_id = $1` predicates in repository SQL.
  - Cross-tenant or nonexistent tenant IDs return identical `404 NOT_FOUND` responses to prevent existence enumeration.
  - **Option B.1 Dedicated Schemas:** Promoted enterprise tenants route chunk reads/writes via `ChunkTarget::Dedicated(ValidatedSchema)` (`tenant_<uuid_hex>.document_chunks`) with single-tenant `CHECK` constraints, while `public.documents` and `public.lexical_search_chunks` preserve unified metadata and GIN lexical indexing.
  - **Cross-Tenant Exceptions (`db_owner` only):** `sweep_ingestion_jobs()`, `reconcile-orphans --deep`, and `promote-tenant` run explicitly scoped `SECURITY DEFINER` or migration-role operations.

---

## 5. End-to-End Platform Data Flow

```text
1. UPLOAD & INGESTION (Async)
   POST /documents ─► stream & sniff bytes ─► object storage (S3/MinIO)
                   ─► [tx] insert documents + ingestion_jobs + outbox_events + audit_logs
                   ─► 202 Accepted
   tenant-saas-worker:
     outbox_publisher ─► Redis Stream ─► ingestion_consumer
     ─► pre-flight + Docling/builtin PDF parse + figure_filter + Vision (vision-v2)
     ─► chunk (p4-v3) ─► embed (quota + breaker + lease heartbeat)
     ─► [tx] persist chunks + usage_records (ingestion_embed, ingestion_vision) + ready

2. HYBRID SEARCH & GROUNDED RAG (Sync / SSE)
   POST /search | /rag/ask | /rag/ask/stream
     ─► rate limit + quota check
     ─► embed query (Redis emb:v1 cache, fail-open -> lexical_only fallback)
     ─► [micro-tx] HNSW vector CTE + GIN lexical_search_chunks ─► Rust RRF ─► hydrate
     ─► (RAG) CoreBPE context assembly ─► LLM /ask (+ risk-triggered verifier) or SSE stream
     ─► [micro-tx] append-only usage_records
```

---

## 6. Database Schema & Migrations (`001..017`)

| Migrations | Area | Key Tables / Functions |
|---|---|---|
| `001`–`002` | Foundation & Identity | `users`, `tenants`, `memberships`, `refresh_tokens`, `app_runtime` role & RLS GUC helpers |
| `003`–`005` | Documents & Ingestion | `documents`, `document_chunks` (`vector(1536)` + `tsvector`), `storage_orphans`, `ingestion_jobs`, `outbox_events`, `sweep_ingestion_jobs()` |
| `006` | Hybrid Search | HNSW `vector_cosine_ops` + GIN `tsv_content` indexes |
| `007`–`010`, `013` | Option B.1 Dedicated Schemas | `tenants.dedicated_schema` unique index, `promotion_fenced`, `provision_dedicated_schema*()` |
| `011`–`012`, `017` | Usage & Audit | Append-only `usage_records` (`rag_ask`, `rag_stream`, `ingestion_embed`, `ingestion_vision`), `audit_logs` |
| `014`–`016` | Performance & Hardening | `PARALLEL SAFE` RLS helpers, `public.lexical_search_chunks()`, Phase 1–4 constraint hardening |

---

## 7. Graceful Shutdown & Observability

- **Telemetry:** JSON logs never record passwords, tokens, API keys, raw questions, chunk contents, or LLM answers. `common-telemetry` exports OpenTelemetry OTLP spans (`reqwest-blocking-client`) and Prometheus `/metrics` (`http_*`, `ai_*`, `rag_*`, `rate_limit_*`, `db_pool_*`).
- **API Shutdown (`serve_with_shutdown`):** flips `shutting_down = true` (`503` on `/health/ready`), waits `SHUTDOWN_READINESS_DRAIN_SECS`, drains active HTTP requests and SSE streams up to `SHUTDOWN_GRACE_SECS`, cancels remaining streams via `shutdown_token`, and closes `PgPool`.
- **Worker Shutdown:** cancels `CancellationToken`, stops reading Redis streams, drains in-flight ingestion tasks to commit + `XACK`, and exits cleanly (any unfinished jobs recover via lease expiry in the sweeper).
