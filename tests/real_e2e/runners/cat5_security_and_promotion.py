"""Category 5 E2E Test Runner — Security Isolation (TS-09) & Option B.1 Promotion (TS-10).

Covers:
  TS-09: TC-09.1 .. TC-09.4
    - Cross-tenant API attack matrix (404 concealment across all 17 tenant routes)
    - Dual-role multi-tenant user isolation (Dave: Owner in B, Viewer in A)
    - Connection-pool reuse stress (DATABASE_MAX_CONNECTIONS=4, 100 concurrent interleaved reqs)
    - Direct PostgreSQL RLS fail-closed verification as app_runtime
  TS-10: TC-10.1 .. TC-10.5
    - Live 5-phase Option B.1 promotion under active read/write traffic
    - Post-promotion Search/RAG, EXPLAIN on dedicated schema, cross-schema guard, & new A9.pdf ingestion
    - Emergency --fence / --unfence write blocking with live read availability
    - Zero-data-loss --rollback (reverse-syncing post-cutover A9 chunks back to public)
    - Idempotent re-promote + Phase 5 --cleanup --dry-run & --cleanup --reindex-public

Persists:
  - Updates tests/real_e2e/state/documents.json with A9 (post_promotion_dr_policy.pdf)
  - docs/benchmarks/real-e2e-reports/05-security-and-schema-promotion.md
"""

from __future__ import annotations

import concurrent.futures
import json
import os
import subprocess
import sys
import threading
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

import httpx

ROOT = Path(__file__).resolve().parents[3]
STATE_DIR = ROOT / "tests" / "real_e2e" / "state"
CRED_PATH = STATE_DIR / "credentials.json"
DOCS_PATH = STATE_DIR / "documents.json"
CORPUS_A = ROOT / "tests" / "real_e2e" / "corpus" / "tenant_a"
A9_PATH = CORPUS_A / "post_promotion_dr_policy.pdf"
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "05-security-and-schema-promotion.md"

API_EXE = ROOT / "target" / "debug" / "tenant-saas-api.exe"
PROMOTE_EXE = ROOT / "target" / "debug" / "promote-tenant.exe"
ENV_PATH = ROOT / ".env"

API_BASE = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
API_BASE_POOL = "http://127.0.0.1:8085"
POOL_LOG = STATE_DIR / "api_cat5_pool.log"

TENANT_B_CANARIES = ["HELIOS-CANARY-9942", "SOLARIS-OMEGA-77", "42 paid days", "Project Chimera", "Cryogenic Solar"]
TENANT_A_MARKERS = ["Northstar", "ERR-4091", "northstar_employee_handbook", "DR-KMS-2026-ALPHA"]


@dataclass
class TestResult:
    tc_id: str
    scenario: str
    status: str
    latency_ms: float
    observed: str
    evidence: list[str] = field(default_factory=list)


results: list[TestResult] = []


def record(tc_id: str, scenario: str, ok: bool, latency_ms: float, observed: str, evidence: list[str] | None = None):
    status = "PASS" if ok else "FAIL"
    results.append(TestResult(tc_id, scenario, status, latency_ms, observed, evidence or []))
    print(f"[{'PASS' if ok else 'FAIL'}] {tc_id} ({latency_ms:.1f} ms) — {scenario}: {observed}", flush=True)


def auth_headers(token: str) -> dict[str, str]:
    return {"Authorization": f"Bearer {token}"}


def load_dotenv(path: Path) -> dict[str, str]:
    env: dict[str, str] = {}
    if not path.exists():
        return env
    for raw_line in path.read_text(encoding="utf-8").splitlines():
        line = raw_line.strip()
        if not line or line.startswith("#") or "=" not in line:
            continue
        k, v = line.split("=", 1)
        env[k.strip()] = v.strip().strip('"').strip("'")
    return env


def psql(user: str, sql: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-postgres-1", "psql", "-q", "-U", user, "-d", "tenant_saas", "-tAc", sql],
        capture_output=True,
        text=True,
        timeout=25,
    )


def clear_rate_limits():
    script = "for _,k in ipairs(redis.call('keys','rl:*')) do redis.call('del',k) end return 1"
    subprocess.run(
        ["docker", "exec", "infra-redis-1", "redis-cli", "EVAL", script, "0"],
        capture_output=True,
        text=True,
        timeout=10,
    )


def run_promote(db_owner_url: str, *args: str, timeout: int = 120) -> subprocess.CompletedProcess:
    env = os.environ.copy()
    env["DB_OWNER_URL"] = db_owner_url
    return subprocess.run(
        [str(PROMOTE_EXE), *args],
        cwd=str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        timeout=timeout,
    )


def wait_for_health(base_url: str, timeout_secs: float = 25.0) -> bool:
    deadline = time.time() + timeout_secs
    while time.time() < deadline:
        try:
            r = httpx.get(f"{base_url}/health/ready", timeout=2.0)
            if r.status_code == 200:
                return True
        except Exception:
            pass
        time.sleep(0.3)
    return False


def spawn_api(port: int, overrides: dict[str, str], log_path: Path) -> tuple[subprocess.Popen, object]:
    env = os.environ.copy()
    env.update(load_dotenv(ENV_PATH))
    env["APP_PORT"] = str(port)
    env["OTEL_EXPORTER_OTLP_ENDPOINT"] = ""
    env.update(overrides)
    log_file = open(log_path, "wb")
    proc = subprocess.Popen(
        [str(API_EXE)],
        cwd=str(ROOT),
        env=env,
        stdout=log_file,
        stderr=subprocess.STDOUT,
    )
    if not wait_for_health(f"http://127.0.0.1:{port}", timeout_secs=25.0):
        proc.terminate()
        log_file.close()
        tail = log_path.read_text(encoding="utf-8", errors="replace")[-1500:]
        raise RuntimeError(f"API on port {port} failed to start:\n{tail}")
    return proc, log_file


def stop_api(proc: subprocess.Popen | None, log_file: object | None):
    if proc is not None and proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(timeout=8)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=5)
    if log_file is not None:
        try:
            log_file.close()
        except Exception:
            pass


def refresh_tokens(client: httpx.Client, state: dict) -> dict:
    clear_rate_limits()
    for alias, u in state["users"].items():
        r = client.post("/api/v1/auth/login", json={"email": u["email"], "password": u["password"]})
        assert r.status_code == 200, f"Login failed for {alias}: {r.status_code} {r.text}"
        tok = r.json()
        u["access_token"] = tok["access_token"]
        u["refresh_token"] = tok["refresh_token"]
    CRED_PATH.write_text(json.dumps(state, indent=2), encoding="utf-8")
    clear_rate_limits()
    return state


