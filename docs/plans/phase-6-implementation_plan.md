# Implementation Details: Phase 6 — RAG, SSE Streaming, Citations & Usage Tracking
> **Multi-Tenant AI SaaS Platform — Phase 6**  
> Covers: `RagConfig`, migration `011_usage_records.sql`, pure `domain/rag.rs`, `LlmProvider` (`OpenAiLlm` + `FakeLlm`), micro-scoped `rag_service.rs`, `POST /rag/ask`, `POST /rag/ask/stream`, `GET /usage`, and Phase 6 integration & cross-tenant security suites.

---

## 1. Overview

Phase 6 adds end-to-end Retrieval-Augmented Generation with Server-Sent Events (SSE) streaming, DB-verified citations, prompt-injection framing, and append-only tenant usage tracking, while preserving every architectural invariant established in Phases 1–5 (`ADR-009`).

### Architecture Principles
- **Micro-scoped transactions (§7.3.1)** — retrieval delegates directly to `search_service::search_with_options(..., SearchOptions { include_snippets: false })` (skipping `ts_headline()` snippet CPU work since RAG consumes full chunk `content`, cutting P95 hydration latency 15×–41× at 100k chunks), which commits and releases the PostgreSQL connection before any LLM network I/O begins. Usage persistence runs afterward in its own short `begin_tenant_tx` (best-effort with structured `tracing::error!` fallback). Zero DB connections are held during LLM generation.
- **Zero new dependencies** — `OpenAiLlm` (`openai_llm.rs`) builds directly on existing `reqwest` with separate completion vs streaming HTTP clients, bounded 256 KiB SSE line parsing, and instant upstream cancellation via `mpsc::Sender::closed()`. `futures-util` was already in the workspace lockfile.
- **Pure domain core** — `domain/rag.rs` has zero `sqlx`/`axum` dependencies and owns query validation, `tiktoken-rs` exact context token budgeting (using a cached `CoreBPE` in `AppState`), XML fence escaping (`</source`, `</question`), deterministic `[N]` citation verification, and cost estimation.
- **Zero-context short-circuit & verified citations** — empty retrieval returns a deterministic abstention (`finish_reason = "no_context"`) with `0` LLM calls. Streaming emits a metadata-only `sources` preview in `event: message_start` (no chunk text or `object_key`), streams `token` deltas immediately for minimal TTFT, and emits verified `event: citation` frames post-stream with hallucinated `[99]` markers dropped.
- **Enterprise-safe resilience** — single configured provider (honoring §14.6 DPA boundaries), 1 pre-stream retry on transient `429`/`5xx`/connect errors, shared atomic `CircuitBreaker` (`AppState.llm_breaker`, 3 failures → 30 s open), and a `tokio::sync::Semaphore` stream cap (`RAG_MAX_CONCURRENT_STREAMS`, default 64, returning `429 Retry-After: 5`).
- **Append-only usage with RLS** — `usage_records` grants `SELECT, INSERT` only to `app_runtime` (no `UPDATE`/`DELETE`) with `ENABLE ROW LEVEL SECURITY`. `GET /usage` enforces `UsageViewAll` (Owner/Admin → `scope = "tenant"`) vs `UsageViewOwn` (Member → `scope = "self"`) vs `403` (Viewer).
- **Strict logging hygiene (L14)** — neither `usage_records` nor any log line ever contains raw questions, chunk content, prompts, LLM answers, object keys, or API keys.

---

## 2. Files Produced & Updated

