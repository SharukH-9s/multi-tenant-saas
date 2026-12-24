# Frontend Phase 6 — Complete Backend API Coverage Plan

**Status:** Approved  
**Target:** `apps/web/`  
**Design Decisions:**
1. **Operational endpoints (`/health/*`, `/metrics`):** Keep infra-only (not proxied or exposed in the user SPA). Frontend covers 100% of `/api/v1/*` user/tenant APIs.
2. **Document detail view (`GET /tenants/{id}/documents/{doc_id}`):** Dedicated route `/t/:tenantId/documents/:documentId` directly linkable from Documents, Search, Ask, and Audit Logs.

## Goal

Complete `apps/web/` so every backend `/api/v1/*` API and RBAC capability is accessible through a simple, modular, zero-extra-dependency architecture matching Phases 0–5 (React 19, React Router 7, TanStack Query 5, Tailwind CSS 4, strict TypeScript).

## Backend API Coverage Matrix

| Area | Endpoint | Previous Status | Phase 6 Work |
|---|---|---|---|
| **Auth** | `POST /auth/register`, `/login`, `/refresh`, `/logout`, `GET /auth/me` | Covered | Unchanged |
| **Tenants** | `POST /tenants` | Covered | Unchanged |
| **Tenants** | `GET /tenants` (`after`, `limit`) | Missing | Paginated `GET /tenants` on `TenantPickerPage` showing `plan`, `status`, and Load more |
| **Tenants** | `GET /tenants/{id}` | Missing | `SettingsPage` (`/t/:tenantId/settings`) showing plan, status, slug, role, timestamps |
| **Tenants** | `PATCH /tenants/{id}` (`name`, `slug`, `status`) | Missing | Role-aware edit form in `SettingsPage` (`name` for Admin/Owner; `slug` & `status` for Owner only) |
| **Invitations** | `GET /invitations`, `POST /invitations/{id}/accept` | Covered | Unchanged |
| **Invitations** | `POST /tenants/{id}/invitations` (`email`, `role`) | Missing | Invite member form in `MembersPage` (`/t/:tenantId/members`) |
| **Members** | `GET /tenants/{id}/members` | Missing | Member roster in `MembersPage` (Owner/Admin) |
| **Members** | `PATCH /tenants/{id}/members/{uid}` (`role`, `status`) | Missing | Inline role/status controls respecting `can_manage`, non-self, `INVITATION_PENDING`, and `LAST_OWNER` |
| **Members** | `DELETE /tenants/{id}/members/{uid}` | Missing | Remove member in `MembersPage` (Owner/Admin) + Leave workspace self-removal in `SettingsPage` (all roles) |
| **Documents** | `POST /documents`, `GET /documents`, `/status`, `/retry`, `DELETE` | Covered | Unchanged |
| **Documents** | `GET /tenants/{id}/documents/{doc_id}` | Missing | `DocumentDetailPage` (`/t/:tenantId/documents/:documentId`) showing full metadata + actions |
| **Search** | `POST /tenants/{id}/search` | Partial (missing `limit`) | Add optional `limit` input (`1–50`, default `10`) on `SearchPage` |
| **RAG** | `POST /tenants/{id}/rag/ask/stream` | Partial (missing `top_k`; stale `prompt_version` type) | Add optional `top_k` (`1–20`, default `8`) and widen `prompt_version` to `string` (`rag-v4`) |
| **RAG** | `POST /tenants/{id}/rag/ask` (non-streaming verified JSON) | Missing | Add Response Mode toggle on `AskPage`: Stream (live) vs Standard (verified JSON) |
| **Usage** | `GET /tenants/{id}/usage` (`from`, `to`) | Missing | `UsagePage` (`/t/:tenantId/usage`) with presets/custom range, scope badge (`tenant` vs `self`), KPI cards, and per-model breakdown |
| **Audit Logs** | `GET /tenants/{id}/audit-logs` | Missing | `AuditLogsPage` (`/t/:tenantId/audit-logs`) for Owner/Admin with allowlisted filters, metadata rendering, and cursor pagination |

## Modular Architecture

### 1. Shared Core (`apps/web/src/lib/`)
- `api/types.ts` — Add DTOs for `UserTenantResponse`, `TenantDetailResponse`, `PatchTenantRequest`, `MemberStatus`, `MemberResponse`, `UpdateMemberRequest`, `MembershipResponse`, `InviteMemberRequest`, `RagAnswerResponse`, `UsageScope`, `ModelUsageRow`, `UsageResponse`, `AuditAction`, `AuditResourceType`, `AuditLogItem`, `AuditCursor`, `AuditLogsResponse`. Widen `MessageStartPayload.prompt_version` to `string`.
- `permissions.ts` — Pure RBAC helper mirroring `crates/common-auth` (`roleRank`, `canManageRole`, `assignableRoles`, `canManageMembers`, `canUpdateTenantSettings`, `canManageTenantCritical`, `canViewUsage`, `canViewAllUsage`, `canViewAuditLogs`).
- `validation.ts` — Add `validateSearchLimit` (1–50), `validateRagTopK` (1–20), `validateDateRange` (`from <= to`), `validateOptionalUuid`.
- `format.ts` — Add `formatNumber`, `formatUsd`, `formatDateTime`.

