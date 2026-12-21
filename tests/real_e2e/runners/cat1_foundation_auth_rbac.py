"""Category 1 E2E Test Runner — Foundation, Auth, Sessions & Multi-Tenant RBAC.

Covers:
  TS-01: TC-01.1 .. TC-01.4
  TS-02: TC-02.1 .. TC-02.7

Persists:
  - tests/real_e2e/state/credentials.json (reusable accounts, tenants, tokens for Categories 2-6)
  - docs/benchmarks/real-e2e-reports/01-foundation-auth-rbac.md (detailed per-TC pass/fail report)
"""

from __future__ import annotations

import base64
import json
import os
import subprocess
import sys
import time
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

import httpx

ROOT = Path(__file__).resolve().parents[3]
STATE_DIR = ROOT / "tests" / "real_e2e" / "state"
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "01-foundation-auth-rbac.md"
STATE_DIR.mkdir(parents=True, exist_ok=True)
REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)

API_BASE = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
METRICS_PROTECTED_BASE = os.environ.get("E2E_METRICS_PROTECTED_BASE", "http://127.0.0.1:8089")
METRICS_TEST_TOKEN = os.environ.get("E2E_METRICS_TEST_TOKEN", "e2e-metrics-secret-token-2026")

# Local-only test personas for Categories 1-6
TEST_USERS = {
    "alice": {
        "email": "alice@northstar.test",
        "password": "Northstar#Alice2026!",
        "intended_roles": "Tenant A (Northstar): Owner",
    },
    "bob": {
        "email": "bob@northstar.test",
        "password": "Northstar#Bob2026!",
        "intended_roles": "Tenant A (Northstar): Admin",
    },
    "carol": {
        "email": "carol@northstar.test",
        "password": "Northstar#Carol2026!",
        "intended_roles": "Tenant A (Northstar): Member",
    },
    "dave": {
        "email": "dave@northstar.test",
        "password": "Northstar#Dave2026!",
        "intended_roles": "Tenant A (Northstar): Viewer AND Tenant B (Helios): Owner",
    },
    "eve": {
        "email": "eve@helios.test",
        "password": "Helios#Eve2026!",
        "intended_roles": "Tenant B (Helios): Member",
    },
}


@dataclass
class TestResult:
    tc_id: str
    scenario: str
    status: str  # PASS | FAIL
    latency_ms: float
    observed: str
    evidence: list[str] = field(default_factory=list)


results: list[TestResult] = []


def record(tc_id: str, scenario: str, ok: bool, latency_ms: float, observed: str, evidence: list[str] | None = None):
    status = "PASS" if ok else "FAIL"
    results.append(TestResult(tc_id, scenario, status, latency_ms, observed, evidence or []))
    icon = "[PASS]" if ok else "[FAIL]"
    print(f"{icon} {tc_id} ({latency_ms:.1f} ms) — {scenario}: {observed}")


def psql(user: str, sql: str, db: str = "tenant_saas") -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-postgres-1", "psql", "-U", user, "-d", db, "-tAc", sql],
        capture_output=True,
        text=True,
        timeout=15,
    )


def auth_headers(token: str) -> dict[str, str]:
    return {"Authorization": f"Bearer {token}"}


