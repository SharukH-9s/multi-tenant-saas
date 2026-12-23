# RAG Pipeline Architecture (`rag-v4`)

**Source modules:** [handlers/rag.rs](../../apps/tenant-saas/src/handlers/rag.rs), [services/rag_service.rs](../../apps/tenant-saas/src/services/rag_service.rs), [domain/rag.rs](../../apps/tenant-saas/src/domain/rag.rs), [ai/llm.rs](../../apps/tenant-saas/src/ai/llm.rs), [ai/openai_llm.rs](../../apps/tenant-saas/src/ai/openai_llm.rs).  
**Decisions & API:** [ADR-009](../adr/ADR-009-rag-streaming-and-usage.md), [RAG API Contract](../api/rag.md).

---

## 1. End-to-End Pipeline Flow

```text
POST /api/v1/tenants/{tenant_id}/rag/ask  (or /rag/ask/stream)
  │
  ├─ 1. Auth + RBAC + Rate Limit (Permission::DocumentsSearch, RateLimitClass::Rag)
  ├─ 2. RagQuery::parse (question 1..=2000 chars, top_k 1..=20, <=100 deduped document_ids)
  ├─ 3. (SSE only) Acquire TenantStreamSlots -> Acquire global rag_stream_slots
  │
  ├─ 4. Micro-Scoped Retrieval (search_service::search_with_options, include_snippets=false)
  │      ├─ Embed query outside DB tx (Redis emb:v1 cache -> Embedder; timeout -> lexical_only)
  │      └─ Short begin_tenant_tx: HNSW + GIN -> Rust RRF -> hydrate chunks -> commit & drop conn
  │
  ├─ 5. Context Assembly (domain::rag::assemble_context, CoreBPE token budget <= RAG_MAX_CONTEXT_TOKENS)
  │      └─ If 0 sources: short-circuit (finish_reason = "no_context", 0 LLM calls)
  │
  ├─ 6. Pre-LLM Gates: enforce_ai_quota (short read tx) + llm_breaker.is_open()
  │
  ├─ 7a. NON-STREAMING (/rag/ask) — zero DB connections held
  │      ├─ Generator LLM (complete_with_retry, max 1 transient retry)
  │      ├─ extract_verified_citations_detailed -> sanitized_answer + verified [S#] citations
  │      ├─ verify_claim_grounding(question, sanitized_answer, sources)
  │      └─ maybe_verify_answer (if RAG_VERIFICATION_ENABLED && assess_grounding_risk triggers):
  │            Independent verifier pass -> VERIFIED | Revised (sum tokens, fail open on error)
  │
  ├─ 7b. STREAMING (/rag/ask/stream) — zero DB connections held
  │      ├─ Emit `message_start` (metadata-only sources preview)
  │      ├─ Open upstream stream (1 pre-stream retry; TTFT / idle / max-duration timeouts)
  │      ├─ Emit `token` deltas; select! on tx.closed() + shutdown_token for instant cancel
  │      └─ On completion: extract_verified_citations_detailed + verify_claim_grounding
  │         -> emit `citation` events -> `usage` -> `message_end`
  │
  └─ 8. Best-Effort Usage Write (short begin_tenant_tx -> usage_records) + safe metrics/logs
```

**Core invariant:** No PostgreSQL connection is ever held during query embedding, generator completion/streaming, or grounding verification I/O.

---

## 2. Retrieval & Context Assembly (`domain::rag`)

1. **Retrieval Delegation:** Calls `search_service::search_with_options(&state, &ctx, search_query, SearchOptions { include_snippets: false })`, skipping `ts_headline()` CPU work because RAG passes full chunk text.
2. **Token-Budgeted Packing (`assemble_context`):**
   - Iterates retrieved chunks in RRF rank order, deduplicating by `(document_id, chunk_index)` and trimmed content.
   - Measures exact tokens with the cached `cl100k_base` `CoreBPE` tokenizer against `RAG_MAX_CONTEXT_TOKENS` (default `3000`).
   - If the very first chunk exceeds the budget, truncates its body cleanly at the token boundary so the prompt is never empty and never exceeds budget.
3. **Prompt-Injection Framing & Provenance (`build_prompts`):**
   - Renders each chunk as `<source id="S{i}" title="..." page="..." section="..." type="..." source="...">...</source>`.
   - `section` uses hierarchical `heading_path.join(" > ")` when present (`p4-v2`/`p4-v3`), falling back to `heading` for legacy `p4-v1` chunks.
   - `type` (`element_type`: `text`, `table`, `figure`, `mixed`) and `source` (`source_type`: `extracted`, `vision_generated`) expose Docling/vision provenance directly to the model.
   - `escape_xml_fence` neutralizes closing tags (`</source>`, `</question>`, `</draft_answer>`, `</audit_notes>`) inside untrusted document or question text.

---

## 3. Grounding & Citation Pipeline (`rag-v4`)

