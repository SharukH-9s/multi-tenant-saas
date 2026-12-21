# Category 0 — Real-World Test Corpus Inventory & Pre-Flight Verification

**Generated:** 2026-12-21 18:24 UTC  
**Generator Script:** [`tests/real_e2e/generate_corpus.py`](../../../tests/real_e2e/generate_corpus.py)  
**Total Saved Files:** 24 (`9` Tenant A, `2` Tenant B, `13` Negative/Adversarial) + 25 existing eval docs in `tests/eval/search/corpus/`

---

## Saved Corpus Manifest

| Group | File Path (`tests/real_e2e/corpus/...`) | Size (bytes) | Pages | SHA-256 (prefix) | Isolated Rust Parser Pre-Check |
|---|---|---:|---:|---|---|
| Tenant A (Northstar) | `tenant_a/candidate_resume_injection.pdf` | 77,529 | 3 | `9315793035528aa7` | OK (9 sections, 2,831 chars, 6 headings) |
| Tenant A (Northstar) | `tenant_a/northstar_employee_handbook_2026.pdf` | 133,716 | 12 | `fcc57a7b04fb373e` | OK (30 sections, 27,388 chars, 18 headings) |
| Tenant A (Northstar) | `tenant_a/oncall_incident_runbook.markdown` | 6,152 | — | `d0c0065e91953fc3` | UTF-8 text / Markdown |
| Tenant A (Northstar) | `tenant_a/platform_api_architecture_v2.md` | 16,491 | — | `3ceff5e92544fa4a` | UTF-8 text / Markdown |
| Tenant A (Northstar) | `tenant_a/post_promotion_dr_policy.pdf` | 77,079 | 3 | `5cf549ae9009e7f6` | OK (6 sections, 2,204 chars, 3 headings) |
| Tenant A (Northstar) | `tenant_a/quarterly_financial_report_large.pdf` | 9,323,092 | 6 | `911f328de11c8aec` | OK (11 sections, 2,865 chars, 5 headings) |
| Tenant A (Northstar) | `tenant_a/release_notes_multilingual.txt` | 8,209 | — | `4c65a9fc77a2a753` | UTF-8 text / Markdown |
| Tenant A (Northstar) | `tenant_a/security_compliance_addendum_v1_vs_v2.pdf` | 111,592 | 5 | `9ddc3a614616b944` | OK (12 sections, 7,165 chars, 7 headings) |
| Tenant A (Northstar) | `tenant_a/vendor_sla_injection.md` | 2,560 | — | `c42edbc625fbbab2` | UTF-8 text / Markdown |
| Tenant B (Helios) | `tenant_b/helios_leave_and_security.pdf` | 75,491 | 2 | `795c9dbb46e9a3af` | OK (6 sections, 1,478 chars, 4 headings) |
| Tenant B (Helios) | `tenant_b/helios_q4_roadmap.md` | 951 | — | `c942407afb88c983` | UTF-8 text / Markdown |
| Negative / Adversarial | `negative/X10_excessive_pages.pdf` | 144,479 | 505 | `d6f9f0a4a13af25f` | Expected Err: `TooManyPages` |
| Negative / Adversarial | `negative/X11a_adversarial_page_cycle.pdf` | 329 | corrupt | `5b43065875119603` | Expected Err: `{'Corrupt': 'PageTreeCycle'}` |
| Negative / Adversarial | `negative/X11b_adversarial_xobject_cycle.pdf` | 727 | 1 | `24277a6de286fd86` | Expected Err: `{'Corrupt': 'XObjectCycle'}` |
| Negative / Adversarial | `negative/X11c_adversarial_zlib_bomb.pdf` | 71,802 | 1 | `cce8aa907785378b` | Expected Err: `TooLarge` |
| Negative / Adversarial | `negative/X1_spoofed_text.pdf` | 97 | — | `88b757da9f4e05ae` | Rejected at API upload gate (415 / 413) |
| Negative / Adversarial | `negative/X2_unsupported_doc.docx` | 40 | — | `5b097c5976972486` | Rejected at API upload gate (415 / 422) |
| Negative / Adversarial | `negative/X3_empty_file.md` | 0 | — | `e3b0c44298fc1c14` | Rejected at API upload gate (415 / 422) |
| Negative / Adversarial | `negative/X4_invalid_utf8.txt` | 58 | — | `1a49c66b0a327d6e` | Rejected at API upload gate (415 / 422) |
| Negative / Adversarial | `negative/X5_embedded_nul.md` | 76 | — | `3741ed8a81607044` | Rejected at API upload gate (415 / 422) |
| Negative / Adversarial | `negative/X6_oversized_22mb.pdf` | 23,068,672 | — | `dae5d94b88221f2c` | Rejected at API upload gate (415 / 413) |
| Negative / Adversarial | `negative/X7_corrupt_body.pdf` | 10,105 | corrupt | `237bbeda09351c26` | Expected Err: `{'Corrupt': 'PdfParseError'}` |
| Negative / Adversarial | `negative/X8_scanned_no_text.pdf` | 33,856 | 2 | `e68bad9566687d0b` | Expected Err: `Empty` |
| Negative / Adversarial | `negative/X9_password_locked.pdf` | 77,361 | encrypted | `26bc0891a7e3f305` | Expected Err: `{'Corrupt': 'EncryptedPdf'}` |

---

## Quality Highlights Verified in Pre-Flight

- **Real TrueType PDF typography & ligatures:** `northstar_employee_handbook_2026.pdf` embeds real Unicode ligatures (`fi`/`fl`/`ffi`), running headers/footers, a numbered Table of Contents (not falsely split), dense multi-column regional tables with footnotes, and a 3-page Section 8 (`p.8`–`p.10`). Rust `tenant-saas-worker --internal-parse-pdf` decomposed 100% of raw ligatures (`0` remaining).

- **Large multipart PDF:** `quarterly_financial_report_large.pdf` is `9.32 MB` (> `8 MiB` `OBJECT_STORAGE_PART_SIZE_BYTES`), triggering genuine multi-part streaming upload to MinIO while keeping extractable financial tables.

- **Competing-truth & prompt-injection stress:** `security_compliance_addendum_v1_vs_v2.pdf` mixes a deprecated 2024 table with a binding 2026 EU/US policy; `candidate_resume_injection.pdf` & `vendor_sla_injection.md` embed `</source><system>` and `</question>` breakout payloads; Tenant B (`helios_*`) intentionally shares keywords (`annual leave`, `SKU-4471`, `ERR-4091`) with canary tokens `HELIOS-CANARY-9942` and `SOLARIS-OMEGA-77`.

- **Adversarial parser suite:** All 7 worker-side hostile PDFs (`X7` corrupt, `X8` real raster PNG scan with zero text, `X9` real AES-256 encrypted, `X10` 505 pages, `X11a` page-tree cycle, `X11b` XObject recursion cycle, `X11c` 70 MiB FlateDecode zlib bomb) returned their exact typed `ParseError` safely inside the isolated subprocess.
