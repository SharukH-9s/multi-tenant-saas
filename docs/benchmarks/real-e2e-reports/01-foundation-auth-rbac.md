# Category 1 — Real-World E2E Test Report: Foundation, Auth & Multi-Tenant RBAC

**Executed:** 2026-12-21 18:38 UTC  
**Target API:** `http://127.0.0.1:8080` (live `tenant-saas-api`, PostgreSQL 16 + pgvector 0.8.0, Redis 7, MinIO `pgsty/silo`)  
**Result:** **11 / 11 PASSED** (`0` failed)  
**Saved Credentials File:** [`tests/real_e2e/state/credentials.json`](../../../tests/real_e2e/state/credentials.json)  
**Runner Script:** [`tests/real_e2e/runners/cat1_foundation_auth_rbac.py`](../../../tests/real_e2e/runners/cat1_foundation_auth_rbac.py)

---

## 1. Saved Test Accounts & Tenants (Reused in Categories 2–6)

### Tenants

| Alias | Name | Slug | Tenant ID | Plan | Status |
|---|---|---|---|---|---|
| `northstar` | Northstar Digital Solutions | `northstar` | `b7145aae-31c2-4f1f-a536-5f8856d07b97` | `free` | `active` |
| `helios` | Helios Labs | `helios` | `27b3c41c-d4b2-4026-a0d1-8dd282e0d40c` | `free` | `active` |
| `scratch_suspended` | Scratch Suspend Co | `scratch-suspend` | `c078c668-c764-4c23-9ec4-ce778e063932` | `free` | `suspended` |

### Users (Local Test-Only Accounts)

| Alias | Email | Password (Local Test Only) | User ID | Assigned Roles |
|---|---|---|---|---|
| `alice` | `alice@northstar.test` | `Northstar#Alice2026!` | `8ac059e7-c2bc-4f62-97c6-aa806898b308` | Tenant A (Northstar): Owner |
| `bob` | `bob@northstar.test` | `Northstar#Bob2026!` | `a98fa0be-87d7-426d-91be-8d7bd1b99bd7` | Tenant A (Northstar): Admin |
| `carol` | `carol@northstar.test` | `Northstar#Carol2026!` | `b7a26ffe-3bc5-4fc1-b97e-abd21794c2a5` | Tenant A (Northstar): Member |
| `dave` | `dave@northstar.test` | `Northstar#Dave2026!` | `b7878c80-b369-4e82-b667-9cfd542d5844` | Tenant A (Northstar): Viewer AND Tenant B (Helios): Owner |
| `eve` | `eve@helios.test` | `Helios#Eve2026!` | `b5f931e0-df70-45fd-a890-6da3cf050004` | Tenant B (Helios): Member |

---

## 2. Per-Test Pass/Fail Summary (`TS-01` & `TS-02`)

| TC ID | Scenario | Status | Latency | Actual Observed Result |
|---|---|---|---:|---|
| `TC-01.1` | Clean migration from scratch (001–016) | **PASS** | 119.6 ms | 16 migrations applied cleanly (all success=t) |
| `TC-01.2` | Health endpoints & 404 envelope + x-request-id | **PASS** | 47.4 ms | live=200, ready=200, deps=200, 404_req_id_match=True |
| `TC-01.3` | Runtime DB role (app_runtime) least-privilege check (incl. 016 column revokes) | **PASS** | 836.3 ms | rolsuper/bypassrls=false,false, DDL=True, SET_ROLE=True, audit_UPD=True, usage_DEL=True, plan_UPD=True, users_UPD=True |
| `TC-01.4` | /metrics protection (unset=open vs METRICS_AUTH_TOKEN=Bearer) | **PASS** | 255.5 ms | open_200=True, protected_401_401_200=True |
| `TC-02.1` | Registration, Argon2id hashing, Login (Cache-Control: no-store), /auth/me | **PASS** | 2308.2 ms | 5/5 users registered & logged in; Argon2id hashes verified=True |
| `TC-02.2` | Generic login error (anti-enumeration) & auth rate limiting | **PASS** | 315.8 ms | same_401_envelope=True, burst_statuses=[401, 401, 401, 401, 401, 429, 429], hit_429=True |
| `TC-02.3` | Refresh token rotation, replay-family revocation & logout | **PASS** | 449.6 ms | rotate=200, replay_t1=401, t2_revoked=401, logout=204, post_logout_ref=401 |
| `TC-02.4` | Malformed, alg:none, tampered-signature & expired JWT rejection | **PASS** | 5.3 ms | alg:none=401, tampered_sig=401, tampered_payload=401, expired=401, missing=401 |
| `TC-02.5` | Tenant creation, invitations & dual-role multi-tenant membership | **PASS** | 365.0 ms | Northstar=b7145aae-31c2-4f1f-a536-5f8856d07b97, Helios=27b3c41c-d4b2-4026-a0d1-8dd282e0d40c, Dave memberships={'helios': 'owner', 'northstar': 'viewer'} |
| `TC-02.6` | Role escalation guards, last-Owner protection & member suspension | **PASS** | 123.7 ms | bob_to_owner=403, bob_rm_owner=403, last_owner_demote=403, last_owner_rm=409, carol_suspended=403, carol_restored=200 |
| `TC-02.7` | Tenant settings RBAC, tenant suspension & tenant.updated audit | **PASS** | 127.9 ms | member_patch=403, viewer_patch=403, owner_patch=200, suspended_tenant_get=403, audit_recorded=True |

