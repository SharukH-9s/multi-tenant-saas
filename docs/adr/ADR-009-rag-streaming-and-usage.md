# ADR-009: RAG Architecture, SSE Streaming, Citations, and Usage Tracking

**Status**: Accepted  
**Date**: 2026-12-15  
**Deciders**: Platform Engineering  
**Phase**: 6 — RAG  

---

## Context

Phase 6 adds Retrieval-Augmented Generation (`POST /api/v1/tenants/{tenant_id}/rag/ask` and `POST /api/v1/tenants/{tenant_id}/rag/ask/stream`) plus append-only usage tracking (`usage_records` and `GET /api/v1/tenants/{tenant_id}/usage`), building directly on Phase 5's hybrid search and Option B.1 dedicated-schema routing (`multi_tenant_ai_saas_system_design.md` §7.3.1, §8.10, §12, §13.5–§13.6, §14.6, §23).

All Phase 1–5 locked decisions remain in force: modular monolith in `apps/tenant-saas`, centralized `TenantCtx` + `begin_tenant_tx` (never `begin_system_tenant_tx` in HTTP paths), pure `domain/` and DB-free `ai/` modules, strict micro-scoped transactions, and zero sensitive data (questions, chunk text, answers, API keys) in logs.

---

## Decisions

### R1: Reuse `search_service::search_with_options` for Micro-Scoped Retrieval
RAG delegates retrieval directly to `services::search_service::search_with_options(&state, &ctx, q, SearchOptions { include_snippets: false })`, which embeds the query outside any transaction, runs hybrid vector+lexical retrieval on the tenant's resolved `ChunkTarget` (shared or dedicated Option B.1 schema), skips `ts_headline()` snippet CPU work (RAG uses full chunk `content`), commits, and returns the PostgreSQL connection to the pool before any LLM call begins. `EmbeddingProvider::embed_with_usage` adds an optional token-count return path with a backwards-compatible default implementation.

### R2: Direct `LlmProvider` Trait Over Existing `reqwest` (Zero New Crates)
`apps/tenant-saas/src/ai/` adds `LlmProvider` (`llm.rs`), `OpenAiLlm` (`openai_llm.rs`, compatible with OpenAI, Azure AI Foundry, vLLM, and OpenRouter), and deterministic offline `FakeLlm` (`fake_llm.rs`), mirroring `EmbeddingProvider`. No third-party LLM orchestration crate is added, giving full control over connect/TTFT/idle/max-duration timeouts, bounded SSE line buffers, instant cancellation on client drop, and zero secret leakage.

### R3: Pure Domain Context Budgeting, Prompt-Injection Framing, and Zero-Context Short-Circuit
`apps/tenant-saas/src/domain/rag.rs` (zero `sqlx`/`axum`) handles:
- Exact token-budgeted context assembly using `tiktoken-rs` (reusing a cached `CoreBPE` in `AppState`), deduplicating identical chunks and truncating only when the first hit alone exceeds budget.
- Prompt-injection mitigation: strict system prompt separating instructions from untrusted reference data, XML `<sources><source id="N" ...>` framing with `</source` / `</sources` escaping, zero secrets in prompts, and zero LLM tool-calling capabilities.
- Zero-context short-circuit: when hybrid search returns 0 hits, return a deterministic abstention (`finish_reason = "no_context"`) without calling the LLM.

### R4: Grounded Citations + Pre-Stream Source Preview (`message_start`)
Every retrieved source is numbered `1..=N` and backed by DB-verified `(document_id, chunk_index, chunk_id, title, page_start, page_end, heading, embedding_version)`.
- In SSE streaming (`/rag/ask/stream`), `event: message_start` includes the retrieved `sources` preview array (metadata only, no chunk text) so UIs can render `[N]` hover cards while tokens stream.
- Token deltas stream immediately for minimal TTFT; once generation finishes, `extract_verified_citations(&full_text, &sources)` verifies inline `[N]` markers deterministically, drops out-of-range markers (never fabricating citations), and emits one `event: citation` per actually cited source before `event: usage` and `event: message_end`.

### R5: Resilience Without Breaking Enterprise DPA Boundaries
- **Single configured provider** (no silent cross-vendor fallback, honoring §14.6 AI data-protection commitments).
- **1 pre-stream retry** on transient `429`/`5xx`/connect errors before any token is emitted (never retrying mid-stream).
- **Reuse `services::circuit_breaker::CircuitBreaker`** (`AppState.llm_breaker`): 3 consecutive upstream failures open the breaker for 30 s, failing fast with `503 Service Unavailable`.
- **Concurrent stream bound**: `tokio::sync::Semaphore` (`RAG_MAX_CONCURRENT_STREAMS`, default 64) fails fast with `429 Too Many Requests` (`Retry-After: 5`) when saturated.
- **Disconnect cancellation**: producer task monitors `mpsc::Sender::closed()` via `tokio::select!`, immediately dropping the upstream `reqwest` stream on client disconnect and recording `outcome = 'cancelled'`.