| File | Purpose |
|---|---|
| [`docs/adr/ADR-009-rag-streaming-and-usage.md`](../adr/ADR-009-rag-streaming-and-usage.md) | Architectural decisions R1–R6 and explicit trade-offs / revisit conditions |
| [`crates/common-config/src/lib.rs`](../crates/common-config/src/lib.rs) | `RagConfig` (`LLM_*` and `RAG_*` env vars, redacted `Debug`, validation) wired into `AppConfig` |
| [`.env.example`](../.env.example) | Documented Phase 6 `LLM_*` and `RAG_*` environment variables |
| [`apps/tenant-saas/migrations/011_usage_records.sql`](../apps/tenant-saas/migrations/011_usage_records.sql) | Append-only `usage_records` table, tenant/actor indexes, `SELECT, INSERT` grants, and RLS policies |
| [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) | Added `usage_records` to CI RLS verification and `app_runtime` `UPDATE`/`DELETE` denial assertions |
| [`apps/tenant-saas/src/domain/rag.rs`](../apps/tenant-saas/src/domain/rag.rs) | Pure RAG domain: `RagQuery`, `assemble_context` (`tiktoken-rs`), XML prompt fencing, `extract_verified_citations`, `estimate_cost_usd`, SQL `CHECK` parity test |
| [`apps/tenant-saas/src/ai/embedding.rs`](../apps/tenant-saas/src/ai/embedding.rs), [`openai.rs`](../apps/tenant-saas/src/ai/openai.rs), [`fake.rs`](../apps/tenant-saas/src/ai/fake.rs) | Backwards-compatible `EmbeddingProvider::embed_with_usage` returning optional query embedding token count |
| [`apps/tenant-saas/src/ai/llm.rs`](../apps/tenant-saas/src/ai/llm.rs), [`openai_llm.rs`](../apps/tenant-saas/src/ai/openai_llm.rs), [`fake_llm.rs`](../apps/tenant-saas/src/ai/fake_llm.rs), [`mod.rs`](../apps/tenant-saas/src/ai/mod.rs) | `LlmProvider` trait, OpenAI-compatible HTTP/SSE client (OpenAI, Azure AI Foundry, vLLM, OpenRouter), deterministic offline `FakeLlm`, and `build_llm` factory |
| [`apps/tenant-saas/src/app_state.rs`](../apps/tenant-saas/src/app_state.rs) | Added `llm`, `llm_breaker`, `rag_stream_slots`, `rag_tokenizer`, plus `with_llm` / `with_rag_stream_slots` test builders |
| [`apps/tenant-saas/src/services/search_service.rs`](../apps/tenant-saas/src/services/search_service.rs) | Exposes `SearchOutcome.embedding_tokens` via `embed_with_usage` |
| [`apps/tenant-saas/src/repositories/usage_repo.rs`](../apps/tenant-saas/src/repositories/usage_repo.rs) | Append-only `insert` and aggregated `summary` (`UsageTotals` + `ModelUsageRow`) under `begin_tenant_tx` |
| [`apps/tenant-saas/src/services/rag_service.rs`](../apps/tenant-saas/src/services/rag_service.rs) | Non-streaming `ask` and SSE streaming `ask_stream` orchestration, timeouts, disconnect cancellation, circuit breaker, best-effort usage persistence |
| [`apps/tenant-saas/src/handlers/rag.rs`](../apps/tenant-saas/src/handlers/rag.rs), [`usage.rs`](../apps/tenant-saas/src/handlers/usage.rs), [`routes.rs`](../apps/tenant-saas/src/routes.rs) | HTTP handlers for `/rag/ask`, `/rag/ask/stream` (15 s SSE keep-alive), and `/usage`, merged under `/api/v1/tenants/{tenant_id}` |
| [`tests/integration/rag.rs`](../tests/integration/rag.rs), [`rag_stream.rs`](../tests/integration/rag_stream.rs), [`usage.rs`](../tests/integration/usage.rs), [`rag_support.rs`](../tests/integration/rag_support.rs) | Integration tests covering shared & dedicated schemas, SSE wire contract, disconnect cancellation, concurrency cap, retries, breaker, 1-conn pool proof, usage RBAC & append-only grants |
| [`tests/security/cross_tenant_rag.rs`](../tests/security/cross_tenant_rag.rs) | Cross-tenant isolation tests for shared & dedicated schemas, usage RLS, and tracing log hygiene |
| [`docs/api/rag.md`](../api/rag.md) | Complete HTTP & SSE API contract for `/rag/ask`, `/rag/ask/stream`, and `/usage` |

