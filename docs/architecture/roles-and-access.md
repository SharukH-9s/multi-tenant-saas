# Roles, Workspaces & Access Control

This document explains both role layers in the backend (**Tenant RBAC Roles** and **PostgreSQL Database Roles**), how workspaces map to tenants, and a complete end-to-end lifecycle journey from fresh deployment to scaling.

---

## 1. Workspaces vs. Tenants

- In this platform, **a workspace *is* a tenant** (the frontend labels `tenants` as "workspaces" in [`TenantPickerPage.tsx`](../../apps/web/src/features/tenants/TenantPickerPage.tsx)).
- **A user** can self-register (`POST /api/v1/auth/register`), create and own up to **10 tenants (workspaces)** (`MAX_OWNED_TENANTS = 10` in [`tenant_service.rs`](../../apps/tenant-saas/src/services/tenant_service.rs)), and join additional workspaces by invitation with a separate role in each.
- **A tenant** does not contain multiple sub-workspaces.
- **No seeded admin on fresh deploy:** There are zero seeded users and **no** centralized platform super-admin HTTP API. Infrastructure maintenance (migrations, `promote-tenant`, `reconcile-orphans --deep`, manual SQL changes) is run by operators using `db_owner` credentials, never through a global HTTP admin user.

---

## 2. Tenant RBAC Roles

Source: [`crates/common-auth/src/role.rs`](../../crates/common-auth/src/role.rs), [`crates/common-auth/src/permission.rs`](../../crates/common-auth/src/permission.rs), [`apps/tenant-saas/src/services/membership_service.rs`](../../apps/tenant-saas/src/services/membership_service.rs).

Every row in `public.memberships` assigns one `TenantRole` (`owner`, `admin`, `member`, or `viewer`) for a user inside one tenant.

| Role | Rank | Granted Permissions (`role_permissions`) | Capabilities |
|---|---|---|---|
| **Owner** | `3` | All 10 permissions | Full control, including `TenantManageCritical` (`slug`, `plan`, `status`), managing all members (including other Owners), and deleting/retrying any document. |
| **Admin** | `2` | 9 permissions (all except `TenantManageCritical`) | Rename tenant (`TenantUpdateSettings`), manage members (`MembersManage` — except Owners), upload/search/delete/retry any document, view tenant-wide AI usage (`UsageViewAll`) and audit logs (`AuditView`). |
| **Member** | `1` | `DocumentsUpload`, `DocumentsSearch`, `DocumentsDeleteOwn`, `UsageViewOwn` | Upload documents, run hybrid search & RAG Q&A, delete or retry only their own uploads (`uploaded_by == user_id`), and view only their own AI usage (`scope = "self"`). Denied `/audit-logs` and member management (`403`). |
| **Viewer** | `0` | `DocumentsSearch` | Read-only hybrid search & RAG (`POST /search`, `POST /rag/ask`, `POST /rag/ask/stream`). Denied uploads, deletes, retries, usage, audit logs, and member management (`403`). |

### Escalation & Integrity Guards
- **Management hierarchy (`can_manage`):** Owners can manage anyone; Admins can manage `Admin`, `Member`, and `Viewer` (never `Owner`, preventing both modifying an Owner and promoting anyone to `Owner`). Members and Viewers manage nobody.
- **No self-modification:** Nobody can change their own role or status via `update_member` (`403`).
- **Last-owner protection:** Demoting, suspending, or removing the last active `Owner` fails with `409 LAST_OWNER` (enforced in service logic and backed by a DB trigger).
- **Invitation acceptance:** Admins/Owners cannot force-activate an `invited` membership (`409 INVITATION_PENDING`); the invited user must explicitly accept via `POST /api/v1/invitations/{id}/accept`.

---

## 3. PostgreSQL Database Roles

Source: [`infra/postgres/init/00_roles.sql`](../../infra/postgres/init/00_roles.sql), [`apps/tenant-saas/migrations/001_foundation.sql`](../../apps/tenant-saas/migrations/001_foundation.sql), [`apps/tenant-saas/src/bin/promote.rs`](../../apps/tenant-saas/src/bin/promote.rs).

