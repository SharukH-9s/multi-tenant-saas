# Frontend Implementation Plan

**Status:** Proposed (Implementation-Ready)  
**Scope:** First usable frontend (`apps/web/`) for the existing multi-tenant RAG API (`apps/tenant-saas/`)  
**Approved planning assumptions:** React + TypeScript + Vite; separately built SPA behind a same-origin reverse proxy (`/api`); core RAG workflow first; simple, modular, readable codebase.

---

## 1. Goal, Release Boundary, and Coding Principles

### 1.1 Goal
Deliver a responsive, keyboard-accessible web application that lets a user:
1. Register, sign in, stay signed in across reloads/tabs safely, and sign out.
2. Select an active tenant, create a new tenant, or accept a pending invitation.
3. Upload documents (`.pdf`, `.txt`, `.md`, `.markdown`), monitor async ingestion status, inspect safe failure codes, retry failed documents, and delete documents.
4. Run hybrid search (`POST /search`) with optional document filters.
5. Ask grounded single-turn questions with streaming answers (`POST /rag/ask/stream`), inline `[S#]` citations, metadata source cards, cancellation, and explicit error/no-context states.

### 1.2 Explicit Non-Goals (v1)
Do **not** build or imply:
- Persistent multi-turn chat history (RAG is stateless single-turn).
- Full chunk text viewer or raw document download (no backend route exposes chunk text or storage objects).
- Cross-query relevance score comparisons or score thresholds (RRF scores are relative within a single response).
- Member management, sending invitations, audit logs, tenant settings, or usage analytics pages.

