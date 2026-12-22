# Docling Layout-Aware PDF Parser — Verification Results

- **Run timestamp (UTC):** `2026-12-22T18:54:03Z`
- **Branch / Commit:** `feat/layout-aware-pdf-parsing` (`66fa959`)
- **API Base:** `http://127.0.0.1:8080`
- **Docling Base:** `http://127.0.0.1:5001`
- **Overall Result:** **FAIL**

## 1. Ingestion Summary

| PDF | Status | Chunks | Ingestion Time (s) | Parser | Embedding Version | Element Types |
|---|---|---:|---:|---|---|---|
| `01_table_heavy_asset_register.pdf` | `ready` | 8 | 24.47 | `docling` (`docling-1.13.0`) | `p4-v3` | mixed:1, table:5, text:2 |
| `02_table_heavy_security_control_matrix.pdf` | `ready` | 8 | 22.47 | `docling` (`docling-1.13.0`) | `p4-v3` | mixed:2, table:5, text:1 |
| `03_scanned_records_ocr_test.pdf` | `ready` | 2 | 13.49 | `docling` (`docling-1.13.0`) | `p4-v3` | mixed:2 |

## 2. Test Suite Results

| Suite | Test | PDFs | Result | Checks Passed |
|---|---|---|---|---|
| **T1** | Table extraction accuracy | 01 and 02 | **PASS** | 8/8 |
| **T2** | Multi-page table continuity | 01 and 02 | **PASS** | 6/6 |
| **T3** | Heading hierarchy | 01 and 02 | **PASS** | 4/4 |
| **T4** | Page provenance | All three | **PASS** | 14/14 |
| **T5** | OCR extraction | 03 | **FAIL** | 1/2 |
| **T6** | Reading order | 03 | **PASS** | 2/2 |
| **T7** | Citation page accuracy | All three | **PASS** | 10/10 |

## 3. Detailed Check Breakdown

### T1: Table extraction accuracy (01 and 02) — PASS

- **[PASS]** 01: All 30 asset rows (AST-1001..AST-1030) extracted — all 30 present
- **[PASS]** 01: Wrapped cell text collapsed cleanly without line break corruption — exact wrapped rule text found
- **[PASS]** 01: All 7 Lifecycle control matrix rows extracted — all 7 present
- **[PASS]** 02: All 28 security control rows (ID-01..SE-28) extracted — all 28 present
- **[PASS]** 02: Wrapped Requirement cell text intact — exact wrapped requirement text found
- **[PASS]** 02: Evidence quality grades and Exception register rows extracted — all 6 tokens present
- **[PASS]** 01: Markdown pipe table structure & element_type metadata valid — 6 table/mixed chunks, 6 pipe-table blocks, 0 malformed
- **[PASS]** 02: Markdown pipe table structure & element_type metadata valid — 7 table/mixed chunks, 7 pipe-table blocks, 0 malformed

### T2: Multi-page table continuity (01 and 02) — PASS

- **[PASS]** 01: Boundary continuity AST-1011 -> AST-1012 — ordered at offsets 3315 -> 3756
- **[PASS]** 01: Boundary continuity AST-1025 -> AST-1026 — ordered at offsets 7205 -> 7652
- **[PASS]** 01: Continuation chunks preserve 2-line headers & stay <= 500 tokens without mid-row splits — continuations_checked=4, max_tokens=490, 0 broken rows
- **[PASS]** 02: Boundary continuity LO-11 -> TH-12 — ordered at offsets 4148 -> 4651
- **[PASS]** 02: Boundary continuity ID-25 -> PR-26 — ordered at offsets 9225 -> 9723
- **[PASS]** 02: Continuation chunks preserve 2-line headers & stay <= 500 tokens without mid-row splits — continuations_checked=4, max_tokens=487, 0 broken rows

### T3: Heading hierarchy (01 and 02) — PASS

