# RAG & Usage API Contract

Retrieval-Augmented Generation (JSON and SSE streaming) and tenant usage reporting. Design decisions and trade-offs are documented in [ADR-009](../adr/ADR-009-rag-streaming-and-usage.md).

All endpoints require `Authorization: Bearer <token>` and a verified active membership in `{tenant_id}`. Tenant isolation is enforced by PostgreSQL Row-Level Security (`app_runtime`) and explicit `tenant_id` scoping across both shared (`public.document_chunks`) and Option B.1 dedicated schemas.

---

## 1. Non-Streaming RAG

`POST /api/v1/tenants/{tenant_id}/rag/ask`

Requires `DocumentsSearch` permission (all roles: Owner, Admin, Member, Viewer).

### Request

```json
{
  "question": "How many days of annual leave roll over?",
  "top_k": 8,
  "document_ids": ["8d1b0b9e-0c2f-4a53-9e8e-5a3f1a7d2c11"]
}
```

| Field | Type | Required | Rules |
|---|---|---|---|
| `question` | string | yes | Trimmed. 1 to `RAG_QUESTION_MAX_CHARS` characters (default `2000`). |
| `top_k` | integer | no | 1 to `RAG_MAX_TOP_K` (default `8`, max `20`; always `<= SEARCH_MAX_LIMIT`). |
| `document_ids` | array of UUID | no | At most 100. Duplicates removed. `[]` means no filter. Foreign tenant IDs match nothing. |

Unknown fields are rejected (`422 VALIDATION_ERROR`).

### Response `200 OK`

```json
{
  "request_id": "0f2e1d5c-8a47-4a62-9d72-4a2b3f7e819a",
  "model": "gpt-4o-mini",
  "prompt_version": "rag-v4",
  "retrieval_mode": "hybrid",
  "answer": "Employees may roll over up to 10 days of annual leave per year [S1].",
  "citations": [
    {
      "index": 1,
      "source_id": "S1",
      "document_id": "8d1b0b9e-0c2f-4a53-9e8e-5a3f1a7d2c11",
      "chunk_index": 0,
      "chunk_id": "2f6f3c0e-6f0e-4a8b-bd0e-3f4a0c7f9d10",
      "title": "Employee Handbook",
      "page_start": 12,
      "page_end": 12,
      "heading": "Leave Policy",
      "heading_path": ["HR Manual", "Leave Policy"],
      "embedding_version": "p4-v3"
    }
  ],
  "usage": {
    "input_tokens": 412,
    "output_tokens": 22,
    "embedding_tokens": 9,
    "estimated_cost_usd": 0.00007518
  },
  "finish_reason": "stop"
}
```

### Zero-Context Short-Circuit

When hybrid retrieval yields zero matching chunks, the service returns `200 OK` **without calling the LLM**:
- `finish_reason`: `"no_context"`
- `answer`: deterministic abstention message
- `citations`: `[]`
- `usage.input_tokens = 0`, `usage.output_tokens = 0`

### Citation & Grounding Verification Rules

- Citations are verified deterministically from inline `[S1]` / `[S1, S2]` markers in `answer` against the DB-retrieved sources (`<source id="S1" ...>`). Bare numeric markers like `[11]` are ignored so document section numbers never collide with citation IDs.
- Out-of-range markers (e.g., `[S99]`, `[S0]`) are stripped from `answer` (non-streaming) and dropped from `citations`.
- If the answer contains no valid markers, `citations` is `[]` (citations are never fabricated).
- Stable citation identity is `(document_id, chunk_index)`. Responses never include raw chunk text or storage `object_key`.
- **Claim audit & risk-triggered verification (`/rag/ask`):** Deterministic numeric claim checking runs on every answer; when `RAG_VERIFICATION_ENABLED=true` and `assess_grounding_risk` detects high-risk patterns (unsupported numeric claims, multi-section rate/tax calculations, cross-structure mappings, visual numeric claims, or uncited high-rank sources on multi-section synthesis), an independent grounding verifier pass audits and optionally repairs the draft (summing token usage and failing open to the original draft on error).

---

## 2. Streaming RAG (SSE)

`POST /api/v1/tenants/{tenant_id}/rag/ask/stream`

Requires `DocumentsSearch` permission. Same request body and validation rules as `/rag/ask`.

Retrieval and pre-flight gates (auth, validation, stream concurrency slot, circuit breaker) execute **before** HTTP `200 OK` SSE headers are sent, so invalid requests or unavailable states return standard JSON HTTP error codes (`401`, `403`, `404`, `422`, `429`, `503`).

### Response `200 OK` (`Content-Type: text/event-stream`)

Events are emitted in strict order:

1. `event: message_start` — sent once at stream start; includes a metadata-only `sources` preview (never contains chunk text or `object_key`) so clients can render `[S1]` hover cards while tokens arrive:
   ```text
   event: message_start
   data: {"request_id":"...","model":"gpt-4o-mini","prompt_version":"rag-v4","retrieval_mode":"hybrid","sources":[{"index":1,"source_id":"S1","document_id":"...","chunk_index":0,"chunk_id":"...","title":"Employee Handbook","page_start":12,"page_end":12,"heading":"Leave Policy","heading_path":["HR Manual","Leave Policy"],"embedding_version":"p4-v3"}]}
   ```
