#!/usr/bin/env python3
"""
Automated verification runner for the Docling Layout-Aware PDF Parser Test Plan.

Requires:
  - tenant-saas-api running at http://127.0.0.1:8080
  - tenant-saas-worker running with PDF_PARSER=docling
  - infra-docling-1 healthy at http://127.0.0.1:5001
  - infra-postgres-1 running (inspected via docker exec psql for chunk metadata)

Outputs:
  - docs/Layout-aware PDF parser testing/docling_test_results.json
  - docs/Layout-aware PDF parser testing/TEST_RESULTS.md
"""

from __future__ import annotations

import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from dataclasses import dataclass, asdict
from pathlib import Path
from typing import Any

API_BASE = os.environ.get("API_BASE", "http://127.0.0.1:8080")
DOCLING_BASE = os.environ.get("DOCLING_BASE", "http://127.0.0.1:5001")
POSTGRES_CONTAINER = os.environ.get("POSTGRES_CONTAINER", "infra-postgres-1")

ROOT_DIR = Path(__file__).resolve().parent
SAMPLE_DIR = ROOT_DIR / "sample pdfs"
RESULTS_JSON_PATH = ROOT_DIR / "docling_test_results.json"
RESULTS_MD_PATH = ROOT_DIR / "TEST_RESULTS.md"

PDF_01 = "01_table_heavy_asset_register.pdf"
PDF_02 = "02_table_heavy_security_control_matrix.pdf"
PDF_03 = "03_scanned_records_ocr_test.pdf"


@dataclass
class CheckResult:
    name: str
    passed: bool
    detail: str


@dataclass
class SuiteResult:
    suite_id: str
    title: str
    pdfs: str
    passed: bool
    checks: list[CheckResult]


def http_json(
    method: str,
    url: str,
    payload: dict[str, Any] | None = None,
    token: str | None = None,
    timeout: int = 60,
) -> tuple[int, Any]:
    headers = {"Accept": "application/json"}
    data = None
    if payload is not None:
        data = json.dumps(payload).encode("utf-8")
        headers["Content-Type"] = "application/json"
    if token:
        headers["Authorization"] = f"Bearer {token}"
    req = urllib.request.Request(url, data=data, headers=headers, method=method)
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8")
            return resp.status, json.loads(raw) if raw else None
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode("utf-8", errors="replace")
        try:
            body = json.loads(raw)
        except Exception:
            body = raw
        return exc.code, body


