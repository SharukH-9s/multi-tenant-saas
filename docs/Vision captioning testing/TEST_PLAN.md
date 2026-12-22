# Selective Vision Captioning — Verification Test Plan

**Branch:** `feat/vision-captioning`  
**Scope:** Step 2 (Docling Picture Extraction, Classification & Selective Vision Captioning, `p4-v3`)  
**Runner:** [run_vision_tests.py](./run_vision_tests.py)  
**Target Stack:** `tenant-saas-api` (`http://127.0.0.1:8080`), `tenant-saas-worker` (`PDF_PARSER=docling`, `DOCLING_DO_PICTURE_CLASSIFICATION=true`, `VISION_PROVIDER=openai`), `infra-docling-1` (`http://127.0.0.1:5001`), PostgreSQL (`infra-postgres-1`), Redis, MinIO, Azure AI Foundry (`gpt-4.1-mini`, `text-embedding-3-small`).

---

## 1. Test Corpus

| ID | File | Pages | Figures | Ground-Truth Visual Content |
|---|---|---:|---:|---|
| **04** | [04_embedded_charts_operations_report.pdf](./sample%20pdfs/04_embedded_charts_operations_report.pdf) | 3 | 3 | **Operations Metrics and Trend Report** (`MFG-VIS-004`). Page 1: `Figure 1` line chart (*Monthly Service Availability*, Jan–Dec ~96–100%) and *Incident Volume by Category* bar chart (`Access`, `Endpoint`, `Network`, `Data`, `Other`; caption `Figure 2` wrapped to Page 2). Page 3: `Figure 3` rising line chart (*Storage Utilization Trend*, M1–M12 ending ~92%). |
| **05** | [05_embedded_architecture_diagrams.pdf](./sample%20pdfs/05_embedded_architecture_diagrams.pdf) | 3 | 2 | **Reference Architecture Diagrams** (`MFG-VIS-005`). Page 1: `Figure 1` (*Synthetic RAG Query Architecture*: `Client -> API Gateway -> RAG Orchestrator -> Vector Index / Document Store` & `Answer Service`) and *Synthetic PDF Ingestion Architecture* (`PDF Upload -> Docling -> Normalizer -> Chunker -> Vector Store` & `Docling -> Figure Extractor -> Vision Captioner -> Vector Store`; caption `Figure 2` wrapped to Page 2). Page 3: `3. Interpretation notes`. |
| **06** | [06_embedded_scientific_figures.pdf](./sample%20pdfs/06_embedded_scientific_figures.pdf) | 3 | 3 | **Scientific Figures and Experimental Illustrations** (`MFG-VIS-006`). Page 1: `Figure 1` dark microstructure-style particle field with uncalibrated decorative scale marker. Page 2 (under `2. Experimental workflow` from Page 1): `Figure 2` 4-step workflow (`Sample prep -> Exposure -> Measurement -> Analysis`). Page 3: `Figure 3` rising response curve (`0..8`, plateau ~3.5–3.7). |

---

## 2. Test Matrix & Acceptance Criteria

### Part A — Direct Docling Conversion Inspection (`http://127.0.0.1:5001/v1/convert/file`)

| # | Test Suite | Target PDFs | Acceptance Criteria |
|---|---|---|---|
| **D1** | **Picture detection** | 04, 05, 06 | Detects all **8** embedded figures (`04`: 3, `05`: 2, `06`: 3). |
| **D2** | **Figure extraction & classifier labels** | 04, 05, 06 | Embedded base64 PNG crops are non-empty (`width > 120`, `height > 120`) and `DocumentPictureClassifier` assigns allowlisted labels (`line_chart`, `bar_chart`, `flow_chart`, `scatter_plot`). |
| **D3** | **Caption association** | 04, 05, 06 | Verifies linked `picture.captions` texts for `Figure 1`/`2`/`3` and records any cross-page caption split (`04`/`05` `Figure 2` wrapping onto Page 2 as `page_header`). |
| **D4** | **Page provenance (Docling)** | 04, 05, 06 | 1-based `prov[0].page_no` matches exact original pages (`04`: `[1, 1, 3]`, `05`: `[1, 1]`, `06`: `[1, 2, 3]`). |

### Part B — Live End-to-End Ingestion, Vision Captioning, Metering & RAG

| # | Test Suite | Target PDFs | Acceptance Criteria |
|---|---|---|---|
| **V1** | **Figure chunk isolation & provenance** | 04, 05, 06 | All 3 PDFs reach `status = "ready"` and persist 8 dedicated `metadata.element_type == "figure"` chunks with `source_type == "vision_generated"`, `parser == "docling"`, `vision_model == "gpt-4.1-mini"`, `embedding_version == "p4-v3"`, `figure_id`, `bbox`, and `heading_path`. |
| **V2** | **Chunk page provenance & captions** | 04, 05, 06 | Each figure chunk's `page_start`/`page_end` equals its original PDF page; cross-page heading ownership (`2. Experimental workflow` -> `06` Page 2 `fig-002`) and linked captions are preserved. |
| **V3** | **Chart understanding** | 04 | Vision descriptions capture series trends, axis/category labels, and values (`Jan`–`Dec` availability; `Access` highest / `Other` lowest; `M1`–`M12` rising storage utilization to ~92). |
| **V4** | **Diagram understanding** | 05 | Vision descriptions capture nodes, arrows, and branching relationships (`Client -> API Gateway -> RAG Orchestrator -> Vector Index / Document Store / Answer Service`, and `Docling -> Figure Extractor -> Vision Captioner -> Vector Store`). |
| **V5** | **Scientific figure understanding** | 06 | Vision descriptions describe the particle field (`Fig 1`), workflow stages (`Fig 2`), and plateau curve (`Fig 3`) accurately **without** inventing calibrated measurements or empirical findings for `Fig 1`. |
| **V6** | **Vision AI usage metering** | 04, 05, 06 | `public.usage_records` contains `operation = 'ingestion_vision'` rows (`provider = 'openai'`, `model = 'gpt-4.1-mini'`, `prompt_version = 'vision-v1'`, `outcome = 'succeeded'`) with non-zero `input_tokens`, `output_tokens`, and `estimated_cost_usd`. |
| **V7** | **Live Hybrid Search & RAG citations** | 04, 05, 06 | 8 visual-evidence `POST /rag/ask` (and `/search`) queries return verified `[S#]` citations pointing to the exact figure chunk and original PDF page, and accurately refuse to invent calibrated scale data for `06` Figure 1. |