2. `event: token` — zero or more incremental text deltas:
   ```text
   event: token
   data: {"text":"Employees may roll over "}
   ```
3. `event: citation` — one event per DB-verified inline `[S#]` citation referenced in the completed answer (emitted in first-appearance order; hallucinated indices dropped):
   ```text
   event: citation
   data: {"index":1,"source_id":"S1","document_id":"...","chunk_index":0,"chunk_id":"...","title":"Employee Handbook","page_start":12,"page_end":12,"heading":"Leave Policy","heading_path":["HR Manual","Leave Policy"],"embedding_version":"p4-v3"}
   ```
4. `event: usage` — token counts and estimated USD cost:
   ```text
   event: usage
   data: {"input_tokens":412,"output_tokens":22,"embedding_tokens":9,"estimated_cost_usd":0.00007518}
   ```
5. `event: message_end` — terminal marker (`"stop"`, `"length"`, `"no_context"`, or `"error"`):
   ```text
   event: message_end
   data: {"finish_reason":"stop"}
   ```

### Keep-Alive, Mid-Stream Errors, and Disconnect Cancellation

- **Keep-alive:** SSE comment `: keep-alive` every 15 seconds to keep proxies alive.
- **Mid-stream failure:** emits a safe `event: error` (`{"code":"LLM_UNAVAILABLE","message":"The AI provider is temporarily unavailable.","request_id":"..."}`) followed by `event: message_end` (`{"finish_reason":"error"}`) and persists `outcome = 'failed'`. Upstream error bodies are never surfaced.
- **Client disconnect:** dropping the HTTP connection immediately cancels the upstream LLM request, releases the stream concurrency slot, and records `outcome = 'cancelled'` with tokenizer-estimated token usage.

---

## 3. Tenant Usage Summary

`GET /api/v1/tenants/{tenant_id}/usage`

Aggregates append-only `usage_records` for the tenant over `[from, to]` (covering `rag_ask`, `rag_stream`, `ingestion_embed`, and `ingestion_vision` operations).

### RBAC Matrix

| Role | Permission | Behavior |
|---|---|---|
| Owner, Admin | `UsageViewAll` | Returns tenant-wide totals (`scope = "tenant"`). |
| Member | `UsageViewOwn` | Returns only the caller's own requests (`scope = "self"`). |
| Viewer | None | `403 Forbidden`. |

### Query Parameters

| Param | Type | Required | Default / Rules |
|---|---|---|---|
| `from` | RFC 3339 timestamp | no | `to - 30 days`. Must satisfy `from <= to` (otherwise `422`). |
| `to` | RFC 3339 timestamp | no | Current UTC timestamp (`now`). |

### Response `200 OK`

```json
{
  "scope": "tenant",
  "from": "2026-11-15T07:00:00Z",
  "to": "2026-12-15T07:00:00Z",
  "total_requests": 14,
  "total_input_tokens": 9420,
  "total_output_tokens": 1820,
  "total_embedding_tokens": 168,
  "total_estimated_cost_usd": 0.00250836,
  "by_model": [
    {
      "provider": "openai",
      "model": "gpt-4o-mini",
      "outcome": "succeeded",
      "requests": 12,
      "input_tokens": 9420,
      "output_tokens": 1820,
      "embedding_tokens": 144,
      "estimated_cost_usd": 0.00250788
    },
    {
      "provider": "openai",
      "model": "gpt-4o-mini",
      "outcome": "no_context",
      "requests": 2,
      "input_tokens": 0,
      "output_tokens": 0,
      "embedding_tokens": 24,
      "estimated_cost_usd": 0.00000048
    }
  ]
}
```

> [!NOTE]
> `estimated_cost_usd` is telemetry derived from configured per-1M token rates (`RAG_*_COST_PER_1M_USD`), not invoice-grade billing truth.

---

## 4. Error Reference

| Case | Status | Code | Notes |
|---|---|---|---|
| Missing or invalid bearer token | `401` | `UNAUTHORIZED` | |
| Suspended tenant/membership, or Viewer calling `/usage` | `403` | `FORBIDDEN` | |
| Non-member, unknown tenant, or malformed tenant UUID | `404` | `NOT_FOUND` | Identical envelope to prevent enumeration |
| Malformed JSON or wrong `Content-Type` | `400` | `BAD_REQUEST` | |
| Empty/long question, invalid `top_k`, `>100` `document_ids`, unknown field, or `from > to` | `422` | `VALIDATION_ERROR` | |
| Concurrent SSE stream cap reached (`RAG_MAX_CONCURRENT_STREAMS`) | `429` | `RATE_LIMITED` | Includes `Retry-After: 5` |
| LLM unavailable, pre-stream timeout, or open circuit breaker | `503` | `SERVICE_UNAVAILABLE` | |
