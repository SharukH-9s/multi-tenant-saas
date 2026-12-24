# Frontend Phase 6 - Completed Work

**Phase:** Full Backend `/api/v1/*` Feature Coverage (`apps/web/`)  
**Outcome:** Completed frontend coverage for every user-facing backend API and RBAC capability while keeping the existing simple, modular, zero-extra-dependency feature-folder architecture.

## Implementation

### Shared types, RBAC permissions, validation & formatting

- Expanded [`types.ts`](../apps/web/src/lib/api/types.ts) with DTOs for paginated tenants (`UserTenantResponse`), tenant detail & updates (`TenantDetailResponse`, `PatchTenantRequest`), member management & invitations (`MemberResponse`, `UpdateMemberRequest`, `MembershipResponse`, `InviteMemberRequest`), non-streaming verified RAG (`RagAnswerResponse`), AI usage (`UsageResponse`, `ModelUsageRow`), and audit logs (`AuditAction`, `AuditResourceType`, `AuditLogItem`, `AuditCursor`, `AuditLogsResponse`). Widened `MessageStartPayload.prompt_version` to `string` (`rag-v4` compatible).
- Added [`permissions.ts`](../apps/web/src/lib/permissions.ts) as a pure RBAC helper mirroring `crates/common-auth` (`roleRank`, `canManageRole`, `assignableRoles`, `canManageMembers`, `canUpdateTenantSettings`, `canManageTenantCritical`, `canViewUsage`, `canViewAllUsage`, `canViewAuditLogs`).
- Added validators in [`validation.ts`](../apps/web/src/lib/validation.ts) for search `limit` (`1–50`), RAG `top_k` (`1–20`), date ranges (`from <= to`), and optional UUIDs.
- Added display formatters in [`format.ts`](../apps/web/src/lib/format.ts) (`formatNumber`, `formatUsd`, `formatDateTime`).

### Role-aware shell, routes & access notices

- Added [`AccessRestricted.tsx`](../apps/web/src/components/AccessRestricted.tsx) for clean restricted-access states when a role visits a disallowed URL directly.
- Updated [`AppShell.tsx`](../apps/web/src/components/AppShell.tsx) with role-aware navigation links (`Documents`, `Search`, `Ask`, `Usage`, `Members`, `Audit Logs`, `Settings`) and nested-route active highlighting.
- Registered `/t/:tenantId/documents/:documentId`, `/t/:tenantId/usage`, `/t/:tenantId/members`, `/t/:tenantId/audit-logs`, and `/t/:tenantId/settings` in [`router.tsx`](../apps/web/src/routes/router.tsx).

### Paginated Workspaces & Workspace Settings

- Expanded [`tenants/api.ts`](../apps/web/src/features/tenants/api.ts) with cursor-paginated `listTenants` (`GET /api/v1/tenants`), `getTenant` (`GET /api/v1/tenants/{id}`), and `updateTenant` (`PATCH /api/v1/tenants/{id}`).
- Updated [`TenantPickerPage.tsx`](../apps/web/src/features/tenants/TenantPickerPage.tsx) to query `GET /api/v1/tenants` via `useInfiniteQuery`, showing plan and status badges plus a "Load more workspaces" action while preserving post-login auto-select.
- Added [`SettingsPage.tsx`](../apps/web/src/features/settings/SettingsPage.tsx):
  - Overview of workspace metadata (`GET /tenants/{id}`).
  - Role-aware general settings form (`PATCH /tenants/{id}` sending only changed fields; `name` for Owner/Admin, `slug` editable for Owner only).
  - Self-removal "Leave workspace" (`DELETE /tenants/{id}/members/{self}`) behind `ConfirmDialog` for all roles.
  - Owner-only "Suspend workspace" Danger Zone (`PATCH /tenants/{id}` with `{ status: "suspended" }`) behind `ConfirmDialog`, clearing tenant cache and returning to `/tenants`.

### Members & Invitations

- Added [`members/api.ts`](../apps/web/src/features/members/api.ts), [`InviteMemberForm.tsx`](../apps/web/src/features/members/InviteMemberForm.tsx), [`MemberRow.tsx`](../apps/web/src/features/members/MemberRow.tsx), and [`MembersPage.tsx`](../apps/web/src/features/members/MembersPage.tsx):
  - Lists members (`GET /tenants/{id}/members`) with status filters (`All`, `Active`, `Invited`, `Suspended`).
  - Sends invitations (`POST /tenants/{id}/invitations`) with role options bounded by `assignableRoles(currentRole)` and neutral `202 Accepted` confirmation.
  - Supports inline role changes and Suspend/Reactivate (`PATCH /tenants/{id}/members/{user_id}`), respecting `canManageRole`, non-self, and never activating `invited` rows.
  - Supports member removal (`DELETE /tenants/{id}/members/{user_id}`) behind `ConfirmDialog`.

### Document Detail, Search Limit & Standard Verified RAG

- Added `getDocument` (`GET /tenants/{id}/documents/{document_id}`) in [`lib/api/documents.ts`](../apps/web/src/lib/api/documents.ts) and [`DocumentDetailPage.tsx`](../apps/web/src/features/documents/DocumentDetailPage.tsx), linked from [`DocumentRow.tsx`](../apps/web/src/features/documents/DocumentRow.tsx), displaying full metadata including copyable SHA-256 `content_hash`, MIME type, uploader ID, timestamps, and role-aware Retry/Delete actions.
- Added optional `limit` (`1–50`, default `10`) on [`SearchPage.tsx`](../apps/web/src/features/search/SearchPage.tsx).
- Added [`ask/api.ts`](../apps/web/src/features/ask/api.ts) (`POST /tenants/{id}/rag/ask`), extended [`useRagStream.ts`](../apps/web/src/features/ask/useRagStream.ts) to support both streaming (`POST /rag/ask/stream`) and non-streaming verified JSON (`POST /rag/ask`) modes plus `top_k`, and added Response Mode + `top_k` (`1–20`, default `8`) controls in [`AskPage.tsx`](../apps/web/src/features/ask/AskPage.tsx).

### AI Usage Analytics & Audit Logs

- Added [`usage/api.ts`](../apps/web/src/features/usage/api.ts) and [`UsagePage.tsx`](../apps/web/src/features/usage/UsagePage.tsx) (`GET /tenants/{id}/usage`): scope badge (`Workspace-wide` vs `Your usage only`), date presets (`7d`/`30d`/`90d`) + custom UTC date range, summary KPI cards with telemetry-only note, per-model/outcome table, and Viewer restriction.
- Added [`audit/api.ts`](../apps/web/src/features/audit/api.ts) and [`AuditLogsPage.tsx`](../apps/web/src/features/audit/AuditLogsPage.tsx) (`GET /tenants/{id}/audit-logs`): closed allowlisted `action` (12) and `resource_type` (4) filters, actor UUID and date filters, cursor pagination (`next_cursor`), clickable links to document detail pages, allowlisted metadata pills, and Member/Viewer restriction.

## Verification

Passed:

- `npm run lint` — 0 errors
- `npm run typecheck` — 0 errors (`strict: true`, `noUncheckedIndexedAccess: true`)
- `npm test` — 16 test files passed, 62 tests passed
- `npm run build` — production SPA bundle built cleanly
- `npm run test:e2e` — Playwright + axe-core passed across Login, Workspaces, Documents, Document Detail, Search, Ask, Usage, Members, Audit Logs, Settings, and Viewer isolation (zero critical/serious accessibility violations and zero tokens in web storage)
