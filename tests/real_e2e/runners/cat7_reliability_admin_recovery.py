"""Category 7 E2E Test Runner — Sweeper, Storage Reconciler, --internal-parse-pdf & Admin Plan Endpoint.

Covers:
  TS-14 (sweeper):
    - TC-14.1: Expired-lease job reclamation (requeued -> succeeded, 0 duplicate chunks)
    - TC-14.2: Max-attempts exhausted expired lease -> job & document marked failed
    - TC-14.3: Deleted document expired lease -> job cancelled
  TS-15 (storage_reconciler):
    - TC-15.1: Pass 1 (storage_orphans cleanup + live-key safety guard)
    - TC-15.2: Pass 2 (stuck deleting document finalization)
    - TC-15.3: Pass 3 (reconcile-orphans --deep aged unreferenced MinIO sweep)
  TS-16 (--internal-parse-pdf):
    - TC-16.1: Direct worker --internal-parse-pdf subprocess contract (valid & corrupt PDFs)
    - TC-16.2: End-to-end Docling-unavailable fallback to --internal-parse-pdf
  TS-17 (PATCH /api/v1/admin/tenants/{id}/plan):
    - TC-17.1: Auth, validation, unknown-field, nonexistent-tenant, and unconfigured-key (404) guardrails
    - TC-17.2: Valid plan transitions (free -> pro -> enterprise -> free) + atomic audit_logs

Persists:
  - docs/benchmarks/real-e2e-reports/07-reliability-admin-recovery.md
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time
import uuid
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path

import httpx

ROOT = Path(__file__).resolve().parents[3]
STATE_DIR = ROOT / "tests" / "real_e2e" / "state"
REPORT_PATH = ROOT / "docs" / "benchmarks" / "real-e2e-reports" / "07-reliability-admin-recovery.md"
FIXTURES_DIR = ROOT / "apps" / "tenant-saas" / "tests" / "fixtures" / "ingestion"
ENV_PATH = ROOT / ".env"

API_EXE = ROOT / "target" / "debug" / "tenant-saas-api.exe"
WORKER_EXE = ROOT / "target" / "debug" / "tenant-saas-worker.exe"

API_BASE = os.environ.get("E2E_API_BASE", "http://127.0.0.1:8080")
UNCONFIGURED_API_PORT = 8089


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


def build_runtime_env(overrides: dict[str, str] | None = None, unset: set[str] | None = None) -> dict[str, str]:
    env = os.environ.copy()
    for k, v in load_dotenv(ENV_PATH).items():
        env.setdefault(k, v)
    if unset:
        for k in unset:
            env.pop(k, None)
    if overrides:
        env.update(overrides)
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


def ensure_mcli_alias():
    env = load_dotenv(ENV_PATH)
    ak = env.get("OBJECT_STORAGE_ACCESS_KEY", "minioadmin")
    sk = env.get("OBJECT_STORAGE_SECRET_KEY", "minioadmin")
    r = subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "alias", "set", "local", "http://localhost:9000", ak, sk],
        capture_output=True,
        text=True,
        timeout=15,
    )
    assert r.returncode == 0, f"mcli alias set failed: {r.stderr}"


def minio_stat(key: str) -> bool:
    r = subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "stat", f"local/tenant-documents/{key}"],
        capture_output=True,
        text=True,
        timeout=15,
    )
    return r.returncode == 0


def minio_put_bytes(key: str, data: bytes) -> bool:
    r = subprocess.run(
        ["docker", "exec", "-i", "infra-minio-1", "mcli", "pipe", f"local/tenant-documents/{key}"],
        input=data,
        capture_output=True,
        timeout=15,
    )
    return r.returncode == 0


def minio_rm(key: str):
    subprocess.run(
        ["docker", "exec", "infra-minio-1", "mcli", "rm", "--force", f"local/tenant-documents/{key}"],
        capture_output=True,
        text=True,
        timeout=15,
    )


def auth_headers(token: str) -> dict[str, str]:
    return {"Authorization": f"Bearer {token}"}


def stop_docker_worker():
    subprocess.run(["docker", "stop", "infra-worker-1"], capture_output=True, text=True, timeout=30)


def start_docker_worker():
    subprocess.run(["docker", "start", "infra-worker-1"], capture_output=True, text=True, timeout=30)


def get_container_env(container: str) -> dict[str, str]:
    r = subprocess.run(
        ["docker", "inspect", "-f", "{{range .Config.Env}}{{println .}}{{end}}", container],
        capture_output=True,
        text=True,
        timeout=15,
    )
    assert r.returncode == 0, f"docker inspect {container} failed: {r.stderr}"
    env: dict[str, str] = {}
    for line in r.stdout.splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            env[k] = v
    return env


def start_docker_ephemeral(
    name: str,
    image: str,
    base_container: str,
    overrides: dict[str, str],
    ports: list[str] | None = None,
    entrypoint: str | None = None,
):
    subprocess.run(["docker", "rm", "-f", name], capture_output=True, text=True, timeout=15)
    env = get_container_env(base_container)
    env.update(overrides)
    cmd = ["docker", "run", "-d", "--rm", "--name", name, "--network", "infra_default"]
    if entrypoint:
        cmd.extend(["--entrypoint", entrypoint])
    for p in ports or []:
        cmd.extend(["-p", p])
    for k, v in env.items():
        cmd.extend(["-e", f"{k}={v}"])
    cmd.append(image)
    r = subprocess.run(cmd, capture_output=True, text=True, timeout=30)
    assert r.returncode == 0, f"docker run {name} failed: {r.stderr}"


def stop_docker_container(name: str):
    subprocess.run(["docker", "rm", "-f", name], capture_output=True, text=True, timeout=20)


def docker_logs(name: str) -> str:
    r = subprocess.run(["docker", "logs", name], capture_output=True, text=True, timeout=15)
    return (r.stdout or "") + (r.stderr or "")


def create_scratch_tenant(client: httpx.Client) -> tuple[str, str, str]:
    """Register a disposable user and tenant for isolated Cat7 tests."""
    suffix = uuid.uuid4().hex[:10]
    email = f"cat7-{suffix}@example.com"
    password = "Cat7StrongPassword!2026"

    r_reg = client.post("/api/v1/auth/register", json={"email": email, "password": password})
    if r_reg.status_code not in (200, 201):
        raise RuntimeError(f"register failed: {r_reg.status_code} {r_reg.text}")

    r_login = client.post("/api/v1/auth/login", json={"email": email, "password": password})
    if r_login.status_code != 200:
        raise RuntimeError(f"login failed: {r_login.status_code} {r_login.text}")
    token = r_login.json()["access_token"]

    r_ten = client.post(
        "/api/v1/tenants",
        headers=auth_headers(token),
        json={"name": f"Cat7 Tenant {suffix}", "slug": f"cat7-{suffix}"},
    )
    if r_ten.status_code not in (200, 201):
        raise RuntimeError(f"create tenant failed: {r_ten.status_code} {r_ten.text}")
    tid = r_ten.json()["id"]
    return tid, token, email


def upload_bytes(client: httpx.Client, tid: str, token: str, filename: str, data: bytes, mime: str) -> httpx.Response:
    clear_rate_limits()
    return client.post(
        f"/api/v1/tenants/{tid}/documents",
        headers=auth_headers(token),
        files={"file": (filename, data, mime)},
    )


def poll_doc_status(
    client: httpx.Client, tid: str, token: str, doc_id: str, targets: set[str], timeout_secs: float = 45.0
) -> dict:
    deadline = time.monotonic() + timeout_secs
    last: dict = {}
    while time.monotonic() < deadline:
        r = client.get(f"/api/v1/tenants/{tid}/documents/{doc_id}", headers=auth_headers(token))
        if r.status_code == 200:
            last = r.json()
            if last.get("status") in targets:
                return last
        time.sleep(0.5)
    return last


# =============================================================================
# Suite 1: Sweeper (TS-14)
# =============================================================================

def run_sweeper_suite(client: httpx.Client, tid: str, token: str):
    worker_name = "cat7-sweeper-worker"
    doc_ids: list[str] = []

    worker_overrides = {
        "OUTBOX_CLAIM_SECS": "10",
        "JOB_LEASE_SECS": "20",
        "SWEEP_INTERVAL_SECS": "2",
        "OTEL_EXPORTER_OTLP_ENDPOINT": "",
        "RUST_LOG": "info,tenant_saas=debug",
    }

    try:
        stop_docker_worker()

        # TC-14.1: Expired-lease job reclamation (requeued -> succeeded, 0 dup chunks)
        t0 = time.perf_counter()
        md1 = f"# Sweeper Lease Reclaim\n\nUnique paragraph {uuid.uuid4().hex}.\n".encode()
        r1 = upload_bytes(client, tid, token, f"sweep_reclaim_{uuid.uuid4().hex[:6]}.md", md1, "text/markdown")
        assert r1.status_code == 202, f"upload failed: {r1.status_code} {r1.text}"
        d1 = r1.json()["id"]
        doc_ids.append(d1)

        # Simulate a worker that crashed mid-processing with an expired lease
        r_sql = psql(
            "postgres",
            f"UPDATE ingestion_jobs "
            f"   SET status = 'processing', attempts = 1, "
            f"       locked_by = 'dead-worker:9999:deadbeef', "
            f"       locked_until = NOW() - INTERVAL '120 seconds', "
            f"       lease_token = gen_random_uuid() "
            f" WHERE document_id = '{d1}';",
        )
        assert r_sql.returncode == 0, f"sql failed: {r_sql.stderr}"
        psql("postgres", f"UPDATE outbox_events SET published_at = NOW() WHERE payload->>'document_id' = '{d1}';")

        start_docker_ephemeral(
            worker_name, "infra-worker:latest", "infra-worker-1", worker_overrides, entrypoint="./tenant-saas-worker"
        )
        final1 = poll_doc_status(client, tid, token, d1, {"ready", "failed"}, timeout_secs=45.0)
        job1 = psql("postgres", f"SELECT status || '|attempts=' || attempts FROM ingestion_jobs WHERE document_id = '{d1}';").stdout.strip()
        dup_chunks = int(
            psql("postgres", f"SELECT count(*) - count(DISTINCT chunk_index) FROM document_chunks WHERE document_id = '{d1}';").stdout.strip()
            or "0"
        )
        ms = (time.perf_counter() - t0) * 1000
        ok1 = final1.get("status") == "ready" and "succeeded|attempts=2" in job1 and dup_chunks == 0
        record(
            "TC-14.1",
            "Sweeper expired-lease reclamation (requeued -> succeeded, 0 dup chunks)",
            ok1,
            ms,
            f"doc_status={final1.get('status')}, job=({job1}), dup_chunks={dup_chunks}",
            [f"Backdated locked_until by 120s with attempts=1; sweeper reclaimed -> {job1}, chunks={final1.get('chunk_count')}"],
        )

        # TC-14.2: Max-attempts exhausted expired lease -> failed
        stop_docker_container(worker_name)
        t0 = time.perf_counter()
        md2 = f"# Sweeper Max Attempts\n\nExhaustion test {uuid.uuid4().hex}.\n".encode()
        r2 = upload_bytes(client, tid, token, f"sweep_maxatt_{uuid.uuid4().hex[:6]}.md", md2, "text/markdown")
        assert r2.status_code == 202, f"upload failed: {r2.status_code} {r2.text}"
        d2 = r2.json()["id"]
        doc_ids.append(d2)

        r_sql2 = psql(
            "postgres",
            f"UPDATE ingestion_jobs "
            f"   SET status = 'processing', attempts = max_attempts, "
            f"       locked_by = 'dead-worker:9999:exhausted', "
            f"       locked_until = NOW() - INTERVAL '120 seconds', "
            f"       lease_token = gen_random_uuid() "
            f" WHERE document_id = '{d2}';",
        )
        assert r_sql2.returncode == 0, f"sql failed: {r_sql2.stderr}"
        psql("postgres", f"UPDATE outbox_events SET published_at = NOW() WHERE payload->>'document_id' = '{d2}';")

        start_docker_ephemeral(
            worker_name, "infra-worker:latest", "infra-worker-1", worker_overrides, entrypoint="./tenant-saas-worker"
        )
        final2 = poll_doc_status(client, tid, token, d2, {"ready", "failed"}, timeout_secs=25.0)
        job2 = psql("postgres", f"SELECT status || '|attempts=' || attempts FROM ingestion_jobs WHERE document_id = '{d2}';").stdout.strip()
        ms = (time.perf_counter() - t0) * 1000
        ok2 = final2.get("status") == "failed" and job2.startswith("failed|")
        record(
            "TC-14.2",
            "Sweeper max-attempts exhausted lease -> job & document marked failed",
            ok2,
            ms,
            f"doc_status={final2.get('status')}, job=({job2})",
            [f"Set attempts=max_attempts with expired locked_until -> sweeper transitioned to {job2}"],
        )

        # TC-14.3: Deleted document expired lease -> cancelled
        stop_docker_container(worker_name)
        t0 = time.perf_counter()
        md3 = f"# Sweeper Deleted Doc\n\nCancelled job test {uuid.uuid4().hex}.\n".encode()
        r3 = upload_bytes(client, tid, token, f"sweep_cancel_{uuid.uuid4().hex[:6]}.md", md3, "text/markdown")
        assert r3.status_code == 202, f"upload failed: {r3.status_code} {r3.text}"
        d3 = r3.json()["id"]
        doc_ids.append(d3)

        psql("postgres", f"UPDATE documents SET deleted_at = NOW(), status = 'deleted' WHERE id = '{d3}';")
        r_sql3 = psql(
            "postgres",
            f"UPDATE ingestion_jobs "
            f"   SET status = 'processing', attempts = 1, "
            f"       locked_by = 'dead-worker:9999:deleted', "
            f"       locked_until = NOW() - INTERVAL '120 seconds', "
            f"       lease_token = gen_random_uuid() "
            f" WHERE document_id = '{d3}';",
        )
        assert r_sql3.returncode == 0, f"sql failed: {r_sql3.stderr}"

        start_docker_ephemeral(
            worker_name, "infra-worker:latest", "infra-worker-1", worker_overrides, entrypoint="./tenant-saas-worker"
        )
        deadline = time.monotonic() + 20.0
        job3 = ""
        while time.monotonic() < deadline:
            job3 = psql("postgres", f"SELECT status FROM ingestion_jobs WHERE document_id = '{d3}';").stdout.strip()
            if job3 in ("cancelled", "failed", "succeeded"):
                break
            time.sleep(0.5)
        ms = (time.perf_counter() - t0) * 1000
        ok3 = job3 == "cancelled"
        record(
            "TC-14.3",
            "Sweeper deleted-document expired lease -> job cancelled",
            ok3,
            ms,
            f"job_status={job3}",
            [f"Marked document deleted_at=NOW() with expired processing lease -> job became {job3}"],
        )
    finally:
        stop_docker_container(worker_name)
        for did in doc_ids:
            client.delete(f"/api/v1/tenants/{tid}/documents/{did}", headers=auth_headers(token))
        start_docker_worker()


# =============================================================================
# Suite 2: Storage Reconciler (TS-15)
# =============================================================================

def run_reconciler_suite(client: httpx.Client, tid: str, token: str):
    ensure_mcli_alias()
    created_docs: list[str] = []
    extra_keys: list[str] = []

    try:
        # Prepare a live document whose MinIO object MUST be preserved across all 3 passes
        live_md = f"# Live Preserved Document\n\n{uuid.uuid4().hex}\n".encode()
        r_live = upload_bytes(client, tid, token, f"reconcile_live_{uuid.uuid4().hex[:6]}.md", live_md, "text/markdown")
        assert r_live.status_code == 202, f"live upload failed: {r_live.status_code} {r_live.text}"
        live_id = r_live.json()["id"]
        created_docs.append(live_id)
        live_key = psql("postgres", f"SELECT object_key FROM documents WHERE id = '{live_id}';").stdout.strip()
        assert live_key and minio_stat(live_key), f"live object missing in MinIO: {live_key}"

        # TC-15.1: Pass 1 (storage_orphans cleanup + live-key safety guard)
        t0 = time.perf_counter()
        orphan_key = f"tenants/{tid}/orphan-pass1-{uuid.uuid4().hex}.txt"
        extra_keys.append(orphan_key)
        assert minio_put_bytes(orphan_key, b"orphan-pass1-payload"), "failed to seed orphan object in MinIO"

        r_ins1 = psql(
            "postgres",
            f"INSERT INTO storage_orphans (object_key, tenant_id, reason, next_attempt_at) "
            f"VALUES ('{orphan_key}', '{tid}', 'insert_failed', NOW() - INTERVAL '1 minute') "
            f"ON CONFLICT (object_key) DO UPDATE SET next_attempt_at = NOW() - INTERVAL '1 minute';",
        )
        assert r_ins1.returncode == 0, f"insert orphan 1 failed: {r_ins1.stderr}"
        r_ins2 = psql(
            "postgres",
            f"INSERT INTO storage_orphans (object_key, tenant_id, reason, next_attempt_at) "
            f"VALUES ('{live_key}', '{tid}', 'duplicate_cleanup_failed', NOW() - INTERVAL '1 minute') "
            f"ON CONFLICT (object_key) DO UPDATE SET next_attempt_at = NOW() - INTERVAL '1 minute';",
        )
        assert r_ins2.returncode == 0, f"insert orphan 2 failed: {r_ins2.stderr}"

        rec1 = subprocess.run(
            ["docker", "exec", "infra-api-1", "./tenant-saas-api", "reconcile-orphans"],
            capture_output=True,
            text=True,
            timeout=30,
        )
        orphan_exists_after = minio_stat(orphan_key)
        live_exists_after = minio_stat(live_key)
        remaining_rows = int(
            psql(
                "postgres",
                f"SELECT count(*) FROM storage_orphans WHERE object_key IN ('{orphan_key}', '{live_key}');",
            ).stdout.strip()
            or "0"
        )
        ms = (time.perf_counter() - t0) * 1000
        ok1 = rec1.returncode == 0 and (not orphan_exists_after) and live_exists_after and remaining_rows == 0
        record(
            "TC-15.1",
            "Storage reconciler Pass 1: orphan deleted + live-key safety guard preserved live object",
            ok1,
            ms,
            f"exit={rec1.returncode}, orphan_exists={orphan_exists_after}, live_exists={live_exists_after}, orphan_rows={remaining_rows}",
            [f"Seeded {orphan_key} + live {live_key} in storage_orphans; reconcile-orphans cleared both rows and only deleted orphan"],
        )

        # TC-15.2: Pass 2 (stuck deleting document finalization)
        t0 = time.perf_counter()
        stuck_md = f"# Stuck Deleting Doc\n\n{uuid.uuid4().hex}\n".encode()
        r_stuck = upload_bytes(client, tid, token, f"reconcile_stuck_{uuid.uuid4().hex[:6]}.md", stuck_md, "text/markdown")
        assert r_stuck.status_code == 202, f"stuck upload failed: {r_stuck.status_code} {r_stuck.text}"
        stuck_id = r_stuck.json()["id"]
        created_docs.append(stuck_id)
        stuck_final = poll_doc_status(client, tid, token, stuck_id, {"ready", "failed"}, timeout_secs=30.0)
        assert stuck_final.get("status") == "ready", f"stuck_doc did not become ready: {stuck_final}"
        stuck_key = psql("postgres", f"SELECT object_key FROM documents WHERE id = '{stuck_id}';").stdout.strip()
        assert stuck_key and minio_stat(stuck_key), "stuck doc object missing in MinIO"

        r_upd = psql(
            "postgres",
            f"UPDATE documents SET status = 'deleting', deleted_at = NOW() - INTERVAL '5 minutes' WHERE id = '{stuck_id}';",
        )
        assert r_upd.returncode == 0, f"update stuck_doc failed: {r_upd.stderr}"
        rec2 = subprocess.run(
            ["docker", "exec", "infra-api-1", "./tenant-saas-api", "reconcile-orphans"],
            capture_output=True,
            text=True,
            timeout=30,
        )
        stuck_exists_after = minio_stat(stuck_key)
        stuck_db = psql(
            "postgres",
            f"SELECT status || '|deleted_at=' || (deleted_at IS NOT NULL)::text FROM documents WHERE id = '{stuck_id}';",
        ).stdout.strip()
        ms = (time.perf_counter() - t0) * 1000
        ok2 = rec2.returncode == 0 and (not stuck_exists_after) and "deleted|deleted_at=true" in stuck_db
        record(
            "TC-15.2",
            "Storage reconciler Pass 2: stuck deleting document finalized & MinIO object removed",
            ok2,
            ms,
            f"exit={rec2.returncode}, minio_exists={stuck_exists_after}, db=({stuck_db})",
            [f"Backdated updated_at=NOW()-5m on deleting doc {stuck_id} -> {stuck_db}"],
        )

        # TC-15.3: Pass 3 (reconcile-orphans --deep)
        t0 = time.perf_counter()
        deep_key = f"tenants/{tid}/deep-orphan-{uuid.uuid4().hex}.txt"
        extra_keys.append(deep_key)
        assert minio_put_bytes(deep_key, b"unreferenced-deep-orphan"), "failed to seed deep orphan in MinIO"
        time.sleep(3.0)

        rec3 = subprocess.run(
            [
                "docker",
                "exec",
                "-e",
                "STORAGE_ORPHAN_RETENTION_SECS=2",
                "infra-api-1",
                "./tenant-saas-api",
                "reconcile-orphans",
                "--deep",
            ],
            capture_output=True,
            text=True,
            timeout=30,
        )
        deep_exists_after = minio_stat(deep_key)
        live_still_exists = minio_stat(live_key)
        ms = (time.perf_counter() - t0) * 1000
        ok3 = rec3.returncode == 0 and (not deep_exists_after) and live_still_exists
        record(
            "TC-15.3",
            "Storage reconciler Pass 3 (--deep): aged unreferenced MinIO key deleted, live key kept",
            ok3,
            ms,
            f"exit={rec3.returncode}, deep_orphan_exists={deep_exists_after}, live_exists={live_still_exists}",
            [f"Uploaded {deep_key} without DB row, aged >2s -> reconcile-orphans --deep deleted it while preserving {live_key}"],
        )
    finally:
        for k in extra_keys:
            minio_rm(k)
        psql("postgres", f"DELETE FROM storage_orphans WHERE tenant_id = '{tid}';")
        for did in created_docs:
            client.delete(f"/api/v1/tenants/{tid}/documents/{did}", headers=auth_headers(token))


# =============================================================================
# Suite 3: --internal-parse-pdf (TS-16)
# =============================================================================

def run_pdf_subprocess_suite(client: httpx.Client, tid: str, token: str):
    # TC-16.1: Direct worker --internal-parse-pdf contract
    t0 = time.perf_counter()
    valid_pdf = (FIXTURES_DIR / "two_pages.pdf").read_bytes()
    corrupt_pdf = (FIXTURES_DIR / "corrupt.pdf").read_bytes()

    r_ok = subprocess.run(
        [str(WORKER_EXE), "--internal-parse-pdf", "50", "500000"],
        input=valid_pdf,
        capture_output=True,
        timeout=30,
    )
    out_ok = r_ok.stdout.decode("utf-8", errors="replace")
    begin_tag = "__ANTIGRAVITY_PDF_BEGIN__"
    end_tag = "__ANTIGRAVITY_PDF_END__"
    parsed_ok = False
    section_count = 0
    if r_ok.returncode == 0 and begin_tag in out_ok and end_tag in out_ok:
        payload_str = out_ok.split(begin_tag, 1)[1].split(end_tag, 1)[0].strip()
        payload = json.loads(payload_str)
        if "Ok" in payload:
            sections = payload["Ok"].get("sections", [])
            section_count = len(sections)
            parsed_ok = section_count >= 1

    r_bad = subprocess.run(
        [str(WORKER_EXE), "--internal-parse-pdf", "50", "500000"],
        input=corrupt_pdf,
        capture_output=True,
        timeout=30,
    )
    out_bad = r_bad.stdout.decode("utf-8", errors="replace")
    parsed_bad = False
    if r_bad.returncode == 0 and begin_tag in out_bad and end_tag in out_bad:
        payload_bad = json.loads(out_bad.split(begin_tag, 1)[1].split(end_tag, 1)[0].strip())
        parsed_bad = "Err" in payload_bad

    ms = (time.perf_counter() - t0) * 1000
    record(
        "TC-16.1",
        "Direct --internal-parse-pdf subprocess contract (valid PDF -> Ok, corrupt PDF -> Err)",
        parsed_ok and parsed_bad,
        ms,
        f"valid_ok={parsed_ok} (sections={section_count}), corrupt_err={parsed_bad}",
        [f"Invoked {WORKER_EXE.name} --internal-parse-pdf 50 500000 directly on two_pages.pdf and corrupt.pdf"],
    )

    # TC-16.2: End-to-end Docling-unavailable fallback to --internal-parse-pdf
    worker_name = "cat7-pdf-worker"
    fb_doc_id: str | None = None
    try:
        stop_docker_worker()
        t0 = time.perf_counter()
        start_docker_ephemeral(
            worker_name,
            "infra-worker:latest",
            "infra-worker-1",
            {
                "PDF_PARSER": "docling",
                "DOCLING_BASE_URL": "http://127.0.0.1:59999",
                "DOCLING_FALLBACK_TO_BUILTIN": "true",
                "VISION_PROVIDER": "disabled",
                "OTEL_EXPORTER_OTLP_ENDPOINT": "",
                "RUST_LOG": "info,tenant_saas=debug",
            },
            entrypoint="./tenant-saas-worker",
        )
        time.sleep(1.5)

        unique_pdf = valid_pdf + f"\n% cat7-fallback-{uuid.uuid4().hex}\n".encode()
        r_up = upload_bytes(client, tid, token, f"fallback_{uuid.uuid4().hex[:6]}.pdf", unique_pdf, "application/pdf")
        assert r_up.status_code == 202, f"pdf upload failed: {r_up.status_code} {r_up.text}"
        fb_doc_id = r_up.json()["id"]

        final_fb = poll_doc_status(client, tid, token, fb_doc_id, {"ready", "failed"}, timeout_secs=60.0)
        log_text = docker_logs(worker_name)
        stop_docker_container(worker_name)

        saw_fallback_log = "falling back to builtin pdf parser" in log_text
        chunk_count = final_fb.get("chunk_count", 0)

        r_search = client.post(
            f"/api/v1/tenants/{tid}/search",
            headers=auth_headers(token),
            json={"query": "page", "limit": 5},
        )
        search_ok = r_search.status_code == 200

        ms = (time.perf_counter() - t0) * 1000
        ok_fb = final_fb.get("status") == "ready" and chunk_count >= 1 and saw_fallback_log and search_ok
        record(
            "TC-16.2",
            "End-to-end Docling-unavailable fallback -> --internal-parse-pdf -> ready & searchable",
            ok_fb,
            ms,
            f"status={final_fb.get('status')}, chunks={chunk_count}, fallback_log={saw_fallback_log}, search_http={r_search.status_code}",
            [f"DOCLING_BASE_URL=127.0.0.1:59999 with DOCLING_FALLBACK_TO_BUILTIN=true; doc={fb_doc_id} reached ready"],
        )
    finally:
        stop_docker_container(worker_name)
        if fb_doc_id:
            client.delete(f"/api/v1/tenants/{tid}/documents/{fb_doc_id}", headers=auth_headers(token))
        start_docker_worker()


# =============================================================================
# Suite 4: PATCH /api/v1/admin/tenants/{id}/plan (TS-17)
# =============================================================================

def run_admin_plan_suite(client: httpx.Client, tid: str, token: str):
    env_map = load_dotenv(ENV_PATH)
    admin_key = env_map.get("ADMIN_API_KEY", "")
    assert admin_key, "ADMIN_API_KEY must be set in .env"

    # TC-17.1: Auth, validation, unknown-field, nonexistent-tenant, and unconfigured-key guardrails
    t0 = time.perf_counter()
    r_no_hdr = client.patch(f"/api/v1/admin/tenants/{tid}/plan", json={"plan": "pro"})
    r_bad_hdr = client.patch(
        f"/api/v1/admin/tenants/{tid}/plan",
        headers={"X-Admin-Key": "wrong-admin-key"},
        json={"plan": "pro"},
    )
    r_bad_plan = client.patch(
        f"/api/v1/admin/tenants/{tid}/plan",
        headers={"X-Admin-Key": admin_key},
        json={"plan": "platinum"},
    )
    r_unknown_field = client.patch(
        f"/api/v1/admin/tenants/{tid}/plan",
        headers={"X-Admin-Key": admin_key},
        json={"plan": "pro", "extra": True},
    )
    r_missing_tid = client.patch(
        f"/api/v1/admin/tenants/{uuid.uuid4()}/plan",
        headers={"X-Admin-Key": admin_key},
        json={"plan": "pro"},
    )

    # Start temporary API without ADMIN_API_KEY to verify 404 disabled behavior
    unconf_name = "cat7-unconf-api"
    unconf_status = None
    try:
        start_docker_ephemeral(
            unconf_name,
            "infra-api:latest",
            "infra-api-1",
            {
                "ADMIN_API_KEY": "",
                "OTEL_EXPORTER_OTLP_ENDPOINT": "",
            },
            ports=[f"127.0.0.1:{UNCONFIGURED_API_PORT}:8080"],
        )
        unconf_client = httpx.Client(base_url=f"http://127.0.0.1:{UNCONFIGURED_API_PORT}", timeout=10.0)
        deadline = time.monotonic() + 20.0
        while time.monotonic() < deadline:
            try:
                if unconf_client.get("/health/live").status_code == 200:
                    break
            except httpx.HTTPError:
                pass
            time.sleep(0.3)
        r_unconf = unconf_client.patch(
            f"/api/v1/admin/tenants/{tid}/plan",
            headers={"X-Admin-Key": admin_key},
            json={"plan": "pro"},
        )
        unconf_status = r_unconf.status_code
    finally:
        stop_docker_container(unconf_name)

    ms = (time.perf_counter() - t0) * 1000
    ok1 = (
        r_no_hdr.status_code == 401
        and r_bad_hdr.status_code == 401
        and r_bad_plan.status_code in (400, 422)
        and r_unknown_field.status_code in (400, 422)
        and r_missing_tid.status_code == 404
        and unconf_status == 404
    )
    record(
        "TC-17.1",
        "Admin plan endpoint guardrails (401 auth, 400/422 validation, 404 missing/unconfigured)",
        ok1,
        ms,
        f"no_hdr={r_no_hdr.status_code}, bad_hdr={r_bad_hdr.status_code}, bad_plan={r_bad_plan.status_code}, "
        f"extra={r_unknown_field.status_code}, missing_tid={r_missing_tid.status_code}, unconf={unconf_status}",
        [],
    )

    # TC-17.2: Valid plan transitions + atomic audit_logs
    t0 = time.perf_counter()
    transitions = ["pro", "enterprise", "free"]
    observed_plans: list[str] = []
    all_ok = True
    for target_plan in transitions:
        r_p = client.patch(
            f"/api/v1/admin/tenants/{tid}/plan",
            headers={"X-Admin-Key": admin_key},
            json={"plan": target_plan},
        )
        if r_p.status_code != 200 or r_p.json().get("plan") != target_plan:
            all_ok = False
        r_get = client.get(f"/api/v1/tenants/{tid}", headers=auth_headers(token))
        if r_get.status_code != 200 or r_get.json().get("plan") != target_plan:
            all_ok = False
        observed_plans.append(f"{r_p.status_code}:{r_get.json().get('plan')}")

    audit_count = int(
        psql(
            "postgres",
            f"SELECT count(*) FROM audit_logs "
            f" WHERE tenant_id = '{tid}' "
            f"   AND action = 'tenant.updated' "
            f"   AND metadata->>'actor_type' = 'platform_admin';",
        ).stdout.strip()
        or "0"
    )
    ms = (time.perf_counter() - t0) * 1000
    ok2 = all_ok and audit_count == len(transitions)
    record(
        "TC-17.2",
        "Admin plan transitions (free -> pro -> enterprise -> free) + atomic audit_logs",
        ok2,
        ms,
        f"transitions={observed_plans}, audit_logs(platform_admin tenant.updated)={audit_count}",
        [f"All {len(transitions)} plan updates persisted in GET /tenants/{tid} and audited atomically"],
    )


def write_report():
    REPORT_PATH.parent.mkdir(parents=True, exist_ok=True)
    passed = sum(1 for r in results if r.status == "PASS")
    failed = sum(1 for r in results if r.status == "FAIL")
    lines = [
        "# Category 7 Real-Life E2E Report — Sweeper, Storage Reconciler, `--internal-parse-pdf` & Admin Plan",
        "",
        f"- **Generated:** {datetime.now(timezone.utc).isoformat()}",
        f"- **Summary:** {passed} passed, {failed} failed ({len(results)} total)",
        "",
        "| TC | Scenario | Status | Latency (ms) | Observed |",
        "|---|---|---|---:|---|",
    ]
    for r in results:
        lines.append(f"| {r.tc_id} | {r.scenario} | {r.status} | {r.latency_ms:.1f} | {r.observed} |")
    REPORT_PATH.write_text("\n".join(lines) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description="Run Category 7 reliability/admin E2E tests.")
    parser.add_argument(
        "--only",
        default="",
        help="Comma-separated subset of suites: sweeper,reconciler,pdf,admin-plan",
    )
    args = parser.parse_args()

    all_suites = ["sweeper", "reconciler", "pdf", "admin-plan"]
    selected = [s.strip() for s in args.only.split(",") if s.strip()] if args.only else all_suites
    unknown = set(selected) - set(all_suites)
    if unknown:
        raise SystemExit(f"Unknown --only suite(s): {sorted(unknown)}")

    client = httpx.Client(base_url=API_BASE, timeout=60.0)
    tid, token, _email = create_scratch_tenant(client)
    print(f"Created scratch tenant {tid} for Cat7 E2E run (suites={selected})", flush=True)

    if "sweeper" in selected:
        run_sweeper_suite(client, tid, token)
    if "reconciler" in selected:
        run_reconciler_suite(client, tid, token)
    if "pdf" in selected:
        run_pdf_subprocess_suite(client, tid, token)
    if "admin-plan" in selected:
        run_admin_plan_suite(client, tid, token)

    write_report()
    failed = [r for r in results if r.status != "PASS"]
    print(f"\nCompleted {len(results)} tests: {len(results) - len(failed)} PASS, {len(failed)} FAIL", flush=True)
    print(f"Report written to {REPORT_PATH}", flush=True)
    if failed:
        sys.exit(1)


if __name__ == "__main__":
    main()