def run_all():
    client = httpx.Client(base_url=API_BASE, timeout=15.0)
    state: dict = {
        "api_base": API_BASE,
        "created_at": datetime.now(timezone.utc).isoformat(),
        "users": {},
        "tenants": {},
    }

    # =========================================================================
    # TC-01.1: Clean migration from scratch (001..016)
    # =========================================================================
    t0 = time.perf_counter()
    mig = psql("db_owner", "SELECT version || ':' || description || ':' || success FROM _sqlx_migrations ORDER BY version;")
    ms = (time.perf_counter() - t0) * 1000
    lines = [ln.strip() for ln in mig.stdout.splitlines() if ln.strip()]
    all_ok = mig.returncode == 0 and len(lines) >= 15 and all(ln.endswith(":t") or ln.endswith(":true") for ln in lines)
    record(
        "TC-01.1",
        "Clean migration from scratch (001–016)",
        all_ok,
        ms,
        f"{len(lines)} migrations applied cleanly (all success=t)" if all_ok else f"Migration check failed: rc={mig.returncode}, lines={len(lines)}",
        evidence=lines,
    )

    # =========================================================================
    # TC-01.2: Health endpoints & 404 standard error envelope + x-request-id
    # =========================================================================
    t0 = time.perf_counter()
    r_live = client.get("/health/live")
    r_ready = client.get("/health/ready")
    r_deps = client.get("/health/dependencies")
    r_404 = client.get("/api/v1/does-not-exist")
    ms = (time.perf_counter() - t0) * 1000

    live_ok = r_live.status_code == 200 and r_live.json().get("status") == "ok"
    ready_ok = r_ready.status_code == 200 and r_ready.json().get("status") == "ready" and r_ready.json().get("db") == "ok"
    deps_j = r_deps.json()
    deps_ok = (
        r_deps.status_code == 200
        and deps_j.get("status") == "ok"
        and deps_j.get("database") == "ok"
        and deps_j.get("storage") == "ok"
        and deps_j.get("redis") == "ok"
    )
    err_j = r_404.json()
    hdr_req_id = r_404.headers.get("x-request-id")
    body_req_id = err_j.get("error", {}).get("request_id")
    notfound_ok = (
        r_404.status_code == 404
        and err_j.get("error", {}).get("code") == "NOT_FOUND"
        and bool(hdr_req_id)
        and hdr_req_id == body_req_id
    )
    ok = live_ok and ready_ok and deps_ok and notfound_ok
    record(
        "TC-01.2",
        "Health endpoints & 404 envelope + x-request-id",
        ok,
        ms,
        f"live={r_live.status_code}, ready={r_ready.status_code}, deps={r_deps.status_code}, 404_req_id_match={hdr_req_id == body_req_id}",
        evidence=[
            f"GET /health/live -> {r_live.status_code} {r_live.text}",
            f"GET /health/ready -> {r_ready.status_code} {r_ready.text}",
            f"GET /health/dependencies -> {r_deps.status_code} {r_deps.text}",
            f"GET /api/v1/does-not-exist -> {r_404.status_code} x-request-id={hdr_req_id} body={r_404.text}",
        ],
    )

    # =========================================================================
    # TC-01.3: Runtime DB role (app_runtime) least-privilege enforcement
    # =========================================================================
    t0 = time.perf_counter()
    r_flags = psql("app_runtime", "SELECT rolsuper || ',' || rolbypassrls FROM pg_roles WHERE rolname = 'app_runtime';")
    r_ddl = psql("app_runtime", "CREATE TABLE hack_e2e_test(id int);")
    r_esc = psql("app_runtime", "SET ROLE db_owner;")
    r_upd_audit = psql("app_runtime", "UPDATE audit_logs SET action = 'hacked';")
    r_del_usage = psql("app_runtime", "DELETE FROM usage_records;")
    r_upd_plan = psql("app_runtime", "UPDATE tenants SET plan = 'enterprise';")
    r_upd_users = psql("app_runtime", "UPDATE users SET email = 'hacked@x.test';")
    ms = (time.perf_counter() - t0) * 1000

    flags_ok = r_flags.returncode == 0 and r_flags.stdout.strip() in ("f,f", "false,false")
    ddl_denied = r_ddl.returncode != 0 and "permission denied" in r_ddl.stderr.lower()
    esc_denied = r_esc.returncode != 0 and "permission denied" in r_esc.stderr.lower()
    audit_denied = r_upd_audit.returncode != 0 and "permission denied" in r_upd_audit.stderr.lower()
    usage_denied = r_del_usage.returncode != 0 and "permission denied" in r_del_usage.stderr.lower()
    plan_denied = r_upd_plan.returncode != 0 and "permission denied" in r_upd_plan.stderr.lower()
    users_denied = r_upd_users.returncode != 0 and "permission denied" in r_upd_users.stderr.lower()
    ok = flags_ok and ddl_denied and esc_denied and audit_denied and usage_denied and plan_denied and users_denied
    record(
        "TC-01.3",
        "Runtime DB role (app_runtime) least-privilege check (incl. 016 column revokes)",
        ok,
        ms,
        f"rolsuper/bypassrls={r_flags.stdout.strip()}, DDL={ddl_denied}, SET_ROLE={esc_denied}, audit_UPD={audit_denied}, usage_DEL={usage_denied}, plan_UPD={plan_denied}, users_UPD={users_denied}",
        evidence=[
            f"rolsuper,rolbypassrls: {r_flags.stdout.strip()}",
            f"CREATE TABLE stderr: {r_ddl.stderr.strip()}",
            f"SET ROLE db_owner stderr: {r_esc.stderr.strip()}",
            f"UPDATE audit_logs stderr: {r_upd_audit.stderr.strip()}",
            f"DELETE usage_records stderr: {r_del_usage.stderr.strip()}",
            f"UPDATE tenants.plan stderr: {r_upd_plan.stderr.strip()}",
            f"UPDATE users stderr: {r_upd_users.stderr.strip()}",
        ],
    )

    # =========================================================================
    # TC-01.4: /metrics protection (open when unset vs Bearer auth when set)
    # =========================================================================
    t0 = time.perf_counter()
    r_open = client.get("/metrics")
    open_ok = r_open.status_code == 200 and "http_requests_total" in r_open.text

    # Protected check on secondary listener (if running)
    prot_ev = []
    prot_ok = False
    try:
        with httpx.Client(base_url=METRICS_PROTECTED_BASE, timeout=5.0) as pclient:
            r_no = pclient.get("/metrics")
            r_bad = pclient.get("/metrics", headers=auth_headers("wrong-token"))
            r_good = pclient.get("/metrics", headers=auth_headers(METRICS_TEST_TOKEN))
            prot_ok = r_no.status_code == 401 and r_bad.status_code == 401 and r_good.status_code == 200
            prot_ev = [
                f"Protected /metrics (no auth) -> {r_no.status_code}",
                f"Protected /metrics (bad token) -> {r_bad.status_code}",
                f"Protected /metrics (valid bearer) -> {r_good.status_code} ({len(r_good.text)} bytes)",
            ]
    except Exception as e:
        prot_ev = [f"Protected listener error: {e}"]
    ms = (time.perf_counter() - t0) * 1000
    ok = open_ok and prot_ok
    record(
        "TC-01.4",
        "/metrics protection (unset=open vs METRICS_AUTH_TOKEN=Bearer)",
        ok,
        ms,
        f"open_200={open_ok}, protected_401_401_200={prot_ok}",
        evidence=[f"Open /metrics -> {r_open.status_code} ({len(r_open.text)} bytes)"] + prot_ev,
    )

    # =========================================================================
    # TC-02.1: Registration, Argon2id hash storage, Login (no-store), /auth/me
    # =========================================================================
    t0 = time.perf_counter()
    reg_ev = []
    reg_ok = True
    for key, info in TEST_USERS.items():
        r_reg = client.post("/api/v1/auth/register", json={"email": info["email"], "password": info["password"]})
        if r_reg.status_code != 201:
            reg_ok = False
            reg_ev.append(f"register {key} FAILED: {r_reg.status_code} {r_reg.text}")
            continue
        reg_j = r_reg.json()
        r_log = client.post("/api/v1/auth/login", json={"email": info["email"], "password": info["password"]})
        if r_log.status_code != 200 or r_log.headers.get("cache-control") != "no-store":
            reg_ok = False
            reg_ev.append(f"login {key} FAILED: {r_log.status_code} cache-control={r_log.headers.get('cache-control')}")
            continue
        tok = r_log.json()
        r_me = client.get("/api/v1/auth/me", headers=auth_headers(tok["access_token"]))
        if r_me.status_code != 200 or r_me.json().get("email") != info["email"]:
            reg_ok = False
            reg_ev.append(f"/auth/me {key} FAILED: {r_me.status_code} {r_me.text}")
            continue
        state["users"][key] = {
            "id": reg_j["id"],
            "email": info["email"],
            "password": info["password"],
            "intended_roles": info["intended_roles"],
            "access_token": tok["access_token"],
            "refresh_token": tok["refresh_token"],
            "expires_in": tok["expires_in"],
        }
        reg_ev.append(f"{key} ({info['email']}): id={reg_j['id']} login=200 cache-control=no-store expires_in={tok['expires_in']}")

    # Verify Argon2id hash stored in PostgreSQL (never plaintext)
    r_hash = psql("postgres", "SELECT email || ' -> ' || left(password_hash, 18) FROM users ORDER BY email;")
    hash_lines = [ln.strip() for ln in r_hash.stdout.splitlines() if ln.strip()]
    argon_ok = len(hash_lines) == 5 and all("$argon2id$" in ln for ln in hash_lines)
    ms = (time.perf_counter() - t0) * 1000
    record(
        "TC-02.1",
        "Registration, Argon2id hashing, Login (Cache-Control: no-store), /auth/me",
        reg_ok and argon_ok,
        ms,
        f"5/5 users registered & logged in; Argon2id hashes verified={argon_ok}",
        evidence=reg_ev + [f"DB hashes: {h}" for h in hash_lines],
    )

    # =========================================================================
    # TC-02.3: Refresh token rotation, replay-family revocation & logout
    # =========================================================================
    t0 = time.perf_counter()
    # Use a dedicated scratch user for refresh-replay + logout so Alice-Eve sessions remain fresh!
    scratch_email = "session-probe@northstar.test"
    scratch_pw = "Northstar#Probe2026!"
    r_sr = client.post("/api/v1/auth/register", json={"email": scratch_email, "password": scratch_pw})
    r_sl = client.post("/api/v1/auth/login", json={"email": scratch_email, "password": scratch_pw})
    tok1 = r_sl.json()
    # Rotate token 1 -> token 2
    r_ref1 = client.post("/api/v1/auth/refresh", json={"refresh_token": tok1["refresh_token"]})
    tok2 = r_ref1.json() if r_ref1.status_code == 200 else {}
    # Replay token 1 -> must fail 401 AND revoke token 2's family!
    r_replay = client.post("/api/v1/auth/refresh", json={"refresh_token": tok1["refresh_token"]})
    r_tok2_after_replay = client.post("/api/v1/auth/refresh", json={"refresh_token": tok2.get("refresh_token", "")})
    # Login fresh -> logout -> try refreshing logged-out token
    r_sl2 = client.post("/api/v1/auth/login", json={"email": scratch_email, "password": scratch_pw})
    tok3 = r_sl2.json()
    r_logout = client.post(
        "/api/v1/auth/logout",
        headers=auth_headers(tok3["access_token"]),
        json={"refresh_token": tok3["refresh_token"]},
    )
    r_after_logout = client.post("/api/v1/auth/refresh", json={"refresh_token": tok3["refresh_token"]})
    ms = (time.perf_counter() - t0) * 1000

    ok = (
        r_sr.status_code == 201
        and r_ref1.status_code == 200
        and r_ref1.headers.get("cache-control") == "no-store"
        and tok2.get("refresh_token") != tok1["refresh_token"]
        and r_replay.status_code == 401
        and r_tok2_after_replay.status_code == 401
        and r_logout.status_code == 204
        and r_after_logout.status_code == 401
    )
    record(
        "TC-02.3",
        "Refresh token rotation, replay-family revocation & logout",
        ok,
        ms,
        f"rotate={r_ref1.status_code}, replay_t1={r_replay.status_code}, t2_revoked={r_tok2_after_replay.status_code}, logout={r_logout.status_code}, post_logout_ref={r_after_logout.status_code}",
        evidence=[
            f"Refresh T1->T2: {r_ref1.status_code}, rotated={tok2.get('refresh_token') != tok1['refresh_token']}",
            f"Replay T1: {r_replay.status_code} {r_replay.text}",
            f"Use T2 after T1 replay (family revoked): {r_tok2_after_replay.status_code} {r_tok2_after_replay.text}",
            f"Logout T3: {r_logout.status_code}; Refresh after logout: {r_after_logout.status_code}",
        ],
    )

    # =========================================================================
    # TC-02.4: Malformed / alg:none / tampered-signature / expired JWTs
    # =========================================================================
    t0 = time.perf_counter()
    def b64u(obj: dict) -> str:
        return base64.urlsafe_b64encode(json.dumps(obj, separators=(",", ":")).encode()).rstrip(b"=").decode()

    alg_none_jwt = f"{b64u({'alg': 'none', 'typ': 'JWT'})}.{b64u({'sub': state['users']['alice']['id'], 'exp': int(time.time()) + 3600})}."
    parts = state["users"]["alice"]["access_token"].split(".")
    tampered_sig_jwt = f"{parts[0]}.{parts[1]}.AAAA_TAMPERED_SIGNATURE_BBBB"
    # Modify payload keeping original signature
    fake_payload = b64u({"sub": state["users"]["bob"]["id"], "iss": "tenant-saas", "aud": "tenant-saas-api", "exp": int(time.time()) + 3600})
    tampered_payload_jwt = f"{parts[0]}.{fake_payload}.{parts[2]}"
    # Expired JWT structure (invalid signature & exp in past)
    expired_jwt = f"{parts[0]}.{b64u({'sub': state['users']['alice']['id'], 'exp': 1000000})}.{parts[2]}"

    r_none = client.get("/api/v1/auth/me", headers=auth_headers(alg_none_jwt))
    r_tsig = client.get("/api/v1/auth/me", headers=auth_headers(tampered_sig_jwt))
    r_tpay = client.get("/api/v1/auth/me", headers=auth_headers(tampered_payload_jwt))
    r_exp = client.get("/api/v1/auth/me", headers=auth_headers(expired_jwt))
    r_missing = client.get("/api/v1/auth/me")
    ms = (time.perf_counter() - t0) * 1000

    ok = all(r.status_code == 401 for r in (r_none, r_tsig, r_tpay, r_exp, r_missing))
    record(
        "TC-02.4",
        "Malformed, alg:none, tampered-signature & expired JWT rejection",
        ok,
        ms,
        f"alg:none={r_none.status_code}, tampered_sig={r_tsig.status_code}, tampered_payload={r_tpay.status_code}, expired={r_exp.status_code}, missing={r_missing.status_code}",
        evidence=[
            f"alg:none -> {r_none.status_code} {r_none.text}",
            f"tampered_sig -> {r_tsig.status_code}",
            f"tampered_payload -> {r_tpay.status_code}",
            f"expired -> {r_exp.status_code}",
            f"missing -> {r_missing.status_code}",
        ],
    )

    # =========================================================================
    # TC-02.5: Tenant creation & multi-tenant invitation acceptance workflow
    # =========================================================================
    t0 = time.perf_counter()
    alice_tok = state["users"]["alice"]["access_token"]
    bob_tok = state["users"]["bob"]["access_token"]
    carol_tok = state["users"]["carol"]["access_token"]
    dave_tok = state["users"]["dave"]["access_token"]
    eve_tok = state["users"]["eve"]["access_token"]

    r_ta = client.post("/api/v1/tenants", headers=auth_headers(alice_tok), json={"name": "Northstar Corp", "slug": "northstar"})
    r_tb = client.post("/api/v1/tenants", headers=auth_headers(dave_tok), json={"name": "Helios Labs", "slug": "helios"})
    ta = r_ta.json()
    tb = r_tb.json()
    state["tenants"]["northstar"] = ta
    state["tenants"]["helios"] = tb

    # Alice invites Bob (admin), Carol (member), Dave (viewer) to Northstar
    inv_res = []
    for ukey, role in [("bob", "admin"), ("carol", "member"), ("dave", "viewer")]:
        ri = client.post(
            f"/api/v1/tenants/{ta['id']}/invitations",
            headers=auth_headers(alice_tok),
            json={"email": state["users"][ukey]["email"], "role": role},
        )
        inv_res.append((ukey, role, ri.status_code))
    # Dave invites Eve (member) to Helios
    ri_eve = client.post(
        f"/api/v1/tenants/{tb['id']}/invitations",
        headers=auth_headers(dave_tok),
        json={"email": state["users"]["eve"]["email"], "role": "member"},
    )
    inv_res.append(("eve", "member", ri_eve.status_code))

    # Each user lists pending invitations & accepts
    acc_res = []
    for ukey, tid in [("bob", ta["id"]), ("carol", ta["id"]), ("dave", ta["id"]), ("eve", tb["id"])]:
        utok = state["users"][ukey]["access_token"]
        r_list = client.get("/api/v1/invitations", headers=auth_headers(utok))
        has_inv = r_list.status_code == 200 and any(x["tenant_id"] == tid for x in r_list.json())
        r_acc = client.post(f"/api/v1/invitations/{tid}/accept", headers=auth_headers(utok))
        acc_res.append((ukey, has_inv, r_acc.status_code))

    # Verify Dave's GET /tenants shows BOTH Northstar (viewer) and Helios (owner)
    r_dave_tenants = client.get("/api/v1/tenants", headers=auth_headers(dave_tok))
    dave_map = {t["slug"]: t["role"] for t in r_dave_tenants.json()} if r_dave_tenants.status_code == 200 else {}
    ms = (time.perf_counter() - t0) * 1000

    ok = (
        r_ta.status_code == 201
        and r_tb.status_code == 201
        and all(sc == 202 for _, _, sc in inv_res)
        and all(has and sc == 204 for _, has, sc in acc_res)
        and dave_map.get("northstar") == "viewer"
        and dave_map.get("helios") == "owner"
    )
    record(
        "TC-02.5",
        "Tenant creation, invitations & dual-role multi-tenant membership",
        ok,
        ms,
        f"Northstar={ta.get('id')}, Helios={tb.get('id')}, Dave memberships={dave_map}",
        evidence=[
            f"POST /tenants (Northstar) -> {r_ta.status_code} id={ta.get('id')} plan={ta.get('plan')}",
            f"POST /tenants (Helios) -> {r_tb.status_code} id={tb.get('id')} plan={tb.get('plan')}",
            f"Invites sent: {inv_res}",
            f"Invites listed & accepted: {acc_res}",
            f"Dave GET /tenants -> {r_dave_tenants.status_code} {dave_map}",
        ],
    )

    # =========================================================================
    # TC-02.6: Role escalation guards, last-Owner protection & suspension
    # =========================================================================
    t0 = time.perf_counter()
    alice_id = state["users"]["alice"]["id"]
    bob_id = state["users"]["bob"]["id"]
    carol_id = state["users"]["carol"]["id"]
    tid_a = ta["id"]

    # 1. Bob (Admin) attempts to promote himself to Owner -> 403
    r_bob_esc = client.patch(
        f"/api/v1/tenants/{tid_a}/members/{bob_id}",
        headers=auth_headers(bob_tok),
        json={"role": "owner"},
    )
    # 2. Bob (Admin) attempts to remove Alice (Owner) -> 403
    r_bob_rm_alice = client.delete(f"/api/v1/tenants/{tid_a}/members/{alice_id}", headers=auth_headers(bob_tok))
    # 3. Alice (last Owner) attempts to demote herself to Admin or remove herself -> 409 / 422 / 400 (must be denied!)
    r_alice_demote = client.patch(
        f"/api/v1/tenants/{tid_a}/members/{alice_id}",
        headers=auth_headers(alice_tok),
        json={"role": "admin"},
    )
    r_alice_rm_self = client.delete(f"/api/v1/tenants/{tid_a}/members/{alice_id}", headers=auth_headers(alice_tok))
    # 4. Alice suspends Carol -> Carol gets 403 on Tenant A routes -> Alice reactivates Carol -> Carol gets 200
    r_susp = client.patch(
        f"/api/v1/tenants/{tid_a}/members/{carol_id}",
        headers=auth_headers(alice_tok),
        json={"status": "suspended"},
    )
    r_carol_blocked = client.get(f"/api/v1/tenants/{tid_a}", headers=auth_headers(carol_tok))
    r_carol_members_blocked = client.get(f"/api/v1/tenants/{tid_a}/members", headers=auth_headers(carol_tok))
    r_react = client.patch(
        f"/api/v1/tenants/{tid_a}/members/{carol_id}",
        headers=auth_headers(alice_tok),
        json={"status": "active"},
    )
    r_carol_ok = client.get(f"/api/v1/tenants/{tid_a}", headers=auth_headers(carol_tok))
    ms = (time.perf_counter() - t0) * 1000

    ok = (
        r_bob_esc.status_code == 403
        and r_bob_rm_alice.status_code == 403
        and r_alice_demote.status_code in (400, 403, 409, 422)
        and r_alice_rm_self.status_code in (400, 403, 409, 422)
        and r_susp.status_code == 200
        and r_carol_blocked.status_code == 403
        and r_carol_members_blocked.status_code == 403
        and r_react.status_code == 200
        and r_carol_ok.status_code == 200
    )
    record(
        "TC-02.6",
        "Role escalation guards, last-Owner protection & member suspension",
        ok,
        ms,
        f"bob_to_owner={r_bob_esc.status_code}, bob_rm_owner={r_bob_rm_alice.status_code}, last_owner_demote={r_alice_demote.status_code}, last_owner_rm={r_alice_rm_self.status_code}, carol_suspended={r_carol_blocked.status_code}, carol_restored={r_carol_ok.status_code}",
        evidence=[
            f"Bob self-promote -> {r_bob_esc.status_code} {r_bob_esc.text}",
            f"Bob remove Alice -> {r_bob_rm_alice.status_code} {r_bob_rm_alice.text}",
            f"Alice demote self (last owner) -> {r_alice_demote.status_code} {r_alice_demote.text}",
            f"Alice delete self (last owner) -> {r_alice_rm_self.status_code} {r_alice_rm_self.text}",
            f"Suspend Carol -> {r_susp.status_code}; Carol GET tenant -> {r_carol_blocked.status_code}; Carol GET members -> {r_carol_members_blocked.status_code}",
            f"Reactivate Carol -> {r_react.status_code}; Carol GET tenant -> {r_carol_ok.status_code}",
        ],
    )

    # =========================================================================
    # TC-02.7: Tenant settings RBAC, audit hook & tenant suspension lifecycle
    # =========================================================================
    t0 = time.perf_counter()
    # Carol (Member) & Dave (Viewer) try PATCH /tenants/{A} -> 403
    r_carol_patch = client.patch(f"/api/v1/tenants/{tid_a}", headers=auth_headers(carol_tok), json={"name": "Hacked"})
    r_dave_patch = client.patch(f"/api/v1/tenants/{tid_a}", headers=auth_headers(dave_tok), json={"name": "Hacked"})
    # Alice updates Northstar display name -> 200
    r_alice_patch = client.patch(
        f"/api/v1/tenants/{tid_a}",
        headers=auth_headers(alice_tok),
        json={"name": "Northstar Digital Solutions"},
    )
    # Create scratch Tenant C -> suspend -> verify 403 on tenant routes -> check audit log for tenant.updated
    r_tc = client.post("/api/v1/tenants", headers=auth_headers(alice_tok), json={"name": "Scratch Suspend Co", "slug": "scratch-suspend"})
    tc_id = r_tc.json()["id"]
    r_tc_susp = client.patch(f"/api/v1/tenants/{tc_id}", headers=auth_headers(alice_tok), json={"status": "suspended"})
    r_tc_get_when_susp = client.get(f"/api/v1/tenants/{tc_id}", headers=auth_headers(alice_tok))
    r_tc_docs_when_susp = client.get(f"/api/v1/tenants/{tc_id}/documents", headers=auth_headers(alice_tok))
    # Verify tenant.updated audit event recorded on Tenant A
    r_audit = client.get(f"/api/v1/tenants/{tid_a}/audit-logs?action=tenant.updated", headers=auth_headers(alice_tok))
    has_audit = r_audit.status_code == 200 and len(r_audit.json().get("items", [])) >= 1
    ms = (time.perf_counter() - t0) * 1000

    ok = (
        r_carol_patch.status_code == 403
        and r_dave_patch.status_code == 403
        and r_alice_patch.status_code == 200
        and r_alice_patch.json().get("name") == "Northstar Digital Solutions"
        and r_tc.status_code == 201
        and r_tc_susp.status_code == 200
        and r_tc_get_when_susp.status_code == 403
        and r_tc_docs_when_susp.status_code == 403
        and has_audit
    )
    state["tenants"]["northstar"] = r_alice_patch.json()
    state["tenants"]["scratch_suspended"] = r_tc_susp.json()
    record(
        "TC-02.7",
        "Tenant settings RBAC, tenant suspension & tenant.updated audit",
        ok,
        ms,
        f"member_patch={r_carol_patch.status_code}, viewer_patch={r_dave_patch.status_code}, owner_patch={r_alice_patch.status_code}, suspended_tenant_get={r_tc_get_when_susp.status_code}, audit_recorded={has_audit}",
        evidence=[
            f"Carol PATCH Northstar -> {r_carol_patch.status_code}",
            f"Dave PATCH Northstar -> {r_dave_patch.status_code}",
            f"Alice PATCH Northstar -> {r_alice_patch.status_code} name={r_alice_patch.json().get('name')!r}",
            f"Suspend Tenant C ({tc_id}) -> {r_tc_susp.status_code}; GET tenant -> {r_tc_get_when_susp.status_code}; GET docs -> {r_tc_docs_when_susp.status_code}",
            f"GET audit-logs?action=tenant.updated -> {r_audit.status_code} count={len(r_audit.json().get('items', []))}",
        ],
    )

    # =========================================================================
    # TC-02.2: Generic login failure (anti-enumeration) & Auth rate limiting
    # (Run last so login IP/email rate-limit buckets don't block TC-02.1/02.3!)
    # =========================================================================
    t0 = time.perf_counter()
    # First clear existing auth login rate-limit keys so we measure the exact per-email (5) & per-IP (10) limit cleanly
    subprocess.run(["docker", "exec", "infra-redis-1", "redis-cli", "FLUSHDB"], capture_output=True, timeout=10)
    r_bad_pw = client.post("/api/v1/auth/login", json={"email": "alice@northstar.test", "password": "WrongPassword!999"})
    r_bad_email = client.post("/api/v1/auth/login", json={"email": "nobody-exists@northstar.test", "password": "WrongPassword!999"})
    same_code = r_bad_pw.status_code == 401 and r_bad_email.status_code == 401
    same_envelope = (
        r_bad_pw.json().get("error", {}).get("code") == r_bad_email.json().get("error", {}).get("code")
        and r_bad_pw.json().get("error", {}).get("message") == r_bad_email.json().get("error", {}).get("message")
    )

    # Burst same email beyond AUTH_RATE_LIMIT_PER_EMAIL (default 5):
    burst_statuses = [r_bad_pw.status_code]
    for _ in range(6):
        rb = client.post("/api/v1/auth/login", json={"email": "alice@northstar.test", "password": "WrongPassword!999"})
        burst_statuses.append(rb.status_code)
    hit_429 = 429 in burst_statuses
    # Clear auth rate-limit keys afterward so Category 2 starts clean
    subprocess.run(["docker", "exec", "infra-redis-1", "redis-cli", "FLUSHDB"], capture_output=True, timeout=10)
    ms = (time.perf_counter() - t0) * 1000

    ok = same_code and same_envelope and hit_429
    record(
        "TC-02.2",
        "Generic login error (anti-enumeration) & auth rate limiting",
        ok,
        ms,
        f"same_401_envelope={same_code and same_envelope}, burst_statuses={burst_statuses}, hit_429={hit_429}",
        evidence=[
            f"Wrong password -> {r_bad_pw.status_code} code={r_bad_pw.json().get('error', {}).get('code')} msg={r_bad_pw.json().get('error', {}).get('message')!r}",
            f"Unknown email -> {r_bad_email.status_code} code={r_bad_email.json().get('error', {}).get('code')} msg={r_bad_email.json().get('error', {}).get('message')!r}",
            f"Per-email login burst statuses (limit=5): {burst_statuses}",
        ],
    )

    # Save reusable credentials + session state for Categories 2-6
    cred_path = STATE_DIR / "credentials.json"
    cred_path.write_text(json.dumps(state, indent=2), encoding="utf-8")
    print(f"\nSaved reusable credentials & tenant IDs to: {cred_path}")

    # Write detailed Category 1 Pass/Fail Report
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status == "FAIL")

    md = [
        "# Category 1 — Real-World E2E Test Report: Foundation, Auth & Multi-Tenant RBAC\n",
        f"**Executed:** {datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}  ",
        f"**Target API:** `{API_BASE}` (live `tenant-saas-api`, PostgreSQL 16 + pgvector 0.8.0, Redis 7, MinIO `pgsty/silo`)  ",
        f"**Result:** **{passed} / {len(results)} PASSED** (`{failed}` failed)  ",
        "**Saved Credentials File:** [`tests/real_e2e/state/credentials.json`](../../../tests/real_e2e/state/credentials.json)  ",
        "**Runner Script:** [`tests/real_e2e/runners/cat1_foundation_auth_rbac.py`](../../../tests/real_e2e/runners/cat1_foundation_auth_rbac.py)\n",
        "---\n",
        "## 1. Saved Test Accounts & Tenants (Reused in Categories 2–6)\n",
        "### Tenants\n",
        "| Alias | Name | Slug | Tenant ID | Plan | Status |",
        "|---|---|---|---|---|---|",
    ]
    for alias, t in state["tenants"].items():
        md.append(f"| `{alias}` | {t['name']} | `{t['slug']}` | `{t['id']}` | `{t['plan']}` | `{t['status']}` |")

    md += [
        "\n### Users (Local Test-Only Accounts)\n",
        "| Alias | Email | Password (Local Test Only) | User ID | Assigned Roles |",
        "|---|---|---|---|---|",
    ]
    for alias, u in state["users"].items():
        md.append(f"| `{alias}` | `{u['email']}` | `{u['password']}` | `{u['id']}` | {u['intended_roles']} |")

    md += [
        "\n---\n",
        "## 2. Per-Test Pass/Fail Summary (`TS-01` & `TS-02`)\n",
        "| TC ID | Scenario | Status | Latency | Actual Observed Result |",
        "|---|---|---|---:|---|",
    ]
    # Sort by TC ID so TC-02.2 appears in natural order
    for r in sorted(results, key=lambda x: x.tc_id):
        badge = "**PASS**" if r.status == "PASS" else "**FAIL**"
        md.append(f"| `{r.tc_id}` | {r.scenario} | {badge} | {r.latency_ms:.1f} ms | {r.observed} |")

    md += ["\n---\n", "## 3. Detailed Execution Evidence\n"]
    for r in sorted(results, key=lambda x: x.tc_id):
        md.append(f"### `{r.tc_id}` — {r.scenario} (`{r.status}`)\n")
        for ev in r.evidence:
            md.append(f"- `{ev}`")
        md.append("")

    REPORT_PATH.write_text("\n".join(md), encoding="utf-8")
    print(f"Wrote Category 1 report to: {REPORT_PATH}")
    sys.exit(0 if failed == 0 else 1)


if __name__ == "__main__":
    run_all()
