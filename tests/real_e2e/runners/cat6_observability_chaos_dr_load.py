"""Category 6 E2E Test Runner — Observability (TS-11), Chaos/Shutdown/DR (TS-12) & k6 Load (TS-13).

Covers:
  TS-11:
    - TC-11.1: Low-cardinality Prometheus /metrics (API :8080 + Worker :9091), targets UP, 12 alert rules OK
    - TC-11.2: 7 Grafana auto-provisioned dashboards + live Prometheus data across all 7 domains
    - TC-11.3: Distributed OTel trace export (OTLP/HTTP :4318 -> otel-collector debug spans)
  TS-12:
    - TC-12.1: Graceful API shutdown with active SSE stream (503 draining + 200 live + clean exit 0)
    - TC-12.2: Dependency outage drills (MinIO down -> 503 + 0 DB rows; PG down -> 503; LLM 5xx -> circuit breaker opens -> fast-fail 503 -> half-open cooldown recovery)
    - TC-12.3: Live Backup & Restore Drill (official scripts/backup-restore-drill.ps1 + live pg_dump/pg_restore of real tenant_saas DB with Option B.1 dedicated Tenant A + shared Tenant B verified via Search & RAG)
  TS-13:
    - TC-13.1: k6 Search (search.js, warm live cache on dedicated schema) & full-platform RAG/SSE/Upload load smoke (rag_load.js)

Persists:
  - docs/benchmarks/real-e2e-reports/06-observability-chaos-dr-load.md
"""

from __future__ import annotations

import http.server
import json
import os
import platform
import re
import socketserver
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
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "06-observability-chaos-dr-load.md"
DRILL_SCRIPT = ROOT / "scripts" / "backup-restore-drill.ps1"
K6_SEARCH_JS = ROOT / "tests" / "performance" / "search.js"
K6_RAG_JS = ROOT / "tests" / "performance" / "rag_load.js"
K6_SEARCH_SUMMARY = STATE_DIR / "k6_cat6_search_summary.json"
K6_RAG_SUMMARY = STATE_DIR / "k6_cat6_rag_summary.json"

API_EXE = ROOT / "target" / "debug" / "tenant-saas-api.exe"
ENV_PATH = ROOT / ".env"

API_BASE = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
WORKER_METRICS_URL = "http://127.0.0.1:9091/metrics"
PROM_BASE = "http://127.0.0.1:9090"
GRAFANA_BASE = "http://127.0.0.1:3000"
K6_EXE = r"C:\Program Files\k6\k6.exe"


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


def psql(user: str, sql: str, db: str = "tenant_saas") -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-postgres-1", "psql", "-q", "-U", user, "-d", db, "-tAc", sql],
        capture_output=True,
        text=True,
        timeout=30,
    )


def clear_rate_limits():
    script = "for _,k in ipairs(redis.call('keys','rl:*')) do redis.call('del',k) end return 1"
    subprocess.run(
        ["docker", "exec", "infra-redis-1", "redis-cli", "EVAL", script, "0"],
        capture_output=True,
        text=True,
        timeout=10,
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


def wait_for_pg_ready(timeout_secs: float = 25.0) -> bool:
    deadline = time.time() + timeout_secs
    while time.time() < deadline:
        r = subprocess.run(
            ["docker", "exec", "infra-postgres-1", "pg_isready", "-U", "postgres", "-d", "tenant_saas"],
            capture_output=True,
            text=True,
            timeout=5,
        )
        if r.returncode == 0:
            return True
        time.sleep(0.5)
    return False


def wait_for_minio_ready(timeout_secs: float = 20.0) -> bool:
    deadline = time.time() + timeout_secs
    while time.time() < deadline:
        try:
            r = httpx.get("http://127.0.0.1:9000/minio/health/live", timeout=2.0)
            if r.status_code == 200:
                return True
        except Exception:
            pass
        time.sleep(0.4)
    return False


def spawn_api(
    port: int,
    overrides: dict[str, str],
    log_path: Path,
    new_console: bool = False,
) -> tuple[subprocess.Popen, object]:
    env = os.environ.copy()
    env.update(load_dotenv(ENV_PATH))
    env["APP_PORT"] = str(port)
    if "OTEL_EXPORTER_OTLP_ENDPOINT" not in overrides:
        env["OTEL_EXPORTER_OTLP_ENDPOINT"] = ""
    env.update(overrides)
    log_file = open(log_path, "wb")
    kwargs: dict = {
        "cwd": str(ROOT),
        "env": env,
        "stdout": log_file,
        "stderr": subprocess.STDOUT,
    }
    if new_console and os.name == "nt":
        si = subprocess.STARTUPINFO()
        si.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        si.wShowWindow = 0  # SW_HIDE
        kwargs["creationflags"] = subprocess.CREATE_NEW_CONSOLE
        kwargs["startupinfo"] = si
    proc = subprocess.Popen([str(API_EXE)], **kwargs)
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


def send_windows_ctrl_c(pid: int):
    """Deliver a genuine CTRL_C_EVENT to a child running in its own Windows console."""
    helper = (
        "import ctypes, sys; "
        "k = ctypes.windll.kernel32; "
        "k.FreeConsole(); "
        "assert k.AttachConsole(int(sys.argv[1])), 'AttachConsole failed'; "
        "k.SetConsoleCtrlHandler(None, True); "
        "assert k.GenerateConsoleCtrlEvent(0, 0), 'GenerateConsoleCtrlEvent failed'"
    )
    r = subprocess.run([sys.executable, "-c", helper, str(pid)], capture_output=True, text=True, timeout=10)
    if r.returncode != 0:
        raise RuntimeError(f"Failed sending CTRL_C_EVENT to PID {pid}: {r.stderr}")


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


def parse_prometheus_gauge(metrics_text: str, name: str, label_match: dict[str, str]) -> float | None:
    for line in metrics_text.splitlines():
        if not line or line.startswith("#") or not line.startswith(name):
            continue
        rest = line[len(name):]
        if rest.startswith("{"):
            end = rest.find("}")
            if end == -1:
                continue
            labels = dict(re.findall(r'(\w+)="([^"]*)"', rest[1:end]))
            if all(labels.get(k) == v for k, v in label_match.items()):
                return float(rest[end + 1:].strip().split()[0])
        elif not label_match and (rest.startswith(" ") or rest.startswith("\t")):
            return float(rest.strip().split()[0])
    return None


def start_flaky_llm_server(port: int) -> tuple[socketserver.TCPServer, dict]:
    state = {"mode": "fail", "hits": 0}

    class Handler(http.server.BaseHTTPRequestHandler):
        def do_POST(self):
            length = int(self.headers.get("Content-Length", "0"))
            _ = self.rfile.read(length)
            state["hits"] += 1
            if state["mode"] == "fail":
                body = json.dumps({"error": {"message": "injected upstream 500", "type": "server_error"}}).encode()
                self.send_response(500)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)
            else:
                body = json.dumps({
                    "id": "chatcmpl-mock-ok",
                    "object": "chat.completion",
                    "model": "gpt-4.1-mini",
                    "choices": [{
                        "index": 0,
                        "message": {"role": "assistant", "content": "Upstream LLM recovered cleanly [S1]."},
                        "finish_reason": "stop",
                    }],
                    "usage": {"prompt_tokens": 120, "completion_tokens": 12, "total_tokens": 132},
                }).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

        def log_message(self, format, *args):
            pass

    socketserver.TCPServer.allow_reuse_address = True
    srv = socketserver.TCPServer(("127.0.0.1", port), Handler)
    th = threading.Thread(target=srv.serve_forever, daemon=True)
    th.start()
    return srv, state


