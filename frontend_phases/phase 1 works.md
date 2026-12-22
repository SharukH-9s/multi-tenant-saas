# Frontend Phase 1 - Completed Work

**Branch:** `frontend`
**Phase:** App Scaffold & Shared Core (`apps/web/`)
**Outcome:** Added a bootable, tested React + TypeScript + Vite application with typed API infrastructure, upload handling, validation/formatting helpers, routing skeleton, and responsive shared shell.

## Implementation

### App scaffold

- Added the `apps/web/` Vite application with React 19, strict TypeScript, Tailwind CSS, React Router, TanStack Query, `eventsource-parser`, Vitest, Testing Library, MSW, ESLint, and Prettier dependencies.
- Configured Vite on port `5173`.
- Configured same-origin `/api` proxying to `http://127.0.0.1:8080` with `changeOrigin: false`, preserving `Host` and `Origin` behavior for the backend's cookie-mode CSRF checks.
- Added strict TypeScript settings, including `strict: true` and `noUncheckedIndexedAccess: true`.
- Replaced the Vite starter page with a Portfolio Engine entry point and responsive Tailwind base styles.
- Added the Portfolio Engine page title and metadata.

### Typed API contracts

Implemented the exact frontend DTO surface in [`types.ts`](../apps/web/src/lib/api/types.ts), including:

- Auth credentials, access/refresh responses, current-user memberships, tenants, and invitations.
- Document responses and status responses.
- Hybrid search requests/results.
- RAG streaming request, source citation, usage, token, stream-error, and message-end payloads.
- Standard `ErrorEnvelope` shape.

No extra fields are sent in later search or RAG request bodies.

### API and auth infrastructure

- Added [`client.ts`](../apps/web/src/lib/api/client.ts) for JSON fetch requests:
  - Prefixes relative paths with `/api/v1`.
  - Injects `Authorization: Bearer <token>` when an access token exists.
  - Sends JSON request bodies.
  - Performs one refresh attempt and one retry after `401` for non-auth routes.
  - Propagates `AbortSignal`.
  - Converts non-2xx responses into typed `ApiError` values.
- Added [`errors.ts`](../apps/web/src/lib/api/errors.ts):
  - Safely parses standard JSON error envelopes.
  - Falls back to safe generic messages for HTML or proxy responses.
  - Exposes `requestId`, `retryAfterSecs`, `isQuotaExceeded`, and `isRetryable`.
  - Distinguishes transient `429` responses with `Retry-After` from quota-exceeded responses without it.
- Added [`tokenStore.ts`](../apps/web/src/lib/auth/tokenStore.ts):
  - Stores access tokens and expiry only in module memory.
  - Provides `get`, `set`, `clear`, and `isExpiringSoon`.
  - Does not persist tokens in `localStorage` or `sessionStorage`.
- Added [`refreshCoordinator.ts`](../apps/web/src/lib/auth/refreshCoordinator.ts) as the browser refresh boundary:
  - Uses one in-tab refresh promise.
  - Uses `navigator.locks` where available.
  - Requests cookie refresh with `X-Auth-Mode: cookie` and `credentials: "same-origin"`.

### Upload handling

Added [`upload.ts`](../apps/web/src/lib/api/upload.ts) using `XMLHttpRequest` for multipart uploads:

- Sends `file` and optional trimmed `title` fields to `/api/v1/tenants/{tenantId}/documents`.
- Reports upload progress.
- Supports `AbortSignal` cancellation.
- Distinguishes `202` new uploads from `200` deduplicated uploads.
- Handles one refresh and retry after `401`.
- Maps upload failures through the same typed API error parser.

### Validation and formatting

Added [`validation.ts`](../apps/web/src/lib/validation.ts) for:

- Email shape and 254-character limit.
- Password length from 12–128 characters.
- Tenant name bounds and control-character rejection.
- Tenant slug format and 3–50-character bounds.
- Search query bounds.
- RAG question bounds.

Added [`format.ts`](../apps/web/src/lib/format.ts) for human-readable byte sizes and safe document `failure_code` labels.

### Routing and shared UI

Added [`router.tsx`](../apps/web/src/routes/router.tsx) with routes for:

- `/login`
- `/register`
- `/tenants`
- `/t/:tenantId/documents`
- `/t/:tenantId/search`
- `/t/:tenantId/ask`
- `/404`
- SPA catch-all not-found handling

Added shared components:

- [`AppShell.tsx`](../apps/web/src/components/AppShell.tsx): responsive application header, primary navigation, and route outlet.
- [`ErrorBanner.tsx`](../apps/web/src/components/ErrorBanner.tsx): safe API error display with request ID and optional retry action.
- [`EmptyState.tsx`](../apps/web/src/components/EmptyState.tsx): reusable empty or placeholder state.
- [`StatusBadge.tsx`](../apps/web/src/components/StatusBadge.tsx): document lifecycle status styling.
- [`ConfirmDialog.tsx`](../apps/web/src/components/ConfirmDialog.tsx): native accessible confirmation dialog.

The route feature pages remain placeholders in Phase 1 and are ready for authentication, tenant, document, search, and RAG implementation in later phases.

## Tests Added

- [`errors.test.ts`](../apps/web/src/lib/api/errors.test.ts):
  - JSON error-envelope parsing.
  - HTML proxy fallback.
  - `429` retry-with-`Retry-After` behavior.
  - Quota-exceeded `429` behavior.
- [`client.test.ts`](../apps/web/src/lib/api/client.test.ts):
  - Bearer header injection.
  - One coordinated refresh and one `401` retry.
  - Session preservation/clear behavior on refresh failure.
  - `AbortSignal` propagation.
- [`upload.test.ts`](../apps/web/src/lib/api/upload.test.ts):
  - `202` new upload handling.
  - `200` deduplicated upload handling.
  - Progress callback delivery.
  - `AbortSignal` cancellation.
- [`validation.test.ts`](../apps/web/src/lib/validation.test.ts):
  - Email shape.
  - Password bounds.
  - Tenant slug shape.
  - Search and RAG text bounds.

## Remediation Applied

The later frontend audit remediation is reflected in the current implementation:

- Tailwind v4 import remains first in `index.css`, while typography, body, focus, and reduced-motion defaults are scoped to `@layer base`. The Vite starter CSS and unused starter image/logo assets have been removed.
- `AppShell` is now presentational. `AppLayout` supplies auth, active workspace, user, and navigation state without making shared components import feature internals.
- Workspace navigation now links to Documents, Search, and Ask, highlights the active page, exposes the current workspace/role, and provides a workspace switcher and sign-out.
- Added a dedicated `NotFoundPage`.
- `ErrorBanner` now copies request IDs and suppresses retries for non-retryable errors and quota exhaustion. `ConfirmDialog` handles Escape without leaving its controlled state open.
- Login, registration, and tenant-form validation only marks fields invalid after they are touched or submission is attempted. The document empty state provides an upload CTA for roles that can upload.

## Verification

Passed:

- `npm run lint`
- `npm run typecheck`
- `npm test` — 4 test files passed, 14 tests passed
- `npm run build`
- Preview smoke check: `/` and a tenant-scoped route both returned `200 OK`

The production build generated the SPA bundle under `apps/web/dist/`. The preview server confirmed that browser navigation and direct tenant-scoped SPA route requests are served correctly.