### 2. Navigation, Shell & Route Guards (`apps/web/src/components/`, `apps/web/src/routes/`)
- `components/AccessRestricted.tsx` — Presentational restricted-access view for roles hitting a disallowed URL directly.
- `components/AppShell.tsx` — Presentational role-aware workspace links (`Documents`, `Search`, `Ask`, `Usage`, `Members`, `Audit Logs`, `Settings`) with nested-route active highlighting.
- `routes/router.tsx` — Add `/t/:tenantId/documents/:documentId`, `/t/:tenantId/usage`, `/t/:tenantId/members`, `/t/:tenantId/audit-logs`, `/t/:tenantId/settings`.

### 3. Paginated Workspaces & Settings (`apps/web/src/features/tenants/`, `apps/web/src/features/settings/`)
- `tenants/api.ts` — Add `listTenants`, `getTenant`, `updateTenant`.
- `tenants/TenantPickerPage.tsx` — Use `useInfiniteQuery` over `GET /api/v1/tenants` to display plan/status and support Load More while preserving post-login `autoSelect`.
- `settings/SettingsPage.tsx` — Workspace overview (`GET /tenants/{id}`), role-aware settings edit (`PATCH /tenants/{id}` sending only modified fields), Leave Workspace (`DELETE /members/{self}`), and Owner-only Suspend Workspace Danger Zone (`ConfirmDialog` + `refreshMe()` + cache clear + redirect to `/tenants`).

### 4. Members & Invitations (`apps/web/src/features/members/`)
- `members/api.ts` — `membersKey`, `listMembers`, `inviteMember`, `updateMember`, `removeMember`.
- `members/InviteMemberForm.tsx` — Email + role select filtered by `assignableRoles(currentRole)` with neutral `202 Accepted` confirmation.
- `members/MemberRow.tsx` — Inline role select, Suspend/Reactivate toggle (never activates `invited` memberships), and Remove with `ConfirmDialog`.
- `members/MembersPage.tsx` — Owner/Admin member directory + status filter; renders `AccessRestricted` for Member/Viewer.

### 5. Document Detail, Search Limit & Standard Verified RAG (`apps/web/src/features/documents/`, `search/`, `ask/`)
- `lib/api/documents.ts` & `features/documents/api.ts` — Add `getDocument` and `documentDetailKey`.
- `features/documents/DocumentDetailPage.tsx` & `DocumentRow.tsx` — Full document metadata view (`content_hash` copy, `mime_type`, `uploaded_by`, timestamps, Retry/Delete) linked from document titles.
- `features/search/SearchPage.tsx` — Optional `limit` control (1–50, default 10).
- `features/ask/api.ts`, `useRagStream.ts`, `AskPage.tsx` — Add `askRag` (`POST /rag/ask`), response mode toggle (`Stream (live)` vs `Standard (verified JSON)`), and `top_k` control (1–20, default 8).

### 6. AI Usage Analytics (`apps/web/src/features/usage/`)
- `usage/api.ts` — `usageKey`, `getUsage`.
- `usage/UsagePage.tsx` — Scope badge (`Workspace usage` vs `Your usage`), presets (`7d`/`30d`/`90d`) + custom date range, KPI cards with telemetry-only note, per-model breakdown table; renders `AccessRestricted` for Viewer.

### 7. Audit Logs (`apps/web/src/features/audit/`)
- `audit/api.ts` — Closed allowlists (`AUDIT_ACTIONS`, `AUDIT_RESOURCE_TYPES`), `auditKey`, `listAuditLogs`.
- `audit/AuditLogsPage.tsx` — Owner/Admin filterable, cursor-paginated audit timeline linking `document` resources to `/t/:tenantId/documents/:id`; renders `AccessRestricted` for Member/Viewer.

## Verification

- Unit tests: `permissions.test.ts`, expanded `validation.test.ts`.
- Integration tests (MSW + Testing Library): `settings.integration.test.tsx`, `members.integration.test.tsx`, `usage.integration.test.tsx`, `audit.integration.test.tsx`, expanded `documents.integration.test.tsx` and `ask.integration.test.tsx`.
- E2E + Accessibility: expanded `e2e/core-journey.spec.ts` with axe-core checks on all new screens.
- Commands: `npm run lint`, `npm run typecheck`, `npm test`, `npm run build`, `npm run test:e2e`, and `graphify update .`.
