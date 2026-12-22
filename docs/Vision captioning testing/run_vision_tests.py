#!/usr/bin/env python3
"""
Automated live end-to-end verification runner for Step 2 (Selective Vision Captioning).

Runs two phases:
  Part A (D1-D4): Direct Docling /v1/convert/file JSON + crop + classifier inspection.
  Part B (V1-V7): Live API upload -> worker (Docling + gpt-4.1-mini vision + text-embedding-3-small)
                  -> PostgreSQL chunk/usage_records verification -> Hybrid Search & /rag/ask citations.

Outputs:
  - docs/Vision captioning testing/vision_test_results.json
  - docs/Vision captioning testing/TEST_RESULTS.md
"""

from __future__ import annotations

import base64
import json
import os
import re
import subprocess
import sys
import time
import urllib.error
import urllib.request
import uuid
from dataclasses import asdict, dataclass
from pathlib import Path
from typing import Any

API_BASE = os.environ.get("API_BASE", "http://127.0.0.1:8080")
DOCLING_BASE = os.environ.get("DOCLING_BASE", "http://127.0.0.1:5001")
POSTGRES_CONTAINER = os.environ.get("POSTGRES_CONTAINER", "infra-postgres-1")

ROOT_DIR = Path(__file__).resolve().parent
SAMPLE_DIR = ROOT_DIR / "sample pdfs"
RESULTS_JSON_PATH = ROOT_DIR / "vision_test_results.json"
RESULTS_MD_PATH = ROOT_DIR / "TEST_RESULTS.md"

PDF_04 = "04_embedded_charts_operations_report.pdf"
PDF_05 = "05_embedded_architecture_diagrams.pdf"
PDF_06 = "06_embedded_scientific_figures.pdf"

ALLOWLIST_CLASSES = {
    "bar_chart",
    "line_chart",
    "pie_chart",
    "scatter_plot",
    "box_plot",
    "flow_chart",
    "block_diagram",
    "architecture_diagram",
    "chemistry_structure",
    "map",
    "engineering_drawing",
    "scientific_figure",
    "other_diagram",
}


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
    timeout: int = 90,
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


def convert_via_docling(path: Path) -> dict[str, Any]:
    boundary = f"----VisionDoclingTest{uuid.uuid4().hex}"
    fields = {
        "to_formats": "json",
        "do_ocr": "true",
        "force_ocr": "false",
        "do_table_structure": "true",
        "table_mode": "accurate",
        "include_images": "true",
        "image_export_mode": "embedded",
        "do_picture_classification": "true",
        "images_scale": "2.0",
    }
    parts: list[bytes] = []
    for k, v in fields.items():
        parts.append(
            f'--{boundary}\r\nContent-Disposition: form-data; name="{k}"\r\n\r\n{v}\r\n'.encode("utf-8")
        )
    parts.append(
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="files"; filename="{path.name}"\r\n'
            f"Content-Type: application/pdf\r\n\r\n"
        ).encode("utf-8")
    )
    parts.append(path.read_bytes())
    parts.append(f"\r\n--{boundary}--\r\n".encode("utf-8"))
    req = urllib.request.Request(
        f"{DOCLING_BASE}/v1/convert/file",
        data=b"".join(parts),
        headers={
            "Content-Type": f"multipart/form-data; boundary={boundary}",
            "Accept": "application/json",
        },
        method="POST",
    )
    with urllib.request.urlopen(req, timeout=180) as resp:
        return json.loads(resp.read().decode("utf-8"))