---

## 3. Detailed Execution Evidence

### `TC-01.1` — Clean migration from scratch (001–016) (`PASS`)

- `1:foundation:true`
- `2:identity:true`
- `3:documents:true`
- `4:ingestion:true`
- `5:ingestion sweeper:true`
- `6:search:true`
- `7:tenant dedicated schema:true`
- `8:tighten dedicated schema length:true`
- `9:provision dedicated schema fn:true`
- `10:provision schema ddl only:true`
- `11:usage records:true`
- `12:audit logs:true`
- `13:harden dedicated schema:true`
- `14:parallel safe rls helpers:true`
- `15:lexical search gin fn:true`
- `16:harden phase1 to 4:true`

### `TC-01.2` — Health endpoints & 404 envelope + x-request-id (`PASS`)

- `GET /health/live -> 200 {"status":"ok"}`
- `GET /health/ready -> 200 {"db":"ok","status":"ready"}`
- `GET /health/dependencies -> 200 {"database":"ok","redis":"ok","status":"ok","storage":"ok"}`
- `GET /api/v1/does-not-exist -> 404 x-request-id=2a3db657-46b2-4b32-8f43-1528753e357d body={"error":{"code":"NOT_FOUND","message":"The requested resource was not found.","request_id":"2a3db657-46b2-4b32-8f43-1528753e357d"}}`

### `TC-01.3` — Runtime DB role (app_runtime) least-privilege check (incl. 016 column revokes) (`PASS`)

- `rolsuper,rolbypassrls: false,false`
- `CREATE TABLE stderr: ERROR:  permission denied for schema public
LINE 1: CREATE TABLE hack_e2e_test(id int);
                     ^`
- `SET ROLE db_owner stderr: ERROR:  permission denied to set role "db_owner"`
- `UPDATE audit_logs stderr: ERROR:  permission denied for table audit_logs`
- `DELETE usage_records stderr: ERROR:  permission denied for table usage_records`
- `UPDATE tenants.plan stderr: ERROR:  permission denied for table tenants`
- `UPDATE users stderr: ERROR:  permission denied for table users`

### `TC-01.4` — /metrics protection (unset=open vs METRICS_AUTH_TOKEN=Bearer) (`PASS`)

- `Open /metrics -> 200 (34797 bytes)`
- `Protected /metrics (no auth) -> 401`
- `Protected /metrics (bad token) -> 401`
- `Protected /metrics (valid bearer) -> 200 (2685 bytes)`

### `TC-02.1` — Registration, Argon2id hashing, Login (Cache-Control: no-store), /auth/me (`PASS`)

- `alice (alice@northstar.test): id=8ac059e7-c2bc-4f62-97c6-aa806898b308 login=200 cache-control=no-store expires_in=3600`
- `bob (bob@northstar.test): id=a98fa0be-87d7-426d-91be-8d7bd1b99bd7 login=200 cache-control=no-store expires_in=3600`
- `carol (carol@northstar.test): id=b7a26ffe-3bc5-4fc1-b97e-abd21794c2a5 login=200 cache-control=no-store expires_in=3600`
- `dave (dave@northstar.test): id=b7878c80-b369-4e82-b667-9cfd542d5844 login=200 cache-control=no-store expires_in=3600`
- `eve (eve@helios.test): id=b5f931e0-df70-45fd-a890-6da3cf050004 login=200 cache-control=no-store expires_in=3600`
- `DB hashes: alice@northstar.test -> $argon2id$v=19$m=1`
- `DB hashes: bob@northstar.test -> $argon2id$v=19$m=1`
- `DB hashes: carol@northstar.test -> $argon2id$v=19$m=1`
- `DB hashes: dave@northstar.test -> $argon2id$v=19$m=1`
- `DB hashes: eve@helios.test -> $argon2id$v=19$m=1`