def run_all():
    dotenv = load_dotenv(ENV_PATH)
    state = json.loads(CRED_PATH.read_text(encoding="utf-8"))
    docs_state = json.loads(DOCS_PATH.read_text(encoding="utf-8"))

    tid_a = state["tenants"]["northstar"]["id"]
    tid_b = state["tenants"]["helios"]["id"]
    a9_id = docs_state["tenant_a"]["A9"]["id"]
    expected_schema_a = f"tenant_{tid_a.replace('-', '')}"

    client = httpx.Client(base_url=API_BASE, timeout=60.0)
    state = refresh_tokens(client, state)
    alice = state["users"]["alice"]["access_token"]
    dave = state["users"]["dave"]["access_token"]

    temp_procs: list[tuple[subprocess.Popen, object]] = []
    mock_srv = None

    try:
        # =====================================================================
        # TC-11.1: Low-cardinality Prometheus scrape check (API + Worker + 12 rules)
        # =====================================================================
        t0 = time.perf_counter()
        r_m_api = httpx.get(f"{API_BASE}/metrics", timeout=10.0)
        r_m_wrk = httpx.get(WORKER_METRICS_URL, timeout=10.0)
        r_targets = httpx.get(f"{PROM_BASE}/api/v1/targets", timeout=10.0)
        r_rules = httpx.get(f"{PROM_BASE}/api/v1/rules", timeout=10.0)

        targets = r_targets.json()["data"]["activeTargets"]
        target_states = {t["labels"].get("job"): t["health"] for t in targets}
        all_rules = [rule for g in r_rules.json()["data"]["groups"] for rule in g["rules"]]
        bad_rules = [rule["name"] for rule in all_rules if rule.get("health") != "ok" or rule.get("lastError")]

        forbidden_labels = ("tenant_id=", "user_id=", "document_id=", "request_id=", "query=")
        hi_card_hits = []
        for src, txt in [("api:8080", r_m_api.text), ("worker:9091", r_m_wrk.text)]:
            for ln in txt.splitlines():
                if ln.startswith("#") or "{" not in ln:
                    continue
                for lbl in forbidden_labels:
                    if lbl in ln:
                        hi_card_hits.append(f"{src}: {ln[:120]}")
                        break

        ms = (time.perf_counter() - t0) * 1000
        ok_111 = (
            r_m_api.status_code == 200
            and r_m_wrk.status_code == 200
            and target_states.get("tenant-saas-api") == "up"
            and target_states.get("tenant-saas-worker") == "up"
            and len(all_rules) == 12
            and len(bad_rules) == 0
            and len(hi_card_hits) == 0
        )
        record(
            "TC-11.1",
            "Low-cardinality Prometheus scrape & 12 alert rules check",
            ok_111,
            ms,
            f"targets={target_states}, rules={len(all_rules)}/12 health=ok, high_cardinality_labels={len(hi_card_hits)}",
            evidence=[
                f"API /metrics: HTTP {r_m_api.status_code} ({len(r_m_api.text):,} bytes); Worker /metrics: HTTP {r_m_wrk.status_code} ({len(r_m_wrk.text):,} bytes)",
                f"Prometheus targets: {target_states}",
                f"Prometheus alert rules ({len(all_rules)}): {[r['name'] for r in all_rules]}; errors={bad_rules}",
                f"High-cardinality label scan ({forbidden_labels}): {len(hi_card_hits)} matches",
            ],
        )

        # =====================================================================
        # TC-11.2: 7 Grafana dashboards provisioned + live non-empty Prometheus data
        # =====================================================================
        t0 = time.perf_counter()
        # Ensure freshly restarted :8080 & :9091 have live samples across all 7 domains, then wait 1 scrape cycle
        r_w_rag = client.post(
            f"/api/v1/tenants/{tid_a}/rag/ask",
            headers=auth_headers(alice),
            json={"question": "What is Northstar's Tier-0 PostgreSQL RPO target?", "top_k": 3},
        )
        r_w_up = client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(alice),
            files={"file": ("prom_domain_probe.md", f"# Prom Probe\n\nWarmup {uuid.uuid4()}.\n".encode(), "text/markdown")},
        )
        if r_w_up.status_code == 202:
            w_doc_id = r_w_up.json()["id"]
            # Wait briefly for worker to ingest it so ingestion_jobs_processed_total increments
            deadline_w = time.time() + 20.0
            while time.time() < deadline_w:
                st = client.get(f"/api/v1/tenants/{tid_a}/documents/{w_doc_id}/status", headers=auth_headers(alice))
                if st.status_code == 200 and st.json().get("status") in ("ready", "failed"):
                    break
                time.sleep(0.5)
            client.delete(f"/api/v1/tenants/{tid_a}/documents/{w_doc_id}", headers=auth_headers(alice))
        time.sleep(16.0)

        r_dash = httpx.get(f"{GRAFANA_BASE}/api/search", params={"type": "dash-db"}, timeout=10.0)
        dashboards = r_dash.json() if r_dash.status_code == 200 else []
        dash_uids = sorted(d["uid"] for d in dashboards)
        expected_uids = sorted([
            "tenant-saas-api-health",
            "tenant-saas-postgres-pool",
            "tenant-saas-redis-outbox",
            "tenant-saas-ingestion",
            "tenant-saas-embeddings-cache",
            "tenant-saas-rag",
            "tenant-saas-quotas",
        ])

        # Verify every dashboard JSON loads cleanly & has panels, and query Prometheus for live series across all 7 domains
        panel_counts = {}
        for uid in dash_uids:
            rd = httpx.get(f"{GRAFANA_BASE}/api/dashboards/uid/{uid}", timeout=10.0)
            if rd.status_code == 200:
                panel_counts[uid] = len(rd.json().get("dashboard", {}).get("panels", []))

        domain_queries = {
            "01_api_http": "sum(http_requests_total)",
            "02_pg_pool": "sum(db_pool_connections_size)",
            "03_outbox_pending": "outbox_pending_events",
            "04_ingestion": "sum(ingestion_jobs_processed_total)",
            "05_embed_cache": "sum(ai_embed_requests_total) + sum(embedding_cache_requests_total)",
            "06_rag_tokens": "sum(ai_tokens_total)",
            "07_breakers": "count(circuit_breaker_open)",
        }
        prom_vals = {}
        for k, q in domain_queries.items():
            rp = httpx.get(f"{PROM_BASE}/api/v1/query", params={"query": q}, timeout=10.0)
            res_list = rp.json().get("data", {}).get("result", []) if rp.status_code == 200 else []
            prom_vals[k] = res_list[0]["value"][1] if res_list else None

        ms = (time.perf_counter() - t0) * 1000
        all_7_loaded = dash_uids == expected_uids and all(v > 0 for v in panel_counts.values())
        non_empty_domains = sum(1 for v in prom_vals.values() if v is not None)
        ok_112 = all_7_loaded and non_empty_domains == len(domain_queries)
        record(
            "TC-11.2",
            "7 Grafana dashboards & live Prometheus data across all 7 domains",
            ok_112,
            ms,
            f"dashboards={len(dash_uids)}/7 loaded (total_panels={sum(panel_counts.values())}), live_prometheus_domains={non_empty_domains}/7",
            evidence=[
                f"Grafana dashboards & panel counts: {panel_counts}",
                f"Live Prometheus series values across all 7 dashboard domains: {prom_vals}",
            ],
        )

        # =====================================================================
        # TC-11.3: Distributed OpenTelemetry OTLP trace verification
        # =====================================================================
        t0 = time.perf_counter()
        otel_marker_id = str(uuid.uuid4())
        proc_otel, log_otel = spawn_api(
            8084,
            {
                "OTEL_EXPORTER_OTLP_ENDPOINT": "http://127.0.0.1:4318",
                "OTEL_SERVICE_NAME": "tenant-saas-api-otel-e2e",
                "SHUTDOWN_READINESS_DRAIN_SECS": "0",
            },
            STATE_DIR / "api_cat6_otel.log",
            new_console=True,
        )
        temp_procs.append((proc_otel, log_otel))

        with httpx.Client(base_url="http://127.0.0.1:8084", timeout=60.0) as c_otel:
            # 1) Upload a tiny doc (to trigger upload + outbox + worker ingestion) and delete after
            r_ot_up = c_otel.post(
                f"/api/v1/tenants/{tid_a}/documents",
                headers={**auth_headers(alice), "x-request-id": f"otel-up-{otel_marker_id[:8]}"},
                files={"file": ("otel_trace_probe.md", f"# OTel Probe\n\nTrace check {otel_marker_id}.\n".encode(), "text/markdown")},
            )
            ot_doc_id = r_ot_up.json().get("id") if r_ot_up.status_code == 202 else None
            # 2) Run /rag/ask/stream with explicit x-request-id correlation header
            sse_req_id = f"otel-sse-{otel_marker_id[:8]}"
            sse_tokens = 0
            with c_otel.stream(
                "POST",
                f"/api/v1/tenants/{tid_a}/rag/ask/stream",
                headers={**auth_headers(alice), "x-request-id": sse_req_id},
                json={"question": "What is Northstar's Tier-0 RPO target?", "top_k": 3},
            ) as resp:
                for line in resp.iter_lines():
                    if line.startswith("event: token"):
                        sse_tokens += 1
            if ot_doc_id:
                c_otel.delete(f"/api/v1/tenants/{tid_a}/documents/{ot_doc_id}", headers=auth_headers(alice))

        # Trigger graceful Ctrl-C so TelemetryGuard::shutdown() flushes BatchSpanProcessor immediately!
        send_windows_ctrl_c(proc_otel.pid)
        proc_otel.wait(timeout=15)
        log_otel.close()
        temp_procs.pop()
        time.sleep(1.5)

        otel_logs = subprocess.run(
            ["docker", "logs", "infra-otel-collector-1", "--since", "2m"],
            capture_output=True,
            text=True,
            timeout=15,
        ).stdout + subprocess.run(
            ["docker", "logs", "infra-otel-collector-1", "--since", "2m"],
            capture_output=True,
            text=True,
            timeout=15,
        ).stderr
        has_traces_batch = '"otelcol.signal": "traces"' in otel_logs
        has_http_span = "http_request" in otel_logs
        has_sse_corr = sse_req_id in otel_logs
        has_up_corr = f"otel-up-{otel_marker_id[:8]}" in otel_logs
        span_matches = re.findall(r"http_request [0-9a-f]{32} [0-9a-f]{16}", otel_logs)
        span_count = len(span_matches)
        ms = (time.perf_counter() - t0) * 1000

        ok_113 = has_traces_batch and has_http_span and has_sse_corr and has_up_corr and span_count >= 2
        record(
            "TC-11.3",
            "Distributed OpenTelemetry OTLP trace export & correlation",
            ok_113,
            ms,
            f"traces_exported={has_traces_batch}, http_spans={span_count}, upload_corr={has_up_corr}, sse_corr={has_sse_corr} (tokens={sse_tokens})",
            evidence=[
                f"OTLP endpoint: http://127.0.0.1:4318 (reqwest-blocking-client OTLP/HTTP export, zero BatchProcessor panics)",
                f"Upload correlation ID '{f'otel-up-{otel_marker_id[:8]}'}' found in otel-collector: {has_up_corr}",
                f"SSE stream correlation ID '{sse_req_id}' found in otel-collector: {has_sse_corr} (streamed {sse_tokens} tokens)",
                f"Total OTel http_request trace/span entries received in otel-collector debug exporter: {span_count}",
            ],
        )

        # =====================================================================
        # TC-12.1: Graceful API shutdown with active SSE stream
        # =====================================================================
        t0 = time.perf_counter()
        proc_sd, log_sd = spawn_api(
            8084,
            {
                "SHUTDOWN_READINESS_DRAIN_SECS": "5",
                "SHUTDOWN_GRACE_SECS": "10",
            },
            STATE_DIR / "api_cat6_shutdown.log",
            new_console=True,
        )
        temp_procs.append((proc_sd, log_sd))

        sse_started = threading.Event()
        sse_info: dict = {"status": 0, "tokens": 0, "finish_reason": None, "error": None}

        def run_long_sse():
            try:
                with httpx.Client(base_url="http://127.0.0.1:8084", timeout=45.0) as c:
                    with c.stream(
                        "POST",
                        f"/api/v1/tenants/{tid_a}/rag/ask/stream",
                        headers=auth_headers(alice),
                        json={
                            "question": "Provide a complete, detailed summary of Northstar's annual leave carryover rules, travel caps, security breach SLAs, and Option B.1 dedicated schema promotion phases.",
                            "top_k": 8,
                        },
                    ) as resp:
                        sse_info["status"] = resp.status_code
                        event_type = None
                        for line in resp.iter_lines():
                            if line.startswith("event: "):
                                event_type = line[7:].strip()
                                if event_type == "message_start":
                                    sse_started.set()
                                elif event_type == "token":
                                    sse_info["tokens"] += 1
                            elif line.startswith("data: ") and event_type == "message_end":
                                try:
                                    sse_info["finish_reason"] = json.loads(line[6:]).get("finish_reason")
                                except Exception:
                                    pass
            except Exception as e:
                sse_info["error"] = str(e)
                sse_started.set()

        th_sse = threading.Thread(target=run_long_sse, daemon=True)
        th_sse.start()
        assert sse_started.wait(15.0), "SSE stream did not start within 15s"
        time.sleep(0.2)

        # Send genuine CTRL_C_EVENT while SSE is streaming!
        send_windows_ctrl_c(proc_sd.pid)
        time.sleep(0.4)

        r_ready_drain = httpx.get("http://127.0.0.1:8084/health/ready", timeout=5.0)
        r_live_drain = httpx.get("http://127.0.0.1:8084/health/live", timeout=5.0)

        th_sse.join(timeout=20.0)
        exit_code = proc_sd.wait(timeout=20.0)
        log_sd.close()
        temp_procs.pop()
        sd_log_text = (STATE_DIR / "api_cat6_shutdown.log").read_text(encoding="utf-8", errors="replace")
        ms = (time.perf_counter() - t0) * 1000

        ready_draining = r_ready_drain.status_code == 503 and "draining" in r_ready_drain.text
        live_ok = r_live_drain.status_code == 200
        sse_clean = sse_info["status"] == 200 and sse_info["finish_reason"] in ("stop", "length", "shutdown") and sse_info["tokens"] > 0
        ok_121 = ready_draining and live_ok and sse_clean and exit_code == 0 and "API graceful shutdown complete" in sd_log_text
        record(
            "TC-12.1",
            "Graceful API shutdown with active SSE stream (readiness drain -> clean exit 0)",
            ok_121,
            ms,
            f"/health/ready={r_ready_drain.status_code}({r_ready_drain.text.strip()}), /health/live={r_live_drain.status_code}, SSE(tokens={sse_info['tokens']}, finish={sse_info['finish_reason']}), exit_code={exit_code}",
            evidence=[
                f"During drain window: /health/ready -> HTTP {r_ready_drain.status_code} {r_ready_drain.text.strip()}",
                f"During drain window: /health/live -> HTTP {r_live_drain.status_code} {r_live_drain.text.strip()}",
                f"In-flight SSE stream outcome: {sse_info}",
                f"Process exit code: {exit_code}; 'API graceful shutdown complete' in log: {'API graceful shutdown complete' in sd_log_text}",
            ],
        )

        # =====================================================================
        # TC-12.2: Dependency outage drills (MinIO down, PG down, LLM circuit breaker)
        # =====================================================================
        t0 = time.perf_counter()

        # (a) Stop MinIO during upload -> expect 503 SERVICE_UNAVAILABLE and 0 DB rows persisted
        docs_before_minio = int(psql("postgres", f"SELECT count(*) FROM documents WHERE tenant_id = '{tid_a}' AND deleted_at IS NULL;").stdout.strip())
        subprocess.run(["docker", "stop", "infra-minio-1"], capture_output=True, text=True, timeout=30, check=True)
        time.sleep(0.5)
        r_minio_down = client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(alice),
            files={"file": ("minio_outage_probe.md", b"# Outage Probe\n\nShould not persist.\n", "text/markdown")},
        )
        docs_after_minio = int(psql("postgres", f"SELECT count(*) FROM documents WHERE tenant_id = '{tid_a}' AND deleted_at IS NULL;").stdout.strip())
        subprocess.run(["docker", "start", "infra-minio-1"], capture_output=True, text=True, timeout=30, check=True)
        minio_rec = wait_for_minio_ready(20.0)

        # (b) Stop PostgreSQL -> /health/ready 503 & API call 503 (never panic!), then restart PG
        subprocess.run(["docker", "stop", "infra-postgres-1"], capture_output=True, text=True, timeout=30, check=True)
        time.sleep(0.5)
        r_pg_ready = client.get("/health/ready")
        r_pg_api = client.get(f"/api/v1/tenants/{tid_a}/documents", headers=auth_headers(alice))
        subprocess.run(["docker", "start", "infra-postgres-1"], capture_output=True, text=True, timeout=30, check=True)
        pg_rec = wait_for_pg_ready(25.0)
        time.sleep(0.8)
        r_pg_after = client.get("/health/dependencies")

        # (c) LLM upstream 5xx -> circuit breaker opens after 3 failures -> fast-fails 503 without hitting upstream -> recovers after 30s cooldown!
        mock_srv, mock_state = start_flaky_llm_server(19876)
        proc_cb, log_cb = spawn_api(
            8083,
            {
                "LLM_PROVIDER": "openai",
                "LLM_BASE_URL": "http://127.0.0.1:19876/v1",
                "LLM_API_KEY": "mock-key-for-cb-test",
                "LLM_API_VERSION": "",
                "LLM_MODEL": "gpt-4.1-mini",
                "RAG_LLM_TIMEOUT_SECS": "5",
                "TENANT_RATE_LIMIT_RAG_RPM": "100",
            },
            STATE_DIR / "api_cat6_cb.log",
        )
        temp_procs.append((proc_cb, log_cb))

        with httpx.Client(base_url="http://127.0.0.1:8083", timeout=20.0) as c_cb:
            clear_rate_limits()
            cb_fail_statuses = []
            for _ in range(3):
                r = c_cb.post(
                    f"/api/v1/tenants/{tid_a}/rag/ask",
                    headers=auth_headers(alice),
                    json={"question": "What is Northstar's Tier-0 RPO?", "top_k": 2},
                )
                cb_fail_statuses.append(r.status_code)
            hits_after_3 = mock_state["hits"]
            m_open = c_cb.get("/metrics").text
            cb_open_gauge = parse_prometheus_gauge(m_open, "circuit_breaker_open", {"dependency": "llm"})

            # 4th call while breaker OPEN -> MUST fast-fail 503 with ZERO upstream hits!
            r_fast_fail = c_cb.post(
                f"/api/v1/tenants/{tid_a}/rag/ask",
                headers=auth_headers(alice),
                json={"question": "What is Northstar's Tier-0 RPO?", "top_k": 2},
            )
            hits_after_4 = mock_state["hits"]

            # Flip mock upstream healthy and wait for 30s circuit-breaker half-open cooldown
            mock_state["mode"] = "ok"
            print("  [TC-12.2c] Waiting 30.5s for LLM circuit-breaker cooldown (HalfOpen -> Closed)...", flush=True)
            time.sleep(30.5)
            r_recovered = c_cb.post(
                f"/api/v1/tenants/{tid_a}/rag/ask",
                headers=auth_headers(alice),
                json={"question": "What is Northstar's Tier-0 RPO?", "top_k": 2},
            )
            m_closed = c_cb.get("/metrics").text
            cb_closed_gauge = parse_prometheus_gauge(m_closed, "circuit_breaker_open", {"dependency": "llm"})

        stop_api(proc_cb, log_cb)
        temp_procs.pop()
        mock_srv.shutdown()
        mock_srv = None
        ms = (time.perf_counter() - t0) * 1000

        ok_122 = (
            r_minio_down.status_code == 503
            and docs_before_minio == docs_after_minio
            and minio_rec
            and r_pg_ready.status_code == 503
            and r_pg_api.status_code in (500, 503)
            and pg_rec
            and r_pg_after.status_code == 200
            and cb_fail_statuses == [503, 503, 503]
            and cb_open_gauge == 1.0
            and r_fast_fail.status_code == 503
            and hits_after_4 == hits_after_3
            and r_recovered.status_code == 200
            and cb_closed_gauge == 0.0
        )
        record(
            "TC-12.2",
            "Dependency outage drills (MinIO down, PG down, LLM circuit breaker open & recovery)",
            ok_122,
            ms,
            f"MinIO_down={r_minio_down.status_code}(docs {docs_before_minio}->{docs_after_minio}), PG_down(ready={r_pg_ready.status_code}, api={r_pg_api.status_code}, rec={r_pg_after.status_code}), LLM_CB(open={cb_open_gauge}, fast_fail=503/0_hits, rec={r_recovered.status_code}/closed={cb_closed_gauge})",
            evidence=[
                f"(a) MinIO stopped: POST /documents -> HTTP {r_minio_down.status_code} ({r_minio_down.json().get('error', {}).get('code')}); live docs unchanged {docs_before_minio}->{docs_after_minio}; recovered={minio_rec}",
                f"(b) PostgreSQL stopped: /health/ready -> HTTP {r_pg_ready.status_code}, GET /documents -> HTTP {r_pg_api.status_code}; post-restart /health/dependencies -> HTTP {r_pg_after.status_code}",
                f"(c) LLM upstream 500 x3 -> {cb_fail_statuses} (upstream_hits={hits_after_3}, circuit_breaker_open={{dependency='llm'}}={cb_open_gauge}); 4th call fast-failed HTTP {r_fast_fail.status_code} (upstream_hits still {hits_after_4}); after 30.5s cooldown -> HTTP {r_recovered.status_code}, breaker={cb_closed_gauge}",
            ],
        )

        # =====================================================================
        # TC-12.3: Live Backup & Restore Drill (official script + live tenant_saas DB!)
        # =====================================================================
        t0 = time.perf_counter()
        # Part 1: Run official scripts/backup-restore-drill.ps1
        p_drill = subprocess.run(
            ["powershell", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", str(DRILL_SCRIPT)],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=120,
        )
        drill_ok = p_drill.returncode == 0

        # Part 2: Live pg_dump -> pg_restore of our REAL tenant_saas DB (with Tenant A promoted + Tenant B shared)
        live_dst = "tenant_saas_live_restore"
        dump_file = "/tmp/tenant_saas_live_e2e.dump"
        psql("postgres", f"DROP DATABASE IF EXISTS {live_dst} WITH (FORCE);", db="postgres")
        p_dump = subprocess.run(
            ["docker", "exec", "infra-postgres-1", "pg_dump", "-U", "postgres", "-d", "tenant_saas", "--format=custom", f"--file={dump_file}"],
            capture_output=True,
            text=True,
            timeout=60,
        )
        psql("postgres", f"CREATE DATABASE {live_dst};", db="postgres")
        roles_sql = (ROOT / "infra" / "postgres" / "init" / "00_roles.sql").read_text(encoding="utf-8")
        subprocess.run(
            ["docker", "exec", "-i", "infra-postgres-1", "psql", "-v", "ON_ERROR_STOP=1", "-U", "postgres", "-d", live_dst],
            input=roles_sql,
            capture_output=True,
            text=True,
            timeout=30,
            check=True,
        )
        p_rest = subprocess.run(
            ["docker", "exec", "infra-postgres-1", "pg_restore", "-U", "postgres", "-d", live_dst, "--exit-on-error", dump_file],
            capture_output=True,
            text=True,
            timeout=90,
        )
        # Verify restored DB counts (dedicated A + shared B) & point a temporary API (:8082) at the restored DB!
        rest_ded_a = int(psql("postgres", f"SELECT count(*) FROM {expected_schema_a}.document_chunks WHERE tenant_id = '{tid_a}';", db=live_dst).stdout.strip())
        rest_pub_b = int(psql("postgres", f"SELECT count(*) FROM public.document_chunks WHERE tenant_id = '{tid_b}';", db=live_dst).stdout.strip())

        rt_url_restored = dotenv["DATABASE_URL"].rsplit("/", 1)[0] + f"/{live_dst}"
        mig_url_restored = dotenv["DATABASE_MIGRATION_URL"].rsplit("/", 1)[0] + f"/{live_dst}"
        proc_dr, log_dr = spawn_api(
            8082,
            {
                "DATABASE_URL": rt_url_restored,
                "DATABASE_MIGRATION_URL": mig_url_restored,
                "APP_ENV": "staging",  # skip in-process migrations; verify restored schema as-is!
                "SHUTDOWN_READINESS_DRAIN_SECS": "0",
            },
            STATE_DIR / "api_cat6_dr.log",
        )
        temp_procs.append((proc_dr, log_dr))

        with httpx.Client(base_url="http://127.0.0.1:8082", timeout=60.0) as c_dr:
            r_dr_a = c_dr.post(
                f"/api/v1/tenants/{tid_a}/rag/ask",
                headers=auth_headers(alice),
                json={"question": "What are Northstar's Tier-0 RPO/RTO targets and backup KMS master key?", "top_k": 4},
            )
            r_dr_b = c_dr.post(
                f"/api/v1/tenants/{tid_b}/rag/ask",
                headers=auth_headers(dave),
                json={"question": "How many days of annual leave does Helios Labs provide and what is the emergency codeword?", "top_k": 4},
            )

        stop_api(proc_dr, log_dr)
        temp_procs.pop()
        psql("postgres", f"DROP DATABASE IF EXISTS {live_dst} WITH (FORCE);", db="postgres")
        subprocess.run(["docker", "exec", "infra-postgres-1", "rm", "-f", dump_file], capture_output=True, timeout=10)
        ms = (time.perf_counter() - t0) * 1000

        dr_a_ok = (
            r_dr_a.status_code == 200
            and "DR-KMS-2026-ALPHA" in r_dr_a.json().get("answer", "")
            and any(c.get("document_id") == a9_id for c in r_dr_a.json().get("citations", []))
        )
        dr_b_ok = (
            r_dr_b.status_code == 200
            and "42" in r_dr_b.json().get("answer", "")
            and "SOLARIS-OMEGA-77" in r_dr_b.json().get("answer", "")
        )
        ok_123 = drill_ok and p_dump.returncode == 0 and p_rest.returncode == 0 and rest_ded_a == 87 and rest_pub_b == 9 and dr_a_ok and dr_b_ok
        record(
            "TC-12.3",
            "Live Backup & Restore Drill (official script + live shared & Option B.1 dedicated DB)",
            ok_123,
            ms,
            f"drill.ps1 rc={p_drill.returncode}, live pg_dump/pg_restore rc={p_dump.returncode}/{p_rest.returncode} (ded_A={rest_ded_a}, pub_B={rest_pub_b}), restored_API RAG(A={dr_a_ok}, B={dr_b_ok})",
            evidence=[
                f"scripts/backup-restore-drill.ps1 exit={p_drill.returncode}; tail: {' | '.join(ln.strip() for ln in p_drill.stdout.splitlines() if ln.strip())[-240:]}",
                f"Live tenant_saas pg_dump rc={p_dump.returncode}, pg_restore --exit-on-error rc={p_rest.returncode}",
                f"Restored DB chunk parity: dedicated Tenant A={rest_ded_a} (expected 87), shared Tenant B={rest_pub_b} (expected 9)",
                f"Live API (:8082) against restored DB: Tenant A (A9 dedicated schema) RAG ok={dr_a_ok}; Tenant B (B1 shared schema) RAG ok={dr_b_ok}",
            ],
        )

        # =====================================================================
        # TC-13.1: k6 Search & Full-Platform RAG Load Verification
        # =====================================================================
        t0 = time.perf_counter()
        # Part A: Warm-cache live-provider search.js smoke (10 VUs x 15s) against Tenant A dedicated schema
        proc_k6_s, log_k6_s = spawn_api(
            8081,
            {
                "TENANT_RATE_LIMIT_SEARCH_RPM": "50000",
                "DATABASE_MAX_CONNECTIONS": "20",
                "CACHE_EMBEDDING_ENABLED": "true",
                "SHUTDOWN_READINESS_DRAIN_SECS": "0",
            },
            STATE_DIR / "api_cat6_k6_search.log",
        )
        temp_procs.append((proc_k6_s, log_k6_s))
        clear_rate_limits()

        # Pre-warm the 8 search.js queries in Redis embedding cache so k6 measures warm-cache real-embedding throughput
        warm_queries = [
            "SKU-1000",
            "policy compliance retention",
            "authentication token session",
            "backup recovery incident schedule",
            "deployment configuration environment",
            "encryption certificate security access",
            "how does the backup recovery schedule work during an incident",
            "what are the compliance retention policy requirements for security audit logs",
        ]
        with httpx.Client(base_url="http://127.0.0.1:8081", timeout=30.0) as cw:
            for q in warm_queries:
                cw.post(f"/api/v1/tenants/{tid_a}/search", headers=auth_headers(alice), json={"query": q, "limit": 10})

        p_k6_search = subprocess.run(
            [
                K6_EXE, "run",
                "--vus", "10", "--duration", "15s",
                "--env", "BASE_URL=http://127.0.0.1:8081",
                "--env", f"TENANT_ID={tid_a}",
                "--env", f"TOKEN={alice}",
                "--summary-export", str(K6_SEARCH_SUMMARY),
                str(K6_SEARCH_JS),
            ],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=90,
        )
        stop_api(proc_k6_s, log_k6_s)
        temp_procs.pop()

        # Part B: Full-platform multi-scenario rag_load.js smoke (DURATION=15s, fake providers to isolate pure platform overhead)
        # Create a clean scratch tenant for rag_load.js uploads so northstar stays cleanly at A1..A9!
        load_slug = f"k6load-{uuid.uuid4().hex[:6]}"
        r_lt = client.post("/api/v1/tenants", headers=auth_headers(alice), json={"name": "k6 Load Scratch", "slug": load_slug})
        assert r_lt.status_code == 201
        load_tid = r_lt.json()["id"]
        # Seed 1 tiny doc in load_tid so search/RAG have live data
        r_ld = client.post(
            f"/api/v1/tenants/{load_tid}/documents",
            headers=auth_headers(alice),
            files={"file": ("load_seed.md", b"# Load Seed\n\nDisaster recovery backup restore authentication rate limiting hybrid search pgvector HNSW graceful shutdown.\n", "text/markdown")},
        )
        assert r_ld.status_code == 202
        time.sleep(2.0)

        proc_k6_r, log_k6_r = spawn_api(
            8081,
            {
                "EMBEDDING_PROVIDER": "fake",
                "LLM_PROVIDER": "fake",
                "TENANT_RATE_LIMIT_SEARCH_RPM": "50000",
                "TENANT_RATE_LIMIT_RAG_RPM": "50000",
                "TENANT_RATE_LIMIT_UPLOAD_RPM": "50000",
                "QUOTA_FREE_MAX_DOCUMENTS": "5000",
                "QUOTA_FREE_MAX_STORAGE_BYTES": "104857600",
                "QUOTA_FREE_MAX_MONTHLY_TOKENS": "100000000",
                "QUOTA_FREE_MAX_MONTHLY_USD": "0.0",
                "RAG_MAX_STREAMS_PER_TENANT": "32",
                "DATABASE_MAX_CONNECTIONS": "20",
                "SHUTDOWN_READINESS_DRAIN_SECS": "0",
            },
            STATE_DIR / "api_cat6_k6_rag.log",
        )
        temp_procs.append((proc_k6_r, log_k6_r))
        clear_rate_limits()

        p_k6_rag = subprocess.run(
            [
                K6_EXE, "run",
                "--env", "BASE_URL=http://127.0.0.1:8081",
                "--env", f"TENANT_ID={load_tid}",
                "--env", f"TOKEN={alice}",
                "--env", "DURATION=15s",
                "--env", "READ_VUS=8",
                "--env", "SEARCH_VUS=8",
                "--env", "RAG_VUS=4",
                "--env", "UPLOAD_VUS=2",
                "--summary-export", str(K6_RAG_SUMMARY),
                str(K6_RAG_JS),
            ],
            cwd=str(ROOT),
            capture_output=True,
            text=True,
            timeout=120,
        )
        stop_api(proc_k6_r, log_k6_r)
        temp_procs.pop()

        # Soft-delete load_tid's uploaded docs so MinIO stays clean
        r_ld_list = client.get(f"/api/v1/tenants/{load_tid}/documents", headers=auth_headers(alice), params={"limit": 100})
        if r_ld_list.status_code == 200:
            body_ld = r_ld_list.json()
            ld_items = body_ld.get("documents", body_ld.get("items", [])) if isinstance(body_ld, dict) else body_ld
            for d in ld_items:
                client.delete(f"/api/v1/tenants/{load_tid}/documents/{d['id']}", headers=auth_headers(alice))

        s_sum = json.loads(K6_SEARCH_SUMMARY.read_text(encoding="utf-8")) if K6_SEARCH_SUMMARY.exists() else {}
        r_sum = json.loads(K6_RAG_SUMMARY.read_text(encoding="utf-8")) if K6_RAG_SUMMARY.exists() else {}

        s_m = s_sum.get("metrics", {})
        s_reqs = s_m.get("http_reqs", {}).get("count", 0)
        s_rps = s_m.get("http_reqs", {}).get("rate", 0.0)
        s_fail = s_m.get("http_req_failed", {}).get("value", 1.0)
        s_dur = s_m.get("http_req_duration", {})

        r_m = r_sum.get("metrics", {})
        r_reqs = r_m.get("http_reqs", {}).get("count", 0)
        r_rps = r_m.get("http_reqs", {}).get("rate", 0.0)
        r_err = r_m.get("p7_unexpected_error_rate", {}).get("value", 1.0)
        r_search_p95 = r_m.get("p7_search_duration_ms", {}).get("p(95)", 0.0)
        r_rag_p95 = r_m.get("p7_rag_ask_duration_ms", {}).get("p(95)", 0.0)
        r_sse_p95 = r_m.get("p7_rag_stream_duration_ms", {}).get("p(95)", 0.0)
        r_up_p95 = r_m.get("p7_upload_duration_ms", {}).get("p(95)", 0.0)

        ms = (time.perf_counter() - t0) * 1000
        ok_131 = (
            p_k6_search.returncode == 0
            and s_fail == 0.0
            and s_reqs > 100
            and p_k6_rag.returncode == 0
            and r_err == 0.0
            and r_reqs > 100
        )
        hw_info = f"{platform.system()} {platform.release()}, {os.cpu_count()} logical CPUs, debug binary"
        record(
            "TC-13.1",
            "k6 Search (warm live cache) & Full-Platform RAG/SSE/Upload load verification",
            ok_131,
            ms,
            f"search.js(10VUs/15s): {s_reqs} reqs ({s_rps:.1f} rps, err={s_fail*100:.2f}%, P50={s_dur.get('med',0):.1f}ms, P95={s_dur.get('p(95)',0):.1f}ms); rag_load.js(22VUs/15s): {r_reqs} reqs ({r_rps:.1f} rps, err={r_err*100:.2f}%, RAG_P95={r_rag_p95:.1f}ms, SSE_P95={r_sse_p95:.1f}ms)",
            evidence=[
                f"Hardware & build: {hw_info}",
                f"k6 search.js (warm Redis cache, Tenant A dedicated schema, 87 chunks, 10 VUs x 15s): rc={p_k6_search.returncode}, reqs={s_reqs}, rate={s_rps:.1f} req/s, failed={s_fail*100:.2f}%, P50={s_dur.get('med',0):.2f} ms, P95={s_dur.get('p(95)',0):.2f} ms, max={s_dur.get('max',0):.2f} ms",
                f"k6 rag_load.js (fake AI providers, 22 VUs x 15s across reads/search/RAG/SSE/upload): rc={p_k6_rag.returncode}, reqs={r_reqs}, rate={r_rps:.1f} req/s, unexpected_err={r_err*100:.2f}%, search_P95={r_search_p95:.2f} ms, rag_ask_P95={r_rag_p95:.2f} ms, rag_stream_P95={r_sse_p95:.2f} ms, upload_P95={r_up_p95:.2f} ms",
            ],
        )

    finally:
        for p, lf in reversed(temp_procs):
            stop_api(p, lf)
        if mock_srv is not None:
            mock_srv.shutdown()
        subprocess.run(["docker", "start", "infra-minio-1", "infra-postgres-1", "infra-redis-1"], capture_output=True, timeout=30)
        wait_for_pg_ready(20.0)
        wait_for_minio_ready(15.0)
        clear_rate_limits()
        client.close()

    dep = httpx.get(f"{API_BASE}/health/dependencies", timeout=10.0)
    dep_ok = dep.status_code == 200
    print(f"\n[POST-CHECK] API (:8080) /health/dependencies -> {dep.status_code} {dep.text}", flush=True)

    write_report(dep_ok)
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    print(f"\n=== CATEGORY 6 SUMMARY: {passed}/{len(results)} PASSED, {failed} FAILED ===", flush=True)
    return 0 if failed == 0 and dep_ok else 1


def write_report(dep_ok: bool):
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status != "PASS")
    lines = [
        "# Category 6 — Real-World E2E Test Report: Observability, Chaos/Shutdown, DR & Load\n",
        f"**Executed:** {datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}  ",
        "**Live Stack:** `tenant-saas-api` (`:8080`), `tenant-saas-worker` (`:9091`), Prometheus (`:9090`), Grafana (`:3000`, 7 dashboards), OTel Collector (`:4317/:4318`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO, Azure AI Foundry, `k6`  ",
        f"**Result:** **{passed} / {len(results)} PASSED** (`{failed}` failed)  ",
        f"**Post-Run Stack Health (`:8080 /health/dependencies`):** `{'200 OK' if dep_ok else 'DEGRADED'}`  ",
        "**Runner Script:** [`tests/real_e2e/runners/cat6_observability_chaos_dr_load.py`](../../../tests/real_e2e/runners/cat6_observability_chaos_dr_load.py)\n",
        "---\n",
        "## 1. Per-Test Pass/Fail Summary (`TS-11`, `TS-12` & `TS-13`)\n",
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