- **[PASS]** 01: Expected section headings captured in metadata.heading/heading_path — headings=['Enterprise Technology Asset Register', '1. Asset inventory', '2. Lifecycle control matrix', '3. Definitions and notes']; paths=[['Enterprise Technology Asset Register'], ['1. Asset inventory'], ['2. Lifecycle control matrix'], ['3. Definitions and notes']]
- **[PASS]** 01: Running footer excluded as furniture — 0 footer leaks across all chunks
- **[PASS]** 02: Expected section headings captured in metadata.heading/heading_path — headings=['Security Control Applicability and Evidence Matrix', '1. Control applicability', '2. Evidence quality', '3. Exception register']; paths=[['Security Control Applicability and Evidence Matrix'], ['1. Control applicability'], ['2. Evidence quality'], ['3. Exception register']]
- **[PASS]** 02: Running footer excluded as furniture — 0 footer leaks across all chunks

### T4: Page provenance (All three) — PASS

- **[PASS]** 01: All chunks have parser='docling', embedding_version='p4-v3', valid 1-based pages (1..=4) — 8 chunks verified
- **[PASS]** 01: 'AST-1001' mapped to page 1 — found in page range [(1, 1)]
- **[PASS]** 01: 'AST-1018' mapped to page 2 — found in page range [(2, 2)]
- **[PASS]** 01: 'AST-1028' mapped to page 3 — found in page range [(3, 3)]
- **[PASS]** 01: 'Purchase request' mapped to page 4 — found in page range [(4, 4)]
- **[PASS]** 01: 'Definitions and notes' mapped to page 4 — found in page range [(4, 4)]
- **[PASS]** 02: All chunks have parser='docling', embedding_version='p4-v3', valid 1-based pages (1..=4) — 8 chunks verified
- **[PASS]** 02: 'ID-01' mapped to page 1 — found in page range [(1, 1)]
- **[PASS]** 02: 'TH-12' mapped to page 2 — found in page range [(2, 2)]
- **[PASS]** 02: 'PR-26' mapped to page 3 — found in page range [(3, 3)]
- **[PASS]** 02: 'EX-021' mapped to page 4 — found in page range [(4, 4)]
- **[PASS]** 03: All chunks have parser='docling', embedding_version='p4-v3', valid 1-based pages (1..=2) — 2 chunks verified
- **[PASS]** 03: 'ADM-009' mapped to page 1 — found in page range [(1, 1)]
- **[PASS]** 03: 'MED-350' mapped to page 2 — found in page range [(2, 2)]

### T5: OCR extraction (03) — FAIL

- **[PASS]** 03: Image-only PDF parsed to status='ready' via OCR — status=ready, chunks=2
- **[FAIL]** 03: Critical OCR tokens extracted across Page 1 & Page 2 — missing OCR tokens: ['01 October 2026']

### T6: Reading order (03) — PASS

- **[PASS]** 03: Chunk sequence preserves Page 1 -> Page 2 and header -> prose -> table order — all 10 landmarks strictly ordered
- **[PASS]** 03: page_start is monotonically non-decreasing across chunk_index — page_starts=[1, 2]

### T7: Citation page accuracy (All three) — PASS

- **[PASS]** 01 Q1 (exp p.1): 'What is the location and status of asset AST-1003?' — fact=True, cited=['S2:p1-1'], search_top3_match=True
- **[PASS]** 01 Q2 (exp p.2): 'Which location and model correspond to asset AST-1018?' — fact=True, cited=['S1:p2-2'], search_top3_match=True
- **[PASS]** 01 Q3 (exp p.4): 'In the lifecycle control matrix, what is the target time and required approval for Lost / stolen assets?' — fact=True, cited=['S1:p4-4'], search_top3_match=True
- **[PASS]** 02 Q4 (exp p.1): 'For control AU-03, who is the owner and what is the review frequency?' — fact=True, cited=['S2:p1-1'], search_top3_match=True
- **[PASS]** 02 Q5 (exp p.2): 'For control TH-12, what is its family and owner?' — fact=True, cited=['S1:p2-2'], search_top3_match=True
- **[PASS]** 02 Q6 (exp p.4): 'What is the expiry date and control for exception EX-021?' — fact=True, cited=['S1:p4-4'], search_top3_match=True
- **[PASS]** 03 Q7 (exp p.1): 'What is the status and control item for record ADM-009?' — fact=True, cited=['S1:p1-1'], search_top3_match=True
- **[PASS]** 03 Q8 (exp p.1): 'What is the review note for SVC-022?' — fact=True, cited=['S1:p1-1'], search_top3_match=True
- **[PASS]** 03 Q9 (exp p.2): 'What destruction certificate ticket is recorded for MED-350?' — fact=True, cited=['S1:p2-2'], search_top3_match=True
- **[PASS]** 03 Q10 (exp p.1): 'What is the review window start and end date in the Access Review Record?' — fact=True, cited=['S1:p1-1'], search_top3_match=True