### `TC-02.2` — Generic login error (anti-enumeration) & auth rate limiting (`PASS`)

- `Wrong password -> 401 code=INVALID_CREDENTIALS msg='Invalid email or password.'`
- `Unknown email -> 401 code=INVALID_CREDENTIALS msg='Invalid email or password.'`
- `Per-email login burst statuses (limit=5): [401, 401, 401, 401, 401, 429, 429]`

### `TC-02.3` — Refresh token rotation, replay-family revocation & logout (`PASS`)

- `Refresh T1->T2: 200, rotated=True`
- `Replay T1: 401 {"error":{"code":"UNAUTHORIZED","message":"Authentication is required.","request_id":"5413afd2-988c-41be-82fb-66b74eaebab9"}}`
- `Use T2 after T1 replay (family revoked): 401 {"error":{"code":"UNAUTHORIZED","message":"Authentication is required.","request_id":"0db6a3ac-2d11-4fb1-8190-7c46d87e4a8d"}}`
- `Logout T3: 204; Refresh after logout: 401`

### `TC-02.4` — Malformed, alg:none, tampered-signature & expired JWT rejection (`PASS`)

- `alg:none -> 401 {"error":{"code":"UNAUTHORIZED","message":"Authentication is required.","request_id":"55612d8e-6679-48c5-9dfa-8172b037381e"}}`
- `tampered_sig -> 401`
- `tampered_payload -> 401`
- `expired -> 401`
- `missing -> 401`

### `TC-02.5` — Tenant creation, invitations & dual-role multi-tenant membership (`PASS`)

- `POST /tenants (Northstar) -> 201 id=b7145aae-31c2-4f1f-a536-5f8856d07b97 plan=free`
- `POST /tenants (Helios) -> 201 id=27b3c41c-d4b2-4026-a0d1-8dd282e0d40c plan=free`
- `Invites sent: [('bob', 'admin', 202), ('carol', 'member', 202), ('dave', 'viewer', 202), ('eve', 'member', 202)]`
- `Invites listed & accepted: [('bob', True, 204), ('carol', True, 204), ('dave', True, 204), ('eve', True, 204)]`
- `Dave GET /tenants -> 200 {'helios': 'owner', 'northstar': 'viewer'}`

### `TC-02.6` — Role escalation guards, last-Owner protection & member suspension (`PASS`)

- `Bob self-promote -> 403 {"error":{"code":"FORBIDDEN","message":"You do not have permission to perform this action.","request_id":"16df525d-a5d4-4685-acd4-30ed6fd0badb"}}`
- `Bob remove Alice -> 403 {"error":{"code":"FORBIDDEN","message":"You do not have permission to perform this action.","request_id":"b0a5bb15-7a72-4282-a0d7-a646f7e4118b"}}`
- `Alice demote self (last owner) -> 403 {"error":{"code":"FORBIDDEN","message":"You do not have permission to perform this action.","request_id":"740aa92e-ec81-48f2-b5fc-fcdf4e87ad16"}}`
- `Alice delete self (last owner) -> 409 {"error":{"code":"LAST_OWNER","message":"The tenant must retain at least one active owner.","request_id":"2e2c8b90-5e06-4efb-b74c-8f1b3e5f923e"}}`
- `Suspend Carol -> 200; Carol GET tenant -> 403; Carol GET members -> 403`
- `Reactivate Carol -> 200; Carol GET tenant -> 200`

### `TC-02.7` — Tenant settings RBAC, tenant suspension & tenant.updated audit (`PASS`)

- `Carol PATCH Northstar -> 403`
- `Dave PATCH Northstar -> 403`
- `Alice PATCH Northstar -> 200 name='Northstar Digital Solutions'`
- `Suspend Tenant C (c078c668-c764-4c23-9ec4-ce778e063932) -> 200; GET tenant -> 403; GET docs -> 403`
- `GET audit-logs?action=tenant.updated -> 200 count=1`