### 1.3 Architecture & Readability Rules (for Human and AI Implementers)
- **Keep it simple and modular:** Organize by feature (`auth`, `tenants`, `documents`, `search`, `ask`), with pure non-React logic isolated in `src/lib/` so every critical flow (API client, auth lock, SSE parser, citation parser, validators) can be unit-tested without mounting React.
- **One-way dependencies:**
  - `src/routes/*` → `src/features/*`, `src/components/*`
  - `src/features/*` → `src/lib/*`, `src/components/*` (features do **not** import from other features' internals)
  - `src/lib/*` → zero React imports (pure TypeScript + browser APIs)
- **Minimal state management:** Use **TanStack Query** for all server data and polling, and a single small **React Context** for auth + selected tenant ID. Do **not** add Redux, Zustand, or code-generated OpenAPI SDKs.
- **Small, readable files:** Keep components under ~200 lines; extract pure helpers for formatting, validation, and parsing; enable TypeScript `strict: true` and forbid `any`.
- **Never duplicate backend business rules:** Client-side validation and role-based button visibility exist strictly for UX. Always handle `401`, `403`, `404`, `409`, `413`, `415`, `422`, `429`, `503` cleanly from server responses.
- **No sensitive logging:** Never log tokens, passwords, questions, answers, snippets, or document contents to `console` or telemetry.

---

## 2. Tech Stack & Directory Layout

### 2.1 Minimal Dependency Set (`apps/web/package.json`)

| Category | Package | Why |
|---|---|---|
| Core | `react`, `react-dom`, `typescript`, `vite`, `@vitejs/plugin-react` | Standard SPA toolchain |
| Routing | `react-router-dom` | Nested authenticated shell + tenant-scoped routes |
| Server state | `@tanstack/react-query` | Caching, polling, abort signals, one-line cache wipe on tenant switch/logout |
| SSE parsing | `eventsource-parser` | Tiny, spec-compliant SSE frame parser over `fetch` `ReadableStream` |
| Styling | `tailwindcss`, `@tailwindcss/vite` | Readable utility styling, responsive layouts, no heavy UI kit lock-in |
| Unit / Integration tests | `vitest`, `@testing-library/react`, `@testing-library/user-event`, `jsdom`, `msw` | Fast unit + mocked-network integration tests |
| E2E / A11y tests | `@playwright/test`, `@axe-core/playwright` | Full-stack browser smoke + accessibility checks |
| Lint / Format | `eslint`, `prettier` | Consistent style enforced in CI |

### 2.2 Modular Folder Structure (`apps/web/`)

```text
apps/web/
├── Dockerfile                 # Multi-stage Node build + nginx static + /api reverse proxy
├── nginx.conf                 # Production same-origin proxy rules (SPA + /api + SSE + 22 MiB uploads)
├── index.html
├── package.json
├── tsconfig.json              # strict: true, noUncheckedIndexedAccess: true
├── vite.config.ts             # Port 5173, /api proxy -> http://localhost:8080
├── src/
│   ├── main.tsx               # App bootstrap (QueryClientProvider, AuthProvider, RouterProvider)
│   ├── index.css              # Tailwind import + base focus/reduced-motion rules
│   ├── lib/                   # Pure TypeScript (NO React imports)
│   │   ├── api/
│   │   │   ├── types.ts       # Exact backend request/response DTOs
│   │   │   ├── errors.ts      # ApiError class, error-envelope parsing, 429 quota vs Retry-After
│   │   │   ├── client.ts      # JSON fetch wrapper, bearer injection, 401 refresh retry
│   │   │   ├── upload.ts      # XMLHttpRequest multipart uploader (progress + abort + 401 retry)
│   │   │   └── sse.ts         # fetch POST + eventsource-parser reader for /rag/ask/stream
│   │   ├── auth/
│   │   │   ├── tokenStore.ts  # In-memory access token store (never localStorage/sessionStorage)
│   │   │   └── refreshCoordinator.ts # In-tab single-flight + navigator.locks + BroadcastChannel
│   │   ├── citations.ts       # Pure [S#] inline marker parser/tokenizer against verified sources
│   │   ├── validation.ts      # Client-side bounds matching backend domain rules
│   │   └── format.ts          # Byte sizes, timestamps, failure_code human-readable labels
│   ├── components/            # Small, stateless shared UI primitives
│   │   ├── AppShell.tsx       # Responsive nav, tenant switcher, user menu, sign-out
│   │   ├── ErrorBanner.tsx    # Safe error display, request_id copy, retry button (if retryable)
│   │   ├── EmptyState.tsx
│   │   ├── StatusBadge.tsx
│   │   ├── ConfirmDialog.tsx  # Accessible modal confirmation for destructive actions
│   │   └── DocumentFilterPicker.tsx # Shared ready-document multi-select (used by Search & Ask)
│   ├── features/
│   │   ├── auth/
│   │   │   ├── AuthContext.tsx # Session bootstrap, login, register, logout, active tenant state
│   │   │   ├── LoginPage.tsx
│   │   │   └── RegisterPage.tsx
│   │   ├── tenants/
│   │   │   ├── api.ts         # Tenant & invitation API functions
│   │   │   ├── TenantPickerPage.tsx # Existing memberships, create tenant, accept pending invites
│   │   │   └── CreateTenantForm.tsx
│   │   ├── documents/
│   │   │   ├── api.ts         # Upload, list (pageSize+1), get, status, retry, delete
│   │   │   ├── useDocumentPolling.ts # Bounded backoff polling for non-terminal docs
│   │   │   ├── DocumentUploadCard.tsx # Drag/drop, title override, progress, duplicate notice
│   │   │   ├── DocumentRow.tsx
│   │   │   └── DocumentsPage.tsx
│   │   ├── search/
│   │   │   ├── api.ts
│   │   │   ├── SearchResultCard.tsx
│   │   │   └── SearchPage.tsx
│   │   └── ask/
│   │       ├── useRagStream.ts # Streaming state machine hook wrapping lib/api/sse.ts
│   │       ├── AnswerView.tsx  # Streams text + interactive verified [S#] citation pills
│   │       ├── SourceCardList.tsx # Metadata-only source & verified citation cards
│   │       └── AskPage.tsx
│   └── routes/
│       ├── router.tsx         # Route table + RequireAuth + RequireTenant guards
│       └── NotFoundPage.tsx
└── e2e/                       # Playwright smoke + axe accessibility tests
```

---

## 3. Exact Backend Contracts & TypeScript DTOs

Implement `apps/web/src/lib/api/types.ts` directly against these verified backend schemas. Note the subtle field-name differences across endpoints (for example, `SearchResultItem.document_title` vs `SourceCitation.title`).

### 3.1 Endpoints Summary

| Journey | Method & Path | Success Status | Auth / Permission |
|---|---|---|---|
| Register | `POST /api/v1/auth/register` | `201 Created` | Public (IP + email rate-limited) |
| Login | `POST /api/v1/auth/login` | `200 OK` | Public (IP + email rate-limited) |
| Refresh | `POST /api/v1/auth/refresh` | `200 OK` | Cookie (browser) or JSON body (CLI) |
| Logout | `POST /api/v1/auth/logout` | `204 No Content` | Cookie (browser) or Bearer + JSON body |
| Identity & memberships | `GET /api/v1/auth/me` | `200 OK` | Bearer |
| Create tenant | `POST /api/v1/tenants` | `201 Created` | Bearer |
| List my tenants | `GET /api/v1/tenants` | `200 OK` | Bearer |
| Tenant details | `GET /api/v1/tenants/{tenant_id}` | `200 OK` | Bearer + member |
| List pending invites | `GET /api/v1/invitations` | `200 OK` | Bearer |
| Accept pending invite | `POST /api/v1/invitations/{tenant_id}/accept` | `204 No Content` | Bearer |
| Upload document | `POST /api/v1/tenants/{tenant_id}/documents` | `202 Accepted` (new) / `200 OK` (duplicate) | `DocumentsUpload` (Owner/Admin/Member) |
| List documents | `GET /api/v1/tenants/{tenant_id}/documents` | `200 OK` | `DocumentsSearch` (all roles) |
| Get document | `GET /api/v1/tenants/{tenant_id}/documents/{document_id}` | `200 OK` | `DocumentsSearch` |
| Poll status | `GET /api/v1/tenants/{tenant_id}/documents/{document_id}/status` | `200 OK` | `DocumentsSearch` |
| Retry failed doc | `POST /api/v1/tenants/{tenant_id}/documents/{document_id}/retry` | `202 Accepted` | Owner/Admin (any) or Member (own only) |
| Delete document | `DELETE /api/v1/tenants/{tenant_id}/documents/{document_id}` | `204 No Content` | Owner/Admin (any) or Member (own only) |
| Hybrid search | `POST /api/v1/tenants/{tenant_id}/search` | `200 OK` | `DocumentsSearch` (all roles) |
| Streaming RAG | `POST /api/v1/tenants/{tenant_id}/rag/ask/stream` | `200 OK` (`text/event-stream`) | `DocumentsSearch` (all roles) |

### 3.2 Exact TypeScript Interfaces (`src/lib/api/types.ts`)

```ts
export type TenantRole = "owner" | "admin" | "member" | "viewer";

export interface ErrorEnvelope {
  error: {
    code: string;
    message: string;
    request_id?: string;
  };
}

// ── Auth ────────────────────────────────────────────────────────────────────
export interface CredentialsRequest {
  email: string;
  password: string;
}

export interface RegisteredUser {
  id: string;
  email: string;
  created_at: string;
}

/** In browser cookie mode (`X-Auth-Mode: cookie`), `refresh_token` is omitted from JSON and sent via HttpOnly cookie. */
export interface AccessTokenResponse {
  access_token: string;
  token_type: "Bearer";
  expires_in: number; // default 900s (15 min)
  refresh_token?: string;
}

export interface MembershipSummary {
  tenant_id: string;
  slug: string;
  name: string;
  role: TenantRole;
}

export interface MeResponse {
  id: string;
  email: string;
  created_at: string;
  memberships: MembershipSummary[];
}

// ── Tenants & Invitations ───────────────────────────────────────────────────
export interface CreateTenantRequest {
  name: string;
  slug: string;
}

export interface TenantResponse {
  id: string;
  name: string;
  slug: string;
  plan: string;
  status: "active" | "suspended";
  created_at: string;
  updated_at: string;
}

export interface InvitationResponse {
  tenant_id: string;
  tenant_name: string;
  tenant_slug: string;
  role: TenantRole;
  invited_by: string | null;
  created_at: string;
}

// ── Documents ───────────────────────────────────────────────────────────────
export type DocumentStatus =
  | "pending"
  | "processing"
  | "retry_scheduled"
  | "ready"
  | "failed";

export interface DocumentResponse {
  id: string;
  title: string;
  original_filename: string;
  content_hash: string;
  mime_type: string;
  size_bytes: number;
  status: DocumentStatus;
  chunk_count: number;
  uploaded_by: string | null; // nullable — handle safely in Member ownership checks
  failure_code?: string | null; // added in Phase 0 backend prep (optional fallback: fetch /status)
  created_at: string;
  updated_at: string;
}

export interface DocumentStatusResponse {
  id: string;
  status: DocumentStatus;
  chunk_count: number;
  failure_code: string | null;
  updated_at: string;
}

// ── Search ──────────────────────────────────────────────────────────────────
export interface SearchRequest {
  query: string;           // trimmed 1..=1000 chars
  limit?: number;          // 1..=50 (default 10; rejected if out of range)
  document_ids?: string[]; // max 100 UUIDs
}

export interface SearchResultItem {
  document_id: string;
  chunk_index: number;
  chunk_id: string;
  document_title: string;  // NOTE: `document_title` here, `title` in SourceCitation
  snippet: string;         // plain text, no HTML
  page_start: number | null;
  page_end: number | null;
  heading: string | null;
  score: number;           // RRF score: relative within ONE response only
  vector_rank: number | null;
  lexical_rank: number | null;
}

export interface SearchResponse {
  mode: "hybrid" | "lexical_only";
  results: SearchResultItem[];
}

// ── RAG Streaming (rag-v2) ──────────────────────────────────────────────────
export interface RagAskRequest {
  question: string;        // trimmed 1..=2000 chars
  top_k?: number;          // 1..=20 (default 8)
  document_ids?: string[]; // max 100 UUIDs
}

export interface SourceCitation {
  index: number;           // 1-based (1 -> "S1")
  source_id: string;       // "S1", "S2", ... matching inline [S1] / [S1, S2]
  document_id: string;
  chunk_index: number;
  chunk_id: string;
  title: string;
  page_start: number | null;
  page_end: number | null;
  heading: string | null;
  heading_path: string[];
  embedding_version: string;
}

export interface RagUsageSummary {
  input_tokens: number;
  output_tokens: number;
  embedding_tokens: number;
  estimated_cost_usd: number; // telemetry estimate, NOT invoice-grade billing
}

export interface MessageStartPayload {
  request_id: string;
  model: string;
  prompt_version: string; // "rag-v2"
  retrieval_mode: "hybrid" | "lexical_only";
  sources: SourceCitation[];
}

export interface TokenPayload {
  text: string;
}

export interface StreamErrorPayload {
  code: string;
  message: string;
  request_id: string;
}

export type FinishReason = "stop" | "length" | "no_context" | "error" | "shutdown";

export interface MessageEndPayload {
  finish_reason: FinishReason;
}
```

### 3.3 Validation Bounds & Error Semantics

| Rule | Exact Backend Constraint |
|---|---|
| Email | Trimmed, lowercased, `<= 254` chars, single `@`, non-empty local/domain with `.` |
| Password | `12..=128` characters |
| Tenant name | Trimmed `1..=100` chars, no control chars |
| Tenant slug | `3..=50` chars, `/^[a-z0-9]([a-z0-9-]{1,48}[a-z0-9])?$/` (not auto-lowercased by API) |
| Upload file | Extensions: `.pdf`, `.txt`, `.md`, `.markdown`; `1 byte ..= 20 MiB` (`20_971_520` bytes); body limit `21 MiB`; route timeout `120s` |
| Upload title (optional) | Trimmed `1..=200` chars; omit if empty so API derives from filename stem |
| Search query | Trimmed `1..=1000` chars; `limit` `1..=50`; `document_ids` `<= 100` |
| RAG question | Trimmed `1..=2000` chars; `top_k` `1..=20`; `document_ids` `<= 100` |
| Unknown JSON fields | `SearchRequest` and `RagAskRequest` use `#[serde(deny_unknown_fields)]` — never send extra keys |
| `429 RATE_LIMITED` | **Two distinct cases:** (1) Transient rate limit / stream-slot cap → includes `Retry-After` header; retryable after delay. (2) Plan quota exceeded (`QuotaExceeded`) → **no** `Retry-After` header, specific safe `message`; **do not auto-retry**, display message directly. |

---

## 4. Security & Integration Architecture

### 4.1 Browser Auth & Refresh Rotation (Phase 0 Backend Prep)

Because the backend uses **strict single-use refresh token rotation** (`auth_service::refresh` revokes the entire token family if a rotated token is presented twice) and `POST /auth/logout` currently requires an active `AuthUser` bearer token, Phase 0 adds a small, backward-compatible **cookie mode** to `apps/tenant-saas`:

- **Opt-in header:** Browser requests to `/api/v1/auth/{login,refresh,logout}` send `X-Auth-Mode: cookie`. Requests without this header keep the exact existing JSON-body contract (zero breaking changes to CLI clients or existing Rust tests).
- **Cookie attributes:**
  ```http
  Set-Cookie: refresh_token=<plain>; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=<refresh_token_ttl_secs>[; Secure]
  ```
  - `Secure` is controlled by config `AUTH_COOKIE_SECURE` (default `true` when `APP_ENV=production`, `false` in `development` for local HTTP).
  - In cookie mode, `login` and `refresh` omit `refresh_token` from the JSON response body (`#[serde(skip_serializing_if = "Option::is_none")]`) so JS never touches it.
- **CSRF defense on cookie-mode `POST /refresh` and `POST /logout`:**
  1. Require the custom header `X-Auth-Mode: cookie` (cross-origin browser requests cannot set custom headers without CORS preflight, and the API has no CORS).
  2. Validate `Sec-Fetch-Site` (when present, must be `same-origin`) or `Origin` (must match configured `AUTH_COOKIE_ALLOWED_ORIGIN` or the request's `Host` / `X-Forwarded-Host`). Reject mismatches with `403 FORBIDDEN`.
- **Expired-token logout:** In cookie mode, `POST /api/v1/auth/logout` does **not** require a valid `AuthUser` bearer header. If the `refresh_token` cookie is present, revoke its family via a new `refresh_token_repo::revoke_family_by_token_hash(&state.db, &hash)` helper; always respond `204 No Content` with `Set-Cookie: refresh_token=; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=0[; Secure]`.
- **Cache headers:** Ensure `/api/v1/auth/me` (and authenticated `/api/*` responses via proxy/middleware) carry `Cache-Control: no-store`.
- **Reverse-proxy client IP:** In production behind nginx/ingress, set `AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS=1` (matching actual proxy hops) so users do not collide in a single `10 req/min` IP bucket.

### 4.2 Multi-Tab Refresh Coordination (`src/lib/auth/refreshCoordinator.ts`)

To prevent concurrent `401`s or multiple open browser tabs from presenting the same rotated cookie and triggering `auth.refresh_reuse_detected`:

1. **In-tab single-flight:** Store `let inFlight: Promise<string | null> | null = null`. Multiple concurrent callers in the same tab await the same promise.
2. **Cross-tab lock + broadcast:**
   - Wrap the `POST /api/v1/auth/refresh` call inside `navigator.locks.request("portfolio-engine-auth-refresh", ...)` (with graceful fallback when `navigator.locks` is unavailable in JSDOM/older environments).
   - Maintain a `BroadcastChannel("portfolio-engine-auth")` carrying `{ type: "TOKEN_UPDATED", accessToken, expiresAt }` and `{ type: "SIGNED_OUT" }`.
   - Before calling `/auth/refresh` inside the lock, re-check if `tokenStore` already received a fresh token (with `expiresAt > Date.now() + 15_000`) from another tab while waiting for the lock. If so, return it without hitting `/auth/refresh` again.
   - When a tab signs out, broadcast `SIGNED_OUT` so all open tabs immediately clear `tokenStore`, clear `queryClient`, and redirect to `/login`.

### 4.3 RAG Streaming Transport (`src/lib/api/sse.ts`)

Native `EventSource` cannot send `POST` bodies or `Authorization: Bearer` headers, auto-reconnects on failure (undesirable for quota-metered LLM calls), and hides JSON pre-stream errors. Instead:

1. Issue `fetch("/api/v1/tenants/${tenantId}/rag/ask/stream", { method: "POST", headers: { Authorization, "Content-Type": "application/json", Accept: "text/event-stream" }, body, signal })`.
2. If `!res.ok`: parse `ErrorEnvelope` JSON (including `Retry-After` on `429`), throw `ApiError`. If `401`, run `refreshCoordinator.refresh()` once and retry pre-stream.
3. If `res.ok`: pipe `res.body.getReader()` through `TextDecoder("utf-8", { stream: true })` into `createParser` from `eventsource-parser`.
4. Dispatch strictly typed callbacks: `onStart(MessageStartPayload)`, `onToken(string)`, `onCitation(SourceCitation)`, `onUsage(RagUsageSummary)`, `onStreamError(StreamErrorPayload)`, `onEnd(MessageEndPayload)`.
5. Handle abrupt stream EOF without `message_end` as an interrupted stream error (preserving partial text with a warning).
6. Calling `abortController.abort()` closes the HTTP connection; the Rust backend detects `tx.closed()`, cancels the upstream LLM stream, and releases the tenant/global stream slot immediately.

---

## 5. Phased Implementation Plan

Each phase is self-contained with explicit files, behavior, tests, and exit criteria so it can be executed independently.

---

### Phase 0 — Backend Prep & Contract Alignment (Rust)

**Goal:** Enable secure browser cookie sessions, expired-token logout, and `failure_code` visibility on document lists without breaking any existing JSON API clients or tests.

**Files to modify in `apps/tenant-saas/` and `crates/common-config/`:**
- `crates/common-config/src/lib.rs`: add `auth.cookie_secure: bool` (`AUTH_COOKIE_SECURE`, default `app.env == "production"`) and `auth.cookie_allowed_origin: Option<String>` (`AUTH_COOKIE_ALLOWED_ORIGIN`).
- `apps/tenant-saas/src/repositories/refresh_token_repo.rs`: add `revoke_family_by_token_hash(executor, token_hash)` (revokes family by `token_hash` alone; returns `Ok(())` even if unknown).
- `apps/tenant-saas/src/services/auth_service.rs`: add `logout_by_refresh_token(state, presented_token)` calling `revoke_family_by_token_hash` and logging `audit` event `auth.logout`.
- `apps/tenant-saas/src/handlers/auth.rs`:
  - Parse `X-Auth-Mode: cookie` header helper.
  - Validate `Sec-Fetch-Site` / `Origin` on cookie-mode `refresh` and `logout` (reject with `AppError::Forbidden`).
  - `login`: in cookie mode, attach `Set-Cookie` for `refresh_token` (`HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=...[; Secure]`) and set JSON `refresh_token: None` (skipped in serialization).
  - `refresh`: in cookie mode, read `refresh_token` from `Cookie` header (do not require JSON body), rotate, set rotated `Set-Cookie`, omit `refresh_token` from JSON.
  - `logout`: in cookie mode, do not require `AuthUser` or JSON body; revoke cookie token if present, clear cookie (`Max-Age=0`), return `204 No Content`.
  - `me`: wrap response in `no_store(...)` (`Cache-Control: no-store`).
- `apps/tenant-saas/src/handlers/documents.rs`: add `failure_code: Option<String>` to `DocumentResponse` (populated from `row.failure_code`).
- `.env.example`: document `AUTH_COOKIE_SECURE` and `AUTH_COOKIE_ALLOWED_ORIGIN`.

**Tests & Verification:**
- Add Rust integration tests covering:
  1. Cookie-mode `login` → `refresh` (rotates cookie, omits `refresh_token` from JSON) → `logout` with expired/missing bearer token (revokes family + clears cookie).
  2. Cookie-mode CSRF rejection (`403`) on mismatched `Origin` or `Sec-Fetch-Site: cross-site`.
  3. Existing JSON-mode `login`/`refresh`/`logout` tests still pass unchanged.
  4. `GET /documents` includes `failure_code` (null when healthy, safe code when `failed`/`retry_scheduled`).
- Run: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.

**Exit:** All existing + new Rust tests pass; browser clients can persist sessions via `HttpOnly` cookie without exposing refresh tokens to JavaScript.

---

### Phase 1 — App Scaffold & Shared Core (`apps/web/`)

**Goal:** Bootable, tested Vite + React + TypeScript app with typed API client, upload client, error model, routing skeleton, and responsive shell.

**Files to create:**
- Config: `apps/web/package.json`, `tsconfig.json`, `vite.config.ts`, `eslint.config.js`, `.prettierrc`, `index.html`, `src/index.css`.
- `vite.config.ts`:
  - `server.port = 5173` (avoid `3000`, which conflicts with Grafana in `infra/docker-compose.yml`).
  - `server.proxy = { "/api": { target: "http://127.0.0.1:8080", changeOrigin: false } }` (`changeOrigin: false` preserves `Host`/`Origin` for same-origin CSRF checks).
- `src/lib/api/types.ts`: exact DTOs from Section 3.2.
- `src/lib/api/errors.ts`:
  - `ApiError` class with fields: `status: number`, `code: string`, `message: string`, `requestId?: string`, `retryAfterSecs?: number`, `isQuotaExceeded: boolean`, `isRetryable: boolean`.
  - Helper `parseApiError(status, bodyText, headers)`: parses `ErrorEnvelope` safely (falls back to generic message if proxy returned HTML); sets `isQuotaExceeded = (status === 429 && retryAfterSecs === undefined)`; sets `isRetryable = (status === 408 || status === 503 || status >= 500 || (status === 429 && retryAfterSecs !== undefined))`.
- `src/lib/auth/tokenStore.ts`: simple module storing `{ accessToken, expiresAt }` in memory only, with `get()`, `set(token, expiresInSecs)`, `clear()`, `isExpiringSoon(bufferMs = 15_000)`.
- `src/lib/api/client.ts`:
  - `apiRequest<T>(path, options)` over `fetch` using base `/api/v1`.
  - Injects `Authorization: Bearer <token>` when present.
  - On `401` (for non-auth routes, once per request), awaits `refreshCoordinator.refresh()`, retries once with the new token, or clears session and throws `ApiError`.
- `src/lib/api/upload.ts`:
  - `uploadDocumentFile({ tenantId, file, title, onProgress, signal })` using `XMLHttpRequest` (`POST /api/v1/tenants/${tenantId}/documents`, `FormData` with `"file"` and optional `"title"`).
  - Wires `xhr.upload.onprogress` → `onProgress(percent)` and `AbortSignal` → `xhr.abort()`.
  - Returns `{ document: DocumentResponse; deduplicated: boolean }` (`status === 200` → `deduplicated: true`, `status === 202` → `deduplicated: false`).
  - Handles `401` with single coordinated refresh + retry.
- `src/lib/validation.ts` & `src/lib/format.ts`: validation helpers matching Section 3.3 + human-readable labels for all `failure_code` values (`PARSE_FAILED`, `DOCUMENT_EMPTY`, `DOCUMENT_TOO_LARGE`, etc.).
- Shared components: `AppShell.tsx`, `ErrorBanner.tsx`, `EmptyState.tsx`, `StatusBadge.tsx`, `ConfirmDialog.tsx`.
- `src/routes/router.tsx`: routes `/login`, `/register`, `/tenants`, `/t/:tenantId/documents`, `/t/:tenantId/search`, `/t/:tenantId/ask`, plus `/404`.

**Unit tests (`vitest`):**
- `errors.test.ts`: JSON envelope parsing, HTML fallback (e.g. proxy `502`/`413`), `429` with `Retry-After` vs `429` quota without `Retry-After`.
- `client.test.ts`: bearer injection, `401` single retry on refresh success, session clear on refresh failure, `AbortSignal` propagation.
- `upload.test.ts`: `202` new vs `200` duplicate status handling, progress callback, abort cancellation, error envelope mapping.
- `validation.test.ts`: email, password (12–128), slug (3–50), query/question bounds.

**Exit:** `npm run lint`, `npm run typecheck`, `npm test`, and `npm run build` all pass; shell renders cleanly on desktop and mobile viewports.

---

### Phase 2 — Authentication & Tenant Onboarding

**Goal:** Complete sign-in, registration, reload persistence via cookie refresh, multi-tab refresh safety, tenant selection/creation, optional invitation acceptance, and strict tenant-cache isolation.

**Files to create:**
- `src/lib/auth/refreshCoordinator.ts`:
  - Implements Section 4.2 (`inFlight` single-flight promise + `navigator.locks` + `BroadcastChannel`).
  - Sends `POST /api/v1/auth/refresh` with `X-Auth-Mode: cookie` and `credentials: "same-origin"`.
  - Exposes `refresh()`, `broadcastLogin(token, expiresIn)`, `broadcastLogout()`, and `subscribe(handlers)`.
- `src/features/auth/AuthContext.tsx`:
  - State: `{ status: "bootstrapping" | "authenticated" | "unauthenticated", user: MeResponse | null }`.
  - On mount: calls `refreshCoordinator.refresh()`; if token obtained, fetches `GET /api/v1/auth/me` and sets `authenticated`; otherwise `unauthenticated`.
  - `login(email, password)`: `POST /api/v1/auth/login` (`X-Auth-Mode: cookie`) → stores in-memory token → broadcasts token → loads `/auth/me`.
  - `register(email, password)`: `POST /api/v1/auth/register` (`201`, no tokens) → immediately calls `login(email, password)` (if auto-login fails with `429`, redirects to `/login` with a success banner *"Account created. Please sign in."*).
  - `logout()`: calls `POST /api/v1/auth/logout` (`X-Auth-Mode: cookie`, succeeds even if access token expired), clears `tokenStore`, calls `queryClient.clear()`, clears stored `lastTenantId`, broadcasts `SIGNED_OUT`, navigates to `/login`.
  - Tenant switching helper `selectTenant(tenantId)`: updates `localStorage.setItem("last_tenant_id", tenantId)` (non-secret preference only), calls `queryClient.removeQueries({ queryKey: ["tenant"] })` to immediately purge previous tenant's cached data, and navigates to `/t/${tenantId}/documents`.
- `src/features/auth/LoginPage.tsx` & `RegisterPage.tsx`: accessible forms (`<label>`, `aria-invalid`, `aria-describedby`, password length hint `12–128 chars`), submit disabled while pending, inline `ErrorBanner`.
- `src/features/tenants/api.ts`, `TenantPickerPage.tsx`, `CreateTenantForm.tsx`:
  - Displays user's memberships from `/auth/me` (name, slug, role badge).
  - Auto-redirects to last selected tenant if still present in memberships (or single membership on login).
  - Inline "Create workspace" form (`POST /api/v1/tenants` with name + auto-suggested editable slug validated against `3..=50` lowercase rules) → refreshes `/auth/me` → enters new tenant.
  - "Pending invitations" section (`GET /api/v1/invitations`) with **Accept** button (`POST /api/v1/invitations/{tenant_id}/accept`) → refreshes `/auth/me` → enters tenant.
- Route guards in `src/routes/router.tsx`:
  - `RequireAuth`: shows spinner during `bootstrapping`, redirects to `/login` when `unauthenticated`.
  - `RequireTenant`: verifies `:tenantId` exists in `user.memberships`; otherwise shows tenant-not-found / redirects to `/tenants`.

**Tests:**
- `refreshCoordinator.test.ts`: concurrent calls coalesce into 1 HTTP request; `BroadcastChannel` `TOKEN_UPDATED` prevents redundant refresh; `SIGNED_OUT` clears token.
- Integration tests (`msw`): register → login → `/auth/me` → pick tenant; reload bootstrap via cookie refresh; idle-expired logout still clears cookie/state; switching tenants wipes cached queries from Tenant A before showing Tenant B.

**Exit:** Multi-tab reload never triggers refresh-reuse revocation; expired-token sign-out works; tenant switching leaves zero stale data in memory or React Query cache.

---

### Phase 3 — Document Library & Ingestion Lifecycle

**Goal:** Full document management with progress uploads, duplicate explanations, safe keyset pagination, bounded status polling, failure codes, retry, and role-aware delete.

**Files to create:**
- `src/features/documents/api.ts`:
  - Query keys strictly prefixed with `["tenant", tenantId, "documents", ...]` so tenant switches wipe everything cleanly.
  - `listDocuments({ tenantId, status, cursor, pageSize = 20 })`: requests `limit = Math.min(pageSize + 1, 100)`. If `rows.length > pageSize`, sets `hasMore = true` and slices to `rows.slice(0, pageSize)`. Next cursor is `{ after_created_at: last.created_at, after_id: last.id }`.
  - `getDocumentStatus(tenantId, docId)`, `retryDocument(tenantId, docId)`, `deleteDocument(tenantId, docId)`.
- `src/features/documents/useDocumentPolling.ts`:
  - Identifies visible documents with `status` in `["pending", "processing", "retry_scheduled"]`.
  - Polls `GET /documents/{id}/status` (max 5 concurrent polls) on a bounded backoff schedule (`2s → 3s → 5s → 8s → 10s cap`, reset to `2s` on any status change).
  - Pauses automatically when `document.visibilityState === "hidden"` or component unmounts, and stops immediately once all tracked docs reach `ready` or `failed`.
  - Updates the cached document list in-place via `queryClient.setQueriesData` when status/chunk_count/failure_code changes.
- `src/features/documents/DocumentUploadCard.tsx`:
  - Shown only for `owner`, `admin`, `member` (hidden for `viewer`).
  - Drag/drop zone + file input accepting `.pdf,.txt,.md,.markdown`; optional title input (max 200 chars).
  - Pre-upload checks: extension + `size > 0` + `size <= 20 MiB`.
  - Displays progress bar + **Cancel** button during upload.
  - On `202`: shows *"Uploaded and queued for indexing"* and prepends/invalidates list.
  - On `200` (duplicate): shows informational banner *"This file was already uploaded as '<title>' (status: <status>)."* without error styling.
  - On `413`/`415`/`422`/`429`: renders exact server `error.message` (distinguishing quota reached vs rate limit).
- `src/features/documents/DocumentRow.tsx` & `DocumentsPage.tsx`:
  - Status filter pills: `All`, `Ready`, `Processing` (or individual API statuses: `pending`, `processing`, `retry_scheduled`, `ready`, `failed`).
  - Columns/card fields: title, original filename, status badge, chunk count, formatted size, upload date.
  - For `failed` or `retry_scheduled` docs: displays human-readable label for `failure_code` plus raw code in subtle metadata (reads `doc.failure_code`; falls back to a lazy `/status` fetch only if `failure_code` is `undefined`).
  - Role-gated action buttons (UI convenience only; API enforces):
    - `canManageDoc = role === "owner" || role === "admin" || (role === "member" && doc.uploaded_by !== null && doc.uploaded_by === user.id)`
    - **Retry** button shown when `doc.status === "failed" && canManageDoc` (handles `409 DOCUMENT_NOT_RETRYABLE` / `INGESTION_ALREADY_ACTIVE` by refreshing list).
    - **Delete** button shown when `canManageDoc` → opens `ConfirmDialog` → calls `DELETE` → removes from list / invalidates.
  - Highlights a document row if navigated to via `/t/:tenantId/documents?highlight=<document_id>` (used by citation links from Search/Ask).
  - Empty state with direct CTA focusing the upload card (for upload-capable roles) or explaining no documents exist yet (for Viewers).

**Tests:**
- Unit tests: `pageSize + 1` pagination (`hasMore` true vs exact-multiple false), `canManageDoc` matrix (Owner/Admin/Member own/Member other/Member with `uploaded_by: null`/Viewer), polling backoff + stop on terminal states + pause on tab hidden.
- Integration tests (`msw`): new upload (`202`) → polling transitions `pending → processing → ready`; duplicate upload (`200`) notice; failed doc shows `failure_code` + retry (`202`); delete confirmation (`204`).

**Exit:** Upload, polling, pagination, failure display, retry, and delete work end-to-end across all roles with zero leaked errors or runaway polling.

---

### Phase 4 — Hybrid Search & Grounded RAG Workspace

**Goal:** Standalone hybrid search and streaming single-turn Ask workspace with accurate `rag-v2` `[S#]` citation rendering, cancellation, and full error/interruption handling.

**Files to create:**
- `src/components/DocumentFilterPicker.tsx`:
  - Loads up to 100 `status=ready` documents (`GET /documents?status=ready&limit=100`) with client-side title filter and optional "Load more" if `length === 100` (since `GET /documents` has no server title-search parameter).
  - Allows selecting up to 100 document IDs (empty selection = search all ready documents).
- `src/features/search/api.ts`, `SearchResultCard.tsx`, `SearchPage.tsx`:
  - Query input (`1..=1000` chars), `DocumentFilterPicker`, submit button.
  - Displays subtle banner when `mode === "lexical_only"` (*"Showing keyword-only results because semantic search was temporarily unavailable."*).
  - Result cards show `document_title` (link to `/t/:tenantId/documents?highlight=<document_id>`), `snippet` (rendered as plain text—never `dangerouslySetInnerHTML`), `heading`, `page_start`/`page_end` (when present), and optional subtle rank metadata (`vector_rank`, `lexical_rank`). Never show raw RRF score as a percentage or compare across queries.
  - Empty `results: []` renders a clean `EmptyState` (not an error).
- `src/lib/api/sse.ts`:
  - Implements Section 4.3 using `fetch` + `eventsource-parser`.
  - Ignores `: keep-alive` comments cleanly; validates JSON payloads per event type; surfaces malformed JSON or abrupt EOF without `message_end` as a structured stream error.
- `src/lib/citations.ts`:
  - Pure tokenizer parsing `[S1]` and `[S1, S2]` markers in answer text into segments: `{ type: "text", value: string } | { type: "citation", sourceId: string, index: number }`.
  - **Strict verification rule:** A marker `[S#]` is only tokenized as an interactive citation link if `sourceId` exists in the allowed source set (`verifiedCitations` once stream completes, or `previewSources` from `message_start` while streaming). Unverified/hallucinated markers (e.g. `[S99]`) stay plain text or are visually muted—never broken links.
- `src/features/ask/useRagStream.ts`:
  - Explicit state machine:
    ```ts
    type StreamPhase =
      | "idle"
      | "connecting"   // pre-stream retrieval / auth / quota check
      | "streaming"    // message_start received, tokens arriving
      | "complete"     // message_end: stop | length
      | "no_context"   // message_end: no_context
      | "cancelled"    // user clicked Stop
      | "interrupted"  // message_end: shutdown, or abrupt EOF
      | "error";       // pre-stream ApiError or mid-stream event:error
    ```
  - State fields: `phase`, `question`, `answerText`, `previewSources: SourceCitation[]`, `verifiedCitations: SourceCitation[]`, `retrievalMode`, `model`, `usage: RagUsageSummary | null`, `finishReason: FinishReason | null`, `error: ApiError | StreamErrorPayload | null`.
  - `ask(question, documentIds)` aborts any prior in-flight stream, resets state to `"connecting"`, and starts `streamRagAsk(...)`.
  - `cancel()` aborts the active `AbortController` and transitions to `"cancelled"` (preserving partial text with a *"Generation stopped"* notice).
- `src/features/ask/AnswerView.tsx`, `SourceCardList.tsx`, `AskPage.tsx`:
  - Clear single-turn header (no misleading "conversation history" chrome); **"New question"** button resets view cleanly.
  - Question textarea (`1..=2000` chars with character counter), `DocumentFilterPicker`, **Ask** button, and **Stop generating** button while `connecting`/`streaming`.
  - While `streaming`: displays live answer text (using `aria-live="polite"` on status indicator, not every token, so screen readers aren't flooded) + metadata preview cards from `message_start.sources`.
  - On `complete`: swaps source panel to verified `citation` cards (with `source_id`, `title`, `page_start`–`page_end`, `heading_path.join(" › ")` or `heading`, and link to document library). Clicking an inline `[S1]` pill highlights/scrolls to source card `S1`.
  - On `no_context`: shows distinct informational callout with backend abstention text and suggestion to broaden document filters or upload relevant docs.
  - On `length`: shows subtle note *"Answer reached the maximum output length."*
  - On `shutdown` / `interrupted` / mid-stream `error`: keeps any partial answer visible inside a clearly labeled warning/incomplete container with a **Retry** button and `request_id`.
  - Optional collapsible diagnostic footer showing `model`, `retrieval_mode`, token counts, and *"Estimated cost (telemetry only)"* from `usage`.

**Tests:**
- `sse.test.ts`: chunk boundaries splitting UTF-8 / JSON / `event:` + `data:` lines; CRLF vs LF; `: keep-alive` comments; multiple events in one chunk; `no_context` sequence; mid-stream `event: error` + `message_end(error)`; `message_end(shutdown)`; abrupt EOF without `message_end`; malformed JSON; `AbortController` cancellation; pre-stream `422`/`429` (quota vs stream cap)/`503`.
- `citations.test.ts`: `[S1]`, `[S1, S2]`, repeated markers, out-of-range `[S99]` ignored, normal brackets like `[11]` or `[note]` untouched.
- Integration tests (`msw` + mock `ReadableStream`): full Ask lifecycle, cancel mid-stream, lexical-only banner, document filter propagation.

**Exit:** Search and Ask handle every happy path, degraded mode, citation verification rule, cancellation, and error case cleanly.

---

### Phase 5 — Production Proxy, CI, Accessibility & Hardening

**Goal:** Containerized production build behind same-origin nginx reverse proxy, CI enforcement, accessibility verification, and full-stack E2E smoke tests.

**Files to create / update:**
- `apps/web/Dockerfile`: multi-stage (`node:22-alpine` build with `npm ci` → `nginx:1.27-alpine` serving `/usr/share/nginx/html`).
- `apps/web/nginx.conf` (reference configuration):
  ```nginx
  server {
      listen 80;
      server_name _;

      # Must exceed backend MAX_UPLOAD_BYTES + 1 MiB headroom (default 21 MiB)
      client_max_body_size 22m;

      # Security headers (tune CSP if adding external fonts/analytics)
      add_header X-Content-Type-Options "nosniff" always;
      add_header X-Frame-Options "DENY" always;
      add_header Referrer-Policy "strict-origin-when-cross-origin" always;
      add_header Content-Security-Policy "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none';" always;

      # Streaming RAG SSE endpoint — no buffering, extended read timeout
      location ~ ^/api/v1/tenants/[^/]+/rag/ask/stream$ {
          proxy_pass http://api:8080;
          proxy_http_version 1.1;
          proxy_set_header Connection "";
          proxy_set_header Host $http_host;
          proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
          proxy_set_header X-Forwarded-Proto $scheme;
          proxy_buffering off;
          proxy_cache off;
          proxy_read_timeout 180s;   # > RAG_STREAM_MAX_DURATION_SECS (120s default; raise if configured higher)
          proxy_send_timeout 180s;
          add_header Cache-Control "no-store" always;
          add_header X-Accel-Buffering "no" always;
      }

      # Standard API + multipart uploads (120s backend upload timeout)
      location /api/ {
          proxy_pass http://api:8080;
          proxy_http_version 1.1;
          proxy_set_header Host $http_host;
          proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
          proxy_set_header X-Forwarded-Proto $scheme;
          proxy_read_timeout 150s;
          proxy_send_timeout 150s;
          proxy_request_buffering off;
          add_header Cache-Control "no-store" always;
      }

      # Never swallow /api with SPA history fallback
      location / {
          root /usr/share/nginx/html;
          try_files $uri $uri/ /index.html;
      }
  }
  ```
  - Pair with `AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS=1` (or actual hop count) in API deployment env.
- `.github/workflows/ci.yml`: add a `web` job running `npm ci`, `npm run lint`, `npm run typecheck`, `npm test`, and `npm run build` inside `apps/web/`.
- `apps/web/e2e/core-journey.spec.ts` (Playwright against API with `EMBEDDING_PROVIDER=fake`, `LLM_PROVIDER=fake`, `OBJECT_STORAGE_BACKEND=memory` or MinIO):
  1. Register → auto-login → create tenant → reload page (verify cookie refresh works and `localStorage`/`sessionStorage` contain zero tokens).
  2. Upload fixture `.txt`/`.pdf` → wait for `ready` → re-upload same file and verify duplicate `200` notice.
  3. Search → verify snippet and document link.
  4. Ask → verify streamed tokens, `[S1]` citation pill, source card metadata, and cancel button.
  5. Role & isolation checks: Viewer sees no upload/delete controls; switching tenants clears previous tenant's documents/search results immediately; sign out clears session.
  6. `@axe-core/playwright` check on Login, Tenant Picker, Documents, Search, and Ask views (zero critical/serious violations) + keyboard-only walkthrough.

**Exit:** CI `web` + Rust jobs are green; Dockerized SPA + nginx proxy passes end-to-end smoke (SPA fallback, `/api` proxying, `X-Forwarded-For`, cookies, 20 MiB upload limit, unbuffered SSE).

---

## 6. Release Acceptance Criteria

1. A user can sign in securely, reload across single or multiple tabs without exposing refresh tokens to JS or triggering false refresh-reuse revocations, sign out even after idle access-token expiry, and access only tenants confirmed by `/auth/me`.
2. Tenant switching and sign-out immediately purge all tenant-scoped React Query cache entries.
3. Supported files (up to 20 MiB) upload with progress/cancel feedback, duplicate explanations (`200` vs `202`), bounded status polling, safe `failure_code` display, and role/ownership-aware retry and delete.
4. Search returns snippets and metadata scoped to the selected tenant and optional ready-document filter; `lexical_only` fallback and empty results render cleanly.
5. Ask streams over `fetch` POST + SSE parser, renders verified `rag-v2` `[S#]` citations without linkifying unverified markers, and handles `no_context`, `length`, `shutdown`, cancellation, `429` quota vs rate-limit errors, and mid-stream errors explicitly.
6. The UI never exposes refresh tokens in persistent browser storage, full chunk text, `object_key`, or internal `failure_detail`.
7. Core journeys work on mobile and desktop viewports, pass keyboard-only and axe accessibility checks, and run in CI.

---

## 7. Quick Checklist for Handing Off Phases to AI Models

When delegating any phase to an implementing model:
1. **Execute one phase per PR/session** (Phase 0 → 1 → 2 → 3 → 4 → 5) and run that phase's exit verification commands before moving on.
2. **Point the model to this plan plus the exact backend files** for that phase (`handlers/auth.rs`, `handlers/documents.rs`, `handlers/search.rs`, `handlers/rag.rs`, `domain/rag.rs`).
3. **Keep Phase 0 small:** confirm the 2 remaining product preferences before coding Phase 0:
   - Include **accepting** pending invitations on the tenant picker in v1? *(Recommended: yes — ~50 lines of UI, unblocks Viewer/Member onboarding.)*
   - Allow self-service tenant creation (`POST /tenants`) in v1? *(Recommended: yes for standalone deployments; toggleable if provisioned externally.)*