### R6: Append-Only `usage_records` and Best-Effort Async Persistence
Migration `011_usage_records.sql` adds `usage_records` with PostgreSQL RLS (`ENABLE ROW LEVEL SECURITY`) and `GRANT SELECT, INSERT ON usage_records TO app_runtime` (no `UPDATE` or `DELETE`). Usage is written in a separate short `begin_tenant_tx` after the answer completes or cancels. If that write fails, the completed user response is not broken; instead, a structured `tracing::error!` emits the safe numeric/ID fields (`tenant_id`, `request_id`, `model`, `input_tokens`, `output_tokens`, `embedding_tokens`, `estimated_cost_usd`, `duration_ms`) so usage remains recoverable/alertable from logs. `GET /api/v1/tenants/{tenant_id}/usage` enforces existing `UsageViewAll` (Owner/Admin) vs `UsageViewOwn` (Member) vs `403` (Viewer).

---

## Trade-Offs & Revisit Conditions

| Trade-Off | Consequence | Revisit When |
|---|---|---|
| Micro-scoped tx + best-effort usage write | A document deleted mid-stream finishes generating; rare post-stream DB failures fall back to structured error logs | Billing requires guaranteed exactly-once metered accounting (introduce a local outbox/queue) |
| Post-stream verified `citation` events (with `sources` preview in `message_start`) | Lowest TTFT and zero broken partial `[1` tokens; verified cited list arrives at stream end | Product requires incremental mid-sentence citation-state updates |
| Single-pass grounding without synchronous NLI / LLM-as-a-judge | Single LLM call latency & cost; verifies referential integrity, not semantic entailment | High-stakes vertical requires automated claim-level faithfulness gating |
| Direct OpenAI-compatible HTTP client | Tiny dependency tree; ~45-line custom SSE parser | Native Anthropic or multi-modal wire protocols are required (add another `LlmProvider` impl) |
| Single configured provider (no cross-vendor failover) | Preserves tenant DPA/residency policy (§14.6); prolonged provider outages return `503` | Multi-vendor DPA approval exists and an opt-in fallback policy is configured per tenant |
| Stateless single-turn `/rag/ask` | Fast, zero conversation-state tables or query-rewriting LLM hop | Product adds multi-turn chat threads (`conversations` / `messages`) |
| Env-configured `estimated_cost_usd` | No live vendor pricing dependency; explicitly telemetry rather than invoice truth | Per-tenant billing/quotas launch in Phase 7 |

---

## Amendments (`rag-v4`: Provenance, `[S#]` Citations & Risk-Triggered Grounding Verification, 2026-12-23)

1. **Collision-Free `[S#]` Citations & Rich `<source>` Provenance:**
   - Replaced bare `[N]` markers with `[S1]` / `[S1, S2]` (`source_id`) so numbered document sections (e.g., `[11]`) never collide with source citations.
   - `citations` and SSE `message_start.sources` include `source_id`, `heading_path`, and `embedding_version` (`p4-v3`). `<source>` XML blocks carry `page`, hierarchical `section`, `type` (`element_type`), and `source` (`source_type`, e.g. `vision_generated`).
   - Non-streaming responses return `sanitized_answer` with out-of-range `[S#]` markers stripped.
2. **Domain-Agnostic Claim Audit & Risk-Triggered Grounding Verification (`RAG_VERIFICATION_ENABLED`):**
   - `verify_claim_grounding` audits numeric claims against cited `[S#]` sources, user-supplied `question` quantities, and derived arithmetic chains.
   - When `RAG_VERIFICATION_ENABLED=true` (default when `LLM_PROVIDER=openai`) and `assess_grounding_risk` detects high-risk patterns (unsupported numeric claims, multi-section rate/tax calculations, cross-structure mappings, prominent visual/undefined-metric numeric claims, or uncited `S1..=S3` sources on multi-section synthesis queries), `maybe_verify_answer` runs an independent verifier pass (`VERIFIER_SYSTEM_PROMPT`), summing generator + verifier token usage and failing open to the original draft on error.
3. **Vision Metering & Monthly AI Quotas (Phase 7 + Migration `017`):**
   - `usage_records.operation` includes `'rag_ask'`, `'rag_stream'`, `'ingestion_embed'`, and `'ingestion_vision'` (migration `017`), enforcing per-plan monthly token/USD ceilings before LLM, embedding, and vision calls.