| DB Role | Privileges | Used By |
|---|---|---|
| **`postgres`** | Bootstrap superuser | Initial volume bootstrap only (`00_roles.sql`: creates `db_owner`, `app_runtime`, and `CREATE EXTENSION vector`). Never used at runtime. |
| **`db_owner`** | `NOSUPERUSER`, `NOBYPASSRLS`, `NOCREATEROLE`, `CREATEDB`; owns `public` schema & tables | Migrations (`DATABASE_MIGRATION_URL`), `promote-tenant` CLI (`DB_OWNER_URL`), `reconcile-orphans --deep`, and owns `SECURITY DEFINER` helpers (`sweep_ingestion_jobs()`, `find_user_id_by_email()`). |
| **`app_runtime`** | `NOSUPERUSER`, `NOBYPASSRLS`, `NOCREATEROLE`; `CONNECT` + `USAGE` on `public`, no DDL, strictly bound by Row-Level Security | Long-running `tenant-saas-api` and `tenant-saas-worker` pools (`DATABASE_URL`). Can only read/write rows matching `app.current_tenant_id` (set via `begin_tenant_tx` / `begin_system_tenant_tx`), with column-level restrictions on sensitive fields (`tenants.dedicated_schema`, `tenants.promotion_fenced`) and append-only `SELECT`/`INSERT` on `usage_records` and `audit_logs`. |

---

## 4. End-to-End Real-Life Journey ("Acme Corp")

1. **Fresh Deploy (`db_owner` & `app_runtime`):**
   Infra runs migrations as `db_owner` and starts `tenant-saas-api` and `tenant-saas-worker` as least-privilege `app_runtime`. The `users` and `tenants` tables are empty—no default admin exists.
2. **Alice signs up → `owner`:**
   Alice registers (`POST /api/v1/auth/register`), logs in, and creates **"Acme Corp"** (`POST /api/v1/tenants`). In one atomic transaction she becomes its `owner`. Only she can change critical settings (`slug`, `plan`, `status`) or manage other Owners.
3. **Alice invites Bob → `admin`:**
   Bob registers his own account. Alice invites him as `admin` (`POST /api/v1/tenants/{id}/invitations`), and Bob accepts (`POST /api/v1/invitations/{id}/accept`). Bob handles daily ops—renaming the workspace, inviting/suspending `member` and `viewer` accounts, managing/deleting/retrying any document, and reviewing tenant-wide `/usage` and `/audit-logs`—but gets `403` if he tries to modify Alice or promote anyone to `owner`.
4. **Bob invites Carol → `member`:**
   Carol registers and accepts Bob's `member` invitation. She uploads PDFs/SOPs (`POST /documents`), runs hybrid search and RAG Q&A, and can delete or retry **her own** uploads. She gets `403` if she tries to delete Bob's file, read `/audit-logs`, or manage members, and `/usage` returns only her own token spend.
5. **Bob invites Dave → `viewer`:**
   Dave (an external auditor or new hire) accepts a `viewer` invitation. He can search and ask RAG questions over Acme Corp's documents, but gets `403` on uploads, deletes, retries, usage, audit logs, and member management.
6. **Multi-Workspace Isolation (Carol's Side Project):**
   With the same account, Carol creates a second workspace **"Personal Notes"** (`POST /api/v1/tenants`). She is `owner` there while staying `member` at Acme Corp. Both workspaces stay strictly isolated by PostgreSQL RLS (`app_runtime`), and cross-tenant paths return `404`.
7. **Scaling Up (Infra Operator with `db_owner`):**
   As Acme Corp grows past 50k chunks, an infra operator runs `promote-tenant` using `db_owner` (`DB_OWNER_URL`) to migrate Acme Corp's chunks into a dedicated schema (`tenant_<id>`) with zero downtime—without logging into the app or touching other tenants' data.