def upload_pdf(
    tenant_id: str,
    token: str,
    path: Path,
    title: str,
) -> tuple[int, Any]:
    boundary = f"----DoclingTestBoundary{uuid.uuid4().hex}"
    file_bytes = path.read_bytes()
    parts = [
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="title"\r\n\r\n'
            f"{title}\r\n"
        ).encode("utf-8"),
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="{path.name}"\r\n'
            f"Content-Type: application/pdf\r\n\r\n"
        ).encode("utf-8"),
        file_bytes,
        f"\r\n--{boundary}--\r\n".encode("utf-8"),
    ]
    body = b"".join(parts)
    req = urllib.request.Request(
        f"{API_BASE}/api/v1/tenants/{tenant_id}/documents",
        data=body,
        headers={
            "Authorization": f"Bearer {token}",
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "Accept": "application/json",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=60) as resp:
            return resp.status, json.loads(resp.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        raw = exc.read().decode("utf-8", errors="replace")
        try:
            parsed = json.loads(raw)
        except Exception:
            parsed = raw
        return exc.code, parsed


def poll_document_ready(
    tenant_id: str, token: str, doc_id: str, timeout_secs: int = 240
) -> dict[str, Any]:
    deadline = time.monotonic() + timeout_secs
    last_status = None
    while time.monotonic() < deadline:
        code, body = http_json(
            "GET",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/documents/{doc_id}/status",
            token=token,
        )
        if code != 200:
            raise RuntimeError(f"status poll failed ({code}): {body}")
        last_status = body
        if body["status"] in ("ready", "failed"):
            return body
        time.sleep(1.0)
    raise TimeoutError(f"Document {doc_id} timed out; last status: {last_status}")


def fetch_chunks_from_db(tenant_id: str, doc_id: str) -> list[dict[str, Any]]:
    sql = (
        "SELECT coalesce(json_agg(t ORDER BY t.chunk_index), '[]'::json)::text "
        "FROM ("
        "  SELECT chunk_index, token_count, embedding_model, embedding_version, metadata, content "
        "  FROM public.document_chunks "
        f"  WHERE tenant_id = '{tenant_id}' AND document_id = '{doc_id}'"
        ") t;"
    )
    proc = subprocess.run(
        [
            "docker",
            "exec",
            "-i",
            POSTGRES_CONTAINER,
            "psql",
            "-U",
            "db_owner",
            "-d",
            "tenant_saas",
            "-t",
            "-A",
        ],
        input=sql,
        text=True,
        capture_output=True,
        encoding="utf-8",
        check=True,
    )
    out = proc.stdout.strip()
    if not out:
        return []
    return json.loads(out)


def extract_markdown_table_blocks(text: str) -> list[list[str]]:
    blocks: list[list[str]] = []
    cur: list[str] = []
    for line in text.splitlines():
        s = line.strip()
        if s.startswith("|") and s.endswith("|") and s.count("|") >= 2:
            cur.append(s)
        else:
            if len(cur) >= 2:
                blocks.append(cur)
            cur = []
    if len(cur) >= 2:
        blocks.append(cur)
    return blocks


def is_pipe_separator(line: str) -> bool:
    inner = line.strip().strip("|")
    cells = [c.strip() for c in inner.split("|")]
    return bool(cells) and all(
        len(c) >= 3 and "-" in c and all(ch in "-:" for ch in c) for c in cells
    )


def count_pipe_cols(line: str) -> int:
    # Unescaped pipes delimit columns: count pipes not preceded by backslash.
    unescaped = re.findall(r"(?<!\\)\|", line.strip())
    return max(0, len(unescaped) - 1)


def chunk_page_covers(chunk: dict[str, Any], target_page: int) -> bool:
    meta = chunk.get("metadata") or {}
    ps = meta.get("page_start")
    pe = meta.get("page_end")
    return isinstance(ps, int) and isinstance(pe, int) and ps <= target_page <= pe


def verify_table_accuracy(
    chunks_01: list[dict[str, Any]], chunks_02: list[dict[str, Any]]
) -> SuiteResult:
    checks: list[CheckResult] = []

    text_01 = "\n".join(c["content"] for c in chunks_01)
    missing_assets = [
        f"AST-{n}" for n in range(1001, 1031) if f"AST-{n}" not in text_01
    ]
    checks.append(
        CheckResult(
            "01: All 30 asset rows (AST-1001..AST-1030) extracted",
            len(missing_assets) == 0,
            "all 30 present"
            if not missing_assets
            else f"missing: {missing_assets}",
        )
    )

    wrapped_01 = "Review configuration quarterly; retain approval, maintenance and custody evidence. Replace at end of vendor support or approved lifecycle."
    checks.append(
        CheckResult(
            "01: Wrapped cell text collapsed cleanly without line break corruption",
            wrapped_01 in text_01,
            "exact wrapped rule text found"
            if wrapped_01 in text_01
            else "wrapped text altered or split across lines",
        )
    )

    lifecycle_events = [
        "Purchase request",
        "Receipt and tagging",
        "Assignment",
        "Transfer",
        "Repair / quarantine",
        "Retirement",
        "Lost / stolen",
    ]
    missing_lc = [e for e in lifecycle_events if e not in text_01]
    checks.append(
        CheckResult(
            "01: All 7 Lifecycle control matrix rows extracted",
            len(missing_lc) == 0,
            "all 7 present" if not missing_lc else f"missing: {missing_lc}",
        )
    )

    text_02 = "\n".join(c["content"] for c in chunks_02)
    control_ids = [
        "ID-01", "PR-02", "AU-03", "SE-04", "DA-05", "RE-06", "IN-07", "RE-08",
        "CH-09", "VU-10", "LO-11", "TH-12", "ID-13", "PR-14", "AU-15", "SE-16",
        "DA-17", "RE-18", "IN-19", "RE-20", "CH-21", "VU-22", "LO-23", "TH-24",
        "ID-25", "PR-26", "AU-27", "SE-28",
    ]
    missing_ctrl = [cid for cid in control_ids if cid not in text_02]
    checks.append(
        CheckResult(
            "02: All 28 security control rows (ID-01..SE-28) extracted",
            len(missing_ctrl) == 0,
            "all 28 present"
            if not missing_ctrl
            else f"missing: {missing_ctrl}",
        )
    )

    wrapped_02 = "The control owner must document the requirement, verify operation, record exceptions and retain evidence sufficient to reproduce the review decision."
    checks.append(
        CheckResult(
            "02: Wrapped Requirement cell text intact",
            wrapped_02 in text_02,
            "exact wrapped requirement text found"
            if wrapped_02 in text_02
            else "wrapped requirement text altered",
        )
    )

    page4_02_tokens = ["Verified", "Corroborated", "Indicative", "EX-014", "EX-021", "EX-026"]
    missing_p4 = [t for t in page4_02_tokens if t not in text_02]
    checks.append(
        CheckResult(
            "02: Evidence quality grades and Exception register rows extracted",
            len(missing_p4) == 0,
            "all 6 tokens present" if not missing_p4 else f"missing: {missing_p4}",
        )
    )

    # Check Markdown table structural consistency & element_type metadata
    for label, chunks in [("01", chunks_01), ("02", chunks_02)]:
        table_chunks = [
            c
            for c in chunks
            if (c.get("metadata") or {}).get("element_type") in ("table", "mixed")
        ]
        bad_blocks: list[str] = []
        block_count = 0
        for c in chunks:
            blocks = extract_markdown_table_blocks(c["content"])
            block_count += len(blocks)
            for b in blocks:
                if len(b) < 2 or not is_pipe_separator(b[1]):
                    bad_blocks.append(f"chunk {c['chunk_index']}: missing |---| separator")
                    continue
                expected_cols = count_pipe_cols(b[0])
                for r_idx, row in enumerate(b):
                    cols = count_pipe_cols(row)
                    if cols != expected_cols:
                        bad_blocks.append(
                            f"chunk {c['chunk_index']} row {r_idx}: {cols} cols != {expected_cols}"
                        )
                        break
        checks.append(
            CheckResult(
                f"{label}: Markdown pipe table structure & element_type metadata valid",
                len(table_chunks) > 0 and block_count > 0 and len(bad_blocks) == 0,
                f"{len(table_chunks)} table/mixed chunks, {block_count} pipe-table blocks, 0 malformed"
                if len(table_chunks) > 0 and block_count > 0 and not bad_blocks
                else f"table_chunks={len(table_chunks)}, blocks={block_count}, bad={bad_blocks[:3]}",
            )
        )

    return SuiteResult(
        suite_id="T1",
        title="Table extraction accuracy",
        pdfs="01 and 02",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_multipage_continuity(
    chunks_01: list[dict[str, Any]], chunks_02: list[dict[str, Any]]
) -> SuiteResult:
    checks: list[CheckResult] = []

    for label, chunks, boundaries in [
        ("01", chunks_01, [("AST-1011", "AST-1012"), ("AST-1025", "AST-1026")]),
        ("02", chunks_02, [("LO-11", "TH-12"), ("ID-25", "PR-26")]),
    ]:
        full = "\n".join(c["content"] for c in chunks)
        for left, right in boundaries:
            idx_l = full.find(left)
            idx_r = full.find(right)
            ok = idx_l != -1 and idx_r != -1 and idx_l < idx_r
            checks.append(
                CheckResult(
                    f"{label}: Boundary continuity {left} -> {right}",
                    ok,
                    f"ordered at offsets {idx_l} -> {idx_r}"
                    if ok
                    else f"missing or out-of-order ({idx_l}, {idx_r})",
                )
            )

        # Check continuation header repetition and no mid-row / token-limit violations
        over_tokens = [c["chunk_index"] for c in chunks if c["token_count"] > 500]
        bad_continuations: list[int] = []
        split_table_continuations = 0
        for c in chunks:
            meta = c.get("metadata") or {}
            sci = meta.get("section_chunk_index", 0)
            etype = meta.get("element_type")
            blocks = extract_markdown_table_blocks(c["content"])
            if sci >= 1 and etype in ("table", "mixed"):
                split_table_continuations += 1
                if not blocks or not is_pipe_separator(blocks[0][1]):
                    bad_continuations.append(c["chunk_index"])

        broken_rows = []
        for c in chunks:
            for line in c["content"].splitlines():
                s = line.strip()
                if s.startswith("|") and not s.endswith("|"):
                    broken_rows.append(f"chunk {c['chunk_index']}: {s[:40]}")

        checks.append(
            CheckResult(
                f"{label}: Continuation chunks preserve 2-line headers & stay <= 500 tokens without mid-row splits",
                not over_tokens and not bad_continuations and not broken_rows,
                f"continuations_checked={split_table_continuations}, max_tokens={max(c['token_count'] for c in chunks)}, 0 broken rows"
                if not over_tokens and not bad_continuations and not broken_rows
                else f"over_tokens={over_tokens}, bad_cont={bad_continuations}, broken_rows={broken_rows[:3]}",
            )
        )

    return SuiteResult(
        suite_id="T2",
        title="Multi-page table continuity",
        pdfs="01 and 02",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_heading_hierarchy(
    chunks_01: list[dict[str, Any]], chunks_02: list[dict[str, Any]]
) -> SuiteResult:
    checks: list[CheckResult] = []

    for label, chunks, expected_headings in [
        (
            "01",
            chunks_01,
            ["1. Asset inventory", "2. Lifecycle control matrix", "3. Definitions and notes"],
        ),
        (
            "02",
            chunks_02,
            ["1. Control applicability", "2. Evidence quality", "3. Exception register"],
        ),
    ]:
        seen_headings: list[str] = []
        seen_paths: list[list[str]] = []
        for c in chunks:
            meta = c.get("metadata") or {}
            h = meta.get("heading")
            hp = meta.get("heading_path") or []
            if isinstance(h, str) and h not in seen_headings:
                seen_headings.append(h)
            if hp and hp not in seen_paths:
                seen_paths.append(hp)

        missing = [
            eh
            for eh in expected_headings
            if not any(eh in h or eh.lower() in h.lower() for h in seen_headings)
        ]
        checks.append(
            CheckResult(
                f"{label}: Expected section headings captured in metadata.heading/heading_path",
                len(missing) == 0,
                f"headings={seen_headings}; paths={seen_paths}"
                if not missing
                else f"missing={missing}; got headings={seen_headings}",
            )
        )

        # Furniture running footer exclusion
        footer_leaks = [
            c["chunk_index"]
            for c in chunks
            if "SYNTHETIC RAG TEST FIXTURE" in c["content"]
            or "SYNTHETIC RAG TEST FIXTURE" in str((c.get("metadata") or {}).get("heading") or "")
        ]
        checks.append(
            CheckResult(
                f"{label}: Running footer excluded as furniture",
                len(footer_leaks) == 0,
                "0 footer leaks across all chunks"
                if not footer_leaks
                else f"footer found in chunks: {footer_leaks}",
            )
        )

    return SuiteResult(
        suite_id="T3",
        title="Heading hierarchy",
        pdfs="01 and 02",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_page_provenance(
    chunks_01: list[dict[str, Any]],
    chunks_02: list[dict[str, Any]],
    chunks_03: list[dict[str, Any]],
) -> SuiteResult:
    checks: list[CheckResult] = []

    for label, chunks, max_pages, anchors in [
        (
            "01",
            chunks_01,
            4,
            [
                ("AST-1001", 1),
                ("AST-1018", 2),
                ("AST-1028", 3),
                ("Purchase request", 4),
                ("Definitions and notes", 4),
            ],
        ),
        (
            "02",
            chunks_02,
            4,
            [
                ("ID-01", 1),
                ("TH-12", 2),
                ("PR-26", 3),
                ("EX-021", 4),
            ],
        ),
        (
            "03",
            chunks_03,
            2,
            [
                ("ADM-009", 1),
                ("MED-350", 2),
            ],
        ),
    ]:
        bad_meta = []
        for c in chunks:
            meta = c.get("metadata") or {}
            ps = meta.get("page_start")
            pe = meta.get("page_end")
            if c.get("embedding_version") != "p4-v3":
                bad_meta.append(f"chunk {c['chunk_index']}: version={c.get('embedding_version')}")
            if meta.get("parser") != "docling":
                bad_meta.append(f"chunk {c['chunk_index']}: parser={meta.get('parser')}")
            if not (isinstance(ps, int) and isinstance(pe, int) and 1 <= ps <= pe <= max_pages):
                bad_meta.append(f"chunk {c['chunk_index']}: invalid pages ({ps}, {pe})")

        checks.append(
            CheckResult(
                f"{label}: All chunks have parser='docling', embedding_version='p4-v3', valid 1-based pages (1..={max_pages})",
                len(chunks) > 0 and len(bad_meta) == 0,
                f"{len(chunks)} chunks verified"
                if chunks and not bad_meta
                else f"issues: {bad_meta[:4]}",
            )
        )

        for token, exp_page in anchors:
            matching = [c for c in chunks if token in c["content"]]
            ok = bool(matching) and any(chunk_page_covers(c, exp_page) for c in matching)
            got_pages = [
                (
                    (c.get("metadata") or {}).get("page_start"),
                    (c.get("metadata") or {}).get("page_end"),
                )
                for c in matching
            ]
            checks.append(
                CheckResult(
                    f"{label}: '{token}' mapped to page {exp_page}",
                    ok,
                    f"found in page range {got_pages}"
                    if ok
                    else f"token_matches={len(matching)}, pages={got_pages}",
                )
            )

    return SuiteResult(
        suite_id="T4",
        title="Page provenance",
        pdfs="All three",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_ocr_extraction(
    status_03: dict[str, Any], chunks_03: list[dict[str, Any]]
) -> SuiteResult:
    checks: list[CheckResult] = []
    checks.append(
        CheckResult(
            "03: Image-only PDF parsed to status='ready' via OCR",
            status_03.get("status") == "ready" and len(chunks_03) > 0,
            f"status={status_03.get('status')}, chunks={len(chunks_03)}",
        )
    )

    text_03 = "\n".join(c["content"] for c in chunks_03)
    expected_tokens = [
        "Access Review Record",
        "MFG-RC-001",
        "01 October 2026",
        "Security Operations Manager",
        "USR-104",
        "USR-118",
        "SVC-022",
        "ADM-009",
        "Media Disposal and Exception Record",
        "MFG-RC-002",
        "Records Manager",
        "MED-331",
        "REC-8821",
        "MED-338",
        "MED-342",
        "MED-350",
        "REC-8894",
    ]
    missing = [t for t in expected_tokens if t.lower() not in text_03.lower()]
    checks.append(
        CheckResult(
            "03: Critical OCR tokens extracted across Page 1 & Page 2",
            len(missing) == 0,
            f"all {len(expected_tokens)} expected OCR tokens recovered"
            if not missing
            else f"missing OCR tokens: {missing}",
        )
    )

    return SuiteResult(
        suite_id="T5",
        title="OCR extraction",
        pdfs="03",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_reading_order(chunks_03: list[dict[str, Any]]) -> SuiteResult:
    checks: list[CheckResult] = []
    ordered = sorted(chunks_03, key=lambda c: c["chunk_index"])
    combined = "\n\n".join(c["content"] for c in ordered)

    sequence = [
        "Access Review Record",
        "USR-104",
        "USR-118",
        "SVC-022",
        "ADM-009",
        "Media Disposal and Exception Record",
        "MED-331",
        "MED-338",
        "MED-342",
        "MED-350",
    ]
    positions = [combined.lower().find(tok.lower()) for tok in sequence]
    strictly_increasing = all(p != -1 for p in positions) and all(
        positions[i] < positions[i + 1] for i in range(len(positions) - 1)
    )
    checks.append(
        CheckResult(
            "03: Chunk sequence preserves Page 1 -> Page 2 and header -> prose -> table order",
            strictly_increasing,
            "all 10 landmarks strictly ordered"
            if strictly_increasing
            else f"positions={list(zip(sequence, positions))}",
        )
    )

    # Also verify page_start monotonically non-decreasing across chunk_index
    page_starts = [
        (c.get("metadata") or {}).get("page_start", 0) for c in ordered
    ]
    monotonic_pages = all(
        page_starts[i] <= page_starts[i + 1] for i in range(len(page_starts) - 1)
    )
    checks.append(
        CheckResult(
            "03: page_start is monotonically non-decreasing across chunk_index",
            monotonic_pages,
            f"page_starts={page_starts}",
        )
    )

    return SuiteResult(
        suite_id="T6",
        title="Reading order",
        pdfs="03",
        passed=all(c.passed for c in checks),
        checks=checks,
    )


def verify_citations(
    tenant_id: str,
    token: str,
    doc_ids: dict[str, str],
) -> tuple[SuiteResult, list[dict[str, Any]]]:
    checks: list[CheckResult] = []
    qa_logs: list[dict[str, Any]] = []

    queries = [
        (
            "01",
            doc_ids[PDF_01],
            "What is the location and status of asset AST-1003?",
            "DC-A / Perimeter",
            1,
        ),
        (
            "01",
            doc_ids[PDF_01],
            "Which location and model correspond to asset AST-1018?",
            "Atlas R640",
            2,
        ),
        (
            "01",
            doc_ids[PDF_01],
            "In the lifecycle control matrix, what is the target time and required approval for Lost / stolen assets?",
            "Immediately",
            4,
        ),
        (
            "02",
            doc_ids[PDF_02],
            "For control AU-03, who is the owner and what is the review frequency?",
            "Records Manager",
            1,
        ),
        (
            "02",
            doc_ids[PDF_02],
            "For control TH-12, what is its family and owner?",
            "Third parties",
            2,
        ),
        (
            "02",
            doc_ids[PDF_02],
            "What is the expiry date and control for exception EX-021?",
            "2027-01-15",
            4,
        ),
        (
            "03",
            doc_ids[PDF_03],
            "What is the status and control item for record ADM-009?",
            "Directory administration",
            1,
        ),
        (
            "03",
            doc_ids[PDF_03],
            "What is the review note for SVC-022?",
            "overdue",
            1,
        ),
        (
            "03",
            doc_ids[PDF_03],
            "What destruction certificate ticket is recorded for MED-350?",
            "REC-8894",
            2,
        ),
        (
            "03",
            doc_ids[PDF_03],
            "What is the review window start and end date in the Access Review Record?",
            ["October", "December", "2026"],
            1,
        ),
    ]

    for idx, (label, doc_id, question, expected_fact, expected_page) in enumerate(
        queries, start=1
    ):
        s_code, s_body = http_json(
            "POST",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/search",
            payload={"query": question, "limit": 5, "document_ids": [doc_id]},
            token=token,
        )
        r_code, r_body = http_json(
            "POST",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/rag/ask",
            payload={"question": question, "top_k": 5, "document_ids": [doc_id]},
            token=token,
            timeout=90,
        )

        search_hits = (s_body or {}).get("results", []) if s_code == 200 else []
        search_page_ok = any(
            isinstance(h.get("page_start"), int)
            and isinstance(h.get("page_end"), int)
            and h["page_start"] <= expected_page <= h["page_end"]
            for h in search_hits[:3]
        )

        answer = (r_body or {}).get("answer", "") if r_code == 200 else ""
        citations = (r_body or {}).get("citations", []) if r_code == 200 else []
        has_inline_citation = bool(re.search(r"\[S\d+\]", answer))
        expected_facts = (
            [expected_fact] if isinstance(expected_fact, str) else list(expected_fact)
        )
        fact_ok = all(f.lower() in answer.lower() for f in expected_facts)
        cited_page_ok = any(
            c.get("document_id") == doc_id
            and isinstance(c.get("page_start"), int)
            and isinstance(c.get("page_end"), int)
            and c["page_start"] <= expected_page <= c["page_end"]
            for c in citations
        )

        ok = (
            s_code == 200
            and r_code == 200
            and search_page_ok
            and has_inline_citation
            and fact_ok
            and cited_page_ok
        )
        cited_pages = [
            f"{c.get('source_id')}:p{c.get('page_start')}-{c.get('page_end')}"
            for c in citations
        ]
        checks.append(
            CheckResult(
                f"{label} Q{idx} (exp p.{expected_page}): '{question}'",
                ok,
                f"fact={fact_ok}, cited={cited_pages}, search_top3_match={search_page_ok}",
            )
        )
        qa_logs.append(
            {
                "pdf": label,
                "question": question,
                "expected_fact": expected_fact,
                "expected_page": expected_page,
                "search_status": s_code,
                "search_mode": (s_body or {}).get("mode") if isinstance(s_body, dict) else None,
                "search_top_pages": [
                    (h.get("page_start"), h.get("page_end"), h.get("heading"))
                    for h in search_hits[:3]
                ],
                "rag_status": r_code,
                "answer": answer,
                "citations": citations,
                "passed": ok,
            }
        )

    return (
        SuiteResult(
            suite_id="T7",
            title="Citation page accuracy",
            pdfs="All three",
            passed=all(c.passed for c in checks),
            checks=checks,
        ),
        qa_logs,
    )


def render_markdown_report(report: dict[str, Any]) -> str:
    lines = [
        "# Docling Layout-Aware PDF Parser — Verification Results",
        "",
        f"- **Run timestamp (UTC):** `{report['timestamp_utc']}`",
        f"- **Branch / Commit:** `{report['git_branch']}` (`{report['git_commit']}`)",
        f"- **API Base:** `{report['api_base']}`",
        f"- **Docling Base:** `{report['docling_base']}`",
        f"- **Overall Result:** **{'PASS' if report['overall_passed'] else 'FAIL'}**",
        "",
        "## 1. Ingestion Summary",
        "",
        "| PDF | Status | Chunks | Ingestion Time (s) | Parser | Embedding Version | Element Types |",
        "|---|---|---:|---:|---|---|---|",
    ]
    for pdf_name, info in report["documents"].items():
        etypes = ", ".join(f"{k}:{v}" for k, v in sorted(info["element_types"].items()))
        lines.append(
            f"| `{pdf_name}` | `{info['status']}` | {info['chunk_count']} | {info['ingest_secs']:.2f} | "
            f"`{info['parser']}` (`{info['parser_version']}`) | `{info['embedding_version']}` | {etypes} |"
        )

    lines.extend(
        [
            "",
            "## 2. Test Suite Results",
            "",
            "| Suite | Test | PDFs | Result | Checks Passed |",
            "|---|---|---|---|---|",
        ]
    )
    for s in report["suites"]:
        passed_cnt = sum(1 for c in s["checks"] if c["passed"])
        total_cnt = len(s["checks"])
        badge = "PASS" if s["passed"] else "FAIL"
        lines.append(
            f"| **{s['suite_id']}** | {s['title']} | {s['pdfs']} | **{badge}** | {passed_cnt}/{total_cnt} |"
        )

    lines.extend(["", "## 3. Detailed Check Breakdown", ""])
    for s in report["suites"]:
        lines.append(f"### {s['suite_id']}: {s['title']} ({s['pdfs']}) — {'PASS' if s['passed'] else 'FAIL'}")
        lines.append("")
        for c in s["checks"]:
            mark = "PASS" if c["passed"] else "FAIL"
            lines.append(f"- **[{mark}]** {c['name']} — {c['detail']}")
        lines.append("")

    lines.extend(["## 4. Citation Verification Sample Outputs (T7)", ""])
    for item in report["qa_logs"]:
        cites = ", ".join(
            f"{c.get('source_id')} (p.{c.get('page_start')}-{c.get('page_end')}, {c.get('heading')})"
            for c in item["citations"]
        )
        lines.extend(
            [
                f"#### [{ 'PASS' if item['passed'] else 'FAIL' }] PDF {item['pdf']} (expected p.{item['expected_page']}): {item['question']}",
                f"- **Expected fact:** `{item['expected_fact']}`",
                f"- **Citations:** {cites or 'none'}",
                f"- **Answer:** {item['answer']}",
                "",
            ]
        )
    return "\n".join(lines)


def main() -> int:
    # 1. Health checks
    api_code, api_health = http_json("GET", f"{API_BASE}/health/ready")
    doc_code, doc_health = http_json("GET", f"{DOCLING_BASE}/health")
    if api_code != 200 or doc_code != 200:
        print(f"Health check failed: api=({api_code}, {api_health}), docling=({doc_code}, {doc_health})", file=sys.stderr)
        return 1

    # 2. Register user, login, create isolated tenant
    suffix = uuid.uuid4().hex[:10]
    email = f"docling-test-{suffix}@example.com"
    password = f"TestPass-{suffix}-Secure!"
    reg_code, reg_body = http_json(
        "POST",
        f"{API_BASE}/api/v1/auth/register",
        payload={"email": email, "password": password},
    )
    assert reg_code == 201, f"register failed: {reg_code} {reg_body}"

    login_code, login_body = http_json(
        "POST",
        f"{API_BASE}/api/v1/auth/login",
        payload={"email": email, "password": password},
    )
    assert login_code == 200, f"login failed: {login_code} {login_body}"
    token = login_body["access_token"]

    ten_code, ten_body = http_json(
        "POST",
        f"{API_BASE}/api/v1/tenants",
        payload={"name": f"Docling Test {suffix}", "slug": f"docling-test-{suffix}"},
        token=token,
    )
    assert ten_code == 201, f"create tenant failed: {ten_code} {ten_body}"
    tenant_id = ten_body["id"]

    # 3. Upload and wait for ingestion of all 3 sample PDFs
    doc_ids: dict[str, str] = {}
    statuses: dict[str, dict[str, Any]] = {}
    chunks_by_pdf: dict[str, list[dict[str, Any]]] = {}
    ingest_secs: dict[str, float] = {}

    for pdf_name in (PDF_01, PDF_02, PDF_03):
        pdf_path = SAMPLE_DIR / pdf_name
        t0 = time.monotonic()
        up_code, up_body = upload_pdf(tenant_id, token, pdf_path, pdf_path.stem)
        assert up_code == 202, f"upload {pdf_name} failed: {up_code} {up_body}"
        doc_id = up_body["id"]
        doc_ids[pdf_name] = doc_id
        st = poll_document_ready(tenant_id, token, doc_id, timeout_secs=240)
        ingest_secs[pdf_name] = time.monotonic() - t0
        statuses[pdf_name] = st
        assert st["status"] == "ready", f"{pdf_name} failed ingestion: {st}"
        chunks_by_pdf[pdf_name] = fetch_chunks_from_db(tenant_id, doc_id)

    # 4. Run all 7 suites
    s1 = verify_table_accuracy(chunks_by_pdf[PDF_01], chunks_by_pdf[PDF_02])
    s2 = verify_multipage_continuity(chunks_by_pdf[PDF_01], chunks_by_pdf[PDF_02])
    s3 = verify_heading_hierarchy(chunks_by_pdf[PDF_01], chunks_by_pdf[PDF_02])
    s4 = verify_page_provenance(
        chunks_by_pdf[PDF_01], chunks_by_pdf[PDF_02], chunks_by_pdf[PDF_03]
    )
    s5 = verify_ocr_extraction(statuses[PDF_03], chunks_by_pdf[PDF_03])
    s6 = verify_reading_order(chunks_by_pdf[PDF_03])
    s7, qa_logs = verify_citations(tenant_id, token, doc_ids)

    suites = [s1, s2, s3, s4, s5, s6, s7]
    overall_passed = all(s.passed for s in suites)

    git_branch = subprocess.check_output(["git", "rev-parse", "--abbrev-ref", "HEAD"], text=True).strip()
    git_commit = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], text=True).strip()

    doc_summaries: dict[str, Any] = {}
    for pdf_name in (PDF_01, PDF_02, PDF_03):
        ch = chunks_by_pdf[pdf_name]
        etypes: dict[str, int] = {}
        for c in ch:
            et = (c.get("metadata") or {}).get("element_type", "unknown")
            etypes[et] = etypes.get(et, 0) + 1
        first_meta = (ch[0].get("metadata") or {}) if ch else {}
        doc_summaries[pdf_name] = {
            "document_id": doc_ids[pdf_name],
            "status": statuses[pdf_name]["status"],
            "chunk_count": len(ch),
            "ingest_secs": ingest_secs[pdf_name],
            "parser": first_meta.get("parser"),
            "parser_version": first_meta.get("parser_version"),
            "embedding_version": ch[0].get("embedding_version") if ch else None,
            "embedding_model": ch[0].get("embedding_model") if ch else None,
            "element_types": etypes,
            "chunks": ch,
        }

    report = {
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "git_branch": git_branch,
        "git_commit": git_commit,
        "api_base": API_BASE,
        "docling_base": DOCLING_BASE,
        "tenant_id": tenant_id,
        "overall_passed": overall_passed,
        "documents": doc_summaries,
        "suites": [
            {
                "suite_id": s.suite_id,
                "title": s.title,
                "pdfs": s.pdfs,
                "passed": s.passed,
                "checks": [asdict(c) for c in s.checks],
            }
            for s in suites
        ],
        "qa_logs": qa_logs,
    }

    RESULTS_JSON_PATH.write_text(json.dumps(report, indent=2), encoding="utf-8")
    RESULTS_MD_PATH.write_text(render_markdown_report(report), encoding="utf-8")

    for s in suites:
        passed_cnt = sum(1 for c in s.checks if c.passed)
        print(f"[{ 'PASS' if s.passed else 'FAIL' }] {s.suite_id} {s.title} ({passed_cnt}/{len(s.checks)})")

    return 0 if overall_passed else 2


if __name__ == "__main__":
    raise SystemExit(main())
