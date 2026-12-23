# Frontend Phase 4 - Completed Work

**Branch:** `frontend`
**Phase:** Hybrid Search & Grounded RAG Workspace
**Outcome:** Added standalone hybrid search and a streaming single-turn RAG Ask workspace with document filtering, verified citations, cancellation, lexical-only and no-context states, and interruption/error handling.

## Implementation

### Search

Added [`search/api.ts`](../apps/web/src/features/search/api.ts) for `POST /api/v1/tenants/{tenantId}/search`.

Added [`SearchPage.tsx`](../apps/web/src/features/search/SearchPage.tsx):

- Accepts a trimmed search query of 1–1000 characters.
- Supports an optional ready-document filter.
- Sends no extra keys beyond `query`, `limit`, and `document_ids`.
- Displays a lexical-only warning when semantic search is unavailable.
- Renders empty result states without treating them as errors.
- Displays API errors through the shared typed error banner.

Added [`SearchResultCard.tsx`](../apps/web/src/features/search/SearchResultCard.tsx):

- Links results to `/t/:tenantId/documents?highlight=<document_id>`.
- Renders snippets as plain text.
- Displays heading and page ranges.
- Displays vector and lexical ranks without presenting RRF scores as percentages or cross-query comparisons.

### Ready-document filter

Expanded [`DocumentFilterPicker.tsx`](../apps/web/src/components/DocumentFilterPicker.tsx):

- Loads ready documents for the active tenant.
- Provides client-side title filtering.
- Allows up to 100 selected document IDs.
- Sends an empty `document_ids` selection as no filter, meaning search or Ask the authorized tenant corpus.

### SSE RAG transport

Added [`sse.ts`](../apps/web/src/lib/api/sse.ts):

- Uses `fetch` rather than `EventSource`.
- Sends bearer authorization and JSON request bodies.
- Supports cancellation through `AbortSignal`.
- Uses `eventsource-parser` for incremental UTF-8/SSE parsing.
- Ignores keep-alive comments.
- Dispatches `message_start`, `token`, `citation`, `usage`, `error`, and `message_end`.
- Performs one coordinated access-token refresh after `401`.
- Parses pre-stream JSON error envelopes.
- Runtime-validates event payloads, including `message_start`, `citation`, `usage`, and finish-reason fields.
- Detects malformed JSON/shapes and streams ending without `message_end`.
- Aborts on component unmount and resets screen-local Search/Ask state when tenant routes change.

The transport calls the tenant-specific:

- `POST /api/v1/tenants/{tenantId}/rag/ask/stream`

### Citation verification

Added [`citations.ts`](../apps/web/src/lib/citations.ts):

- Tokenizes `[S1]` and `[S1, S2]` style markers.
- Leaves normal bracket text such as `[11]` and `[note]` untouched.
- Keeps unverified markers such as `[S99]` as plain text.
- Creates interactive citation segments only for source IDs present in the allowed source set.
- Uses only verified citations after completion, including when that list is empty; preview sources are limited to streaming or incomplete states.

Added citation tests covering verified markers, repeated markers, unverified out-of-range markers, and ordinary brackets.

### Streaming state machine

Expanded [`useRagStream.ts`](../apps/web/src/features/ask/useRagStream.ts) with explicit phases:

- `idle`
- `connecting`
- `streaming`
- `complete`
- `no_context`
- `cancelled`
- `interrupted`
- `error`

The hook:

- Aborts a previous stream before a new question.
- Preserves partial answer text.
- Collects preview and verified source citations.
- Tracks retrieval mode, model, usage, finish reason, and structured errors.
- Maps `no_context`, `length`, `shutdown`, mid-stream `error`, and EOF interruption separately.

### Ask workspace

Added [`AskPage.tsx`](../apps/web/src/features/ask/AskPage.tsx), [`AnswerView.tsx`](../apps/web/src/features/ask/AnswerView.tsx), and [`SourceCardList.tsx`](../apps/web/src/features/ask/SourceCardList.tsx):

- Provides a single-turn question textarea with a 2000-character limit and counter.
- Supports ready-document filtering.
- Displays Stop generating while connecting or streaming.
- Displays live answer text without flooding screen readers with each token.
- Renders verified inline citation pills.
- Scrolls to matching source cards from citation pills.
- Shows source metadata without chunk content.
- Distinguishes no-context, cancelled, interrupted, and error states.
- Shows the lexical-only warning for Ask whenever retrieval falls back to keyword-only mode.
- Discriminates pre-stream `ApiError` values from mid-stream error payloads; quota and non-retryable errors do not offer Retry.
- Shows a restart-specific interruption notice and Retry action for `shutdown`.
- Preserves partial answers in warning containers.
- Displays length-limit notices.
- Provides optional model, retrieval mode, token usage, and estimated telemetry cost diagnostics.
- Offers a New question reset action.

## Tests Added

Added [`citations.test.ts`](../apps/web/src/lib/citations.test.ts) covering:

- `[S1]` and `[S1, S2]` parsing.
- Repeated verified markers.
- Out-of-range `[S99]` as plain text.
- Ordinary `[11]` and `[note]` bracket text.

Added [`sse.test.ts`](../apps/web/src/lib/api/sse.test.ts) coverage for split UTF-8/SSE data, CRLF, keep-alive comments, multiple events, no-context, mid-stream errors, shutdown, malformed payloads, abrupt EOF, cancellation, `401` retry, and pre-stream errors.

Added [`ask.integration.test.tsx`](../apps/web/src/features/ask/ask.integration.test.tsx) coverage for Search lexical-only results and Ask verified/unverified citations, zero-verified-citation completion, quota `429`, and shutdown retry behavior.

## Verification

Passed:

- `npm run lint`
- `npm run typecheck`
- `npm test` — unit and integration suite passed at the time of this phase; subsequent coverage is summarized above and in Phase 5
- `npm run build`
- Preview smoke checks:
  - `/t/tenant-id/search`
  - `/t/tenant-id/ask`

Both tenant-scoped routes returned `200 OK` from the Vite preview server.
