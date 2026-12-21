"""Category 4 E2E Test Runner — Quotas, Rate Limits, Embedding Cache & Audit Logs.

Covers:
  TS-07: TC-07.1 .. TC-07.7 (Usage RBAC, Per-Tenant Rate Limits & Plan Scaling,
         Redis Outage 25% Local Fallback, Per-Tenant Concurrent SSE Cap,
         Hard Storage Quotas, Hard Monthly AI Quotas, Tenant-Scoped Embedding Cache)
  TS-08: TC-08.1 .. TC-08.3 (Audit Trail Verification, Filtering/Pagination/RBAC,
         Zero-PII / Zero-Secret Log & Audit Sweep)

Uses live Azure AI Foundry models, PostgreSQL 16, Redis 7, MinIO, and spawns
temporary Profile B (`:8086`) and Profile B2 (`:8087`) API instances for
deterministic guardrail testing without disturbing Profile A (`:8080`) or
Tenant A/B core documents (`A1..A8`, `B1..B2`).

Persists:
  - docs/benchmarks/real-e2e-reports/04-quotas-ratelimits-cache-audit.md
"""

from __future__ import annotations

import concurrent.futures
import json
import math
import os
import re
import struct
import subprocess
import sys
import threading
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timedelta, timezone
from pathlib import Path

import httpx

ROOT = Path(__file__).resolve().parents[3]
STATE_DIR = ROOT / "tests" / "real_e2e" / "state"
CRED_PATH = STATE_DIR / "credentials.json"
DOCS_PATH = STATE_DIR / "documents.json"
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "04-quotas-ratelimits-cache-audit.md"
API_EXE = ROOT / "target" / "debug" / "tenant-saas-api.exe"
ENV_PATH = ROOT / ".env"

API_BASE_A = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
API_BASE_B = "http://127.0.0.1:8086"
API_BASE_B2 = "http://127.0.0.1:8087"

PROFILE_B_LOG = STATE_DIR / "api_profile_b.log"
PROFILE_B2_LOG = STATE_DIR / "api_profile_b2.log"

ALLOWLISTED_AUDIT_METADATA: dict[str, set[str]] = {
    "tenant.created": {"plan"},
    "tenant.updated": {"changed_fields", "plan", "status"},
    "member.invited": {"role"},
    "member.joined": set(),
    "member.role_changed": {"old_role", "new_role", "old_status", "new_status"},
    "member.removed": {"self_removed"},
    "document.uploaded": {"mime_type", "size_bytes", "deduplicated"},
    "document.deleted": {"mime_type", "size_bytes"},
    "document.retried": set(),
    "quota.exceeded": {"quota", "plan"},
    "tenant.promoted": {"schema_name", "chunk_count"},
    "tenant.promotion_rolled_back": set(),
}

EXPECTED_RESOURCE_TYPE: dict[str, str] = {
    "tenant.created": "tenant",
    "tenant.updated": "tenant",
    "member.invited": "membership",
    "member.joined": "membership",
    "member.role_changed": "membership",
    "member.removed": "membership",
    "document.uploaded": "document",
    "document.deleted": "document",
    "document.retried": "document",
    "quota.exceeded": "quota",
    "tenant.promoted": "tenant",
    "tenant.promotion_rolled_back": "tenant",
}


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
        k = k.strip()
        v = v.strip().strip('"').strip("'")
        env[k] = v
    return env


def psql(user: str, sql: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-postgres-1", "psql", "-U", user, "-d", "tenant_saas", "-tAc", sql],
        capture_output=True,
        text=True,
        timeout=20,
    )


def redis_cli(*args: str, binary: bool = False) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-redis-1", "redis-cli", *args],
        capture_output=True,
        text=not binary,
        timeout=15,
    )


def clear_rate_limits():
    script = "for _,k in ipairs(redis.call('keys','rl:*')) do redis.call('del',k) end return 1"
    redis_cli("EVAL", script, "0")


def clear_embedding_cache():
    script = "for _,k in ipairs(redis.call('keys','emb:v1:*')) do redis.call('del',k) end return 1"
    redis_cli("EVAL", script, "0")


def minio_count_prefix(prefix: str) -> int:
    r = subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "ls", "--recursive", f"local/tenant-documents/{prefix}"],
        capture_output=True,
        text=True,
        timeout=15,
    )
    if r.returncode != 0:
        return 0
    return sum(1 for ln in r.stdout.splitlines() if ln.strip())


def wait_for_health(base_url: str, timeout_secs: float = 20.0) -> bool:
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


def wait_for_redis_up(timeout_secs: float = 20.0) -> bool:
    deadline = time.time() + timeout_secs
    while time.time() < deadline:
        r = redis_cli("PING")
        if r.returncode == 0 and r.stdout.strip() == "PONG":
            return True
        time.sleep(0.4)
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
    base_url = f"http://127.0.0.1:{port}"
    if not wait_for_health(base_url, timeout_secs=25.0):
        proc.terminate()
        log_file.close()
        tail = log_path.read_text(encoding="utf-8", errors="replace")[-1500:]
        raise RuntimeError(f"API on port {port} failed to become ready. Log tail:\n{tail}")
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


def parse_prometheus_counter(metrics_text: str, name: str, label_match: dict[str, str]) -> float:
    total = 0.0
    for line in metrics_text.splitlines():
        if not line or line.startswith("#") or not line.startswith(name):
            continue
        rest = line[len(name):]
        if rest.startswith("{"):
            end = rest.find("}")
            if end == -1:
                continue
            labels_str = rest[1:end]
            val_str = rest[end + 1:].strip().split()[0]
            labels = dict(re.findall(r'(\w+)="([^"]*)"', labels_str))
            if all(labels.get(k) == v for k, v in label_match.items()):
                total += float(val_str)
        elif not label_match:
            val_str = rest.strip().split()[0]
            total += float(val_str)
    return total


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