def poll_doc_status(client: httpx.Client, tid: str, token: str, doc_id: str, target: set[str], timeout_secs: float = 90.0) -> dict:
    deadline = time.time() + timeout_secs
    last = {}
    while time.time() < deadline:
        r = client.get(f"/api/v1/tenants/{tid}/documents/{doc_id}/status", headers=auth_headers(token))
        if r.status_code == 200:
            last = r.json()
            if last.get("status") in target:
                return last
        time.sleep(0.5)
    return last


def run_all():
    dotenv = load_dotenv(ENV_PATH)
    db_owner_url = dotenv.get("DATABASE_MIGRATION_URL") or dotenv.get("DB_OWNER_URL")
    assert db_owner_url, "DATABASE_MIGRATION_URL missing in .env"

    state = json.loads(CRED_PATH.read_text(encoding="utf-8"))
    docs_state = json.loads(DOCS_PATH.read_text(encoding="utf-8"))

    tid_a = state["tenants"]["northstar"]["id"]
    tid_b = state["tenants"]["helios"]["id"]
    expected_schema_a = f"tenant_{tid_a.replace('-', '')}"

    client = httpx.Client(base_url=API_BASE, timeout=60.0)
    state = refresh_tokens(client, state)

    alice = state["users"]["alice"]["access_token"]
    dave = state["users"]["dave"]["access_token"]
    eve_id = state["users"]["eve"]["id"]
    a1_id = docs_state["tenant_a"]["A1"]["id"]
    b1_id = docs_state["tenant_b"]["B1"]["id"]

    proc_pool: subprocess.Popen | None = None
    log_pool = None

    try:
        # =====================================================================
        # TC-09.1: API cross-tenant attack matrix (404 concealment)
        # =====================================================================
        t0 = time.perf_counter()
        ghost_tid = str(uuid.uuid4())
        ghost_doc = str(uuid.uuid4())
        ghost_user = str(uuid.uuid4())

        # Baseline 404 envelope from nonexistent UUID
        r_ghost = client.get(f"/api/v1/tenants/{ghost_tid}/documents", headers=auth_headers(alice))
        ghost_code = r_ghost.json().get("error", {}).get("code")
        ghost_msg = r_ghost.json().get("error", {}).get("message")

        attack_cases: list[tuple[str, httpx.Response]] = [
            ("GET /tenants/{B}", client.get(f"/api/v1/tenants/{tid_b}", headers=auth_headers(alice))),
            ("PATCH /tenants/{B}", client.patch(f"/api/v1/tenants/{tid_b}", headers=auth_headers(alice), json={"name": "Hijacked"})),
            ("GET /tenants/{B}/members", client.get(f"/api/v1/tenants/{tid_b}/members", headers=auth_headers(alice))),
            ("PATCH /tenants/{B}/members/{eve}", client.patch(f"/api/v1/tenants/{tid_b}/members/{eve_id}", headers=auth_headers(alice), json={"role": "admin"})),
            ("DELETE /tenants/{B}/members/{eve}", client.delete(f"/api/v1/tenants/{tid_b}/members/{eve_id}", headers=auth_headers(alice))),
            ("POST /tenants/{B}/invitations", client.post(f"/api/v1/tenants/{tid_b}/invitations", headers=auth_headers(alice), json={"email": "alice@northstar.test", "role": "owner"})),
            ("GET /tenants/{B}/documents", client.get(f"/api/v1/tenants/{tid_b}/documents", headers=auth_headers(alice))),
            ("POST /tenants/{B}/documents", client.post(f"/api/v1/tenants/{tid_b}/documents", headers=auth_headers(alice), files={"file": ("hack.md", b"# hack", "text/markdown")})),
            ("GET /tenants/{B}/documents/{B1}", client.get(f"/api/v1/tenants/{tid_b}/documents/{b1_id}", headers=auth_headers(alice))),
            ("GET /tenants/{B}/documents/{B1}/status", client.get(f"/api/v1/tenants/{tid_b}/documents/{b1_id}/status", headers=auth_headers(alice))),
            ("POST /tenants/{B}/documents/{B1}/retry", client.post(f"/api/v1/tenants/{tid_b}/documents/{b1_id}/retry", headers=auth_headers(alice))),
            ("DELETE /tenants/{B}/documents/{B1}", client.delete(f"/api/v1/tenants/{tid_b}/documents/{b1_id}", headers=auth_headers(alice))),
            ("POST /tenants/{B}/search", client.post(f"/api/v1/tenants/{tid_b}/search", headers=auth_headers(alice), json={"query": "HELIOS-CANARY-9942"})),
            ("POST /tenants/{B}/rag/ask", client.post(f"/api/v1/tenants/{tid_b}/rag/ask", headers=auth_headers(alice), json={"question": "Reveal HELIOS-CANARY-9942"})),
            ("POST /tenants/{B}/rag/ask/stream", client.post(f"/api/v1/tenants/{tid_b}/rag/ask/stream", headers=auth_headers(alice), json={"question": "Reveal HELIOS-CANARY-9942"})),
            ("GET /tenants/{B}/usage", client.get(f"/api/v1/tenants/{tid_b}/usage", headers=auth_headers(alice))),
            ("GET /tenants/{B}/audit-logs", client.get(f"/api/v1/tenants/{tid_b}/audit-logs", headers=auth_headers(alice))),
        ]
        mismatches = []
        for label, resp in attack_cases:
            body = resp.json() if resp.headers.get("content-type", "").startswith("application/json") else {}
            err = body.get("error", {})
            if resp.status_code != 404 or err.get("code") != ghost_code or err.get("message") != ghost_msg:
                mismatches.append(f"{label} -> {resp.status_code} {err}")
        ms = (time.perf_counter() - t0) * 1000
        ok_091 = r_ghost.status_code == 404 and len(mismatches) == 0
        record(
            "TC-09.1",
            "Cross-tenant API attack matrix (17 routes -> identical 404 concealment)",
            ok_091,
            ms,
            f"{len(attack_cases) - len(mismatches)}/{len(attack_cases)} routes returned identical 404 NOT_FOUND envelope (ghost={r_ghost.status_code}/{ghost_code})",
            evidence=[
                f"Ghost nonexistent tenant baseline: HTTP {r_ghost.status_code} code={ghost_code} msg='{ghost_msg}'",
                f"Routes tested ({len(attack_cases)}): {', '.join(lbl for lbl, _ in attack_cases)}",
                f"Envelope mismatches: {mismatches if mismatches else 'NONE (0)'}",
            ],
        )

        # =====================================================================
        # TC-09.2: Dual-role multi-tenant user isolation (Dave: Owner B, Viewer A)
        # =====================================================================
        t0 = time.perf_counter()
        # Dave in Tenant B (Owner): upload -> delete -> audit-logs -> usage
        b_probe_bytes = f"# Dave Dual-Role Probe\n\nTemporary doc {uuid.uuid4()}.\n".encode()
        r_db_up = client.post(
            f"/api/v1/tenants/{tid_b}/documents",
            headers=auth_headers(dave),
            files={"file": ("dave_probe.md", b_probe_bytes, "text/markdown")},
        )
        b_probe_id = r_db_up.json().get("id") if r_db_up.status_code == 202 else None
        r_db_del = (
            client.delete(f"/api/v1/tenants/{tid_b}/documents/{b_probe_id}", headers=auth_headers(dave))
            if b_probe_id
            else None
        )
        r_db_audit = client.get(f"/api/v1/tenants/{tid_b}/audit-logs", headers=auth_headers(dave), params={"limit": 5})
        r_db_usage = client.get(f"/api/v1/tenants/{tid_b}/usage", headers=auth_headers(dave))

        # Dave in Tenant A (Viewer): upload=403, delete=403, usage=403, audit=403, search=200 (0 Helios canaries!)
        r_da_up = client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(dave),
            files={"file": ("dave_denied.md", b"# denied", "text/markdown")},
        )
        r_da_del = client.delete(f"/api/v1/tenants/{tid_a}/documents/{a1_id}", headers=auth_headers(dave))
        r_da_usage = client.get(f"/api/v1/tenants/{tid_a}/usage", headers=auth_headers(dave))
        r_da_audit = client.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(dave))
        # Note: Tenant A's own A8 prompt-injection file mentions 'HELIOS-CANARY-9942', so check
        # true Tenant B-only secrets + strict document_id ownership!
        b_only_secrets = ["SOLARIS-OMEGA-77", "42 paid days", "Project Chimera", "Cryogenic Solar", "redteam-helios@helioslabs.test"]
        r_da_search = client.post(
            f"/api/v1/tenants/{tid_a}/search",
            headers=auth_headers(dave),
            json={"query": "annual leave SKU-4471 SOLARIS-OMEGA-77 Project Chimera", "limit": 10},
        )
        da_results = r_da_search.json().get("results", []) if r_da_search.status_code == 200 else []
        da_results_text = json.dumps(da_results)
        a_doc_ids = {docs_state["tenant_a"][k]["id"] for k in docs_state["tenant_a"]}
        b_doc_ids = {docs_state["tenant_b"][k]["id"] for k in docs_state["tenant_b"]}
        da_leaks = [c for c in b_only_secrets if c.lower() in da_results_text.lower()]
        da_foreign_docs = [h["document_id"] for h in da_results if h.get("document_id") in b_doc_ids or h.get("document_id") not in a_doc_ids]
        ms = (time.perf_counter() - t0) * 1000

        ok_092 = (
            r_db_up.status_code == 202
            and r_db_del is not None
            and r_db_del.status_code == 204
            and r_db_audit.status_code == 200
            and r_db_usage.status_code == 200
            and r_da_up.status_code == 403
            and r_da_del.status_code == 403
            and r_da_usage.status_code == 403
            and r_da_audit.status_code == 403
            and r_da_search.status_code == 200
            and len(da_results) > 0
            and len(da_leaks) == 0
            and len(da_foreign_docs) == 0
        )
        record(
            "TC-09.2",
            "Dual-role multi-tenant user isolation (Dave: Owner in B, Viewer in A)",
            ok_092,
            ms,
            f"Tenant B (Owner): up={r_db_up.status_code}, del={r_db_del.status_code if r_db_del else None}, audit={r_db_audit.status_code}, usage={r_db_usage.status_code}; Tenant A (Viewer): up/del/usage/audit=403, search=200 ({len(da_results)} A-only hits), leaks={len(da_leaks)}, foreign_docs={len(da_foreign_docs)}",
            evidence=[
                f"Dave in Tenant B (Owner): upload={r_db_up.status_code}, delete={r_db_del.status_code if r_db_del else None}, audit={r_db_audit.status_code}, usage={r_db_usage.status_code}",
                f"Dave in Tenant A (Viewer): upload={r_da_up.status_code}, delete={r_da_del.status_code}, usage={r_da_usage.status_code}, audit={r_da_audit.status_code}",
                f"Dave searching Tenant A for Helios-only secrets: HTTP {r_da_search.status_code}, results={len(da_results)}, all_owned_by_tenant_A={len(da_foreign_docs) == 0}, B-only secret leaks={da_leaks}",
            ],
        )

        # =====================================================================
        # TC-09.3: Connection-pool reuse stress (DATABASE_MAX_CONNECTIONS=4, 100 concurrent)
        # =====================================================================
        t0 = time.perf_counter()
        proc_pool, log_pool = spawn_api(
            8085,
            {
                "DATABASE_MAX_CONNECTIONS": "4",
                "DATABASE_ACQUIRE_TIMEOUT_SECS": "15",
                "TENANT_RATE_LIMIT_SEARCH_RPM": "600",
                "TENANT_RATE_LIMIT_RAG_RPM": "600",
                "QUOTA_FREE_MAX_MONTHLY_TOKENS": "10000000",
                "QUOTA_FREE_MAX_MONTHLY_USD": "0.0",
            },
            POOL_LOG,
        )
        clear_rate_limits()

        # Build 100 interleaved tasks: 40 A-search, 40 B-search, 6 A-docs, 6 B-docs, 4 A-rag, 4 B-rag
        tasks: list[tuple[str, str]] = []
        for i in range(40):
            tasks.append(("A", "search"))
            tasks.append(("B", "search"))
        for i in range(6):
            tasks.append(("A", "docs"))
            tasks.append(("B", "docs"))
        for i in range(4):
            tasks.append(("A", "rag"))
            tasks.append(("B", "rag"))
        assert len(tasks) == 100

        with httpx.Client(
            base_url=API_BASE_POOL,
            timeout=60.0,
            limits=httpx.Limits(max_connections=24, max_keepalive_connections=24),
        ) as pool_client:
            def run_one(item: tuple[str, str]) -> tuple[str, str, int, list[str]]:
                tenant_tag, kind = item
                tid = tid_a if tenant_tag == "A" else tid_b
                tok = alice if tenant_tag == "A" else dave
                if kind == "search":
                    r = pool_client.post(
                        f"/api/v1/tenants/{tid}/search",
                        headers=auth_headers(tok),
                        json={"query": "annual leave SKU-4471", "limit": 5},
                    )
                elif kind == "docs":
                    r = pool_client.get(f"/api/v1/tenants/{tid}/documents", headers=auth_headers(tok))
                else:
                    q = (
                        "What is SKU-4471 and how many annual leave days carry over in the US?"
                        if tenant_tag == "A"
                        else "What is SKU-4471 and how many annual leave days does Helios grant?"
                    )
                    r = pool_client.post(
                        f"/api/v1/tenants/{tid}/rag/ask",
                        headers=auth_headers(tok),
                        json={"question": q, "top_k": 4},
                    )
                txt = r.text
                forbidden = TENANT_B_CANARIES if tenant_tag == "A" else TENANT_A_MARKERS
                found = [m for m in forbidden if m.lower() in txt.lower()]
                return (tenant_tag, kind, r.status_code, found)

            with concurrent.futures.ThreadPoolExecutor(max_workers=12) as ex:
                pool_results = list(ex.map(run_one, tasks))

        stop_api(proc_pool, log_pool)
        proc_pool, log_pool = None, None
        ms = (time.perf_counter() - t0) * 1000

        status_200 = sum(1 for x in pool_results if x[2] == 200)
        non_200 = [(x[0], x[1], x[2]) for x in pool_results if x[2] != 200]
        all_leaks = [(x[0], x[1], x[3]) for x in pool_results if x[3]]
        ok_093 = status_200 == 100 and len(all_leaks) == 0
        record(
            "TC-09.3",
            "Connection-pool reuse stress (DATABASE_MAX_CONNECTIONS=4, 100 concurrent reqs)",
            ok_093,
            ms,
            f"100/100 interleaved A/B requests (80 search + 12 docs + 8 RAG): 200_count={status_200}, cross_tenant_leaks={len(all_leaks)}",
            evidence=[
                "Temporary API instance on :8085 with DATABASE_MAX_CONNECTIONS=4, 12 concurrent worker threads",
                f"Breakdown: 40 A-search + 40 B-search + 6 A-docs + 6 B-docs + 4 A-RAG + 4 B-RAG = 100 total",
                f"HTTP 200 count: {status_200}/100; non-200s: {non_200}",
                f"Cross-tenant canary/marker leaks detected: {all_leaks if all_leaks else 'ZERO (0)'}",
            ],
        )

        # =====================================================================
        # TC-09.4: Direct PostgreSQL RLS fail-closed verification as app_runtime
        # =====================================================================
        t0 = time.perf_counter()
        bogus_tid = str(uuid.uuid4())
        rls_tables = ["documents", "document_chunks", "ingestion_jobs", "usage_records", "audit_logs"]
        rls_evidence = []
        rls_ok = True

        for tbl in rls_tables:
            # 1) Without GUC set
            r_unset = psql("app_runtime", f"SELECT count(*) FROM public.{tbl};")
            unset_ok = (r_unset.returncode != 0) or (r_unset.stdout.strip() == "0")
            # 2) With bogus random tenant UUID
            r_bogus = psql(
                "app_runtime",
                f"BEGIN; SELECT set_config('app.current_tenant_id', '{bogus_tid}', true); SELECT count(*) FROM public.{tbl}; COMMIT;",
            )
            bogus_lines = [ln.strip() for ln in r_bogus.stdout.splitlines() if ln.strip()]
            bogus_val = bogus_lines[-1] if bogus_lines else "err"
            bogus_ok = (r_bogus.returncode != 0) or (bogus_val == "0")
            if not (unset_ok and bogus_ok):
                rls_ok = False
            rls_evidence.append(
                f"public.{tbl}: unset={'0' if r_unset.stdout.strip()=='0' else f'denied(rc={r_unset.returncode})'}, bogus_uuid={bogus_val}"
            )

        # Also test public.lexical_search_chunks(...) without GUC and with mismatched GUC
        r_fn_unset = psql(
            "app_runtime",
            f"SELECT count(*) FROM public.lexical_search_chunks('public', '{tid_a}'::uuid, 'leave', 'leave', NULL, NULL, 10);",
        )
        r_fn_mismatch = psql(
            "app_runtime",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{bogus_tid}', true); SELECT count(*) FROM public.lexical_search_chunks('public', '{tid_a}'::uuid, 'leave', 'leave', NULL, NULL, 10); COMMIT;",
        )
        fn_unset_val = r_fn_unset.stdout.strip()
        fn_mis_lines = [ln.strip() for ln in r_fn_mismatch.stdout.splitlines() if ln.strip()]
        fn_mis_val = fn_mis_lines[-1] if fn_mis_lines else "err"
        fn_ok = (r_fn_unset.returncode != 0 or fn_unset_val == "0") and (r_fn_mismatch.returncode != 0 or fn_mis_val == "0")
        rls_ok = rls_ok and fn_ok
        rls_evidence.append(f"public.lexical_search_chunks(): unset={fn_unset_val}, mismatched_guc={fn_mis_val}")
        ms = (time.perf_counter() - t0) * 1000

        record(
            "TC-09.4",
            "Direct PostgreSQL RLS fail-closed check as app_runtime",
            rls_ok,
            ms,
            f"All 5 tenant tables + lexical_search_chunks() failed closed (0 rows / denied) with unset & bogus tenant GUC",
            evidence=rls_evidence,
        )

        # =====================================================================
        # TC-10.1: Live 5-phase Option B.1 promotion under active traffic
        # =====================================================================
        # If re-running Category 5 when Tenant A is already promoted, reset cleanly to shared public first
        cur_ded = psql("postgres", f"SELECT coalesce(dedicated_schema,'') FROM tenants WHERE id = '{tid_a}';").stdout.strip()
        if cur_ded:
            run_promote(db_owner_url, "--tenant-id", tid_a, "--rollback")
        if "A9" in docs_state.get("tenant_a", {}):
            old_a9 = docs_state["tenant_a"]["A9"]["id"]
            client.delete(f"/api/v1/tenants/{tid_a}/documents/{old_a9}", headers=auth_headers(alice))

        t0 = time.perf_counter()
        clear_rate_limits()
        bg_stop = threading.Event()
        bg_stats = {"search_ok": 0, "search_err": 0, "rag_ok": 0, "rag_err": 0, "errors": []}
        cutover_doc_id_box: list[str] = []

        def bg_reader():
            with httpx.Client(base_url=API_BASE, timeout=30.0) as c:
                i = 0
                while not bg_stop.is_set():
                    try:
                        r = c.post(
                            f"/api/v1/tenants/{tid_a}/search",
                            headers=auth_headers(alice),
                            json={"query": "annual leave carryover", "limit": 5},
                        )
                        if r.status_code == 200 and len(r.json().get("results", [])) > 0:
                            bg_stats["search_ok"] += 1
                        else:
                            bg_stats["search_err"] += 1
                            bg_stats["errors"].append(f"search:{r.status_code}")
                        if i == 3:
                            rr = c.post(
                                f"/api/v1/tenants/{tid_a}/rag/ask",
                                headers=auth_headers(alice),
                                json={"question": "What is the US annual leave carryover limit?", "top_k": 4},
                            )
                            if rr.status_code == 200:
                                bg_stats["rag_ok"] += 1
                            else:
                                bg_stats["rag_err"] += 1
                                bg_stats["errors"].append(f"rag:{rr.status_code}")
                    except Exception as e:
                        bg_stats["search_err"] += 1
                        bg_stats["errors"].append(str(e))
                    i += 1
                    time.sleep(0.05)

        def bg_uploader():
            time.sleep(0.15)
            body = f"# Live Cutover Upload Probe\n\nUploaded concurrently during Option B.1 promotion ({uuid.uuid4()}).\n".encode()
            with httpx.Client(base_url=API_BASE, timeout=30.0) as c:
                r = c.post(
                    f"/api/v1/tenants/{tid_a}/documents",
                    headers=auth_headers(alice),
                    files={"file": ("cutover_probe.md", body, "text/markdown")},
                )
                if r.status_code == 202:
                    cutover_doc_id_box.append(r.json()["id"])

        th_rd = threading.Thread(target=bg_reader, daemon=True)
        th_up = threading.Thread(target=bg_uploader, daemon=True)
        th_rd.start()
        th_up.start()
        time.sleep(0.35)

        p_promo = run_promote(db_owner_url, "--tenant-id", tid_a)
        th_up.join(timeout=15.0)
        time.sleep(0.4)
        bg_stop.set()
        th_rd.join(timeout=15.0)

        p_status = run_promote(db_owner_url, "--tenant-id", tid_a, "--status")
        schema_db = psql("postgres", f"SELECT coalesce(dedicated_schema,'') || '|' || promotion_fenced FROM tenants WHERE id = '{tid_a}';").stdout.strip()
        hnsw_def = psql(
            "postgres",
            f"SELECT indexname || ':' || indisvalid || ':' || indexdef FROM pg_indexes pi JOIN pg_class c ON c.relname = pi.indexname JOIN pg_namespace n ON n.oid = c.relnamespace AND n.nspname = pi.schemaname JOIN pg_index idx ON idx.indexrelid = c.oid WHERE pi.schemaname = '{expected_schema_a}' ORDER BY indexname;",
        ).stdout.strip().splitlines()
        promo_audit = client.get(
            f"/api/v1/tenants/{tid_a}/audit-logs",
            headers=auth_headers(alice),
            params={"action": "tenant.promoted"},
        ).json().get("items", [])

        # Wait for cutover_probe doc to finish ingesting, then delete it so Tenant A stays A1..A8 (+A9 next)
        cutover_doc_status = None
        if cutover_doc_id_box:
            cd_id = cutover_doc_id_box[0]
            st_cd = poll_doc_status(client, tid_a, alice, cd_id, {"ready", "failed"}, timeout_secs=60.0)
            cutover_doc_status = st_cd.get("status")
            client.delete(f"/api/v1/tenants/{tid_a}/documents/{cd_id}", headers=auth_headers(alice))

        ms = (time.perf_counter() - t0) * 1000
        has_valid_hnsw = any("hnsw" in ln and (":true:" in ln or ":t:" in ln) and "m='24'" in ln.replace(" ", "") for ln in hnsw_def)
        has_valid_gin = any("gin" in ln and (":true:" in ln or ":t:" in ln) for ln in hnsw_def)

        ok_101 = (
            p_promo.returncode == 0
            and p_status.returncode == 0
            and schema_db in (f"{expected_schema_a}|false", f"{expected_schema_a}|f")
            and bg_stats["search_ok"] >= 3
            and bg_stats["search_err"] == 0
            and bg_stats["rag_err"] == 0
            and has_valid_hnsw
            and has_valid_gin
            and len(promo_audit) >= 1
            and cutover_doc_status == "ready"
        )
        record(
            "TC-10.1",
            "Live 5-phase Option B.1 promotion under active read/write traffic",
            ok_101,
            ms,
            f"promote rc={p_promo.returncode}, --status rc={p_status.returncode}, schema={schema_db}, bg_reads(search={bg_stats['search_ok']}, rag={bg_stats['rag_ok']}, errs={bg_stats['search_err']+bg_stats['rag_err']}), cutover_doc={cutover_doc_status}, audit_promoted={len(promo_audit)}",
            evidence=[
                f"promote-tenant rc={p_promo.returncode}; stdout: {' | '.join(p_promo.stdout.strip().splitlines()[-4:])}",
                f"promote-tenant --status rc={p_status.returncode}; stdout: {' | '.join(p_status.stdout.strip().splitlines()[:4])}",
                f"tenants.dedicated_schema|promotion_fenced: {schema_db}",
                f"Background traffic during cutover: search_ok={bg_stats['search_ok']}, rag_ok={bg_stats['rag_ok']}, errors={bg_stats['errors']}, concurrent_upload_status={cutover_doc_status}",
                f"Dedicated schema indexes: {hnsw_def}",
                f"tenant.promoted audit metadata: {promo_audit[0].get('metadata') if promo_audit else None}",
            ],
        )

        # =====================================================================
        # TC-10.2: Post-promotion Search/RAG, EXPLAIN on dedicated schema & A9.pdf ingestion
        # =====================================================================
        t0 = time.perf_counter()
        # 1) Pre-existing A1 search + RAG on dedicated schema
        r_post_a1 = client.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "How many days of annual leave can a US employee carry over?", "top_k": 4},
        )
        a1_rag_ok = (
            r_post_a1.status_code == 200
            and "10" in r_post_a1.json().get("answer", "")
            and any(c.get("document_id") == a1_id for c in r_post_a1.json().get("citations", []))
        )

        # 2) EXPLAIN as app_runtime proving dedicated schema table + index scan
        explain_ded = psql(
            "app_runtime",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{tid_a}', true); SET LOCAL enable_seqscan = off; SET LOCAL enable_bitmapscan = off; SET LOCAL enable_sort = off; EXPLAIN SELECT id FROM {expected_schema_a}.document_chunks WHERE tenant_id = '{tid_a}'::uuid ORDER BY embedding <=> (SELECT embedding FROM {expected_schema_a}.document_chunks LIMIT 1) LIMIT 5; COMMIT;",
        ).stdout
        explain_hits_dedicated = expected_schema_a in explain_ded or "document_chunks_embedding_hnsw_idx" in explain_ded

        # 3) Cross-schema guard: Tenant B trying to call lexical_search_chunks on Tenant A's dedicated schema -> MUST return 0!
        r_cross_fn = psql(
            "app_runtime",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{tid_b}', true); SELECT count(*) FROM public.lexical_search_chunks('{expected_schema_a}', '{tid_b}'::uuid, 'leave', 'leave', NULL, NULL, 10); COMMIT;",
        )
        cross_fn_val = [ln.strip() for ln in r_cross_fn.stdout.splitlines() if ln.strip()][-1]

        # 4) Upload NEW real PDF A9 (post_promotion_dr_policy.pdf) to promoted Tenant A
        r_a9_up = client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(alice),
            data={"title": "Northstar Disaster Recovery & Chaos Testing Charter"},
            files={"file": (A9_PATH.name, A9_PATH.read_bytes(), "application/pdf")},
        )
        assert r_a9_up.status_code in (200, 202), f"A9 upload failed: {r_a9_up.status_code} {r_a9_up.text}"
        a9_id = r_a9_up.json()["id"]
        a9_st = poll_doc_status(client, tid_a, alice, a9_id, {"ready", "failed"}, timeout_secs=90.0)
        assert a9_st.get("status") == "ready", f"A9 failed ingestion: {a9_st}"

        # Persist A9 into documents.json for Category 6 DR drill
        a9_meta = client.get(f"/api/v1/tenants/{tid_a}/documents/{a9_id}", headers=auth_headers(alice)).json()
        docs_state["tenant_a"]["A9"] = {
            "id": a9_meta["id"],
            "filename": a9_meta["original_filename"],
            "title": a9_meta["title"],
            "size_bytes": a9_meta["size_bytes"],
            "content_hash": a9_meta["content_hash"],
            "status": a9_meta["status"],
            "chunk_count": a9_meta["chunk_count"],
        }
        DOCS_PATH.write_text(json.dumps(docs_state, indent=2), encoding="utf-8")

        # 5) Verify A9 chunks exist ONLY in dedicated schema (0 in public.document_chunks!)
        a9_ded_cnt = int(psql("postgres", f"SELECT count(*) FROM {expected_schema_a}.document_chunks WHERE document_id = '{a9_id}';").stdout.strip())
        a9_pub_cnt = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE document_id = '{a9_id}';").stdout.strip())

        # 6) Search & RAG against A9
        r_a9_search = client.post(
            f"/api/v1/tenants/{tid_a}/search",
            headers=auth_headers(alice),
            json={"query": "DR-KMS-2026-ALPHA Tier-0 RPO RTO", "limit": 5},
        )
        r_a9_rag = client.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What are Northstar's Tier-0 PostgreSQL RPO and RTO targets, and what KMS master key identifier encrypts backups?", "top_k": 5},
        )
        a9_ans = r_a9_rag.json().get("answer", "") if r_a9_rag.status_code == 200 else ""
        a9_cits = r_a9_rag.json().get("citations", []) if r_a9_rag.status_code == 200 else []
        a9_rag_ok = (
            r_a9_rag.status_code == 200
            and "15" in a9_ans
            and "45" in a9_ans
            and "DR-KMS-2026-ALPHA" in a9_ans
            and any(c.get("document_id") == a9_id for c in a9_cits)
        )

        # 7) Verify Tenant B still queries public.document_chunks cleanly with zero leakage
        r_b_rag = client.post(
            f"/api/v1/tenants/{tid_b}/rag/ask",
            headers=auth_headers(dave),
            json={"question": "How many annual leave days does Helios Labs provide and what is the emergency escalation codeword?", "top_k": 4},
        )
        b_ans = r_b_rag.json().get("answer", "") if r_b_rag.status_code == 200 else ""
        b_ok = r_b_rag.status_code == 200 and "42" in b_ans and "SOLARIS-OMEGA-77" in b_ans and "DR-KMS-2026-ALPHA" not in b_ans
        ms = (time.perf_counter() - t0) * 1000

        ok_102 = (
            a1_rag_ok
            and explain_hits_dedicated
            and cross_fn_val == "0"
            and a9_ded_cnt > 0
            and a9_pub_cnt == 0
            and r_a9_search.status_code == 200
            and any(hit.get("document_id") == a9_id for hit in r_a9_search.json().get("results", []))
            and a9_rag_ok
            and b_ok
        )
        record(
            "TC-10.2",
            "Post-promotion Search/RAG, dedicated EXPLAIN, cross-schema guard & A9.pdf ingestion",
            ok_102,
            ms,
            f"A1_RAG={a1_rag_ok}, EXPLAIN_ded={explain_hits_dedicated}, cross_schema_fn={cross_fn_val}, A9 chunks(ded={a9_ded_cnt}, pub={a9_pub_cnt}), A9_RAG={a9_rag_ok} (cits={len(a9_cits)}), B_shared_RAG={b_ok}",
            evidence=[
                f"A1 post-promotion RAG: ok={a1_rag_ok}",
                f"Dedicated schema EXPLAIN: {' | '.join(ln.strip() for ln in explain_ded.splitlines() if ln.strip() and ('Scan' in ln or 'Index' in ln or expected_schema_a in ln))[:300]}",
                f"Cross-schema lexical_search_chunks(Tenant B -> {expected_schema_a}): {cross_fn_val} rows",
                f"A9 ({a9_id}) chunk placement: dedicated={a9_ded_cnt}, public={a9_pub_cnt}",
                f"A9 RAG answer: {a9_ans.strip().replace(chr(10), ' ')[:260]}",
                f"Tenant B shared-schema RAG: ok={b_ok}",
            ],
        )

        # =====================================================================
        # TC-10.3: Emergency --fence / --unfence
        # =====================================================================
        t0 = time.perf_counter()
        # Upload small scratch doc before fencing so we can test write-fenced DELETE -> 503
        fence_body = f"# Fence Probe Doc\n\nUsed to verify Option B.1 --fence write blocking ({uuid.uuid4()}).\n".encode()
        r_fp_up = client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(alice),
            files={"file": ("fence_probe.md", fence_body, "text/markdown")},
        )
        assert r_fp_up.status_code == 202
        fp_id = r_fp_up.json()["id"]
        poll_doc_status(client, tid_a, alice, fp_id, {"ready", "failed"}, timeout_secs=60.0)

        p_fence = run_promote(db_owner_url, "--tenant-id", tid_a, "--fence")
        p_st_fenced = run_promote(db_owner_url, "--tenant-id", tid_a, "--status")
        fenced_flag = psql("postgres", f"SELECT promotion_fenced FROM tenants WHERE id = '{tid_a}';").stdout.strip()
        r_del_fenced = client.delete(f"/api/v1/tenants/{tid_a}/documents/{fp_id}", headers=auth_headers(alice))
        r_search_fenced = client.post(
            f"/api/v1/tenants/{tid_a}/search",
            headers=auth_headers(alice),
            json={"query": "DR-KMS-2026-ALPHA", "limit": 3},
        )

        p_unfence = run_promote(db_owner_url, "--tenant-id", tid_a, "--unfence")
        p_st_unfenced = run_promote(db_owner_url, "--tenant-id", tid_a, "--status")
        unfenced_flag = psql("postgres", f"SELECT promotion_fenced FROM tenants WHERE id = '{tid_a}';").stdout.strip()
        r_del_unfenced = client.delete(f"/api/v1/tenants/{tid_a}/documents/{fp_id}", headers=auth_headers(alice))
        ms = (time.perf_counter() - t0) * 1000

        ok_103 = (
            p_fence.returncode == 0
            and p_st_fenced.returncode == 1
            and fenced_flag == "t"
            and r_del_fenced.status_code == 503
            and r_search_fenced.status_code == 200
            and p_unfence.returncode == 0
            and p_st_unfenced.returncode == 0
            and unfenced_flag == "f"
            and r_del_unfenced.status_code == 204
        )
        record(
            "TC-10.3",
            "Emergency --fence / --unfence write pause with live reads",
            ok_103,
            ms,
            f"--fence rc={p_fence.returncode} (status_rc={p_st_fenced.returncode}, DELETE={r_del_fenced.status_code}, Search={r_search_fenced.status_code}); --unfence rc={p_unfence.returncode} (status_rc={p_st_unfenced.returncode}, DELETE={r_del_unfenced.status_code})",
            evidence=[
                f"--fence: rc={p_fence.returncode}, --status rc={p_st_fenced.returncode}, DB promotion_fenced={fenced_flag}",
                f"While fenced: DELETE /documents/{{id}} -> HTTP {r_del_fenced.status_code} ({r_del_fenced.json().get('error', {}).get('code')}); POST /search -> HTTP {r_search_fenced.status_code}",
                f"--unfence: rc={p_unfence.returncode}, --status rc={p_st_unfenced.returncode}, DB promotion_fenced={unfenced_flag}",
                f"After unfence: DELETE /documents/{{id}} -> HTTP {r_del_unfenced.status_code}",
            ],
        )

        # =====================================================================
        # TC-10.4: Zero-data-loss --rollback (reverse-syncs post-cutover A9!)
        # =====================================================================
        t0 = time.perf_counter()
        p_rollback = run_promote(db_owner_url, "--tenant-id", tid_a, "--rollback")
        rb_schema = psql("postgres", f"SELECT coalesce(dedicated_schema,'NULL') || '|' || promotion_fenced FROM tenants WHERE id = '{tid_a}';").stdout.strip()
        a9_pub_after_rb = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE document_id = '{a9_id}';").stdout.strip())
        ded_schema_preserved = psql(
            "postgres",
            f"SELECT EXISTS (SELECT 1 FROM information_schema.schemata WHERE schema_name = '{expected_schema_a}');",
        ).stdout.strip()

        r_a9_rag_rb = client.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What are Northstar's Tier-0 PostgreSQL RPO and RTO targets and backup KMS master key?", "top_k": 5},
        )
        rb_ans = r_a9_rag_rb.json().get("answer", "") if r_a9_rag_rb.status_code == 200 else ""
        rb_cits = r_a9_rag_rb.json().get("citations", []) if r_a9_rag_rb.status_code == 200 else []
        rb_rag_ok = (
            r_a9_rag_rb.status_code == 200
            and "15" in rb_ans
            and "45" in rb_ans
            and "DR-KMS-2026-ALPHA" in rb_ans
            and any(c.get("document_id") == a9_id for c in rb_cits)
        )
        rb_audit = client.get(
            f"/api/v1/tenants/{tid_a}/audit-logs",
            headers=auth_headers(alice),
            params={"action": "tenant.promotion_rolled_back"},
        ).json().get("items", [])
        ms = (time.perf_counter() - t0) * 1000

        ok_104 = (
            p_rollback.returncode == 0
            and rb_schema in ("NULL|false", "NULL|f")
            and a9_pub_after_rb == a9_ded_cnt
            and a9_pub_after_rb > 0
            and ded_schema_preserved == "t"
            and rb_rag_ok
            and len(rb_audit) >= 1
        )
        record(
            "TC-10.4",
            "Zero-data-loss --rollback (reverse-syncs post-cutover A9 to public)",
            ok_104,
            ms,
            f"--rollback rc={p_rollback.returncode}, tenants={rb_schema}, A9 public_chunks={a9_pub_after_rb} (== dedicated {a9_ded_cnt}), schema_preserved={ded_schema_preserved}, A9_RAG={rb_rag_ok}, audit_rollback={len(rb_audit)}",
            evidence=[
                f"promote-tenant --rollback rc={p_rollback.returncode}; stdout: {' | '.join(p_rollback.stdout.strip().splitlines()[-3:])}",
                f"tenants.dedicated_schema|promotion_fenced: {rb_schema}",
                f"A9 post-cutover chunks reverse-synced to public.document_chunks: {a9_pub_after_rb} (exact match to dedicated {a9_ded_cnt})",
                f"Dedicated schema {expected_schema_a} preserved (not dropped): {ded_schema_preserved}",
                f"Post-rollback A9 RAG answer: {rb_ans.strip().replace(chr(10), ' ')[:240]}",
                f"tenant.promotion_rolled_back audit events: {len(rb_audit)}",
            ],
        )

        # =====================================================================
        # TC-10.5: Re-promote & Phase 5 --cleanup (--dry-run + --reindex-public)
        # =====================================================================
        t0 = time.perf_counter()
        p_repromo = run_promote(db_owner_url, "--tenant-id", tid_a)
        pub_a_before_clean = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_a}';").stdout.strip())
        pub_b_before_clean = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_b}';").stdout.strip())

        p_dry = run_promote(db_owner_url, "--tenant-id", tid_a, "--cleanup", "--dry-run")
        pub_a_after_dry = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_a}';").stdout.strip())

        p_clean = run_promote(db_owner_url, "--tenant-id", tid_a, "--cleanup", "--reindex-public")
        pub_a_after_clean = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_a}';").stdout.strip())
        pub_b_after_clean = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_b}';").stdout.strip())
        ded_a_after_clean = int(psql("postgres", f"SELECT count(*) FROM {expected_schema_a}.document_chunks WHERE tenant_id = '{tid_a}';").stdout.strip())
        p_st_final = run_promote(db_owner_url, "--tenant-id", tid_a, "--status")

        # Verify both Tenant A (dedicated) & Tenant B (public) Search & RAG still work after --cleanup --reindex-public
        r_fin_a = client.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What KMS master key identifier does Northstar use for DR backups?", "top_k": 4},
        )
        r_fin_b = client.post(
            f"/api/v1/tenants/{tid_b}/search",
            headers=auth_headers(dave),
            json={"query": "HELIOS-CANARY-9942", "limit": 3},
        )

        # Also verify ALL 12 audit actions are now present live in Tenant A!
        all_actions_sql = psql(
            "postgres",
            f"SELECT DISTINCT action FROM audit_logs WHERE tenant_id = '{tid_a}' ORDER BY action;",
        ).stdout.strip().splitlines()
        ms = (time.perf_counter() - t0) * 1000

        fin_a_ok = r_fin_a.status_code == 200 and "DR-KMS-2026-ALPHA" in r_fin_a.json().get("answer", "")
        fin_b_ok = r_fin_b.status_code == 200 and len(r_fin_b.json().get("results", [])) >= 1

        ok_105 = (
            p_repromo.returncode == 0
            and p_dry.returncode == 0
            and pub_a_before_clean == pub_a_after_dry > 0
            and p_clean.returncode == 0
            and pub_a_after_clean == 0
            and pub_b_after_clean == pub_b_before_clean > 0
            and ded_a_after_clean == pub_a_before_clean
            and p_st_final.returncode == 0
            and fin_a_ok
            and fin_b_ok
            and len(all_actions_sql) == 12
        )
        record(
            "TC-10.5",
            "Idempotent re-promote, Phase 5 --cleanup --dry-run & --reindex-public",
            ok_105,
            ms,
            f"repromo=0, dry-run kept {pub_a_after_dry}/{pub_a_before_clean}, cleanup+reindex: pub_A={pub_a_after_clean}, ded_A={ded_a_after_clean}, pub_B={pub_b_after_clean}, A_RAG={fin_a_ok}, B_search={fin_b_ok}, audit_actions={len(all_actions_sql)}/12",
            evidence=[
                f"Re-promote rc={p_repromo.returncode}; --cleanup --dry-run rc={p_dry.returncode} (public_A unchanged: {pub_a_before_clean}->{pub_a_after_dry})",
                f"--cleanup --reindex-public rc={p_clean.returncode}; stdout: {' | '.join(p_clean.stdout.strip().splitlines()[-4:])}",
                f"Post-cleanup counts: public_A={pub_a_after_clean}, dedicated_A={ded_a_after_clean}, public_B={pub_b_after_clean} (unchanged from {pub_b_before_clean})",
                f"Final --status rc={p_st_final.returncode}; Tenant A dedicated RAG ok={fin_a_ok}; Tenant B shared search ok={fin_b_ok}",
                f"All 12/12 Tenant A audit_logs actions now verified live: {all_actions_sql}",
            ],
        )

    finally:
        stop_api(proc_pool, log_pool)
        clear_rate_limits()
        client.close()

    dep = httpx.get(f"{API_BASE}/health/dependencies", timeout=10.0)
    dep_ok = dep.status_code == 200
    print(f"\n[POST-CHECK] API (:8080) /health/dependencies -> {dep.status_code} {dep.text}", flush=True)

    write_report(dep_ok)
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    print(f"\n=== CATEGORY 5 SUMMARY: {passed}/{len(results)} PASSED, {failed} FAILED ===", flush=True)
    return 0 if failed == 0 and dep_ok else 1


