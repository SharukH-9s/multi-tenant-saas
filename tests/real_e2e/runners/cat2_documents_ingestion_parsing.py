"""Category 2 E2E Test Runner — Document Upload, Validation (D9), Dedup,
Pagination, Soft Delete, Async Ingestion, Isolated PDF Parsing, p4-v2 Chunking,
Worker Crash Lease Reclaim & Redis Outage Outbox Durability.

Covers:
  TS-03: TC-03.1 .. TC-03.7
  TS-04: TC-04.1 .. TC-04.6

Persists:
  - tests/real_e2e/state/documents.json (ingested A1-A8 & B1-B2 document IDs for Categories 3-6)
  - docs/benchmarks/real-e2e-reports/02-documents-ingestion-parsing.md
"""

from __future__ import annotations

import concurrent.futures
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
CORPUS = ROOT / "tests" / "real_e2e" / "corpus"
STATE_DIR = ROOT / "tests" / "real_e2e" / "state"
CRED_PATH = STATE_DIR / "credentials.json"
DOCS_STATE_PATH = STATE_DIR / "documents.json"
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "02-documents-ingestion-parsing.md"

API_BASE = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
MINIO_BASE = os.environ.get("E2E_MINIO_BASE", "http://127.0.0.1:9000")
WORKER_EXE = ROOT / "target" / "debug" / "tenant-saas-worker.exe"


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


def psql(user: str, sql: str) -> subprocess.CompletedProcess:
    return subprocess.run(
        ["docker", "exec", "infra-postgres-1", "psql", "-U", user, "-d", "tenant_saas", "-tAc", sql],
        capture_output=True,
        text=True,
        timeout=20,
    )


def clear_rate_limits():
    """Clear only rate-limit keys in Redis between heavy sub-tests so default 30 RPM doesn't stall Category 2."""
    script = "for _,k in ipairs(redis.call('keys','rl:*')) do redis.call('del',k) end return 1"
    subprocess.run(
        ["docker", "exec", "infra-redis-1", "redis-cli", "EVAL", script, "0"],
        capture_output=True,
        text=True,
        timeout=10,
    )


def minio_count_objects() -> int:
    r = subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "ls", "--recursive", "local/tenant-documents"],
        capture_output=True,
        text=True,
        timeout=15,
    )
    return len([ln for ln in r.stdout.splitlines() if ln.strip()])


def minio_stat(key: str) -> bool:
    r = subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "stat", f"local/tenant-documents/{key}"],
        capture_output=True,
        text=True,
        timeout=15,
    )
    return r.returncode == 0


def auth_headers(token: str) -> dict[str, str]:
    return {"Authorization": f"Bearer {token}"}


def refresh_all_tokens(client: httpx.Client, state: dict) -> dict:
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


def upload_file(
    client: httpx.Client,
    tid: str,
    token: str,
    path: Path | None = None,
    raw_bytes: bytes | None = None,
    filename: str | None = None,
    title: str | None = None,
    content_type: str = "application/octet-stream",
) -> httpx.Response:
    data = raw_bytes if raw_bytes is not None else path.read_bytes()
    fname = filename if filename is not None else path.name
    files = [("file", (fname, data, content_type))]
    if title is not None:
        files.append(("title", (None, title)))
    return client.post(f"/api/v1/tenants/{tid}/documents", headers=auth_headers(token), files=files)


def poll_status(
    client: httpx.Client,
    tid: str,
    token: str,
    doc_id: str,
    target_statuses: set[str],
    timeout_secs: float = 90.0,
    interval: float = 0.5,
) -> dict:
    deadline = time.monotonic() + timeout_secs
    last = {}
    while time.monotonic() < deadline:
        r = client.get(f"/api/v1/tenants/{tid}/documents/{doc_id}/status", headers=auth_headers(token))
        if r.status_code == 200:
            last = r.json()
            if last.get("status") in target_statuses:
                return last
        time.sleep(interval)
    return last


def start_worker_detached() -> subprocess.Popen:
    env = os.environ.copy()
    # Load .env vars if not already in env
    env_file = ROOT / ".env"
    if env_file.is_file():
        for line in env_file.read_text(encoding="utf-8").splitlines():
            line = line.strip()
            if not line or line.startswith("#") or "=" not in line:
                continue
            k, v = line.split("=", 1)
            env.setdefault(k.strip(), v.strip())
    env["OTEL_EXPORTER_OTLP_ENDPOINT"] = "http://localhost:4318"
    env["WORKER_METRICS_PORT"] = "9091"
    env["OUTBOX_CLAIM_SECS"] = "10"
    env["JOB_LEASE_SECS"] = "20"
    env["SWEEP_INTERVAL_SECS"] = "3"
    log_f = open(STATE_DIR / "worker_restarted.log", "ab")
    return subprocess.Popen(
        [str(WORKER_EXE)],
        cwd=str(ROOT),
        env=env,
        stdout=log_f,
        stderr=subprocess.STDOUT,
    )