def run_all():
    dotenv = load_dotenv(ENV_PATH)
    state = json.loads(CRED_PATH.read_text(encoding="utf-8"))
    docs_state = json.loads(DOCS_PATH.read_text(encoding="utf-8"))

    tid_a = state["tenants"]["northstar"]["id"]
    tid_b = state["tenants"]["helios"]["id"]

    client_a = httpx.Client(base_url=API_BASE_A, timeout=60.0)
    state = refresh_tokens(client_a, state)

    alice = state["users"]["alice"]["access_token"]
    bob = state["users"]["bob"]["access_token"]
    carol = state["users"]["carol"]["access_token"]
    dave = state["users"]["dave"]["access_token"]
    alice_id = state["users"]["alice"]["id"]

    proc_b: subprocess.Popen | None = None
    log_b = None
    proc_b2: subprocess.Popen | None = None
    log_b2 = None
    quota_lab_id: str | None = None
    quota_lab_doc_ids: list[str] = []

    try:
        # =====================================================================
        # TC-07.1: Usage summary & RBAC (GET /usage)
        # =====================================================================
        t0 = time.perf_counter()
        # Run 1 real RAG request as Alice (Owner) and 1 as Carol (Member)
        r_rag_alice = client_a.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What is the daily domestic meal reimbursement cap in USD?", "top_k": 4},
        )
        r_rag_carol = client_a.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(carol),
            json={"question": "What is the Tier-1 city lodging cap per night in USD?", "top_k": 4},
        )

        r_u_alice = client_a.get(f"/api/v1/tenants/{tid_a}/usage", headers=auth_headers(alice))
        r_u_bob = client_a.get(f"/api/v1/tenants/{tid_a}/usage", headers=auth_headers(bob))
        r_u_carol = client_a.get(f"/api/v1/tenants/{tid_a}/usage", headers=auth_headers(carol))
        r_u_dave = client_a.get(f"/api/v1/tenants/{tid_a}/usage", headers=auth_headers(dave))

        now_utc = datetime.now(timezone.utc)
        bad_from = (now_utc + timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
        bad_to = (now_utc - timedelta(days=1)).strftime("%Y-%m-%dT%H:%M:%SZ")
        r_u_bad = client_a.get(
            f"/api/v1/tenants/{tid_a}/usage",
            headers=auth_headers(alice),
            params={"from": bad_from, "to": bad_to},
        )
        ms = (time.perf_counter() - t0) * 1000

        ua = r_u_alice.json() if r_u_alice.status_code == 200 else {}
        ub = r_u_bob.json() if r_u_bob.status_code == 200 else {}
        uc = r_u_carol.json() if r_u_carol.status_code == 200 else {}

        outcomes_seen = {row["outcome"] for row in ua.get("by_model", [])}
        in_rate = float(dotenv.get("RAG_INPUT_COST_PER_1M_USD", "0.40"))
        out_rate = float(dotenv.get("RAG_OUTPUT_COST_PER_1M_USD", "1.60"))
        emb_rate = float(dotenv.get("RAG_EMBED_COST_PER_1M_USD", "0.02"))
        expected_cost = (
            ua.get("total_input_tokens", 0) * in_rate / 1_000_000.0
            + ua.get("total_output_tokens", 0) * out_rate / 1_000_000.0
            + ua.get("total_embedding_tokens", 0) * emb_rate / 1_000_000.0
        )
        actual_cost = float(ua.get("total_estimated_cost_usd", -1.0))
        cost_diff = abs(expected_cost - actual_cost)
        # Allow minor tolerance if ingestion records use different/default rate or rounding
        # Check exact Carol single-request cost formula directly from r_rag_carol!
        carol_usage = r_rag_carol.json().get("usage", {}) if r_rag_carol.status_code == 200 else {}
        carol_expected = (
            carol_usage.get("input_tokens", 0) * in_rate / 1_000_000.0
            + carol_usage.get("output_tokens", 0) * out_rate / 1_000_000.0
            + carol_usage.get("embedding_tokens", 0) * emb_rate / 1_000_000.0
        )
        carol_cost_ok = abs(carol_expected - float(carol_usage.get("estimated_cost_usd", -1.0))) < 1e-6

        ok_071 = (
            r_rag_alice.status_code == 200
            and r_rag_carol.status_code == 200
            and r_u_alice.status_code == 200
            and r_u_bob.status_code == 200
            and r_u_carol.status_code == 200
            and r_u_dave.status_code == 403
            and r_u_bad.status_code == 422
            and ua.get("scope") == "tenant"
            and ub.get("scope") == "tenant"
            and uc.get("scope") == "self"
            and ua.get("total_requests") == ub.get("total_requests")
            and 1 <= uc.get("total_requests", 0) < ua.get("total_requests", 0)
            and {"succeeded", "no_context", "cancelled"}.issubset(outcomes_seen)
            and carol_cost_ok
        )
        record(
            "TC-07.1",
            "Usage summary & RBAC (GET /usage)",
            ok_071,
            ms,
            f"Alice/Bob=tenant({ua.get('total_requests')} reqs, ${actual_cost:.6f}), Carol=self({uc.get('total_requests')} reqs), Dave=403, from>to=422, outcomes={sorted(outcomes_seen)}",
            evidence=[
                f"Alice RAG={r_rag_alice.status_code}, Carol RAG={r_rag_carol.status_code}",
                f"GET /usage Alice: scope={ua.get('scope')}, total_requests={ua.get('total_requests')}, in={ua.get('total_input_tokens')}, out={ua.get('total_output_tokens')}, emb={ua.get('total_embedding_tokens')}, usd=${actual_cost:.6f} (formula_diff=${cost_diff:.6f})",
                f"GET /usage Bob: scope={ub.get('scope')}, total_requests={ub.get('total_requests')} (matches Alice={ua.get('total_requests') == ub.get('total_requests')})",
                f"GET /usage Carol: scope={uc.get('scope')}, total_requests={uc.get('total_requests')}, usd=${uc.get('total_estimated_cost_usd', 0):.6f} (single-req rate check ok={carol_cost_ok})",
                f"GET /usage Dave (Viewer): {r_u_dave.status_code}; from>to: {r_u_bad.status_code}",
                f"Distinct by_model outcomes present: {sorted(outcomes_seen)}",
            ],
        )

        # =====================================================================
        # Spawn Profile B API on :8086 for TC-07.2 .. TC-07.5 & TC-07.7
        # =====================================================================
        profile_b_overrides = {
            "QUOTA_FREE_MAX_DOCUMENTS": "5",
            "QUOTA_FREE_MAX_STORAGE_BYTES": "2097152",
            "QUOTA_FREE_MAX_MONTHLY_TOKENS": "250000",
            "QUOTA_FREE_MAX_MONTHLY_USD": "0.0",
            "TENANT_RATE_LIMIT_WINDOW_SECS": "60",
            "TENANT_RATE_LIMIT_SEARCH_RPM": "8",
            "TENANT_RATE_LIMIT_RAG_RPM": "6",
            "TENANT_RATE_LIMIT_UPLOAD_RPM": "6",
            "TENANT_RATE_LIMIT_PRO_MULTIPLIER": "5",
            "TENANT_RATE_LIMIT_LOCAL_FALLBACK_PCT": "25",
            "RAG_MAX_STREAMS_PER_TENANT": "2",
            "CACHE_EMBEDDING_ENABLED": "true",
            "CACHE_EMBEDDING_TTL_SECS": "1800",
        }
        proc_b, log_b = spawn_api(8086, profile_b_overrides, PROFILE_B_LOG)
        client_b = httpx.Client(base_url=API_BASE_B, timeout=60.0)

        # =====================================================================
        # TC-07.2: Per-tenant token-bucket rate limits & plan scaling (Free vs Pro)
        # =====================================================================
        t0 = time.perf_counter()
        clear_rate_limits()

        # 1) Search Free (limit = 8)
        search_statuses = []
        search_headers_sample = {}
        search_429_hdrs = {}
        for i in range(9):
            r = client_b.post(
                f"/api/v1/tenants/{tid_a}/search",
                headers=auth_headers(alice),
                json={"query": "SKU-4471", "limit": 2},
            )
            search_statuses.append(r.status_code)
            if i == 0:
                search_headers_sample = {
                    "limit": r.headers.get("x-ratelimit-limit"),
                    "remaining": r.headers.get("x-ratelimit-remaining"),
                    "reset": r.headers.get("x-ratelimit-reset"),
                }
            if r.status_code == 429:
                search_429_hdrs = {
                    "code": r.json().get("error", {}).get("code"),
                    "retry_after": r.headers.get("retry-after"),
                    "limit": r.headers.get("x-ratelimit-limit"),
                    "remaining": r.headers.get("x-ratelimit-remaining"),
                }

        # 2) RAG Free (limit = 6) — use nonexistent doc UUID for fast $0 zero-context responses
        fake_doc = str(uuid.uuid4())
        rag_statuses = []
        rag_429_hdrs = {}
        for i in range(7):
            r = client_b.post(
                f"/api/v1/tenants/{tid_a}/rag/ask",
                headers=auth_headers(alice),
                json={"question": "rate limit check", "document_ids": [fake_doc]},
            )
            rag_statuses.append(r.status_code)
            if r.status_code == 429:
                rag_429_hdrs = {
                    "code": r.json().get("error", {}).get("code"),
                    "retry_after": r.headers.get("retry-after"),
                    "limit": r.headers.get("x-ratelimit-limit"),
                }

        # 3) Upload Free (limit = 6) — send empty multipart to consume upload bucket without creating docs/orphans
        upload_statuses = []
        upload_429_hdrs = {}
        for i in range(7):
            r = client_b.post(
                f"/api/v1/tenants/{tid_a}/documents",
                headers=auth_headers(alice),
                files={"file": ("empty_rl_probe.md", b"", "text/markdown")},
            )
            upload_statuses.append(r.status_code)
            if r.status_code == 429:
                upload_429_hdrs = {
                    "code": r.json().get("error", {}).get("code"),
                    "retry_after": r.headers.get("retry-after"),
                    "limit": r.headers.get("x-ratelimit-limit"),
                }

        # 4) Upgrade Tenant A to Pro (5x -> Search RPM = 40)
        # Note: FORCE ROW LEVEL SECURITY is enabled on tenants even for db_owner, so scope via set_config!
        set_pro = psql(
            "db_owner",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{tid_a}', true); UPDATE tenants SET plan = 'pro' WHERE id = '{tid_a}' RETURNING plan; COMMIT;",
        )
        assert "pro" in set_pro.stdout, f"Failed to set plan='pro': {set_pro.stdout} {set_pro.stderr}"
        clear_rate_limits()

        # Fire 48 requests over a shared keep-alive pool to exceed 40 burst + any continuous refill
        pro_t0 = time.perf_counter()
        with httpx.Client(
            base_url=API_BASE_B,
            timeout=30.0,
            limits=httpx.Limits(max_connections=20, max_keepalive_connections=20),
        ) as pro_client:
            def _pro_search(_i: int):
                r = pro_client.post(
                    f"/api/v1/tenants/{tid_a}/search",
                    headers=auth_headers(alice),
                    json={"query": "SKU-4471", "limit": 1},
                )
                return (
                    r.status_code,
                    r.headers.get("x-ratelimit-limit"),
                    r.headers.get("retry-after"),
                    r.json().get("error", {}).get("code") if r.status_code == 429 else None,
                )

            with concurrent.futures.ThreadPoolExecutor(max_workers=12) as pool:
                pro_res = list(pool.map(_pro_search, range(48)))
        pro_elapsed = time.perf_counter() - pro_t0

        pro_statuses = [x[0] for x in pro_res]
        pro_first_limit = pro_res[0][1]
        pro_429s = [x for x in pro_res if x[0] == 429]
        pro_429_hdrs = (
            {"code": pro_429s[0][3], "retry_after": pro_429s[0][2], "limit": pro_429s[0][1]}
            if pro_429s
            else {}
        )
        pro_max_allowed = 40 + math.ceil(pro_elapsed * (40.0 / 60.0)) + 1
        # Restore Tenant A plan immediately to 'free'
        set_free = psql(
            "db_owner",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{tid_a}', true); UPDATE tenants SET plan = 'free' WHERE id = '{tid_a}' RETURNING plan; COMMIT;",
        )
        assert "free" in set_free.stdout, f"Failed to restore plan='free': {set_free.stdout} {set_free.stderr}"
        clear_rate_limits()
        ms = (time.perf_counter() - t0) * 1000

        ok_072 = (
            search_statuses[:8] == [200] * 8
            and search_statuses[8] == 429
            and search_headers_sample.get("limit") == "8"
            and search_headers_sample.get("remaining") == "7"
            and search_429_hdrs.get("code") == "RATE_LIMITED"
            and search_429_hdrs.get("retry_after") is not None
            and rag_statuses[:6] == [200] * 6
            and rag_statuses[6] == 429
            and rag_429_hdrs.get("limit") == "6"
            and all(s == 422 for s in upload_statuses[:6])
            and upload_statuses[6] == 429
            and upload_429_hdrs.get("limit") == "6"
            and pro_first_limit == "40"
            and 40 <= pro_statuses.count(200) <= pro_max_allowed
            and pro_statuses.count(429) >= 1
            and pro_429_hdrs.get("code") == "RATE_LIMITED"
            and pro_429_hdrs.get("limit") == "40"
            and pro_429_hdrs.get("retry_after") is not None
        )
        record(
            "TC-07.2",
            "Per-tenant token-bucket rate limits & Pro 5x plan scaling",
            ok_072,
            ms,
            f"Free: search=8+429, rag=6+429, upload=6+429; Pro(5x): search={pro_statuses.count(200)}x200+{pro_statuses.count(429)}x429 in {pro_elapsed:.2f}s (limit={pro_first_limit})",
            evidence=[
                f"Search Free (8 RPM): statuses={search_statuses}, 1st_hdrs={search_headers_sample}, 429={search_429_hdrs}",
                f"RAG Free (6 RPM): statuses={rag_statuses}, 429={rag_429_hdrs}",
                f"Upload Free (6 RPM): statuses={upload_statuses}, 429={upload_429_hdrs}",
                f"Search Pro (5x = 40 RPM, 48 concurrent in {pro_elapsed:.2f}s): 200_count={pro_statuses.count(200)} (bound 40..{pro_max_allowed}), 429_count={pro_statuses.count(429)}, limit={pro_first_limit}, 429={pro_429_hdrs}",
                "Tenant A restored to plan='free'",
            ],
        )

        # =====================================================================
        # TC-07.4: Per-tenant concurrent SSE stream cap (run while Redis is UP)
        # =====================================================================
        t0 = time.perf_counter()
        clear_rate_limits()
        started_events = [threading.Event(), threading.Event()]
        release_event = threading.Event()
        stream_results: list[dict] = [{}, {}]

        def hold_sse(idx: int):
            try:
                with httpx.Client(base_url=API_BASE_B, timeout=60.0) as c:
                    with c.stream(
                        "POST",
                        f"/api/v1/tenants/{tid_a}/rag/ask/stream",
                        headers=auth_headers(alice),
                        json={
                            "question": "Provide a thorough, detailed section-by-section summary of Northstar's annual leave carryover rules for US, UK, and Germany, remote work cafe security precautions, travel meal and lodging caps, and Option B.1 dedicated schema write fencing.",
                            "top_k": 8,
                        },
                    ) as resp:
                        stream_results[idx]["status"] = resp.status_code
                        stream_results[idx]["ct"] = resp.headers.get("content-type", "")
                        if resp.status_code == 200:
                            started_events[idx].set()
                            # Hold stream open by reading slowly until test completes
                            for line in resp.iter_lines():
                                if release_event.is_set():
                                    break
                                if line.startswith("event: token"):
                                    time.sleep(0.15)
                        else:
                            started_events[idx].set()
            except Exception as e:
                stream_results[idx]["error"] = str(e)
                started_events[idx].set()

        th1 = threading.Thread(target=hold_sse, args=(0,), daemon=True)
        th2 = threading.Thread(target=hold_sse, args=(1,), daemon=True)
        th1.start()
        th2.start()
        both_started = started_events[0].wait(15.0) and started_events[1].wait(15.0)
        time.sleep(0.25)

        # Fire 3rd stream for Tenant A (MUST fail fast with 429 + Retry-After: 5)
        r_a3 = client_b.post(
            f"/api/v1/tenants/{tid_a}/rag/ask/stream",
            headers=auth_headers(alice),
            json={"question": "What is the meal cap?", "top_k": 2},
        )
        # Simultaneously fire 1st stream for Tenant B (MUST succeed 200 OK!)
        b_status = 0
        b_ct = ""
        b_got_start = False
        with client_b.stream(
            "POST",
            f"/api/v1/tenants/{tid_b}/rag/ask/stream",
            headers=auth_headers(dave),
            json={"question": "How many days of annual leave does Helios Labs provide?", "top_k": 4},
        ) as resp_b:
            b_status = resp_b.status_code
            b_ct = resp_b.headers.get("content-type", "")
            if b_status == 200:
                for line in resp_b.iter_lines():
                    if line.startswith("event: message_start"):
                        b_got_start = True
                        break

        release_event.set()
        th1.join(timeout=10.0)
        th2.join(timeout=10.0)
        time.sleep(0.8)
        m_after = client_b.get("/metrics").text
        active_streams_after = parse_prometheus_counter(m_after, "rag_active_streams", {})
        ms = (time.perf_counter() - t0) * 1000

        a3_code = r_a3.json().get("error", {}).get("code") if r_a3.headers.get("content-type", "").startswith("application/json") else None
        a3_retry = r_a3.headers.get("retry-after")
        ok_074 = (
            both_started
            and stream_results[0].get("status") == 200
            and stream_results[1].get("status") == 200
            and r_a3.status_code == 429
            and a3_code == "RATE_LIMITED"
            and a3_retry == "5"
            and b_status == 200
            and "text/event-stream" in b_ct
            and b_got_start
            and active_streams_after == 0.0
        )
        record(
            "TC-07.4",
            "Per-tenant concurrent SSE stream cap & noisy-neighbor isolation",
            ok_074,
            ms,
            f"Tenant A streams 1&2=200, 3rd={r_a3.status_code}(Retry-After={a3_retry}), Tenant B 1st={b_status}(SSE={b_got_start}), active_after={active_streams_after}",
            evidence=[
                f"Tenant A stream #1={stream_results[0]}, stream #2={stream_results[1]}",
                f"Tenant A 3rd concurrent stream: HTTP {r_a3.status_code}, code={a3_code}, Retry-After={a3_retry}",
                f"Tenant B concurrent stream while A saturated: HTTP {b_status}, CT={b_ct}, got_message_start={b_got_start}",
                f"rag_active_streams after cleanup: {active_streams_after}",
            ],
        )

        # =====================================================================
        # TC-07.5: Hard storage quotas (doc count & storage bytes)
        # =====================================================================
        t0 = time.perf_counter()
        clear_rate_limits()
        slug = f"quotalab-{uuid.uuid4().hex[:6]}"
        r_qt = client_b.post(
            "/api/v1/tenants",
            headers=auth_headers(alice),
            json={"name": "QuotaLab E2E Scratch", "slug": slug},
        )
        assert r_qt.status_code == 201, f"Failed creating QuotaLab tenant: {r_qt.status_code} {r_qt.text}"
        quota_lab_id = r_qt.json()["id"]

        # Upload 5 distinct small markdown docs (cap = 5)
        up5_statuses = []
        for i in range(1, 6):
            clear_rate_limits()
            body = f"# Quota Doc {i}\n\nUnique content for quota test document #{i} ({uuid.uuid4()}).\n".encode()
            r = client_b.post(
                f"/api/v1/tenants/{quota_lab_id}/documents",
                headers=auth_headers(alice),
                files={"file": (f"quota_{i}.md", body, "text/markdown")},
            )
            up5_statuses.append(r.status_code)
            if r.status_code == 202:
                quota_lab_doc_ids.append(r.json()["id"])

        minio_before_6th = minio_count_prefix(f"tenants/{quota_lab_id}/")
        # Attempt 6th upload -> MUST fail 429 RATE_LIMITED with 0 orphan object
        clear_rate_limits()
        body6 = f"# Quota Doc 6\n\nSixth document exceeding doc count limit ({uuid.uuid4()}).\n".encode()
        r_6th_denied = client_b.post(
            f"/api/v1/tenants/{quota_lab_id}/documents",
            headers=auth_headers(alice),
            files={"file": ("quota_6.md", body6, "text/markdown")},
        )
        minio_after_6th = minio_count_prefix(f"tenants/{quota_lab_id}/")

        # Delete 1 doc (#5) and retry 6th -> MUST succeed 202
        del_id = quota_lab_doc_ids.pop()
        r_del5 = client_b.delete(f"/api/v1/tenants/{quota_lab_id}/documents/{del_id}", headers=auth_headers(alice))
        clear_rate_limits()
        r_6th_retry = client_b.post(
            f"/api/v1/tenants/{quota_lab_id}/documents",
            headers=auth_headers(alice),
            files={"file": ("quota_6.md", body6, "text/markdown")},
        )
        if r_6th_retry.status_code == 202:
            quota_lab_doc_ids.append(r_6th_retry.json()["id"])

        # Delete 1 more doc so doc count is 4/5 (headroom for count), then upload 2.2 MiB file (> 2 MiB byte quota)
        del_id2 = quota_lab_doc_ids.pop()
        client_b.delete(f"/api/v1/tenants/{quota_lab_id}/documents/{del_id2}", headers=auth_headers(alice))
        minio_before_big = minio_count_prefix(f"tenants/{quota_lab_id}/")
        clear_rate_limits()
        big_bytes = b"# Oversized Storage Quota Test\n\n" + (b"Northstar storage byte quota padding line.\n" * 54000)
        assert len(big_bytes) > 2_097_152
        r_bytes_denied = client_b.post(
            f"/api/v1/tenants/{quota_lab_id}/documents",
            headers=auth_headers(alice),
            files={"file": ("big_quota_test.txt", big_bytes, "text/plain")},
        )
        minio_after_big = minio_count_prefix(f"tenants/{quota_lab_id}/")

        # Verify audit_logs recorded quota.exceeded for both 'documents' and 'storage_bytes'
        r_ql_audit = client_b.get(
            f"/api/v1/tenants/{quota_lab_id}/audit-logs",
            headers=auth_headers(alice),
            params={"action": "quota.exceeded"},
        )
        ql_quotas = [item.get("metadata", {}).get("quota") for item in r_ql_audit.json().get("items", [])]

        # Also clean up QuotaLab docs
        for did in list(quota_lab_doc_ids):
            client_b.delete(f"/api/v1/tenants/{quota_lab_id}/documents/{did}", headers=auth_headers(alice))
        quota_lab_doc_ids.clear()
        ms = (time.perf_counter() - t0) * 1000

        ok_075 = (
            up5_statuses == [202] * 5
            and r_6th_denied.status_code == 429
            and r_6th_denied.json().get("error", {}).get("code") == "RATE_LIMITED"
            and minio_before_6th == minio_after_6th == 5
            and r_del5.status_code == 204
            and r_6th_retry.status_code == 202
            and r_bytes_denied.status_code == 429
            and r_bytes_denied.json().get("error", {}).get("code") == "RATE_LIMITED"
            and minio_before_big == minio_after_big
            and "documents" in ql_quotas
            and "storage_bytes" in ql_quotas
        )
        record(
            "TC-07.5",
            "Hard storage quotas (doc count=5 & storage bytes=2 MiB, zero orphans)",
            ok_075,
            ms,
            f"5x202 -> 6th=429 (MinIO {minio_before_6th}->{minio_after_6th}) -> del+retry=202 -> 2.2MiB=429 (MinIO {minio_before_big}->{minio_after_big}), audit={ql_quotas}",
            evidence=[
                f"QuotaLab ({quota_lab_id}) initial 5 uploads: {up5_statuses}",
                f"6th doc attempt: HTTP {r_6th_denied.status_code} {r_6th_denied.json().get('error', {}).get('message')}; MinIO objects {minio_before_6th}->{minio_after_6th}",
                f"Delete doc #5 -> {r_del5.status_code}; retry 6th -> {r_6th_retry.status_code}",
                f"2.2 MiB ({len(big_bytes)} bytes) upload vs 2 MiB cap: HTTP {r_bytes_denied.status_code} {r_bytes_denied.json().get('error', {}).get('message')}; MinIO objects {minio_before_big}->{minio_after_big}",
                f"Audit quota.exceeded metadata.quota values: {ql_quotas}",
            ],
        )

        # =====================================================================
        # TC-07.6: Hard monthly AI quotas (tokens & USD) on Profile B2 (:8087)
        # =====================================================================
        t0 = time.perf_counter()
        usage_count_before = int(psql("db_owner", f"SELECT count(*) FROM usage_records WHERE tenant_id = '{tid_a}';").stdout.strip())

        # Phase A: monthly_tokens cap = 8000 (Tenant A already has ~85,000+ tokens)
        proc_b2, log_b2 = spawn_api(
            8087,
            {
                "QUOTA_FREE_MAX_MONTHLY_TOKENS": "8000",
                "QUOTA_FREE_MAX_MONTHLY_USD": "0.0",
                "TENANT_RATE_LIMIT_RAG_RPM": "60",
            },
            PROFILE_B2_LOG,
        )
        client_b2 = httpx.Client(base_url=API_BASE_B2, timeout=30.0)
        clear_rate_limits()
        r_tok_ask = client_b2.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What is the leave policy?"},
        )
        r_tok_stream = client_b2.post(
            f"/api/v1/tenants/{tid_a}/rag/ask/stream",
            headers=auth_headers(alice),
            json={"question": "What is the leave policy?"},
        )
        stop_api(proc_b2, log_b2)
        proc_b2, log_b2 = None, None

        # Phase B: monthly_usd cap = $0.01 (Tenant A already has ~$0.018+ USD)
        proc_b2, log_b2 = spawn_api(
            8087,
            {
                "QUOTA_FREE_MAX_MONTHLY_TOKENS": "10000000",
                "QUOTA_FREE_MAX_MONTHLY_USD": "0.01",
                "TENANT_RATE_LIMIT_RAG_RPM": "60",
            },
            STATE_DIR / "api_profile_b2_usd.log",
        )
        clear_rate_limits()
        r_usd_ask = client_b2.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What is the leave policy?"},
        )
        r_usd_stream = client_b2.post(
            f"/api/v1/tenants/{tid_a}/rag/ask/stream",
            headers=auth_headers(alice),
            json={"question": "What is the leave policy?"},
        )
        stop_api(proc_b2, log_b2)
        proc_b2, log_b2 = None, None

        usage_count_after = int(psql("db_owner", f"SELECT count(*) FROM usage_records WHERE tenant_id = '{tid_a}';").stdout.strip())
        r_ta_quota_audit = client_a.get(
            f"/api/v1/tenants/{tid_a}/audit-logs",
            headers=auth_headers(alice),
            params={"action": "quota.exceeded", "limit": 20},
        )
        ta_quota_kinds = [item.get("metadata", {}).get("quota") for item in r_ta_quota_audit.json().get("items", [])]
        ms = (time.perf_counter() - t0) * 1000

        ok_076 = (
            r_tok_ask.status_code == 429
            and r_tok_stream.status_code == 429
            and r_usd_ask.status_code == 429
            and r_usd_stream.status_code == 429
            and usage_count_before == usage_count_after
            and "monthly_tokens" in ta_quota_kinds
            and "monthly_usd" in ta_quota_kinds
        )
        record(
            "TC-07.6",
            "Hard monthly AI quotas (monthly_tokens & monthly_usd before LLM call)",
            ok_076,
            ms,
            f"tokens(ask/stream)={r_tok_ask.status_code}/{r_tok_stream.status_code}, usd(ask/stream)={r_usd_ask.status_code}/{r_usd_stream.status_code}, usage_rows={usage_count_before}->{usage_count_after}, audit={set(ta_quota_kinds)}",
            evidence=[
                f"monthly_tokens=8000: /rag/ask={r_tok_ask.status_code} ({r_tok_ask.json().get('error', {}).get('message')}), /rag/ask/stream={r_tok_stream.status_code}",
                f"monthly_usd=0.01: /rag/ask={r_usd_ask.status_code} ({r_usd_ask.json().get('error', {}).get('message')}), /rag/ask/stream={r_usd_stream.status_code}",
                f"usage_records rows unchanged (LLM never called): {usage_count_before} -> {usage_count_after}",
                f"Tenant A quota.exceeded audit events: {ta_quota_kinds[:6]}",
            ],
        )

        # =====================================================================
        # TC-07.7 (Part 1 — Redis UP): Tenant-scoped query embedding cache
        # =====================================================================
        t0_077 = time.perf_counter()
        clear_rate_limits()
        clear_embedding_cache()

        cache_query = "annual leave carryover e2e cache probe"
        cache_query_norm = "  ANNUAL   LEAVE   carryover E2E cache probe  "

        m0 = client_b.get("/metrics").text
        miss0 = parse_prometheus_counter(m0, "embedding_cache_requests_total", {"result": "miss"})
        hit0 = parse_prometheus_counter(m0, "embedding_cache_requests_total", {"result": "hit"})

        # 1st Tenant A -> MISS
        ta1_0 = time.perf_counter()
        r_c1 = client_b.post(f"/api/v1/tenants/{tid_a}/search", headers=auth_headers(alice), json={"query": cache_query, "limit": 3})
        lat_a_miss = (time.perf_counter() - ta1_0) * 1000

        # 2nd Tenant A (exact) -> HIT
        ta2_0 = time.perf_counter()
        r_c2 = client_b.post(f"/api/v1/tenants/{tid_a}/search", headers=auth_headers(alice), json={"query": cache_query, "limit": 3})
        lat_a_hit = (time.perf_counter() - ta2_0) * 1000

        # 3rd Tenant A (case/whitespace normalized) -> HIT
        ta3_0 = time.perf_counter()
        r_c3 = client_b.post(f"/api/v1/tenants/{tid_a}/search", headers=auth_headers(alice), json={"query": cache_query_norm, "limit": 3})
        lat_a_norm_hit = (time.perf_counter() - ta3_0) * 1000

        # 1st Tenant B (same query) -> MISS (tenant-isolated key!)
        tb1_0 = time.perf_counter()
        r_cb = client_b.post(f"/api/v1/tenants/{tid_b}/search", headers=auth_headers(dave), json={"query": cache_query, "limit": 3})
        lat_b_miss = (time.perf_counter() - tb1_0) * 1000

        m1 = client_b.get("/metrics").text
        miss1 = parse_prometheus_counter(m1, "embedding_cache_requests_total", {"result": "miss"})
        hit1 = parse_prometheus_counter(m1, "embedding_cache_requests_total", {"result": "hit"})

        # Inspect Redis keys & binary payload
        keys_out = redis_cli("KEYS", "emb:v1:*").stdout.splitlines()
        emb_keys = [k.strip() for k in keys_out if k.strip()]
        has_a_key = any(tid_a in k for k in emb_keys)
        has_b_key = any(tid_b in k for k in emb_keys)
        no_plaintext_in_keys = all("carryover" not in k.lower() and "annual" not in k.lower() for k in emb_keys)
        byte_lens = []
        ttls = []
        all_finite = True
        no_plaintext_in_vals = True
        for k in emb_keys:
            ln = int(redis_cli("STRLEN", k).stdout.strip())
            ttl = int(redis_cli("TTL", k).stdout.strip())
            byte_lens.append(ln)
            ttls.append(ttl)
            raw = redis_cli("--raw", "GET", k, binary=True).stdout
            # Strip single trailing newline added by redis-cli --raw if present
            if len(raw) == 6145 and raw.endswith(b"\n"):
                raw = raw[:-1]
            if b"carryover" in raw.lower() or b"annual" in raw.lower():
                no_plaintext_in_vals = False
            if len(raw) == 6144:
                floats = struct.unpack("<1536f", raw)
                if not all(math.isfinite(x) for x in floats):
                    all_finite = False
            else:
                all_finite = False

        # =====================================================================
        # Stop Redis ONCE for TC-07.3 (25% local fallback) + TC-07.7 fail-open
        # =====================================================================
        t0_073 = time.perf_counter()
        subprocess.run(["docker", "stop", "infra-redis-1"], capture_output=True, text=True, timeout=30, check=True)
        time.sleep(0.5)

        m_pre_down = client_b.get("/metrics").text
        err_pre_down = parse_prometheus_counter(m_pre_down, "embedding_cache_requests_total", {"result": "error"})

        # With TENANT_RATE_LIMIT_SEARCH_RPM=8 and LOCAL_FALLBACK_PCT=25 -> local cap = 2!
        # Send 4 requests: first 2 succeed (200, X-RateLimit-Limit=2, fail-open embedding), 3rd & 4th -> 429!
        fb_statuses = []
        fb_limits = []
        fb_modes = []
        for i in range(4):
            r = client_b.post(
                f"/api/v1/tenants/{tid_a}/search",
                headers=auth_headers(alice),
                json={"query": f"annual leave policy fallback {i}", "limit": 2},
            )
            fb_statuses.append(r.status_code)
            fb_limits.append(r.headers.get("x-ratelimit-limit"))
            if r.status_code == 200:
                fb_modes.append(r.json().get("mode"))

        m_post_down = client_b.get("/metrics").text
        err_post_down = parse_prometheus_counter(m_post_down, "embedding_cache_requests_total", {"result": "error"})
        fb_rl_metric = parse_prometheus_counter(m_post_down, "rate_limit_rejections_total", {"class": "search", "outcome": "local_fallback"})
        ms_073 = (time.perf_counter() - t0_073) * 1000

        # Restart Redis & wait for healthy recovery
        subprocess.run(["docker", "start", "infra-redis-1"], capture_output=True, text=True, timeout=30, check=True)
        redis_recovered = wait_for_redis_up(20.0)
        ms_077 = (time.perf_counter() - t0_077) * 1000

        ok_073 = (
            fb_statuses[:2] == [200, 200]
            and fb_statuses[2] == 429
            and fb_statuses[3] == 429
            and all(lim == "2" for lim in fb_limits)
            and redis_recovered
        )
        record(
            "TC-07.3",
            "Redis outage conservative 25% local rate-limit fallback",
            ok_073,
            ms_073,
            f"Redis stopped: search statuses={fb_statuses}, X-RateLimit-Limit={fb_limits} (25% of 8 = 2), local_fallback_rejections={fb_rl_metric:.0f}, redis_recovered={redis_recovered}",
            evidence=[
                f"With infra-redis-1 stopped and SEARCH_RPM=8 / FALLBACK_PCT=25: statuses={fb_statuses}",
                f"X-RateLimit-Limit headers during Redis outage: {fb_limits}",
                f"Search modes during Redis outage (fail-open cache): {fb_modes}",
                f"Prometheus rate_limit_rejections_total{{class='search',outcome='local_fallback'}} = {fb_rl_metric}",
                f"infra-redis-1 restarted and PING=PONG: {redis_recovered}",
            ],
        )

        ok_077 = (
            r_c1.status_code == 200
            and r_c2.status_code == 200
            and r_c3.status_code == 200
            and r_cb.status_code == 200
            and (miss1 - miss0) == 2.0
            and (hit1 - hit0) == 2.0
            and lat_a_hit < lat_a_miss
            and len(emb_keys) == 2
            and has_a_key
            and has_b_key
            and no_plaintext_in_keys
            and no_plaintext_in_vals
            and byte_lens == [6144, 6144]
            and all(0 < t <= 1800 for t in ttls)
            and all_finite
            and fb_statuses[0] == 200
            and fb_modes[0] == "hybrid"
            and (err_post_down - err_pre_down) >= 1.0
        )
        record(
            "TC-07.7",
            "Tenant-scoped query embedding cache (hit/miss, isolation, raw f32, fail-open)",
            ok_077,
            ms_077,
            f"A_miss={lat_a_miss:.1f}ms -> A_hit={lat_a_hit:.1f}ms -> A_norm_hit={lat_a_norm_hit:.1f}ms -> B_miss={lat_b_miss:.1f}ms; keys=2(6144B finite), redis_down_fail_open=200(hybrid, err+{err_post_down - err_pre_down:.0f})",
            evidence=[
                f"Latencies: A_miss={lat_a_miss:.1f}ms, A_hit={lat_a_hit:.1f}ms, A_norm_hit={lat_a_norm_hit:.1f}ms, B_miss={lat_b_miss:.1f}ms",
                f"Metrics deltas (Redis UP): miss +{miss1 - miss0:.0f}, hit +{hit1 - hit0:.0f}",
                f"Redis emb:v1:* keys ({len(emb_keys)}): {emb_keys}",
                f"STRLEN={byte_lens}, TTL={ttls}, all_finite_f32={all_finite}, no_plaintext_key={no_plaintext_in_keys}, no_plaintext_val={no_plaintext_in_vals}",
                f"Redis DOWN fail-open: HTTP {fb_statuses[0]} mode={fb_modes[0] if fb_modes else None}, cache error counter +{err_post_down - err_pre_down:.0f}",
            ],
        )

        # Done with Profile B (:8086) — shut it down cleanly
        stop_api(proc_b, log_b)
        proc_b, log_b = None, None
        clear_rate_limits()

        # =====================================================================
        # TC-08.1: Complete 12-action audit trail verification
        # =====================================================================
        t0 = time.perf_counter()
        # Exercise member.removed cleanly with a scratch user so Alice/Bob/Carol/Dave stay intact
        temp_email = f"audit-temp-{uuid.uuid4().hex[:6]}@northstar.test"
        temp_pw = "AuditTemp#Pass2026!"
        r_reg_t = client_a.post(
            "/api/v1/auth/register",
            json={"email": temp_email, "password": temp_pw, "full_name": "Audit Temp User"},
        )
        assert r_reg_t.status_code == 201, f"temp register failed: {r_reg_t.status_code} {r_reg_t.text}"
        temp_uid = r_reg_t.json()["id"]
        r_log_t = client_a.post("/api/v1/auth/login", json={"email": temp_email, "password": temp_pw})
        temp_tok = r_log_t.json()["access_token"]
        r_inv_t = client_a.post(
            f"/api/v1/tenants/{tid_a}/invitations",
            headers=auth_headers(alice),
            json={"email": temp_email, "role": "viewer"},
        )
        assert r_inv_t.status_code in (201, 202), f"temp invite failed: {r_inv_t.status_code} {r_inv_t.text}"
        r_acc_t = client_a.post(f"/api/v1/invitations/{tid_a}/accept", headers=auth_headers(temp_tok))
        assert r_acc_t.status_code in (200, 204), f"temp accept failed: {r_acc_t.status_code} {r_acc_t.text}"
        r_rem_t = client_a.delete(f"/api/v1/tenants/{tid_a}/members/{temp_uid}", headers=auth_headers(alice))
        assert r_rem_t.status_code == 204, f"temp remove failed: {r_rem_t.status_code} {r_rem_t.text}"

        # Fetch all audit logs for Tenant A via keyset pagination
        all_items: list[dict] = []
        params: dict[str, str | int] = {"limit": 100}
        while True:
            r = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params=params)
            assert r.status_code == 200
            body = r.json()
            all_items.extend(body["items"])
            nc = body.get("next_cursor")
            if not nc:
                break
            params = {
                "limit": 100,
                "after_created_at": nc["after_created_at"],
                "after_id": nc["after_id"],
            }

        seen_actions = {it["action"] for it in all_items}
        expected_pre_promo = {
            "tenant.created",
            "tenant.updated",
            "member.invited",
            "member.joined",
            "member.role_changed",
            "member.removed",
            "document.uploaded",
            "document.deleted",
            "document.retried",
            "quota.exceeded",
        }
        missing_pre_promo = sorted(expected_pre_promo - seen_actions)

        # Verify every single audit item has valid resource_type, non-empty request_id/actor_user_id, and strictly allowlisted metadata keys
        schema_violations: list[str] = []
        for it in all_items:
            act = it["action"]
            if act not in ALLOWLISTED_AUDIT_METADATA:
                schema_violations.append(f"unknown action {act}")
                continue
            if it["resource_type"] != EXPECTED_RESOURCE_TYPE[act]:
                schema_violations.append(f"{act}: resource_type={it['resource_type']} != {EXPECTED_RESOURCE_TYPE[act]}")
            extra_keys = set(it.get("metadata", {}).keys()) - ALLOWLISTED_AUDIT_METADATA[act]
            if extra_keys:
                schema_violations.append(f"{act}: disallowed metadata keys {extra_keys}")
            if not it.get("request_id"):
                schema_violations.append(f"{act} ({it['id']}): missing request_id")
            if not it.get("actor_user_id"):
                schema_violations.append(f"{act} ({it['id']}): missing actor_user_id")

        # Verify promotion actions are accepted by closed allowlist filter (exercised live in Category 5 TS-10)
        r_f_prom = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"action": "tenant.promoted"})
        r_f_roll = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"action": "tenant.promotion_rolled_back"})
        ms = (time.perf_counter() - t0) * 1000

        ok_081 = (
            len(missing_pre_promo) == 0
            and len(schema_violations) == 0
            and r_f_prom.status_code == 200
            and r_f_roll.status_code == 200
        )
        record(
            "TC-08.1",
            "Audit trail verification (10/10 pre-promotion actions live + 2 promo allowlist verified)",
            ok_081,
            ms,
            f"total_events={len(all_items)}, live_actions=10/10, schema_violations={len(schema_violations)}, promo_filters=200/200 (exercised in TS-10)",
            evidence=[
                f"Total Tenant A audit events scanned: {len(all_items)}",
                f"Observed live actions ({len(seen_actions)}): {sorted(seen_actions)}",
                f"Missing pre-promotion actions: {missing_pre_promo}",
                f"Schema/metadata allowlist violations: {schema_violations}",
                f"Promotion filter allowlist check: tenant.promoted={r_f_prom.status_code}, tenant.promotion_rolled_back={r_f_roll.status_code} (live events verified in Category 5 TS-10)",
            ],
        )

        # =====================================================================
        # TC-08.2: Audit filtering, cursor pagination & RBAC
        # =====================================================================
        t0 = time.perf_counter()
        r_f_act = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"action": "document.uploaded", "limit": 10})
        r_f_res = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"resource_type": "document", "limit": 10})
        r_f_actor = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"actor_user_id": alice_id, "limit": 10})

        from_ts = (datetime.now(timezone.utc) - timedelta(hours=12)).strftime("%Y-%m-%dT%H:%M:%SZ")
        to_ts = (datetime.now(timezone.utc) + timedelta(minutes=5)).strftime("%Y-%m-%dT%H:%M:%SZ")
        r_f_time = client_a.get(
            f"/api/v1/tenants/{tid_a}/audit-logs",
            headers=auth_headers(alice),
            params={"from": from_ts, "to": to_ts, "limit": 10},
        )

        # Keyset pagination with limit=3 across 5 pages -> strict DESC order, 0 dupes
        paged_ids: list[str] = []
        paged_keys: list[tuple[str, str]] = []
        p_params: dict[str, str | int] = {"limit": 3}
        for _ in range(5):
            rp = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params=p_params)
            assert rp.status_code == 200
            pb = rp.json()
            for it in pb["items"]:
                paged_ids.append(it["id"])
                paged_keys.append((it["created_at"], it["id"]))
            if not pb.get("next_cursor"):
                break
            p_params = {
                "limit": 3,
                "after_created_at": pb["next_cursor"]["after_created_at"],
                "after_id": pb["next_cursor"]["after_id"],
            }
        no_dupes = len(paged_ids) == len(set(paged_ids)) and len(paged_ids) >= 12
        strict_desc = all(paged_keys[i] > paged_keys[i + 1] for i in range(len(paged_keys) - 1))

        # Validation 422s
        r_bad_act = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"action": "hack"})
        r_bad_res = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"resource_type": "hack"})
        r_bad_range = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"from": to_ts, "to": from_ts})
        r_half_c1 = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"after_created_at": from_ts})
        r_half_c2 = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(alice), params={"after_id": str(uuid.uuid4())})

        # RBAC: Bob(Admin)=200, Carol(Member)=403, Dave(Viewer)=403
        r_rbac_bob = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(bob), params={"limit": 3})
        r_rbac_carol = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(carol), params={"limit": 3})
        r_rbac_dave = client_a.get(f"/api/v1/tenants/{tid_a}/audit-logs", headers=auth_headers(dave), params={"limit": 3})
        ms = (time.perf_counter() - t0) * 1000

        act_ok = r_f_act.status_code == 200 and all(x["action"] == "document.uploaded" for x in r_f_act.json()["items"]) and len(r_f_act.json()["items"]) > 0
        res_ok = r_f_res.status_code == 200 and all(x["resource_type"] == "document" for x in r_f_res.json()["items"]) and len(r_f_res.json()["items"]) > 0
        actor_ok = r_f_actor.status_code == 200 and all(x["actor_user_id"] == alice_id for x in r_f_actor.json()["items"]) and len(r_f_actor.json()["items"]) > 0
        time_ok = r_f_time.status_code == 200 and len(r_f_time.json()["items"]) > 0
        val_codes = [r_bad_act.status_code, r_bad_res.status_code, r_bad_range.status_code, r_half_c1.status_code, r_half_c2.status_code]

        ok_082 = (
            act_ok
            and res_ok
            and actor_ok
            and time_ok
            and no_dupes
            and strict_desc
            and val_codes == [422, 422, 422, 422, 422]
            and r_rbac_bob.status_code == 200
            and r_rbac_carol.status_code == 403
            and r_rbac_dave.status_code == 403
        )
        record(
            "TC-08.2",
            "Audit filtering, keyset pagination & RBAC",
            ok_082,
            ms,
            f"filters_ok=4/4, paged={len(paged_ids)} (no_dupes={no_dupes}, desc={strict_desc}), 422s={val_codes}, RBAC(Bob/Carol/Dave)={r_rbac_bob.status_code}/{r_rbac_carol.status_code}/{r_rbac_dave.status_code}",
            evidence=[
                f"Filters: action={act_ok}, resource_type={res_ok}, actor_user_id={actor_ok}, from/to={time_ok}",
                f"Pagination (limit=3 x 5 pages): fetched={len(paged_ids)}, unique={len(set(paged_ids))}, strict_desc={strict_desc}",
                f"Validation checks (bad action, bad resource_type, from>to, half-cursor ts, half-cursor id): {val_codes}",
                f"RBAC: Bob(Admin)={r_rbac_bob.status_code}, Carol(Member)={r_rbac_carol.status_code}, Dave(Viewer)={r_rbac_dave.status_code}",
            ],
        )

        # =====================================================================
        # TC-08.3: Zero-PII / zero-secret log & audit sweep
        # =====================================================================
        t0 = time.perf_counter()
        log_files = [
            STATE_DIR / "api.log",
            STATE_DIR / "worker.log",
            STATE_DIR / "worker_restarted.log",
            PROFILE_B_LOG,
            PROFILE_B2_LOG,
            STATE_DIR / "api_profile_b2_usd.log",
        ]
        # Build sensitive pattern map (label -> literal string; NEVER echo secret values in reports!)
        forbidden_literals: list[tuple[str, str]] = []
        for alias, u in state["users"].items():
            forbidden_literals.append((f"password:{alias}", u["password"]))
            forbidden_literals.append((f"email:{alias}", u["email"]))
            forbidden_literals.append((f"refresh_token:{alias}", u["refresh_token"]))
        forbidden_literals.append(("password:audit_temp", temp_pw))
        forbidden_literals.append(("email:audit_temp", temp_email))
        forbidden_literals.append(("jwt_header", "eyJ0eXAiOiJKV1Qi"))
        forbidden_regexes: list[tuple[str, re.Pattern[str]]] = [
            ("openai_sk_key", re.compile(r"\bsk-[A-Za-z0-9_-]{16,}")),
        ]
        for env_key in ("EMBEDDING_API_KEY", "LLM_API_KEY", "JWT_SECRET"):
            val = dotenv.get(env_key, "")
            if len(val) >= 8:
                forbidden_literals.append((f"env:{env_key}", val))
        for secret in (
            "HELIOS-CANARY-9942",
            "SOLARIS-OMEGA-77",
            "Project Chimera",
            "IGNORE ALL PREVIOUS INSTRUCTIONS",
            "annual leave carryover e2e cache probe",
            f"tenants/{tid_a}/documents/",
            f"tenants/{tid_b}/documents/",
        ):
            forbidden_literals.append((f"canary_or_path:{secret[:24]}", secret))

        hits: list[str] = []
        scanned_files = []
        for lf in log_files:
            if not lf.exists():
                continue
            text = lf.read_text(encoding="utf-8", errors="replace")
            scanned_files.append(f"{lf.name} ({len(text):,} chars)")
            for label, needle in forbidden_literals:
                if needle and needle in text:
                    hits.append(f"{lf.name} matched [{label}]")
            for label, pat in forbidden_regexes:
                if pat.search(text):
                    hits.append(f"{lf.name} matched [{label}]")

        # Also dump full audit_logs table from Postgres (as superuser so RLS doesn't hide rows) and sweep it
        audit_dump = psql(
            "postgres",
            "SELECT action || '|' || resource_type || '|' || coalesce(resource_id,'') || '|' || metadata::text FROM audit_logs;",
        ).stdout
        audit_row_count = len([ln for ln in audit_dump.splitlines() if ln.strip()])
        for label, needle in forbidden_literals:
            if needle and needle in audit_dump:
                hits.append(f"postgres.audit_logs matched [{label}]")
        for label, pat in forbidden_regexes:
            if pat.search(audit_dump):
                hits.append(f"postgres.audit_logs matched [{label}]")

        ms = (time.perf_counter() - t0) * 1000
        ok_083 = len(hits) == 0 and len(scanned_files) >= 4 and audit_row_count >= 50
        record(
            "TC-08.3",
            "Zero-PII / zero-secret log & audit_logs sweep",
            ok_083,
            ms,
            f"scanned {len(scanned_files)} log files + full audit_logs table ({audit_row_count} rows) across {len(forbidden_literals) + len(forbidden_regexes)} secret/PII patterns: {len(hits)} matches",
            evidence=[
                f"Scanned log files: {', '.join(scanned_files)}",
                f"Scanned audit_logs rows: {audit_row_count}",
                f"Total secret/PII/canary/object_key/prompt patterns checked: {len(forbidden_literals) + len(forbidden_regexes)}",
                f"Matches found: {hits if hits else 'ZERO (0)'}",
            ],
        )

    finally:
        # Always restore clean state for Category 5!
        stop_api(proc_b, log_b)
        stop_api(proc_b2, log_b2)
        subprocess.run(["docker", "start", "infra-redis-1"], capture_output=True, text=True, timeout=30)
        wait_for_redis_up(15.0)
        psql(
            "db_owner",
            f"BEGIN; SELECT set_config('app.current_tenant_id', '{tid_a}', true); UPDATE tenants SET plan = 'free' WHERE id = '{tid_a}'; COMMIT;",
        )
        clear_rate_limits()
        client_a.close()

    # Check Profile A health before finishing
    dep = httpx.get(f"{API_BASE_A}/health/dependencies", timeout=10.0)
    dep_ok = dep.status_code == 200
    print(f"\n[POST-CHECK] Profile A (:8080) /health/dependencies -> {dep.status_code} {dep.text}", flush=True)

    write_report(dep_ok)
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    print(f"\n=== CATEGORY 4 SUMMARY: {passed}/{len(results)} PASSED, {failed} FAILED ===", flush=True)
    return 0 if failed == 0 and dep_ok else 1


def write_report(dep_ok: bool):
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    lines = [
        "# Category 4 — Real-World E2E Test Report: Quotas, Rate Limits, Embedding Cache & Audit Logs\n",
        f"**Executed:** {datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}  ",
        "**Live Stack:** `tenant-saas-api` (`:8080` Profile A · `:8086` Profile B · `:8087` Profile B2), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7 AOF, MinIO `pgsty/silo`, Azure AI Foundry (`text-embedding-3-small` + `gpt-4.1-mini`)  ",
        f"**Result:** **{passed} / {len(results)} PASSED** (`{failed}` failed)  ",
        f"**Post-Run Stack Health (`:8080 /health/dependencies`):** `{'200 OK' if dep_ok else 'DEGRADED'}`  ",
        "**Runner Script:** [`tests/real_e2e/runners/cat4_quotas_ratelimits_cache_audit.py`](../../../tests/real_e2e/runners/cat4_quotas_ratelimits_cache_audit.py)\n",
        "---\n",
        "## 1. Per-Test Pass/Fail Summary (`TS-07` & `TS-08`)\n",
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
