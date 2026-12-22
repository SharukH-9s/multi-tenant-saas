# Docling Layout-Aware PDF Parser — Verification Test Plan

**Branch:** `feat/layout-aware-pdf-parsing`  
**Scope:** Step 1 (Hardened Docling Layout-Aware Parsing & Table-Aware Chunking, `p4-v3`)  
**Runner:** [run_docling_tests.py](./run_docling_tests.py)  
**Target Stack:** `tenant-saas-api` (`http://127.0.0.1:8080`), `tenant-saas-worker` (`PDF_PARSER=docling`), `infra-docling-1` (`http://127.0.0.1:5001`), PostgreSQL (`infra-postgres-1`), Redis, MinIO.

---

## 1. Test Corpus

| ID | File | Pages | Ground-Truth Content |
|---|---|---|---|
| **01** | [01_table_heavy_asset_register.pdf](./sample%20pdfs/01_table_heavy_asset_register.pdf) | 4 | **Enterprise Technology Asset Register** (`MFG-OPS-014`). Section `1. Asset inventory` has a 3-page 8-column table (`AST-1001`..`AST-1011` p.1, `AST-1012`..`AST-1025` p.2, `AST-1026`..`AST-1030` p.3) with repeated headers and wrapped multi-line cells. Page 4 has `2. Lifecycle control matrix` (7-row table) and `3. Definitions and notes`. Running footer on all 4 pages (`SYNTHETIC RAG TEST FIXTURE — NOT AN OFFICIAL STANDARD`). |
| **02** | [02_table_heavy_security_control_matrix.pdf](./sample%20pdfs/02_table_heavy_security_control_matrix.pdf) | 4 | **Security Control Applicability and Evidence Matrix** (`MFG-GRC-022`). Section `1. Control applicability` has a 3-page 7-column table (`ID-01`..`LO-11` p.1, `TH-12`..`ID-25` p.2, `PR-26`..`SE-28` p.3) with repeated headers and wrapped cells. Page 4 has `2. Evidence quality` (3 rows: `A — Verified`, `B — Corroborated`, `C — Indicative`), `3. Exception register` (`EX-014`, `EX-021`, `EX-026`), and `Interpretation note:`. Running footer on all 4 pages. |
| **03** | [03_scanned_records_ocr_test.pdf](./sample%20pdfs/03_scanned_records_ocr_test.pdf) | 2 | **Image-only scanned PDF** (slight skew, paper grain, circular red stamps). Page 1: `Access Review Record` (`MFG-RC-001`, 4-row table `USR-104`, `USR-118`, `SVC-022`, `ADM-009`). Page 2: `Media Disposal and Exception Record` (`MFG-RC-002`, 4-row table `MED-331`/`REC-8821`, `MED-338`, `MED-342`, `MED-350`/`REC-8894`). |

---

## 2. Test Matrix & Acceptance Criteria

| # | Test Suite | Target PDFs | Acceptance Criteria |
|---|---|---|---|
| **T1** | **Table extraction accuracy** | 01, 02 | All 30 asset rows (`AST-1001`..`AST-1030`) + 7 lifecycle rows in `01`, and all 28 control rows (`ID-01`..`SE-28`) + 3 evidence grades + 3 exceptions (`EX-014`, `EX-021`, `EX-026`) in `02` are present in `document_chunks.content`. Markdown pipe tables (`\| ... \|` + `\| --- \|`) have intact wrapped cells collapsed onto single rows, consistent pipe column counts per table block, and `metadata.element_type` in `{"table", "mixed"}`. |
| **T2** | **Multi-page table continuity** | 01, 02 | Zero dropped rows across page breaks (`AST-1011`→`AST-1012` pp.1→2, `AST-1025`→`AST-1026` pp.2→3 in `01`; `LO-11`→`TH-12` pp.1→2, `ID-25`→`PR-26` pp.2→3 in `02`). No table row is split mid-row (`starts_with('\|')` and `ends_with('\|')`), `token_count <= 500`, and any continuation chunk (`section_chunk_index >= 1`) of a split table repeats the 2-line Markdown header row. |
| **T3** | **Heading hierarchy** | 01, 02 | Chunks preserve `metadata.heading` and `metadata.heading_path` for `1. Asset inventory`, `2. Lifecycle control matrix`, `3. Definitions and notes` (`01`), and `1. Control applicability`, `2. Evidence quality`, `3. Exception register` (`02`). Running footer text (`SYNTHETIC RAG TEST FIXTURE`) is excluded as `furniture` (never promoted to a heading or polluting chunk bodies). |
| **T4** | **Page provenance** | 01, 02, 03 | Every chunk has `embedding_version == "p4-v3"`, `metadata.parser == "docling"`, and valid 1-based `page_start` / `page_end` bounded by document page counts (`1..=4` for `01`/`02`, `1..=2` for `03`). Anchor rows map to exact ground-truth pages (`AST-1001` p.1, `AST-1018` p.2, `AST-1028` p.3, `Lifecycle control matrix` p.4; `ID-01` p.1, `TH-12` p.2, `PR-26` p.3, `EX-021` p.4; `ADM-009` p.1, `MED-350` p.2). |
| **T5** | **OCR extraction** | 03 | `03` transitions to `status = "ready"` (not `DOCUMENT_EMPTY`), with `metadata.parser == "docling"`. Key OCR tokens are recovered across both scanned pages: `MFG-RC-001`, `USR-104`, `USR-118`, `SVC-022`, `ADM-009`, `01 October 2026`, `MFG-RC-002`, `MED-331`, `REC-8821`, `MED-338`, `MED-342`, `MED-350`, `REC-8894`. |
| **T6** | **Reading order** | 03 | Ordered chunks (`chunk_index`) preserve natural top-to-bottom order: Page 1 (`Access Review Record` → `Purpose` → `USR-104`..`ADM-009`) precedes Page 2 (`Media Disposal and Exception Record` → `Purpose` → `MED-331`..`MED-350`), and within each page the title/purpose precedes table records. |
| **T7** | **Citation page accuracy** | 01, 02, 03 | 10 targeted `POST /rag/ask` (and `/search`) queries (3 on `01`, 3 on `02`, 4 on `03` across distinct pages) return non-empty `citations[]`, inline `[S#]` markers in `answer`, expected factual tokens, and cited `SourceCitation.page_start..=page_end` covering the exact ground-truth PDF page. |

---

## 3. Execution Procedure

1. Verify `http://127.0.0.1:8080/health/ready` and `http://127.0.0.1:5001/health` return `200 OK`.
2. Register an isolated test user and create a dedicated tenant via `/api/v1/auth/register` and `/api/v1/tenants`.
3. Upload all 3 sample PDFs via multipart `POST /api/v1/tenants/{tenant_id}/documents` and poll `/status` until `ready` (recording end-to-end ingestion latency).
4. Inspect `public.document_chunks` via `infra-postgres-1` for chunk contents, token counts, `embedding_version`, and `metadata` JSONB.
5. Run the 10 `/search` and `/rag/ask` verification queries (scoped per `document_ids`).
6. Write structured output to [docling_test_results.json](./docling_test_results.json) and the human-readable report to [TEST_RESULTS.md](./TEST_RESULTS.md).