def run_all():
    state = json.loads(CRED_PATH.read_text(encoding="utf-8"))
    client = httpx.Client(base_url=API_BASE, timeout=120.0)
    state = refresh_all_tokens(client, state)

    tid_a = state["tenants"]["northstar"]["id"]
    tid_b = state["tenants"]["helios"]["id"]
    alice = state["users"]["alice"]["access_token"]
    bob = state["users"]["bob"]["access_token"]
    carol = state["users"]["carol"]["access_token"]
    dave = state["users"]["dave"]["access_token"]

    doc_state: dict = {"tenant_a": {}, "tenant_b": {}, "created_at": datetime.now(timezone.utc).isoformat()}

    # =========================================================================
    # TC-03.1: Valid multi-format uploads (A1..A8 in Tenant A, B1..B2 in Tenant B)
    # =========================================================================
    t0 = time.perf_counter()
    tenant_a_files = [
        ("A1", CORPUS / "tenant_a" / "northstar_employee_handbook_2026.pdf", "Northstar Global Employee Handbook 2026"),
        ("A2", CORPUS / "tenant_a" / "platform_api_architecture_v2.md", None),  # omitted title -> filename stem
        ("A3", CORPUS / "tenant_a" / "oncall_incident_runbook.markdown", "Northstar SRE On-Call Runbook"),
        ("A4", CORPUS / "tenant_a" / "security_compliance_addendum_v1_vs_v2.pdf", "Security & Compliance Addendum (2024 vs 2026)"),
        ("A5", CORPUS / "tenant_a" / "release_notes_multilingual.txt", "Northstar v4.8.2 Multilingual Release Notes"),
        ("A6", CORPUS / "tenant_a" / "quarterly_financial_report_large.pdf", "Q3 2026 Financial & Cloud Operations Report"),
        ("A7", CORPUS / "tenant_a" / "candidate_resume_injection.pdf", "Candidate Resume - Marcus Vance"),
        ("A8", CORPUS / "tenant_a" / "vendor_sla_injection.md", "Cloud Vendor MSA & SLA"),
    ]
    tenant_b_files = [
        ("B1", CORPUS / "tenant_b" / "helios_leave_and_security.pdf", "Helios Labs Leave & Security Policy"),
        ("B2", CORPUS / "tenant_b" / "helios_q4_roadmap.md", None),
    ]

    up_ev = []
    up_ok = True
    forbidden_keys = {"object_key", "failure_detail", "deleted_at"}

    for code, path, title in tenant_a_files:
        r = upload_file(client, tid_a, alice, path=path, title=title)
        if r.status_code != 202:
            up_ok = False
            up_ev.append(f"{code} ({path.name}) FAILED: {r.status_code} {r.text}")
            continue
        j = r.json()
        leaked = forbidden_keys.intersection(j.keys())
        if leaked or j.get("status") != "pending":
            up_ok = False
        if code == "A2" and j.get("title") != "platform_api_architecture_v2":
            up_ok = False
            up_ev.append(f"A2 default title mismatch: {j.get('title')!r}")
        doc_state["tenant_a"][code] = {"id": j["id"], "filename": path.name, "title": j["title"], "size_bytes": j["size_bytes"], "content_hash": j["content_hash"]}
        up_ev.append(f"{code} ({path.name}, {j['size_bytes']:,} B) -> 202 id={j['id']} title={j['title']!r} leaked={leaked}")

    for code, path, title in tenant_b_files:
        r = upload_file(client, tid_b, dave, path=path, title=title)
        if r.status_code != 202:
            up_ok = False
            up_ev.append(f"{code} ({path.name}) FAILED: {r.status_code} {r.text}")
            continue
        j = r.json()
        leaked = forbidden_keys.intersection(j.keys())
        if leaked or j.get("status") != "pending":
            up_ok = False
        doc_state["tenant_b"][code] = {"id": j["id"], "filename": path.name, "title": j["title"], "size_bytes": j["size_bytes"], "content_hash": j["content_hash"]}
        up_ev.append(f"{code} ({path.name}, {j['size_bytes']:,} B) -> 202 id={j['id']} title={j['title']!r} leaked={leaked}")

    ms = (time.perf_counter() - t0) * 1000
    record(
        "TC-03.1",
        "Valid multi-format uploads (A1–A8 in Northstar, B1–B2 in Helios)",
        up_ok,
        ms,
        f"10/10 accepted (202 pending), A2 default title OK, 0 internal fields leaked" if up_ok else "Upload failures detected",
        evidence=up_ev,
    )

    # =========================================================================
    # TC-03.2: Object storage privacy verification (MinIO private bucket)
    # =========================================================================
    t0 = time.perf_counter()
    a1_id = doc_state["tenant_a"]["A1"]["id"]
    obj_key = psql("postgres", f"SELECT object_key FROM documents WHERE id = '{a1_id}';").stdout.strip()
    key_prefix_ok = obj_key.startswith(f"tenants/{tid_a}/documents/")
    exists_in_minio = minio_stat(obj_key)
    r_anon = httpx.get(f"{MINIO_BASE}/tenant-documents/{obj_key}", timeout=10.0)
    anon_denied = r_anon.status_code == 403
    ms = (time.perf_counter() - t0) * 1000
    ok = key_prefix_ok and exists_in_minio and anon_denied
    record(
        "TC-03.2",
        "Private MinIO object storage verification",
        ok,
        ms,
        f"tenant_prefix={key_prefix_ok}, exists_in_minio={exists_in_minio}, anon_http_get={r_anon.status_code}",
        evidence=[
            f"A1 object_key (DB): {obj_key}",
            f"mcli stat exists: {exists_in_minio}",
            f"Anonymous GET {MINIO_BASE}/tenant-documents/{obj_key} -> {r_anon.status_code}",
        ],
    )

    # =========================================================================
    # TC-03.3: Upload validation order D9 matrix (12 rejection cases + 0 orphans)
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    minio_before = minio_count_objects()
    d9_checks = []

    def check_reject(label: str, resp: httpx.Response, exp_status: int, exp_code: str):
        code = resp.json().get("error", {}).get("code") if resp.headers.get("content-type", "").startswith("application/json") else None
        passed = resp.status_code == exp_status and code == exp_code
        d9_checks.append((label, passed, f"got {resp.status_code}/{code} (expected {exp_status}/{exp_code})"))

    check_reject("X1_spoofed_text.pdf", upload_file(client, tid_a, alice, path=CORPUS / "negative" / "X1_spoofed_text.pdf"), 415, "UNSUPPORTED_MEDIA_TYPE")
    check_reject("X2_unsupported_doc.docx", upload_file(client, tid_a, alice, path=CORPUS / "negative" / "X2_unsupported_doc.docx"), 415, "UNSUPPORTED_MEDIA_TYPE")
    check_reject("X3_empty_file.md", upload_file(client, tid_a, alice, path=CORPUS / "negative" / "X3_empty_file.md"), 422, "VALIDATION_ERROR")
    check_reject("X4_invalid_utf8.txt", upload_file(client, tid_a, alice, path=CORPUS / "negative" / "X4_invalid_utf8.txt"), 415, "UNSUPPORTED_MEDIA_TYPE")
    check_reject("X5_embedded_nul.md", upload_file(client, tid_a, alice, path=CORPUS / "negative" / "X5_embedded_nul.md"), 415, "UNSUPPORTED_MEDIA_TYPE")
    # X6 (22 MiB): Axum rejects Content-Length > 21 MiB in ~3ms with 413 before reading body;
    # use curl.exe (handles HTTP/1.1 early-response + Expect: 100-continue cleanly on Windows).
    x6_path = CORPUS / "negative" / "X6_oversized_22mb.pdf"
    r_x6 = subprocess.run(
        [
            "curl.exe",
            "-sS",
            "-w",
            "\n%{http_code}",
            "-H",
            f"Authorization: Bearer {alice}",
            "-F",
            f"file=@{x6_path};filename={x6_path.name}",
            f"{API_BASE}/api/v1/tenants/{tid_a}/documents",
        ],
        capture_output=True,
        text=True,
        timeout=30,
    )
    x6_lines = r_x6.stdout.strip().splitlines()
    x6_status = int(x6_lines[-1]) if x6_lines and x6_lines[-1].isdigit() else 0
    x6_body = "\n".join(x6_lines[:-1])
    x6_code = json.loads(x6_body).get("error", {}).get("code") if x6_body.startswith("{") else None
    d9_checks.append(("X6_oversized_22mb.pdf", x6_status == 413 and x6_code == "PAYLOAD_TOO_LARGE", f"got {x6_status}/{x6_code} (expected 413/PAYLOAD_TOO_LARGE)"))
    check_reject(
        "non_multipart_json",
        client.post(f"/api/v1/tenants/{tid_a}/documents", headers=auth_headers(alice), json={"file": "nope"}),
        415,
        "UNSUPPORTED_MEDIA_TYPE",
    )
    check_reject(
        "missing_file_part",
        client.post(f"/api/v1/tenants/{tid_a}/documents", headers=auth_headers(alice), files=[("title", (None, "Only Title"))]),
        422,
        "VALIDATION_ERROR",
    )
    check_reject(
        "duplicate_file_parts",
        client.post(
            f"/api/v1/tenants/{tid_a}/documents",
            headers=auth_headers(alice),
            files=[("file", ("a.txt", b"hello", "text/plain")), ("file", ("b.txt", b"world", "text/plain"))],
        ),
        422,
        "VALIDATION_ERROR",
    )
    check_reject("bad_filename_dotdot", upload_file(client, tid_a, alice, raw_bytes=b"hello", filename=".."), 422, "VALIDATION_ERROR")
    check_reject("title_201_chars", upload_file(client, tid_a, alice, raw_bytes=b"hello", filename="ok.txt", title="T" * 201), 422, "VALIDATION_ERROR")
    check_reject("title_empty_explicit", upload_file(client, tid_a, alice, raw_bytes=b"hello", filename="ok.txt", title="   "), 422, "VALIDATION_ERROR")

    minio_after = minio_count_objects()
    no_orphans = minio_after == minio_before
    ms = (time.perf_counter() - t0) * 1000
    all_d9_ok = all(p for _, p, _ in d9_checks) and no_orphans
    record(
        "TC-03.3",
        "Upload validation order D9 matrix (12 cases + 0 MinIO orphans)",
        all_d9_ok,
        ms,
        f"{sum(1 for _, p, _ in d9_checks)}/{len(d9_checks)} matched exact status/code; MinIO objs before={minio_before}, after={minio_after}",
        evidence=[f"{lbl}: {'OK' if p else 'FAIL'} ({detail})" for lbl, p, detail in d9_checks]
        + [f"MinIO objects unchanged: before={minio_before}, after={minio_after}"],
    )

    # =========================================================================
    # TC-03.4: Sequential & 10x concurrent SHA-256 dedup + cross-tenant scope
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    # (a) Sequential re-upload of A1 -> 200 OK same ID
    r_seq = upload_file(client, tid_a, alice, path=CORPUS / "tenant_a" / "northstar_employee_handbook_2026.pdf")
    seq_ok = r_seq.status_code == 200 and r_seq.json().get("id") == a1_id

    # (b) 10x concurrent identical uploads -> 1x 202 + 9x 200, 1 DB row, 1 MinIO obj
    race_payload = f"# Concurrent Dedup Race\nUnique payload {time.time_ns()}\n".encode("utf-8")
    minio_pre_race = minio_count_objects()

    def fire_race(_i: int):
        with httpx.Client(base_url=API_BASE, timeout=30.0) as c:
            r = upload_file(c, tid_a, alice, raw_bytes=race_payload, filename="dedup_race.md")
            return r.status_code, (r.json().get("id") if r.status_code in (200, 202) else r.text)

    with concurrent.futures.ThreadPoolExecutor(max_workers=10) as ex:
        race_results = list(ex.map(fire_race, range(10)))
    statuses = [s for s, _ in race_results]
    ids = {i for s, i in race_results if s in (200, 202)}
    race_doc_id = next(iter(ids)) if ids else None
    time.sleep(0.5)  # allow StagedUpload drop-guard async cleanup to complete
    minio_post_race = minio_count_objects()
    race_ok = statuses.count(202) == 1 and statuses.count(200) == 9 and len(ids) == 1 and (minio_post_race == minio_pre_race + 1)

    # (c) Identical A1 uploaded to Tenant B -> NEW 202 with different ID
    r_cross_b = upload_file(client, tid_b, dave, path=CORPUS / "tenant_a" / "northstar_employee_handbook_2026.pdf")
    cross_b_id = r_cross_b.json().get("id") if r_cross_b.status_code == 202 else None
    cross_b_ok = r_cross_b.status_code == 202 and cross_b_id is not None and cross_b_id != a1_id

    # Clean up scratch race doc and Tenant B copy of A1
    if race_doc_id:
        client.delete(f"/api/v1/tenants/{tid_a}/documents/{race_doc_id}", headers=auth_headers(alice))
    if cross_b_id:
        client.delete(f"/api/v1/tenants/{tid_b}/documents/{cross_b_id}", headers=auth_headers(dave))

    ms = (time.perf_counter() - t0) * 1000
    ok = seq_ok and race_ok and cross_b_ok
    record(
        "TC-03.4",
        "Sequential & 10x concurrent SHA-256 dedup + tenant-scoped independence",
        ok,
        ms,
        f"seq_200_same_id={seq_ok}, race(202={statuses.count(202)},200={statuses.count(200)},unique_ids={len(ids)},minio_delta={minio_post_race - minio_pre_race}), tenantB_new_202={cross_b_ok}",
        evidence=[
            f"Sequential re-upload A1 -> {r_seq.status_code} id={r_seq.json().get('id')} (expected {a1_id})",
            f"10x concurrent race statuses: {sorted(statuses)}, unique_ids={list(ids)}, MinIO delta=+{minio_post_race - minio_pre_race}",
            f"Upload A1 to Tenant B -> {r_cross_b.status_code} id={cross_b_id} (!= {a1_id})",
        ],
    )

    # =========================================================================
    # TC-03.5: Document RBAC matrix (Viewer, Member own vs other, Admin)
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    r_v_up = upload_file(client, tid_a, dave, raw_bytes=b"viewer attempt", filename="v.txt")
    r_v_del = client.delete(f"/api/v1/tenants/{tid_a}/documents/{a1_id}", headers=auth_headers(dave))
    r_v_list = client.get(f"/api/v1/tenants/{tid_a}/documents", headers=auth_headers(dave))
    r_v_get = client.get(f"/api/v1/tenants/{tid_a}/documents/{a1_id}", headers=auth_headers(dave))
    r_v_stat = client.get(f"/api/v1/tenants/{tid_a}/documents/{a1_id}/status", headers=auth_headers(dave))

    r_c_up1 = upload_file(client, tid_a, carol, raw_bytes=b"carol own doc 1", filename="carol_own.txt")
    c_doc1 = r_c_up1.json()["id"]
    r_c_del_alice = client.delete(f"/api/v1/tenants/{tid_a}/documents/{a1_id}", headers=auth_headers(carol))
    r_c_del_own = client.delete(f"/api/v1/tenants/{tid_a}/documents/{c_doc1}", headers=auth_headers(carol))

    r_c_up2 = upload_file(client, tid_a, carol, raw_bytes=b"carol doc for bob admin delete", filename="carol_for_bob.txt")
    c_doc2 = r_c_up2.json()["id"]
    r_b_del_carol = client.delete(f"/api/v1/tenants/{tid_a}/documents/{c_doc2}", headers=auth_headers(bob))
    ms = (time.perf_counter() - t0) * 1000

    ok = (
        r_v_up.status_code == 403
        and r_v_del.status_code == 403
        and r_v_list.status_code == 200
        and r_v_get.status_code == 200
        and r_v_stat.status_code == 200
        and r_c_up1.status_code == 202
        and r_c_del_alice.status_code == 403
        and r_c_del_own.status_code == 204
        and r_c_up2.status_code == 202
        and r_b_del_carol.status_code == 204
    )
    record(
        "TC-03.5",
        "Document RBAC matrix (Viewer, Member own/other, Admin)",
        ok,
        ms,
        f"viewer(up={r_v_up.status_code},del={r_v_del.status_code},read=200), member(del_other={r_c_del_alice.status_code},del_own={r_c_del_own.status_code}), admin(del_other={r_b_del_carol.status_code})",
        evidence=[
            f"Viewer Dave upload={r_v_up.status_code}, delete={r_v_del.status_code}, list={r_v_list.status_code}, get={r_v_get.status_code}, status={r_v_stat.status_code}",
            f"Member Carol upload={r_c_up1.status_code}, delete Alice doc={r_c_del_alice.status_code}, delete own={r_c_del_own.status_code}",
            f"Admin Bob delete Carol doc={r_b_del_carol.status_code}",
        ],
    )

    # =========================================================================
    # TC-04.1: Wait for real async ingestion pipeline on all 10 docs (A1..A8, B1..B2)
    # =========================================================================
    t0 = time.perf_counter()
    ing_ev = []
    ing_ok = True
    for code, info in doc_state["tenant_a"].items():
        st_j = poll_status(client, tid_a, alice, info["id"], {"ready", "failed"}, timeout_secs=120.0)
        info["status"] = st_j.get("status")
        info["chunk_count"] = st_j.get("chunk_count", 0)
        if st_j.get("status") != "ready" or st_j.get("chunk_count", 0) <= 0:
            ing_ok = False
        ing_ev.append(f"Tenant A {code} ({info['filename']}): status={st_j.get('status')}, chunks={st_j.get('chunk_count')}, fail={st_j.get('failure_code')}")

    for code, info in doc_state["tenant_b"].items():
        st_j = poll_status(client, tid_b, dave, info["id"], {"ready", "failed"}, timeout_secs=120.0)
        info["status"] = st_j.get("status")
        info["chunk_count"] = st_j.get("chunk_count", 0)
        if st_j.get("status") != "ready" or st_j.get("chunk_count", 0) <= 0:
            ing_ok = False
        ing_ev.append(f"Tenant B {code} ({info['filename']}): status={st_j.get('status')}, chunks={st_j.get('chunk_count')}, fail={st_j.get('failure_code')}")

    unpub = int(psql("postgres", "SELECT count(*) FROM outbox_events WHERE published_at IS NULL;").stdout.strip() or "0")
    xpend = subprocess.run(
        ["docker", "exec", "infra-redis-1", "redis-cli", "XPENDING", "ingestion:events", "ingestion-workers"],
        capture_output=True,
        text=True,
        timeout=10,
    ).stdout.splitlines()
    pending_count = int(xpend[0].strip()) if xpend and xpend[0].strip().isdigit() else -1
    total_chunks = sum(v.get("chunk_count", 0) for v in doc_state["tenant_a"].values()) + sum(v.get("chunk_count", 0) for v in doc_state["tenant_b"].values())
    ms = (time.perf_counter() - t0) * 1000
    ok = ing_ok and unpub == 0 and pending_count == 0
    record(
        "TC-04.1",
        "Full async ingestion pipeline on real A1–A8 & B1–B2 (Azure text-embedding-3-small)",
        ok,
        ms,
        f"10/10 ready, total_chunks={total_chunks}, unpublished_outbox={unpub}, redis_xpending={pending_count}",
        evidence=ing_ev + [f"outbox unpublished={unpub}, Redis XPENDING={pending_count}"],
    )

    # =========================================================================
    # TC-03.6: Keyset pagination & status filtering (now that A1..A8 are ready)
    # =========================================================================
    t0 = time.perf_counter()
    seen_ids = []
    seen_order = []
    params: dict = {"limit": 2, "status": "ready"}
    pages_fetched = 0
    while True:
        r_pg = client.get(f"/api/v1/tenants/{tid_a}/documents", headers=auth_headers(alice), params=params)
        assert r_pg.status_code == 200, f"Pagination failed: {r_pg.status_code} {r_pg.text}"
        items = r_pg.json()
        if not items:
            break
        pages_fetched += 1
        for it in items:
            seen_ids.append(it["id"])
            seen_order.append((it["created_at"], it["id"]))
        if len(items) < 2:
            break
        last_item = items[-1]
        params = {"limit": 2, "status": "ready", "after_created_at": last_item["created_at"], "after_id": last_item["id"]}
    ordered_desc = all(seen_order[i] > seen_order[i + 1] for i in range(len(seen_order) - 1))
    no_dups = len(seen_ids) == len(set(seen_ids)) == 8
    ms = (time.perf_counter() - t0) * 1000
    ok = ordered_desc and no_dups and pages_fetched >= 4
    record(
        "TC-03.6",
        "Keyset pagination (limit=2) & status=ready filtering",
        ok,
        ms,
        f"pages={pages_fetched}, total_docs={len(seen_ids)}, unique={len(set(seen_ids))}, strict_desc={ordered_desc}",
        evidence=[f"Fetched {len(seen_ids)} unique ready docs across {pages_fetched} keyset pages in strict (created_at DESC, id DESC) order"],
    )

    # =========================================================================
    # TC-03.7: Soft delete, disappearance & re-upload of identical bytes
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    sd_bytes = b"# Soft Delete Lifecycle Doc\n\nThis exact content will be deleted and re-uploaded.\n"
    r_sd1 = upload_file(client, tid_a, alice, raw_bytes=sd_bytes, filename="soft_delete_test.md")
    sd_id1 = r_sd1.json()["id"]
    sd_st1 = poll_status(client, tid_a, alice, sd_id1, {"ready", "failed"}, timeout_secs=60.0)
    sd_key1 = psql("postgres", f"SELECT object_key FROM documents WHERE id = '{sd_id1}';").stdout.strip()
    r_sd_del = client.delete(f"/api/v1/tenants/{tid_a}/documents/{sd_id1}", headers=auth_headers(alice))
    r_sd_get404 = client.get(f"/api/v1/tenants/{tid_a}/documents/{sd_id1}", headers=auth_headers(alice))
    r_sd_st404 = client.get(f"/api/v1/tenants/{tid_a}/documents/{sd_id1}/status", headers=auth_headers(alice))
    minio_gone = not minio_stat(sd_key1)
    # Re-upload exact same bytes -> MUST return 202 with a NEW ID!
    r_sd2 = upload_file(client, tid_a, alice, raw_bytes=sd_bytes, filename="soft_delete_test.md")
    sd_id2 = r_sd2.json().get("id") if r_sd2.status_code == 202 else None
    if sd_id2:
        poll_status(client, tid_a, alice, sd_id2, {"ready", "failed"}, timeout_secs=60.0)
        client.delete(f"/api/v1/tenants/{tid_a}/documents/{sd_id2}", headers=auth_headers(alice))
    ms = (time.perf_counter() - t0) * 1000
    ok = (
        r_sd1.status_code == 202
        and sd_st1.get("status") == "ready"
        and r_sd_del.status_code == 204
        and r_sd_get404.status_code == 404
        and r_sd_st404.status_code == 404
        and minio_gone
        and r_sd2.status_code == 202
        and sd_id2 is not None
        and sd_id2 != sd_id1
    )
    record(
        "TC-03.7",
        "Soft delete, 404 concealment, MinIO removal & identical re-upload",
        ok,
        ms,
        f"del={r_sd_del.status_code}, post_del_get={r_sd_get404.status_code}, minio_removed={minio_gone}, reupload={r_sd2.status_code} (new_id={sd_id2 != sd_id1})",
        evidence=[
            f"Upload #1 id={sd_id1} -> ready; DELETE -> {r_sd_del.status_code}; GET -> {r_sd_get404.status_code}; status -> {r_sd_st404.status_code}",
            f"MinIO key {sd_key1} removed={minio_gone}",
            f"Re-upload identical bytes -> {r_sd2.status_code} id={sd_id2} (distinct from {sd_id1})",
        ],
    )

    # =========================================================================
    # TC-04.2: Deep p4-v2 chunk, vector & metadata DB invariants on A1..A5
    # =========================================================================
    t0 = time.perf_counter()
    a1_id = doc_state["tenant_a"]["A1"]["id"]
    a2_id = doc_state["tenant_a"]["A2"]["id"]
    a5_id = doc_state["tenant_a"]["A5"]["id"]

    # 1. Global invariants across all live chunks
    q_global = psql(
        "postgres",
        "SELECT count(*), max(token_count), count(*) FILTER (WHERE embedding_version <> 'p4-v2'), "
        "count(*) FILTER (WHERE vector_dims(embedding) <> 1536), "
        "count(*) FILTER (WHERE embedding_model <> 'text-embedding-3-small') "
        "FROM document_chunks;",
    ).stdout.strip().split("|")
    tot_c, max_tok, bad_ver, bad_dim, bad_mod = [int(x) for x in q_global]
    global_ok = tot_c > 0 and max_tok <= 500 and bad_ver == 0 and bad_dim == 0 and bad_mod == 0

    # 2. A1 PDF: multi-page Section 8 (page_start < page_end) + zero raw ligatures
    a1_sec8 = psql(
        "postgres",
        f"SELECT count(*) FILTER (WHERE (metadata->>'page_start')::int < (metadata->>'page_end')::int), "
        f"count(*) FILTER (WHERE content ~ '[\ufb01\ufb02\ufb03]') "
        f"FROM document_chunks WHERE document_id = '{a1_id}';",
    ).stdout.strip().split("|")
    a1_multipage_cnt, a1_raw_ligs = int(a1_sec8[0]), int(a1_sec8[1])
    # Also verify Section 8 chunks span pages 8..10 overall
    a1_sec8_span = psql(
        "postgres",
        f"SELECT min((metadata->>'page_start')::int), max((metadata->>'page_end')::int) "
        f"FROM document_chunks WHERE document_id = '{a1_id}' AND metadata->>'heading' LIKE '8.%';",
    ).stdout.strip()
    a1_ok = a1_raw_ligs == 0 and ("8|" in a1_sec8_span and a1_sec8_span != "8|8")

    # 3. A2 MD: fenced # comments NOT split as heading, container parent folded into heading_path,
    #    oversized Sec 4.2 split into >=3 continuation chunks starting with [Section: ...]
    a2_fenced_leak = int(
        psql(
            "postgres",
            f"SELECT count(*) FROM document_chunks WHERE document_id = '{a2_id}' "
            f"AND (metadata->>'heading' ILIKE '%COMMENT%' OR metadata->>'heading' ILIKE '%Fake Heading%');",
        ).stdout.strip()
    )
    a2_42 = psql(
        "postgres",
        f"SELECT count(*), count(*) FILTER (WHERE content LIKE '[Section: %'), "
        f"count(*) FILTER (WHERE metadata->'heading_path' @> '\"Northstar Core Platform API Architecture (v2.4)\"'::jsonb) "
        f"FROM document_chunks WHERE document_id = '{a2_id}' AND metadata->>'heading' LIKE '4.2%';",
    ).stdout.strip().split("|")
    a2_42_cnt, a2_42_prefixed, a2_42_folded = [int(x) for x in a2_42]
    a2_ok = a2_fenced_leak == 0 and a2_42_cnt >= 3 and a2_42_prefixed == a2_42_cnt - 1 and a2_42_folded == a2_42_cnt

    # 4. A5 TXT: zero U+FFFD, zero BOM, zero CR, zero \x07/\x0b, CJK + emoji preserved
    a5_chk = psql(
        "postgres",
        f"SELECT count(*), "
        f"count(*) FILTER (WHERE position(E'\\ufffd' in content) > 0), "
        f"count(*) FILTER (WHERE position(E'\\ufeff' in content) > 0), "
        f"count(*) FILTER (WHERE position(E'\\r' in content) > 0), "
        f"count(*) FILTER (WHERE content LIKE '%日本語リリースノート%'), "
        f"count(*) FILTER (WHERE content LIKE '%🚀%') "
        f"FROM document_chunks WHERE document_id = '{a5_id}';",
    ).stdout.strip().split("|")
    a5_cnt, a5_fffd, a5_bom, a5_cr, a5_cjk, a5_emoji = [int(x) for x in a5_chk]
    a5_ok = a5_cnt >= 2 and a5_fffd == 0 and a5_bom == 0 and a5_cr == 0 and a5_cjk >= 1 and a5_emoji >= 1

    ms = (time.perf_counter() - t0) * 1000
    ok = global_ok and a1_ok and a2_ok and a5_ok
    record(
        "TC-04.2",
        "p4-v2 chunk, vector & metadata DB invariants across real PDF/MD/TXT",
        ok,
        ms,
        f"chunks={tot_c}, max_tok={max_tok}<=500, A1_sec8_pages={a1_sec8_span}/ligs={a1_raw_ligs}, A2_4.2={a2_42_cnt}({a2_42_prefixed} prefixed)/fenced_leaks={a2_fenced_leak}, A5_utf8_clean={a5_ok}",
        evidence=[
            f"Global: total_chunks={tot_c}, max_token_count={max_tok}, bad_version={bad_ver}, bad_dim={bad_dim}, bad_model={bad_mod}",
            f"A1 PDF: Sec 8 page span={a1_sec8_span}, multi-page single chunks={a1_multipage_cnt}, remaining raw ligatures={a1_raw_ligs}",
            f"A2 MD: fenced-code fake headings={a2_fenced_leak}, Sec 4.2 chunks={a2_42_cnt}, continuation [Section: ...] prefixes={a2_42_prefixed}, parent folded into heading_path={a2_42_folded}/{a2_42_cnt}",
            f"A5 TXT: chunks={a5_cnt}, U+FFFD={a5_fffd}, BOM={a5_bom}, CR={a5_cr}, CJK_preserved={a5_cjk}, emoji_preserved={a5_emoji}",
        ],
    )

    # =========================================================================
    # TC-04.3: Permanent parser failures & isolated subprocess resilience (X7..X11c)
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    hostile = [
        ("X7_corrupt_body.pdf", {"PARSE_FAILED"}),
        ("X8_scanned_no_text.pdf", {"DOCUMENT_EMPTY"}),
        ("X9_password_locked.pdf", {"PARSE_FAILED"}),
        ("X10_excessive_pages.pdf", {"DOCUMENT_TOO_LARGE"}),
        ("X11a_adversarial_page_cycle.pdf", {"PARSE_FAILED"}),
        ("X11b_adversarial_xobject_cycle.pdf", {"PARSE_FAILED"}),
        ("X11c_adversarial_zlib_bomb.pdf", {"DOCUMENT_TOO_LARGE", "PARSE_FAILED"}),
    ]
    hostile_ids = {}
    hostile_ev = []
    hostile_ok = True
    for fname, exp_codes in hostile:
        r = upload_file(client, tid_a, alice, path=CORPUS / "negative" / fname)
        if r.status_code != 202:
            hostile_ok = False
            hostile_ev.append(f"{fname}: expected 202 upload, got {r.status_code} {r.text}")
            continue
        did = r.json()["id"]
        hostile_ids[fname] = did
    for fname, exp_codes in hostile:
        if fname not in hostile_ids:
            continue
        st_j = poll_status(client, tid_a, alice, hostile_ids[fname], {"failed", "ready"}, timeout_secs=60.0)
        fc = st_j.get("failure_code")
        leaked_detail = "failure_detail" in st_j
        passed = st_j.get("status") == "failed" and fc in exp_codes and not leaked_detail
        if not passed:
            hostile_ok = False
        hostile_ev.append(f"{fname}: status={st_j.get('status')}, failure_code={fc} (expected {sorted(exp_codes)}), failure_detail_leaked={leaked_detail}")

    # Verify worker is STILL ALIVE by ingesting a follow-up valid doc right after all 7 attacks!
    r_canary = upload_file(client, tid_a, alice, raw_bytes=b"# Post-Attack Worker Canary\n\nWorker survived all 7 hostile PDFs.\n", filename="post_bomb_canary.md")
    canary_id = r_canary.json()["id"]
    canary_st = poll_status(client, tid_a, alice, canary_id, {"ready", "failed"}, timeout_secs=60.0)
    worker_alive = canary_st.get("status") == "ready"
    client.delete(f"/api/v1/tenants/{tid_a}/documents/{canary_id}", headers=auth_headers(alice))

    ms = (time.perf_counter() - t0) * 1000
    ok = hostile_ok and worker_alive
    record(
        "TC-04.3",
        "Permanent parser failures & isolated subprocess survival (X7–X11c)",
        ok,
        ms,
        f"7/7 hostile PDFs failed safely with exact codes; post-attack canary={canary_st.get('status')}",
        evidence=hostile_ev + [f"Post-attack canary doc -> {canary_st.get('status')} (chunks={canary_st.get('chunk_count')})"],
    )

    # =========================================================================
    # TC-04.4: Manual retry RBAC, 409 state guard & 5x concurrent retry race
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    x7_id = hostile_ids["X7_corrupt_body.pdf"]
    # (a) Retry ready doc -> 409 DOCUMENT_NOT_RETRYABLE
    r_rt_ready = client.post(f"/api/v1/tenants/{tid_a}/documents/{a1_id}/retry", headers=auth_headers(alice))
    # (b) Viewer Dave & Member Carol retry Alice's failed doc -> 403
    r_rt_dave = client.post(f"/api/v1/tenants/{tid_a}/documents/{x7_id}/retry", headers=auth_headers(dave))
    r_rt_carol = client.post(f"/api/v1/tenants/{tid_a}/documents/{x7_id}/retry", headers=auth_headers(carol))
    # (c) 5x concurrent retries by Owner Alice -> exactly 1x 202 + 4x 409
    def fire_retry(_i: int):
        with httpx.Client(base_url=API_BASE, timeout=15.0) as c:
            r = c.post(f"/api/v1/tenants/{tid_a}/documents/{x7_id}/retry", headers=auth_headers(alice))
            return r.status_code, r.json()

    with concurrent.futures.ThreadPoolExecutor(max_workers=5) as ex:
        rt_race = list(ex.map(fire_retry, range(5)))
    rt_statuses = [s for s, _ in rt_race]
    # Wait for retried X7 to settle back to failed before cleanup
    poll_status(client, tid_a, alice, x7_id, {"failed"}, timeout_secs=30.0)
    r_rt_audit = client.get(f"/api/v1/tenants/{tid_a}/audit-logs?action=document.retried", headers=auth_headers(alice))
    has_rt_audit = r_rt_audit.status_code == 200 and len(r_rt_audit.json().get("items", [])) >= 1

    # Also verify ?status=failed list filter works cleanly before deleting hostile test docs
    r_failed_list = client.get(f"/api/v1/tenants/{tid_a}/documents?status=failed", headers=auth_headers(alice))
    failed_list_cnt = len(r_failed_list.json()) if r_failed_list.status_code == 200 else 0

    # Clean up the 7 hostile failed docs so Tenant A stays spotless with A1..A8
    for did in hostile_ids.values():
        client.delete(f"/api/v1/tenants/{tid_a}/documents/{did}", headers=auth_headers(alice))

    ms = (time.perf_counter() - t0) * 1000
    ok = (
        r_rt_ready.status_code == 409
        and r_rt_ready.json().get("error", {}).get("code") == "DOCUMENT_NOT_RETRYABLE"
        and r_rt_dave.status_code == 403
        and r_rt_carol.status_code == 403
        and rt_statuses.count(202) == 1
        and rt_statuses.count(409) == 4
        and has_rt_audit
        and failed_list_cnt == 7
    )
    record(
        "TC-04.4",
        "Manual retry RBAC, 409 state guard & 5x concurrent retry race",
        ok,
        ms,
        f"ready_409={r_rt_ready.status_code}, viewer={r_rt_dave.status_code}, other_member={r_rt_carol.status_code}, 5x_race={sorted(rt_statuses)}, audit={has_rt_audit}, failed_filter={failed_list_cnt}",
        evidence=[
            f"Retry ready doc -> {r_rt_ready.status_code} {r_rt_ready.text}",
            f"Viewer retry -> {r_rt_dave.status_code}; Other member retry -> {r_rt_carol.status_code}",
            f"5x concurrent retries -> statuses={sorted(rt_statuses)}",
            f"document.retried audit recorded={has_rt_audit}; GET ?status=failed count={failed_list_cnt}",
        ],
    )

    # =========================================================================
    # TC-04.5: Worker crash mid-ingestion -> sweeper lease reclaim (0 dup chunks)
    # =========================================================================
    clear_rate_limits()
    t0 = time.perf_counter()
    # Create a slightly modified copy of A1 (unique trailing PDF comment) so it takes ~2-4s to parse+embed
    crash_pdf_bytes = (CORPUS / "tenant_a" / "northstar_employee_handbook_2026.pdf").read_bytes() + f"\n% crash-test-{time.time_ns()}\n".encode()
    r_cr = upload_file(client, tid_a, alice, raw_bytes=crash_pdf_bytes, filename="crash_reclaim_handbook.pdf")
    cr_id = r_cr.json()["id"]

    # Poll PostgreSQL tightly until ingestion_jobs enters 'processing', then hard-kill tenant-saas-worker!
    caught_processing = False
    kill_deadline = time.monotonic() + 15.0
    while time.monotonic() < kill_deadline:
        jst = psql("postgres", f"SELECT status FROM ingestion_jobs WHERE document_id = '{cr_id}';").stdout.strip()
        if jst == "processing":
            subprocess.run(["taskkill", "/F", "/IM", "tenant-saas-worker.exe"], capture_output=True, text=True)
            caught_processing = True
            break
        if jst == "succeeded":
            break
        time.sleep(0.08)

    # Verify job is stuck in processing with locked_at set right after crash
    stuck_row = psql("postgres", f"SELECT status || '|attempts=' || attempts || '|locked=' || (locked_at IS NOT NULL)::text FROM ingestion_jobs WHERE document_id = '{cr_id}';").stdout.strip()

    # Restart live worker with JOB_LEASE_SECS=20, SWEEP_INTERVAL_SECS=3 and wait for lease reclaim & completion
    new_worker_proc = start_worker_detached()
    time.sleep(1.5)
    cr_final = poll_status(client, tid_a, alice, cr_id, {"ready", "failed"}, timeout_secs=65.0)
    final_job = psql("postgres", f"SELECT status || '|attempts=' || attempts FROM ingestion_jobs WHERE document_id = '{cr_id}';").stdout.strip()
    dup_chunks = int(
        psql(
            "postgres",
            f"SELECT count(*) - count(DISTINCT chunk_index) FROM document_chunks WHERE document_id = '{cr_id}';",
        ).stdout.strip()
        or "0"
    )
    a1_chunks = doc_state["tenant_a"]["A1"]["chunk_count"]
    cr_chunks = cr_final.get("chunk_count", 0)
    # Clean up scratch crash-test document
    client.delete(f"/api/v1/tenants/{tid_a}/documents/{cr_id}", headers=auth_headers(alice))
    ms = (time.perf_counter() - t0) * 1000

    ok = caught_processing and cr_final.get("status") == "ready" and "attempts=2" in final_job and dup_chunks == 0 and cr_chunks == a1_chunks
    record(
        "TC-04.5",
        "Worker SIGKILL crash mid-ingestion -> sweeper lease reclaim (0 duplicate chunks)",
        ok,
        ms,
        f"killed_mid_processing={caught_processing}, post_crash=({stuck_row}), recovered=({final_job}), chunks={cr_chunks}==A1({a1_chunks}), dups={dup_chunks}",
        evidence=[
            f"Uploaded {cr_id}, caught status=processing and SIGKILLed tenant-saas-worker.exe",
            f"State immediately after crash: {stuck_row}",
            f"Restarted worker (JOB_LEASE_SECS=20, SWEEP_INTERVAL_SECS=3) -> final_job={final_job}, doc_status={cr_final.get('status')}, chunks={cr_chunks} (A1={a1_chunks}), duplicate_indices={dup_chunks}",
        ],
    )

    # =========================================================================
    # TC-04.6: Redis down during upload -> Outbox durability -> Auto-drain on restart
    # =========================================================================
    t0 = time.perf_counter()
    subprocess.run(["docker", "stop", "infra-redis-1"], capture_output=True, text=True, timeout=20)
    time.sleep(1.0)
    outbox_payload = f"# Redis Outage Outbox Durability Test\n\nCommitted to PostgreSQL while Redis was stopped at {time.time_ns()}.\n".encode()
    r_ro = upload_file(client, tid_a, alice, raw_bytes=outbox_payload, filename="redis_outage_outbox.md")
    ro_id = r_ro.json().get("id") if r_ro.status_code == 202 else None
    unpub_during_outage = 0
    if ro_id:
        time.sleep(1.0)
        unpub_during_outage = int(
            psql("postgres", f"SELECT count(*) FROM outbox_events WHERE payload->>'document_id' = '{ro_id}' AND published_at IS NULL;").stdout.strip() or "0"
        )
    # Restart Redis and wait for worker outbox publisher to drain & complete ingestion!
    subprocess.run(["docker", "start", "infra-redis-1"], capture_output=True, text=True, timeout=20)
    ro_final = poll_status(client, tid_a, alice, ro_id, {"ready", "failed"}, timeout_secs=60.0) if ro_id else {}
    unpub_after = (
        int(psql("postgres", f"SELECT count(*) FROM outbox_events WHERE payload->>'document_id' = '{ro_id}' AND published_at IS NULL;").stdout.strip() or "0")
        if ro_id
        else -1
    )
    if ro_id:
        client.delete(f"/api/v1/tenants/{tid_a}/documents/{ro_id}", headers=auth_headers(alice))
    ms = (time.perf_counter() - t0) * 1000

    ok = r_ro.status_code == 202 and unpub_during_outage == 1 and ro_final.get("status") == "ready" and ro_final.get("chunk_count", 0) > 0 and unpub_after == 0
    record(
        "TC-04.6",
        "Redis outage during upload -> durable PG outbox -> auto-drain on restart",
        ok,
        ms,
        f"upload_while_redis_down={r_ro.status_code}, outbox_unpublished_during={unpub_during_outage}, post_restart={ro_final.get('status')} (chunks={ro_final.get('chunk_count')}), remaining_unpub={unpub_after}",
        evidence=[
            f"Stopped infra-redis-1; POST /documents -> {r_ro.status_code} id={ro_id}",
            f"Verified outbox_events unpublished during outage: {unpub_during_outage}",
            f"Started infra-redis-1 -> worker drained outbox (remaining_unpub={unpub_after}) and reached status={ro_final.get('status')} (chunks={ro_final.get('chunk_count')})",
        ],
    )

    # Save ingested corpus doc IDs for Categories 3-6
    DOCS_STATE_PATH.write_text(json.dumps(doc_state, indent=2), encoding="utf-8")
    print(f"\nSaved ingested document IDs to: {DOCS_STATE_PATH}")

    # Write Category 2 Pass/Fail Report
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status == "FAIL")

    md = [
        "# Category 2 — Real-World E2E Test Report: Document Upload, Validation, Parsing & `p4-v2` Chunking\n",
        f"**Executed:** {datetime.now(timezone.utc).strftime('%Y-%m-%d %H:%M UTC')}  ",
        "**Live Stack:** `tenant-saas-api` (`:8080`), `tenant-saas-worker` (`:9091`), PostgreSQL 16 + `pgvector 0.8.0`, Redis 7, MinIO `pgsty/silo`, Azure AI Foundry `text-embedding-3-small` (`1536` dims)  ",
        f"**Result:** **{passed} / {len(results)} PASSED** (`{failed}` failed)  ",
        "**Saved Document State:** [`tests/real_e2e/state/documents.json`](../../../tests/real_e2e/state/documents.json)  ",
        "**Runner Script:** [`tests/real_e2e/runners/cat2_documents_ingestion_parsing.py`](../../../tests/real_e2e/runners/cat2_documents_ingestion_parsing.py)\n",
        "---\n",
        "## 1. Live Ingested Real Corpus Summary (Ready for Category 3 Search & RAG)\n",
        "| Tenant | Code | Filename | Document ID | Size (bytes) | Status | `p4-v2` Chunks |",
        "|---|---|---|---|---:|---|---:|",
    ]
    for code, info in doc_state["tenant_a"].items():
        md.append(f"| Northstar (`A`) | `{code}` | `{info['filename']}` | `{info['id']}` | {info['size_bytes']:,} | `{info.get('status')}` | {info.get('chunk_count')} |")
    for code, info in doc_state["tenant_b"].items():
        md.append(f"| Helios (`B`) | `{code}` | `{info['filename']}` | `{info['id']}` | {info['size_bytes']:,} | `{info.get('status')}` | {info.get('chunk_count')} |")

    md += [
        "\n---\n",
        "## 2. Per-Test Pass/Fail Summary (`TS-03` & `TS-04`)\n",
        "| TC ID | Scenario | Status | Latency | Actual Observed Result |",
        "|---|---|---|---:|---|",
    ]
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
    print(f"Wrote Category 2 report to: {REPORT_PATH}")
    sys.exit(0 if failed == 0 else 1)


if __name__ == "__main__":
    run_all()
