# Audit Logs API

> **Status:** Implemented (Phase 7, `ADR-010 H4`, `multi_tenant_ai_saas_system_design.md` §8.11 & §13.6).  
> **Base path:** `/api/v1/tenants/{tenant_id}`  
> **Authentication:** Bearer JWT (`Authorization: Bearer <access_token>`), active membership in `{tenant_id}`.

---

## Security & Privacy Invariants

- **Append-only at the database privilege level:** `app_runtime` holds `SELECT` and `INSERT` only on `public.audit_logs`. `UPDATE` and `DELETE` are denied by PostgreSQL (`REVOKE ALL ... FROM PUBLIC; GRANT SELECT, INSERT ... TO app_runtime`).
- **Dual tenant isolation:** PostgreSQL Row-Level Security (`ENABLE ROW LEVEL SECURITY`, `tenant_id = (SELECT app_tenant_id())`) **plus** explicit `WHERE tenant_id = $1` in repository queries. Cross-tenant requests return `404 Not Found` (existence concealment).
- **RBAC (`Permission::AuditView`):**
  - `owner`, `admin` → `200 OK`
  - `member`, `viewer` → `403 Forbidden`
- **Zero PII / secrets in `metadata`:** Typed allowlisted metadata builders (`domain/audit.rs`) structurally prevent passwords, access/refresh tokens, API keys, emails, raw filenames, object keys, prompts, or chunk text from being stored.

---

## `GET /api/v1/tenants/{tenant_id}/audit-logs`

Returns a cursor-paginated list of tenant audit events, ordered newest-first (`(created_at DESC, id DESC)`).

### Query Parameters

| Parameter | Type | Default | Description |
|---|---|---|---|
| `action` | string | *(all)* | Closed allowlisted action name (see table below); unknown values return `422`. |
| `resource_type` | string | *(all)* | One of `tenant`, `membership`, `document`, `quota`; unknown values return `422`. |
| `actor_user_id` | uuid | *(all)* | Filter by acting user UUID. |
| `from` | RFC 3339 timestamp | *(none)* | Inclusive lower bound on `created_at`. Must be `<= to` (`422` otherwise). |
| `to` | RFC 3339 timestamp | *(none)* | Inclusive upper bound on `created_at`. |
| `after_created_at` | RFC 3339 timestamp | *(none)* | Keyset cursor timestamp (must be paired with `after_id`). |
| `after_id` | uuid | *(none)* | Keyset cursor UUID (must be paired with `after_created_at`). |
| `limit` | integer | `50` | Page size, clamped to `1..=100`. |

### Recorded Actions

| Action | Resource Type | Commit Semantics | Allowlisted Metadata Keys |
|---|---|---|---|
| `tenant.created` | `tenant` | Atomic in creating tx | `plan` |
| `tenant.updated` | `tenant` | Atomic in update tx | `changed_fields`, optional `plan`, optional `status` |
| `member.invited` | `membership` | Atomic in invite tx | `role` |
| `member.joined` | `membership` | Atomic in accept tx | `{}` |
| `member.role_changed` | `membership` | Atomic in update tx | `old_role`, `new_role`, `old_status`, `new_status` |
| `member.removed` | `membership` | Atomic in delete tx | `self_removed` |
| `document.uploaded` | `document` | Atomic in upload tx | `mime_type`, `size_bytes`, `deduplicated` |
| `document.deleted` | `document` | Atomic in delete tx | `mime_type`, `size_bytes` |
| `document.retried` | `document` | Atomic in retry tx | `{}` |
| `quota.exceeded` | `quota` | Best-effort short tx | `quota`, `plan` |
| `tenant.promoted` | `tenant` | Atomic in cutover tx | `schema_name`, `chunk_count` |
| `tenant.promotion_rolled_back` | `tenant` | Atomic in rollback tx | `{}` |

### Example Response (`200 OK`)

```json
{
  "items": [
    {
      "id": "0195a8f0-9b30-7c4d-a123-456789abcdef",
      "tenant_id": "11111111-1111-4111-8111-111111111111",
      "actor_user_id": "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      "action": "document.uploaded",
      "resource_type": "document",
      "resource_id": "33333333-3333-4333-8333-333333333333",
      "request_id": "4e1d2a7b-8f34-4b22-a610-635a86c8e0f1",
      "source_ip": "198.51.100.42",
      "metadata": {
        "mime_type": "application/pdf",
        "size_bytes": 482910,
        "deduplicated": false
      },
      "created_at": "2026-12-15T12:10:04.512345Z"
    }
  ],
  "next_cursor": {
    "after_created_at": "2026-12-15T12:10:04.512345Z",
    "after_id": "0195a8f0-9b30-7c4d-a123-456789abcdef"
  }
}
```

### Error Codes

| HTTP Status | `error.code` | Cause |
|---|---|---|
| `401` | `UNAUTHORIZED` | Missing, expired, or invalid Bearer JWT |
| `403` | `FORBIDDEN` | Caller is `member` or `viewer` (lacks `audit_view`), or membership/tenant inactive |
| `404` | `NOT_FOUND` | Unknown tenant UUID or caller is not a member |
| `422` | `VALIDATION_ERROR` | Unknown `action`/`resource_type`, `from > to`, or incomplete cursor pair |