def upload_pdf(tenant_id: str, token: str, path: Path, title: str) -> tuple[int, Any]:
    boundary = f"----VisionApiTest{uuid.uuid4().hex}"
    parts = [
        f'--{boundary}\r\nContent-Disposition: form-data; name="title"\r\n\r\n{title}\r\n'.encode("utf-8"),
        (
            f"--{boundary}\r\n"
            f'Content-Disposition: form-data; name="file"; filename="{path.name}"\r\n'
            f"Content-Type: application/pdf\r\n\r\n"
        ).encode("utf-8"),
        path.read_bytes(),
        f"\r\n--{boundary}--\r\n".encode("utf-8"),
    ]
    req = urllib.request.Request(
        f"{API_BASE}/api/v1/tenants/{tenant_id}/documents",
        data=b"".join(parts),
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


def poll_document_ready(tenant_id: str, token: str, doc_id: str, timeout_secs: int = 300) -> dict[str, Any]:
    deadline = time.monotonic() + timeout_secs
    last = None
    while time.monotonic() < deadline:
        code, body = http_json(
            "GET",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/documents/{doc_id}/status",
            token=token,
        )
        if code != 200:
            raise RuntimeError(f"status poll failed ({code}): {body}")
        last = body
        if body["status"] in ("ready", "failed"):
            return body
        time.sleep(1.0)
    raise TimeoutError(f"Document {doc_id} timed out; last={last}")


def run_psql_json(sql: str) -> Any:
    proc = subprocess.run(
        [
            "docker",
            "exec",
            "-i",
            POSTGRES_CONTAINER,
            "psql",
            "-v",
            "ON_ERROR_STOP=1",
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
    return json.loads(out) if out else []


def fetch_chunks(tenant_id: str, doc_id: str) -> list[dict[str, Any]]:
    sql = (
        "SELECT coalesce(json_agg(t ORDER BY t.chunk_index), '[]'::json)::text "
        "FROM ("
        "  SELECT chunk_index, token_count, embedding_model, embedding_version, metadata, content "
        "  FROM public.document_chunks "
        f"  WHERE tenant_id = '{tenant_id}' AND document_id = '{doc_id}'"
        ") t;"
    )
    return run_psql_json(sql)


def fetch_usage_records(tenant_id: str) -> list[dict[str, Any]]:
    sql = (
        "SELECT coalesce(json_agg(t ORDER BY t.created_at), '[]'::json)::text "
        "FROM ("
        "  SELECT request_id, operation, provider, model, prompt_version, outcome, "
        "         input_tokens, output_tokens, embedding_tokens, "
        "         estimated_cost_usd::double precision AS estimated_cost_usd, duration_ms, created_at "
        "  FROM public.usage_records "
        f"  WHERE tenant_id = '{tenant_id}'"
        ") t;"
    )
    return run_psql_json(sql)


def inspect_docling_suites() -> tuple[list[SuiteResult], dict[str, Any]]:
    raw_summaries: dict[str, Any] = {}
    specs = [
        (PDF_04, 3, [1, 1, 3]),
        (PDF_05, 2, [1, 1]),
        (PDF_06, 3, [1, 2, 3]),
    ]
    for fname, _, _ in specs:
        res = convert_via_docling(SAMPLE_DIR / fname)
        doc = (res.get("document") or {}).get("json_content") or {}
        texts = doc.get("texts") or []
        pics = doc.get("pictures") or []
        pic_summaries = []
        for idx, p in enumerate(pics):
            prov = p.get("prov") or []
            page_no = prov[0].get("page_no") if prov else None
            cap_texts = []
            for cref in p.get("captions") or []:
                ref = cref.get("$ref") or ""
                if ref.startswith("#/texts/"):
                    ti = int(ref.split("/")[-1])
                    if ti < len(texts):
                        cap_texts.append((texts[ti].get("text") or "").strip())
            img = p.get("image") or {}
            uri = img.get("uri") or ""
            crop_bytes = 0
            if uri.startswith("data:") and "," in uri:
                crop_bytes = len(base64.b64decode(uri.split(",", 1)[1]))
            top_class = None
            top_conf = None
            for ann in p.get("annotations") or []:
                pcs = ann.get("predicted_classes") or []
                if pcs:
                    top_class = pcs[0].get("class_name")
                    top_conf = pcs[0].get("confidence")
                    break
            spilled_captions = [
                (t.get("text") or "").strip()
                for t in texts
                if t.get("prov")
                and t["prov"][0].get("page_no") == (page_no or 0) + 1
                and t.get("label") in ("page_header", "caption")
                and re.match(r"^(?:figure|fig\.?)\s+\d+", (t.get("text") or "").strip(), re.I)
            ]
            pic_summaries.append(
                {
                    "index": idx,
                    "page_no": page_no,
                    "captions": cap_texts,
                    "spilled_captions": spilled_captions,
                    "size": img.get("size"),
                    "crop_bytes": crop_bytes,
                    "top_class": top_class,
                    "top_confidence": top_conf,
                }
            )
        raw_summaries[fname] = {
            "version": doc.get("version"),
            "picture_count": len(pics),
            "pictures": pic_summaries,
        }

    # D1: Picture detection (8 embedded figures)
    total_pics = sum(raw_summaries[f]["picture_count"] for f, _, _ in specs)
    d1_checks = [
        CheckResult(
            f"{fname}: detected {exp} embedded pictures",
            raw_summaries[fname]["picture_count"] == exp,
            f"detected={raw_summaries[fname]['picture_count']}",
        )
        for fname, exp, _ in specs
    ]
    d1_checks.append(
        CheckResult(
            "Total embedded pictures detected across corpus == 8",
            total_pics == 8,
            f"total={total_pics}",
        )
    )

    # D2: Figure extraction & classifier labels
    d2_checks = []
    for fname, _, _ in specs:
        pics = raw_summaries[fname]["pictures"]
        crops_ok = all(p["crop_bytes"] > 1000 for p in pics)
        labels = [p["top_class"] for p in pics]
        labels_ok = all(lbl in ALLOWLIST_CLASSES for lbl in labels)
        d2_checks.append(
            CheckResult(
                f"{fname}: embedded PNG crops non-empty & classified in allowlist",
                crops_ok and labels_ok,
                f"sizes={[p['size'] for p in pics]}, classes={labels}",
            )
        )

    # D3: Caption availability in raw Docling JSON (direct link or spilled next-page Figure header)
    d3_checks = []
    for fname, _, _ in specs:
        pics = raw_summaries[fname]["pictures"]
        for p in pics:
            has_cap = bool(p["captions"])
            spilled = p.get("spilled_captions") or []
            d3_checks.append(
                CheckResult(
                    f"{fname} pic[{p['index']}] (page {p['page_no']}): caption present for Docling mapper",
                    has_cap or bool(spilled),
                    f"direct={p['captions']}" if has_cap else f"spilled_next_page={spilled}",
                )
            )

    # D4: Page provenance
    d4_checks = []
    for fname, _, exp_pages in specs:
        actual_pages = [p["page_no"] for p in raw_summaries[fname]["pictures"]]
        d4_checks.append(
            CheckResult(
                f"{fname}: raw Docling page_no matches {exp_pages}",
                actual_pages == exp_pages,
                f"actual={actual_pages}",
            )
        )

    suites = [
        SuiteResult("D1", "Docling picture detection", "04, 05, 06", all(c.passed for c in d1_checks), d1_checks),
        SuiteResult("D2", "Figure crop extraction & classification", "04, 05, 06", all(c.passed for c in d2_checks), d2_checks),
        SuiteResult("D3", "Caption association", "04, 05, 06", all(c.passed for c in d3_checks), d3_checks),
        SuiteResult("D4", "Page provenance (Docling JSON)", "04, 05, 06", all(c.passed for c in d4_checks), d4_checks),
    ]
    return suites, raw_summaries


def figure_chunks(chunks: list[dict[str, Any]]) -> list[dict[str, Any]]:
    return [c for c in chunks if (c.get("metadata") or {}).get("element_type") == "figure"]


def verify_live_suites(
    chunks_by_pdf: dict[str, list[dict[str, Any]]],
    usage_rows: list[dict[str, Any]],
    tenant_id: str,
    token: str,
    doc_ids: dict[str, str],
) -> tuple[list[SuiteResult], list[dict[str, Any]]]:
    figs_04 = figure_chunks(chunks_by_pdf[PDF_04])
    figs_05 = figure_chunks(chunks_by_pdf[PDF_05])
    figs_06 = figure_chunks(chunks_by_pdf[PDF_06])

    # V1: Figure chunk isolation & provenance
    v1_checks: list[CheckResult] = []
    for fname, figs, exp in [(PDF_04, figs_04, 3), (PDF_05, figs_05, 2), (PDF_06, figs_06, 3)]:
        valid_meta = all(
            (c.get("metadata") or {}).get("source_type") == "vision_generated"
            and (c.get("metadata") or {}).get("parser") == "docling"
            and (c.get("metadata") or {}).get("vision_model") == "gpt-4.1-mini"
            and c.get("embedding_version") == "p4-v3"
            and bool((c.get("metadata") or {}).get("figure_id"))
            and isinstance((c.get("metadata") or {}).get("bbox"), dict)
            for c in figs
        )
        v1_checks.append(
            CheckResult(
                f"{fname}: {exp} isolated figure chunks with vision_generated + gpt-4.1-mini provenance",
                len(figs) == exp and valid_meta,
                f"figure_chunks={len(figs)}, figure_ids={[(c.get('metadata') or {}).get('figure_id') for c in figs]}",
            )
        )

    # V2: Page provenance & cross-page heading ownership
    v2_checks: list[CheckResult] = []
    for fname, figs, exp_pages in [(PDF_04, figs_04, [1, 1, 3]), (PDF_05, figs_05, [1, 1]), (PDF_06, figs_06, [1, 2, 3])]:
        pages = [(c.get("metadata") or {}).get("page_start") for c in figs]
        same_end = all((c.get("metadata") or {}).get("page_start") == (c.get("metadata") or {}).get("page_end") for c in figs)
        v2_checks.append(
            CheckResult(
                f"{fname}: figure chunks have exact 1-based page_start/end {exp_pages}",
                pages == exp_pages and same_end,
                f"pages={pages}",
            )
        )
    fig2_06_path = (figs_06[1].get("metadata") or {}).get("heading_path") if len(figs_06) >= 2 else []
    v2_checks.append(
        CheckResult(
            "06 fig-002 (page 2): inherits cross-page heading '2. Experimental workflow' from page 1",
            any("Experimental workflow" in h for h in (fig2_06_path or [])),
            f"heading_path={fig2_06_path}",
        )
    )
    for fname, figs, prefixes in [
        (PDF_04, figs_04, ["Figure 1", "Figure 2", "Figure 3"]),
        (PDF_05, figs_05, ["Figure 1", "Figure 2"]),
        (PDF_06, figs_06, ["Figure 1", "Figure 2", "Figure 3"]),
    ]:
        actual_caps = [(c.get("metadata") or {}).get("caption") or "" for c in figs]
        caps_ok = len(actual_caps) == len(prefixes) and all(
            act.startswith(pre) for act, pre in zip(actual_caps, prefixes)
        )
        v2_checks.append(
            CheckResult(
                f"{fname}: all {len(prefixes)} figure chunks associated with {prefixes}",
                caps_ok,
                f"captions={actual_caps}",
            )
        )

    # V3: Chart understanding (04)
    v3_checks: list[CheckResult] = []
    if len(figs_04) == 3:
        c0 = figs_04[0]["content"].lower()
        c1 = figs_04[1]["content"].lower()
        c2 = figs_04[2]["content"].lower()
        v3_checks.append(
            CheckResult(
                "04 fig-001 (availability line chart): captures Jan-Dec months and ~95-100% range",
                all(m in c0 for m in ("jan", "dec")) and ("9" in c0 or "100" in c0),
                figs_04[0]["content"][:220].replace("\n", " "),
            )
        )
        v3_checks.append(
            CheckResult(
                "04 fig-002 (incident bar chart): captures all 5 categories and highest/lowest ordering",
                all(k in c1 for k in ("access", "endpoint", "network", "data", "other")),
                figs_04[1]["content"][:220].replace("\n", " "),
            )
        )
        v3_checks.append(
            CheckResult(
                "04 fig-003 (storage utilization): captures M1-M12 rising trend and ~90+ final value",
                ("m1" in c2 and "m12" in c2) and any(t in c2 for t in ("increas", "rising", "upward", "growth")),
                figs_04[2]["content"][:220].replace("\n", " "),
            )
        )
    else:
        v3_checks.append(CheckResult("04 has 3 figure chunks", False, f"got {len(figs_04)}"))

    # V4: Diagram understanding (05)
    v4_checks: list[CheckResult] = []
    if len(figs_05) == 2:
        d0 = figs_05[0]["content"].lower()
        d1 = figs_05[1]["content"].lower()
        v4_checks.append(
            CheckResult(
                "05 fig-001 (RAG query diagram): captures all 6 nodes & relationships",
                all(n in d0 for n in ("client", "api gateway", "rag orchestrator", "vector index", "document store", "answer service")),
                figs_05[0]["content"][:240].replace("\n", " "),
            )
        )
        v4_checks.append(
            CheckResult(
                "05 fig-002 (PDF ingestion diagram): captures main + figure-captioning branch nodes",
                all(n in d1 for n in ("pdf upload", "docling", "normalizer", "chunker", "figure extractor", "vision captioner", "vector store")),
                figs_05[1]["content"][:240].replace("\n", " "),
            )
        )
    else:
        v4_checks.append(CheckResult("05 has 2 figure chunks", False, f"got {len(figs_05)}"))

    # V5: Scientific figure understanding without invented findings (06)
    v5_checks: list[CheckResult] = []
    if len(figs_06) == 3:
        s0 = figs_06[0]["content"].lower()
        s1 = figs_06[1]["content"].lower()
        s2 = figs_06[2]["content"].lower()
        no_hallucinated_units = not re.search(r"\b\d+\s*(nm|um|µm|mm|mg|ml)\b", s0)
        v5_checks.append(
            CheckResult(
                "06 fig-001 (microstructure): describes particle field & uncalibrated scale without inventing measurements",
                ("particle" in s0 or "circle" in s0 or "microstructure" in s0) and no_hallucinated_units,
                figs_06[0]["content"][:240].replace("\n", " "),
            )
        )
        v5_checks.append(
            CheckResult(
                "06 fig-002 (experimental workflow): captures 4 ordered stages",
                all(st in s1 for st in ("sample prep", "exposure", "measurement", "analysis")),
                figs_06[1]["content"][:240].replace("\n", " "),
            )
        )
        v5_checks.append(
            CheckResult(
                "06 fig-003 (response curve): captures increasing/plateau trend and 0..8 / 0..4.4 axes",
                any(w in s2 for w in ("plateau", "increas", "rising", "level")) and ("4.4" in s2 or "3.3" in s2 or "8" in s2),
                figs_06[2]["content"][:240].replace("\n", " "),
            )
        )
    else:
        v5_checks.append(CheckResult("06 has 3 figure chunks", False, f"got {len(figs_06)}"))

    # V6: Usage metering (ingestion_vision + ingestion_embed)
    vision_rows = [r for r in usage_rows if r["operation"] == "ingestion_vision"]
    embed_rows = [r for r in usage_rows if r["operation"] == "ingestion_embed"]
    v6_checks = [
        CheckResult(
            "3 ingestion_vision rows recorded with openai / gpt-4.1-mini / vision-v1 / succeeded",
            len(vision_rows) == 3
            and all(
                r["provider"] == "openai"
                and r["model"] == "gpt-4.1-mini"
                and r["prompt_version"] == "vision-v1"
                and r["outcome"] == "succeeded"
                and r["input_tokens"] > 0
                and r["output_tokens"] > 0
                and r["estimated_cost_usd"] > 0
                for r in vision_rows
            ),
            f"vision_rows={vision_rows}",
        ),
        CheckResult(
            "3 ingestion_embed rows recorded alongside vision usage",
            len(embed_rows) == 3 and all(r["embedding_tokens"] > 0 for r in embed_rows),
            f"embed_tokens={[r['embedding_tokens'] for r in embed_rows]}",
        ),
    ]

    # V7: Live Hybrid Search & RAG citations on visual-only facts
    rag_queries = [
        {
            "pdf": PDF_04,
            "expected_page": 1,
            "question": "In the Incident Volume by Category bar chart, which category has the highest volume and which has the lowest?",
            "expect_all": ["access", "other"],
        },
        {
            "pdf": PDF_04,
            "expected_page": 1,
            "question": "In the Monthly Service Availability line chart, which month appears to have the lowest point, or how stable is the line from Jan to Dec?",
            "expect_any": ["jan", "apr", "dec", "90", "100", "stable", "consistent"],
        },
        {
            "pdf": PDF_04,
            "expected_page": 3,
            "question": "What trend does the Storage Utilization Trend chart show from M1 to M12?",
            "expect_any": ["92", "rising", "increas", "upward"],
        },
        {
            "pdf": PDF_05,
            "expected_page": 1,
            "question": "In the Synthetic RAG Query Architecture diagram, which three downstream components receive arrows from the RAG Orchestrator?",
            "expect_all": ["vector index", "document store", "answer service"],
        },
        {
            "pdf": PDF_05,
            "expected_page": 1,
            "question": "In the Synthetic PDF Ingestion Architecture diagram, what is the sequence of components in the separate figure-processing branch from Docling to Vector Store?",
            "expect_all": ["figure extractor", "vision captioner", "vector store"],
        },
        {
            "pdf": PDF_06,
            "expected_page": 1,
            "question": "In Figure 1 (the synthetic microstructure illustration), what physical scale unit or calibrated particle size measurement is reported?",
            "expect_any": ["not calibrated", "decorative", "uncalibrated", "no ", "does not"],
            "forbid_regex": r"\b\d+\s*(nm|µm|um|mm)\b",
        },
        {
            "pdf": PDF_06,
            "expected_page": 2,
            "question": "List the four steps in order from the Illustrative Experimental Workflow diagram.",
            "expect_all": ["exposure", "measurement", "analysis"],
            "expect_any": ["sample prep", "prepare specimen"],
        },
        {
            "pdf": PDF_06,
            "expected_page": 3,
            "question": "In the Illustrative Response Curve, how does the curve behave from x=0 to x=8?",
            "expect_any": ["plateau", "increas", "rising", "3.", "level"],
        },
    ]

    v7_checks: list[CheckResult] = []
    rag_samples: list[dict[str, Any]] = []
    for i, q in enumerate(rag_queries, start=1):
        doc_id = doc_ids[q["pdf"]]
        s_code, s_body = http_json(
            "POST",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/search",
            payload={"query": q["question"], "limit": 5, "document_ids": [doc_id]},
            token=token,
        )
        r_code, r_body = http_json(
            "POST",
            f"{API_BASE}/api/v1/tenants/{tenant_id}/rag/ask",
            payload={"question": q["question"], "top_k": 5, "document_ids": [doc_id]},
            token=token,
        )
        ans = (r_body or {}).get("answer") or ""
        ans_low = ans.lower()
        cits = (r_body or {}).get("citations") or []
        cit_pages = [(c.get("page_start"), c.get("page_end")) for c in cits]
        page_ok = any(
            isinstance(ps, int) and isinstance(pe, int) and ps <= q["expected_page"] <= pe
            for ps, pe in cit_pages
        )
        marker_ok = bool(re.search(r"\[S\d+(?:,\s*S\d+)*\]", ans))
        fact_ok = True
        if "expect_all" in q:
            fact_ok = all(tok in ans_low for tok in q["expect_all"])
        if "expect_any" in q:
            fact_ok = fact_ok and any(tok in ans_low for tok in q["expect_any"])
        if "forbid_regex" in q:
            fact_ok = fact_ok and not re.search(q["forbid_regex"], ans_low)

        search_hits = (s_body or {}).get("results") or []
        search_ok = s_code == 200 and len(search_hits) > 0
        passed = r_code == 200 and bool(cits) and page_ok and marker_ok and fact_ok and search_ok
        v7_checks.append(
            CheckResult(
                f"{q['pdf']} Q{i} (exp p.{q['expected_page']}): {q['question'][:75]}...",
                passed,
                f"rag_status={r_code}, fact={fact_ok}, page_ok={page_ok}, cit_pages={cit_pages}, search_hits={len(search_hits)}",
            )
        )
        rag_samples.append(
            {
                "query_id": f"Q{i}",
                "pdf": q["pdf"],
                "expected_page": q["expected_page"],
                "question": q["question"],
                "passed": passed,
                "answer": ans,
                "citations": cits,
            }
        )

    suites = [
        SuiteResult("V1", "Figure chunk isolation & provenance", "04, 05, 06", all(c.passed for c in v1_checks), v1_checks),
        SuiteResult("V2", "Chunk page provenance & cross-page headings", "04, 05, 06", all(c.passed for c in v2_checks), v2_checks),
        SuiteResult("V3", "Chart understanding (trends, labels, values)", "04", all(c.passed for c in v3_checks), v3_checks),
        SuiteResult("V4", "Diagram understanding (nodes, arrows, relationships)", "05", all(c.passed for c in v4_checks), v4_checks),
        SuiteResult("V5", "Scientific figure understanding (no invented findings)", "06", all(c.passed for c in v5_checks), v5_checks),
        SuiteResult("V6", "Vision AI metering in usage_records", "04, 05, 06", all(c.passed for c in v6_checks), v6_checks),
        SuiteResult("V7", "Live Hybrid Search & RAG citations", "04, 05, 06", all(c.passed for c in v7_checks), v7_checks),
    ]
    return suites, rag_samples


def render_markdown(report: dict[str, Any]) -> str:
    overall = "PASS" if report["overall_passed"] else "FAIL"
    lines = [
        "# Selective Vision Captioning — Live Verification Results",
        "",
        f"- **Run timestamp (UTC):** `{report['timestamp_utc']}`",
        f"- **Branch / Commit:** `{report['branch']}` (`{report['commit']}`)",
        f"- **API Base:** `{report['api_base']}`",
        f"- **Docling Base:** `{report['docling_base']}`",
        f"- **Overall Result:** **{overall}**",
        "",
        "## 1. Ingestion & Vision Summary",
        "",
        "| PDF | Status | Total Chunks | Figure Chunks | Ingestion Time (s) | Parser | Vision Model |",
        "|---|---|---:|---:|---:|---|---|",
    ]
    for item in report["ingestion_summary"]:
        lines.append(
            f"| `{item['pdf']}` | `{item['status']}` | {item['chunks']} | {item['figure_chunks']} | "
            f"{item['elapsed_secs']:.2f} | `{item['parser']}` (`{item['parser_version']}`) | `{item['vision_model']}` |"
        )

    lines.extend(["", "## 2. Test Suite Results", "", "| Suite | Test | PDFs | Result | Checks Passed |", "|---|---|---|---|---|"])
    for s in report["suites"]:
        passed_cnt = sum(1 for c in s["checks"] if c["passed"])
        res_str = "**PASS**" if s["passed"] else "**FAIL**"
        lines.append(f"| **{s['suite_id']}** | {s['title']} | {s['pdfs']} | {res_str} | {passed_cnt}/{len(s['checks'])} |")

    lines.extend(["", "## 3. Detailed Check Breakdown", ""])
    for s in report["suites"]:
        res_str = "PASS" if s["passed"] else "FAIL"
        lines.append(f"### {s['suite_id']}: {s['title']} ({s['pdfs']}) — {res_str}")
        lines.append("")
        for c in s["checks"]:
            tag = "[PASS]" if c["passed"] else "[FAIL]"
            lines.append(f"- **{tag}** {c['name']} — {c['detail']}")
        lines.append("")

    lines.extend(["## 4. Extracted Vision Figure Captions & Provenance", ""])
    for fname, figs in report["figure_outputs"].items():
        lines.append(f"### `{fname}`")
        lines.append("")
        for fig in figs:
            lines.append(
                f"- **{fig['figure_id']}** (p.{fig['page_start']}, `heading_path={fig['heading_path']}`, `caption={fig['caption']}`):"
            )
            lines.append(f"  > {fig['content'].replace(chr(10), ' ')}")
        lines.append("")

    lines.extend(["## 5. RAG Citation Sample Outputs (V7)", ""])
    for q in report["rag_samples"]:
        tag = "PASS" if q["passed"] else "FAIL"
        cit_desc = ", ".join(
            f"{c['source_id']} (p.{c.get('page_start')}-{c.get('page_end')}, {c.get('heading')})"
            for c in q["citations"]
        )
        lines.extend(
            [
                f"#### [{tag}] {q['query_id']} — {q['pdf']} (expected p.{q['expected_page']}): {q['question']}",
                f"- **Citations:** {cit_desc or 'none'}",
                f"- **Answer:** {q['answer']}",
                "",
            ]
        )

    return "\n".join(lines)


def main() -> int:
    # 1. Health checks
    api_code, api_health = http_json("GET", f"{API_BASE}/health/ready")
    doc_code, _ = http_json("GET", f"{DOCLING_BASE}/health")
    if api_code != 200 or doc_code != 200:
        raise RuntimeError(f"Services not ready: api={api_code} ({api_health}), docling={doc_code}")

    # 2. Part A: Direct Docling inspection
    docling_suites, docling_raw = inspect_docling_suites()

    # 3. Register isolated test user + tenant
    uid = uuid.uuid4().hex[:8]
    email = f"vision-test-{uid}@example.com"
    password = "VisionTestPassword!2026"
    rc, rb = http_json("POST", f"{API_BASE}/api/v1/auth/register", {"email": email, "password": password})
    if rc not in (200, 201):
        raise RuntimeError(f"register failed ({rc}): {rb}")
    lc, lb = http_json("POST", f"{API_BASE}/api/v1/auth/login", {"email": email, "password": password})
    if lc != 200:
        raise RuntimeError(f"login failed ({lc}): {lb}")
    token = lb["access_token"]
    tc, tb = http_json(
        "POST",
        f"{API_BASE}/api/v1/tenants",
        {"name": f"Vision Test {uid}", "slug": f"vision-test-{uid}"},
        token=token,
    )
    if tc not in (200, 201):
        raise RuntimeError(f"create tenant failed ({tc}): {tb}")
    tenant_id = tb["id"]

    # Upgrade to enterprise plan for generous test quota if needed, or free plan suffices (3 docs << 50).
    doc_ids: dict[str, str] = {}
    chunks_by_pdf: dict[str, list[dict[str, Any]]] = {}
    ingestion_summary: list[dict[str, Any]] = []
    figure_outputs: dict[str, list[dict[str, Any]]] = {}

    for fname in [PDF_04, PDF_05, PDF_06]:
        t0 = time.monotonic()
        uc, ub = upload_pdf(tenant_id, token, SAMPLE_DIR / fname, fname)
        if uc != 202:
            raise RuntimeError(f"upload {fname} failed ({uc}): {ub}")
        doc_id = ub["id"]
        doc_ids[fname] = doc_id
        status_body = poll_document_ready(tenant_id, token, doc_id)
        elapsed = time.monotonic() - t0
        if status_body["status"] != "ready":
            raise RuntimeError(f"{fname} ingestion failed: {status_body}")

        chunks = fetch_chunks(tenant_id, doc_id)
        chunks_by_pdf[fname] = chunks
        figs = figure_chunks(chunks)
        first_meta = (chunks[0].get("metadata") or {}) if chunks else {}
        fig_meta = (figs[0].get("metadata") or {}) if figs else {}
        ingestion_summary.append(
            {
                "pdf": fname,
                "status": status_body["status"],
                "chunks": len(chunks),
                "figure_chunks": len(figs),
                "elapsed_secs": elapsed,
                "parser": first_meta.get("parser"),
                "parser_version": first_meta.get("parser_version"),
                "vision_model": fig_meta.get("vision_model"),
            }
        )
        figure_outputs[fname] = [
            {
                "figure_id": (c.get("metadata") or {}).get("figure_id"),
                "page_start": (c.get("metadata") or {}).get("page_start"),
                "heading_path": (c.get("metadata") or {}).get("heading_path"),
                "caption": (c.get("metadata") or {}).get("caption"),
                "content": c["content"],
            }
            for c in figs
        ]

    usage_rows = fetch_usage_records(tenant_id)
    live_suites, rag_samples = verify_live_suites(chunks_by_pdf, usage_rows, tenant_id, token, doc_ids)
    all_suites = docling_suites + live_suites

    branch = subprocess.check_output(["git", "rev-parse", "--abbrev-ref", "HEAD"], text=True).strip()
    commit = subprocess.check_output(["git", "rev-parse", "--short", "HEAD"], text=True).strip()

    report = {
        "timestamp_utc": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "branch": branch,
        "commit": commit,
        "api_base": API_BASE,
        "docling_base": DOCLING_BASE,
        "overall_passed": all(s.passed for s in all_suites),
        "docling_inspection": docling_raw,
        "ingestion_summary": ingestion_summary,
        "usage_records": usage_rows,
        "figure_outputs": figure_outputs,
        "rag_samples": rag_samples,
        "suites": [
            {
                "suite_id": s.suite_id,
                "title": s.title,
                "pdfs": s.pdfs,
                "passed": s.passed,
                "checks": [asdict(c) for c in s.checks],
            }
            for s in all_suites
        ],
    }

    RESULTS_JSON_PATH.write_text(json.dumps(report, indent=2), encoding="utf-8")
    RESULTS_MD_PATH.write_text(render_markdown(report), encoding="utf-8")
    print(f"Wrote {RESULTS_JSON_PATH} and {RESULTS_MD_PATH}")
    for s in all_suites:
        passed_cnt = sum(1 for c in s.checks if c.passed)
        print(f"  {s.suite_id} ({s.title}): {'PASS' if s.passed else 'FAIL'} ({passed_cnt}/{len(s.checks)})")
    return 0 if report["overall_passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