### 3.1 Citation Verification (`extract_verified_citations_detailed`)
- Uses collision-free `[S1]` / `[S1, S2]` markers (`source_id`); bare numbers like `[11]` are ignored so numbered document clauses cannot collide with source citations.
- Maps valid markers back to DB-verified `SourceCitation` structs in first-appearance order (deduplicated).
- Strips out-of-range markers (e.g., `[S99]`, `[S0]`) from `sanitized_answer` and increments `rag_citations_dropped_total`. Never fabricates citations when the answer is uncited.

### 3.2 Deterministic Numeric Claim Audit (`verify_claim_grounding`)
Audits every paragraph/list block in `sanitized_answer` containing numeric tokens:
- Recognizes numbers grounded in the line/block's cited `[S#]` sources, user-supplied quantities from `question`, previously verified/derived numbers in the answer, and pure decimal ratio conversions (`0.<digits>`, `100`) on arithmetic lines (`=`, `×`, `+`, `*`, `-`).
- Tracks `total_numeric_claims`, `uncited_numeric_claims`, and `unsupported_numeric_claims`, emitting Prometheus counters (`rag_claim_verification_uncited_total`, `rag_claim_verification_unsupported_total`).

### 3.3 Risk-Triggered Grounding Verification & Repair (`assess_grounding_risk` + `maybe_verify_answer`)
On `/rag/ask`, when `RAG_VERIFICATION_ENABLED=true` (default when `LLM_PROVIDER=openai`) and `llm_breaker` is closed, `assess_grounding_risk` triggers an independent verifier pass (`VERIFIER_SYSTEM_PROMPT`) only when at least one of five domain-agnostic signals fires:

| Signal | Trigger Condition |
|---|---|
| `claim_audit_warnings` | `unsupported_numeric_claims > 0`, or `uncited_numeric_claims > 0` with zero verified citations |
| `multi_source_rate_calculation` | Rate/tax/fee/discount/`%` calculation across `>= 2` sections (or `>= 2` unheaded sources) |
| `cross_structure_mapping` | Mapping/correspondence/comparison query spanning `>= 2` distinct section headings |
| `visual_numeric_grounding` | Answer contains numbers while a cited or top-2 source is `figure`/`vision_generated` or notes `"not explicitly defined"` |
| `uncited_high_rank_relevant_source` | Multi-section comparison/synthesis query (`>= 2` headings) where any `S1..=S3` source was not cited |

- **Verifier outcomes (`parse_verification_outcome`):**
  - `VERIFIED` → returns original draft as-is.
  - `Revised(text)` → re-runs `extract_verified_citations_detailed` and `verify_claim_grounding`; accepts the revision only if grounding is preserved (`keeps_grounding`), otherwise keeps the original draft (`rejected_uncited`).
  - **Fail-open & accounting:** Transient verifier errors never fail the user request (`failed_open`); when the verifier responds, its `input_tokens` and `output_tokens` are summed into `RagUsageSummary`.

---

## 4. SSE Streaming Lifecycle (`/rag/ask/stream`)

1. **Pre-stream gates:** Concurrency caps (`TenantStreamSlots` per-plan first, global `rag_stream_slots` second), retrieval, monthly AI quota, and `llm_breaker` run **before** sending HTTP `200 text/event-stream`, ensuring errors return standard JSON HTTP statuses (`401`/`403`/`404`/`422`/`429`/`503`).
2. **Ordered SSE frames:**
   - `event: message_start` (metadata-only `sources` preview so the UI can render `[S#]` cards during streaming)
   - `event: token` (streamed text deltas; `15 s` `: keep-alive` comments from Axum `Sse`)
   - `event: citation` (one event per DB-verified cited source on completion)
   - `event: usage` (provider or `CoreBPE` fallback token counts + `estimated_cost_usd`)
   - `event: message_end` (`"stop"`, `"length"`, `"no_context"`, `"error"`, or `"shutdown"`)
3. **Timeouts & cancellation:** Enforces `RAG_STREAM_TTFT_TIMEOUT_SECS` (`15 s`), `RAG_STREAM_IDLE_TIMEOUT_SECS` (`20 s`), and `RAG_STREAM_MAX_DURATION_SECS` (`120 s`). Dropping the HTTP connection (`tx.closed()`) or server grace-deadline expiry (`shutdown_token`) drops the upstream `reqwest` stream immediately and persists `outcome = 'cancelled'` with tokenizer-estimated output tokens.

---

## 5. Usage Metering, Quotas & Resilience

- **Monthly Quotas (`enforce_ai_quota`):** Checks UTC month-to-date `input_tokens + output_tokens + embedding_tokens` and `estimated_cost_usd` in `usage_records` against the tenant's `TenantPlan` limits (`Free`, `Pro`, `Enterprise`) before calling the LLM; violations emit `quota.exceeded` audit rows and return `429`.
- **Circuit Breaker & Retries:** Generator and verifier requests use `complete_with_retry` (up to `1` transient retry on `429`/`5xx`/connect errors with `Retry-After` respect); `3` consecutive upstream failures trip `llm_breaker` for `30 s` (`503 SERVICE_UNAVAILABLE`).
- **Best-Effort Persistence (`record_usage_best_effort`):** Inserts append-only rows into `usage_records` (`rag_ask` or `rag_stream`). On DB failure, emits an `error!` log with numeric/ID fields only so completed user responses are never broken.