---

## 3. Request & Transaction Lifecycle

```mermaid
sequenceDiagram
    participant C as Client
    participant API as tenant-saas-api (rag_service)
    participant DB as PostgreSQL (app_runtime + RLS)
    participant LLM as LlmProvider (OpenAI / Fake)

    C->>API: POST /tenants/{id}/rag/ask/stream
    Note over API: TenantCtx auth + RagQuery::parse + acquire rag_stream_slots permit
    API->>DB: begin_tenant_tx -> search_service::search_with_options (include_snippets=false, shared or dedicated)
    DB-->>API: Ranked chunks + metadata
    Note over API,DB: COMMIT (DB connection returned to pool)
    alt 0 chunks retrieved
        API-->>C: SSE message_start(sources:[]) -> token(NO_CONTEXT) -> usage -> message_end(no_context)
    else >= 1 chunk retrieved
        Note over API: assemble_context (tiktoken-rs budget + XML fence escaping)
        API-->>C: SSE message_start (metadata-only sources preview)
        API->>LLM: POST /chat/completions (stream: true, 1 pre-stream retry, zero DB conn held)
        loop Streaming tokens (TTFT / idle / max-duration / disconnect watched)
            LLM-->>API: delta chunk
            API-->>C: SSE token
        end
        Note over API: extract_verified_citations (drop hallucinated [N])
        API-->>C: SSE citation+ -> usage -> message_end(stop)
    end
    API->>DB: Separate short begin_tenant_tx -> INSERT usage_records (best-effort; error! fallback)
    DB-->>API: COMMIT
    Note over API: Release rag_stream_slots permit
```

---

## 4. Verification Results

| Suite | Result |
|---|---|
| `common-config` RAG config & redaction unit tests (`cargo test -p common-config`) | ✅ 37 passed (2 new RAG tests), 0 failed |
| `domain::rag` & `ai::{llm, openai_llm, fake_llm}` unit tests (`cargo test -p tenant-saas --lib`) | ✅ 225 passed (14 new Phase 6 tests), 0 failed |
| `tests/integration/rag.rs` (shared + dedicated Option B.1 schemas, zero-context, citation verification, XML prompt-injection escaping, retry + circuit breaker, 1-conn pool micro-scoped tx proof, auth/validation/viewer RBAC) | ✅ 8 passed, 0 failed |
| `tests/integration/rag_stream.rs` (ordered SSE frames + `message_start` `sources` preview + pre-stream retry, zero-context stream, mid-stream safe error, client-disconnect cancellation + slot release, concurrency cap `429 Retry-After: 5`) | ✅ 5 passed, 0 failed |
| `tests/integration/usage.rs` (token/model/cost aggregation, Owner/Admin/Member/Viewer RBAC matrix, date-range validation, `app_runtime` `UPDATE`/`DELETE` denial) | ✅ 4 passed, 0 failed |
| `tests/security/cross_tenant_rag.rs` (shared & dedicated cross-tenant RAG isolation, usage HTTP + RLS + no-GUC isolation, tracing log hygiene) | ✅ 4 passed, 0 failed |
| Migration `011_usage_records.sql` applied & PostgreSQL RLS (`relrowsecurity=t`, `relforcerowsecurity=f`, `app_runtime` `SELECT`/`INSERT` only) | ✅ verified |
| All 4 CI grep guards (`from_verified_membership`, `object_key`, `begin_system_tenant_tx`, pure-module `sqlx`) | ✅ 0 violations |
| `cargo fmt --all --check` & `cargo clippy --workspace --all-targets --all-features -- -D warnings` | ✅ 0 errors, 0 warnings |
| Full `cargo test --workspace` (`EMBEDDING_PROVIDER=fake`, `LLM_PROVIDER=fake`, `OBJECT_STORAGE_BACKEND=s3`, `CI=true`) | ✅ 571 passed, 0 failed (2 ignored) |