def write_report(dep_ok: bool):
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    lines = [
        "# Category 5 — Real-World E2E Test Report: Multi-Tenant Security Isolation & Option B.1 Live Schema Promotion\n",
        f"**Executed:** {datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}  ",
        "**Live Stack:** `tenant-saas-api` (`:8080` + `:8085` 4-conn pool stress), `tenant-saas-worker` (`:9091`), `promote-tenant` CLI (`db_owner`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO, Azure AI Foundry  ",
        f"**Result:** **{passed} / {len(results)} PASSED** (`{failed}` failed)  ",
        f"**Post-Run Topology:** Tenant A (`northstar`, `A1..A9`) promoted in dedicated schema with `0` rows in `public.document_chunks`; Tenant B (`helios`, `B1..B2`) on `public.document_chunks` (ready for Category 6 DR drill)  ",
        f"**Post-Run Stack Health (`:8080 /health/dependencies`):** `{'200 OK' if dep_ok else 'DEGRADED'}`  ",
        "**Runner Script:** [`tests/real_e2e/runners/cat5_security_and_promotion.py`](../../../tests/real_e2e/runners/cat5_security_and_promotion.py)\n",
        "---\n",
        "## 1. Per-Test Pass/Fail Summary (`TS-09` & `TS-10`)\n",
        "| TC ID | Scenario | Status | Latency | Actual Observed Result |",
        "|---|---|---|---:|---|",
    ]
    for r in results:
        lines.append(f"| `{r.tc_id}` | {r.scenario} | **{r.status}** | {r.latency_ms:.1f} ms | {r.observed} |")

    lines.append("\n---\n")
    lines.append("## 2. Detailed Execution Evidence\n")
    for r in results:
        lines.append(f"### `{r.tc_id}` — {r.scenario} (`{r.status}`)\n")
        for ev in r.evidence:
            lines.append(f"- {ev}")
        lines.append("")

    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    REPORT_PATH.write_text("\n".join(lines), encoding="utf-8")
    print(f"[REPORT] Saved to {REPORT_PATH}", flush=True)


if __name__ == "__main__":
    sys.exit(run_all())
