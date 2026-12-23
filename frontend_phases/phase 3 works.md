# Frontend Phase 3 - Completed Work

**Branch:** `frontend`
**Phase:** Document Library & Ingestion Lifecycle
**Outcome:** Added tenant-scoped document listing, upload progress/cancellation, duplicate handling, status filtering, keyset pagination, bounded polling, failure-code display, retry, delete confirmation, and role-aware document actions.

## Implementation

### Tenant-keyed document API

Added [`api.ts`](../apps/web/src/features/documents/api.ts) with tenant-prefixed React Query keys and helpers for:

- Keyset document listing.
- Page-size-plus-one detection.
- `after_created_at` and `after_id` cursors.
- Status filtering.
- Document status polling.
- Failed-document retry.
- Soft-delete operations.

`applyPageLimit()` performs the `pageSize + 1` slice and exposes `hasMore` plus the next keyset cursor. The effective page size is clamped to 99 so the extra row fits within the backend's maximum `limit=100`, preserving accurate `hasMore` behavior.

List pages and the ready-document picker use distinct tenant cache keys:
`["tenant", tenantId, "documents", "list", ...]` and
`["tenant", tenantId, "documents", "picker"]`.

### Upload experience

Added [`DocumentUploadCard.tsx`](../apps/web/src/features/documents/DocumentUploadCard.tsx):

- Hidden for viewer roles.
- Supports drag/drop and file selection.
- Accepts `.pdf`, `.txt`, `.md`, and `.markdown`.
- Rejects empty files and files above 20 MiB before upload.
- Supports an optional title with a 200-character maximum.
- Displays upload progress and a cancel action.
- Uses `AbortController` cancellation through the shared upload client.
- Displays a success banner for new uploads.
- Displays an informational duplicate banner for `200 OK`.
- Displays exact server error messages for API failures.
- Invalidates only the active tenant's document cache after upload.

### Document library

Added [`DocumentsPage.tsx`](../apps/web/src/features/documents/DocumentsPage.tsx) and [`DocumentRow.tsx`](../apps/web/src/features/documents/DocumentRow.tsx):

- Lists documents through TanStack Query infinite paging.
- Supports `All`, `Pending`, `Processing`, `Retry scheduled`, `Ready`, and `Failed` filters.
- Displays title, filename, status, chunk count, formatted size, and upload date.
- Supports a load-more action for keyset pagination.
- Offers a paginated "Load more documents" action in the ready-document picker.
- Highlights a row addressed by `?highlight=<document_id>`.
- Shows a clean empty state for workspaces without documents.
- Uses the viewer-specific empty-description copy.
- Provides a direct upload action for upload-capable roles when the library is empty.

The document route now renders the real library instead of the Phase 1 placeholder.

### Failure codes and role actions

Added [`documentPermissions.ts`](../apps/web/src/features/documents/documentPermissions.ts):

- Owners and admins can manage every document.
- Members can manage only documents they uploaded.
- Members with `uploaded_by: null` cannot manage the document.
- Viewers cannot retry or delete.

Failed and retry-scheduled rows display human-readable labels plus raw failure codes. Rows with an undefined `failure_code` lazily fetch `/status` once.

Document actions:

- Failed documents show Retry for permitted roles.
- Retry success updates or invalidates the tenant document cache.
- `409 DOCUMENT_NOT_RETRYABLE` and `409 INGESTION_ALREADY_ACTIVE` refresh the list.
- Delete opens `ConfirmDialog`.
- Successful delete invalidates the tenant document cache.

### Status polling

Added [`useDocumentPolling.ts`](../apps/web/src/features/documents/useDocumentPolling.ts):

- Tracks `pending`, `processing`, and `retry_scheduled` documents.
- Polls status endpoints with bounded delays: `2s -> 3s -> 5s -> 8s -> 10s`.
- Keys the polling effect by the sorted active document IDs and preserves each document's status metadata and delay index across renders.
- Resets to `2s` when status metadata changes and caps backoff at `10s`.
- Uses a fair queue with at most five requests in flight to avoid starving active documents beyond the first batch.
- Stops tracking documents after `ready` or `failed`, and invalidates the ready-document picker when a document becomes ready.
- Pauses timers while hidden and resumes polling immediately when visible.
- Clears timers on unmount or when a document is no longer active.
- Updates list cache pages only when status metadata changes and guards against non-infinite cache data.

### Routing

Updated [`router.tsx`](../apps/web/src/routes/router.tsx) so:

- `/t/:tenantId/documents` renders `DocumentsPage`.
- Tenant membership and authentication guards remain enforced.

## Tests Added

Added [`documents.test.ts`](../apps/web/src/features/documents/documents.test.ts) covering:

- `pageSize + 1` has-more behavior.
- Exact-multiple pagination without a false next page.
- Owner/Admin/Member/Viewer manage permissions.
- Member own-document behavior.
- Member `uploaded_by: null` behavior.
- Poll backoff reset and 10-second cap.
- Polling backoff without a tight loop, visibility pause/resume, terminal-state stop, and safety when picker cache entries are present.
- Page-size clamp at 99 to preserve the `pageSize + 1` pagination contract.
- [`documents.integration.test.tsx`](../apps/web/src/features/documents/documents.integration.test.tsx) covers failed-document retry/delete behavior, dialog Escape cancellation, and viewer action visibility.

The existing upload tests continue to cover:

- `202` new upload versus `200` duplicate status.
- Progress callbacks.
- Abort cancellation.
- API error mapping.

## Verification

Passed:

- `npm run lint`
- `npm run typecheck`
- `npm test` - 6 test files passed, 25 tests passed
- `npm run build`
- Preview smoke check: `/t/tenant-id/documents` returned `200 OK`

The production build generated the updated SPA bundle under `apps/web/dist/`.