## 4. Citation Verification Sample Outputs (T7)

#### [PASS] PDF 01 (expected p.1): What is the location and status of asset AST-1003?
- **Expected fact:** `DC-A / Perimeter`
- **Citations:** S2 (p.1-1, 1. Asset inventory)
- **Answer:** The location of asset AST-1003 (Edge firewall Gate X9) is DC-A / Perimeter. Its status is Under review [S2].

#### [PASS] PDF 01 (expected p.2): Which location and model correspond to asset AST-1018?
- **Expected fact:** `Atlas R640`
- **Citations:** S1 (p.2-2, 1. Asset inventory)
- **Answer:** Asset AST-1018 corresponds to the model "Compute node Atlas R640" and is located at "DC-A / Rack 04" [S1].

#### [PASS] PDF 01 (expected p.4): In the lifecycle control matrix, what is the target time and required approval for Lost / stolen assets?
- **Expected fact:** `Immediately`
- **Citations:** S1 (p.4-4, 2. Lifecycle control matrix)
- **Answer:** For Lost / stolen assets in the lifecycle control matrix, the target time is "Immediately" and the required approval is from the "Security Incident Manager" [S1].

#### [PASS] PDF 02 (expected p.1): For control AU-03, who is the owner and what is the review frequency?
- **Expected fact:** `Records Manager`
- **Citations:** S2 (p.1-1, 1. Control applicability)
- **Answer:** For control AU-03 (Authentication), the owner is the Records Manager and the review frequency is Per event [S2].

#### [PASS] PDF 02 (expected p.2): For control TH-12, what is its family and owner?
- **Expected fact:** `Third parties`
- **Citations:** S1 (p.2-2, 1. Control applicability)
- **Answer:** Control TH-12 belongs to the "Third parties" family and its owner is "Security Ops" [S1].

#### [PASS] PDF 02 (expected p.4): What is the expiry date and control for exception EX-021?
- **Expected fact:** `2027-01-15`
- **Citations:** S1 (p.4-4, 3. Exception register)
- **Answer:** The expiry date for exception EX-021 is 2027-01-15, and the control associated with it is DP-01. This exception is due to a partner endpoint supporting an older transport profile during migration, with compensating measures including excluding restricted data, gateway mediation, and daily connection review [S1].

#### [PASS] PDF 03 (expected p.1): What is the status and control item for record ADM-009?
- **Expected fact:** `Directory administration`
- **Citations:** S1 (p.1-1, Access Review Record)
- **Answer:** The status for record ADM-009 is "Retain," and the control item is "Directory administration" [S1].

#### [PASS] PDF 03 (expected p.1): What is the review note for SVC-022?
- **Expected fact:** `overdue`
- **Citations:** S1 (p.1-1, Access Review Record)
- **Answer:** The review note for SVC-022 is: "Service owner confirmation is overdue." [S1]

#### [PASS] PDF 03 (expected p.2): What destruction certificate ticket is recorded for MED-350?
- **Expected fact:** `REC-8894`
- **Citations:** S1 (p.2-2, Media Disposal and Exception Record)
- **Answer:** The destruction certificate ticket recorded for MED-350 is REC-8894 [S1].

#### [PASS] PDF 03 (expected p.1): What is the review window start and end date in the Access Review Record?
- **Expected fact:** `['October', 'December', '2026']`
- **Citations:** S1 (p.1-1, Access Review Record)
- **Answer:** The review window start date is 01 October 2026 and the end date is 31 December 2026 in the Access Review Record [S1].
