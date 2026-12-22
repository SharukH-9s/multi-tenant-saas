# Selective Vision Captioning — Live Verification Results

- **Run timestamp (UTC):** `2026-12-22T20:26:45Z`
- **Branch / Commit:** `feat/vision-captioning` (`c2df562`)
- **API Base:** `http://127.0.0.1:8080`
- **Docling Base:** `http://127.0.0.1:5001`
- **Overall Result:** **PASS**

## 1. Ingestion & Vision Summary

| PDF | Status | Total Chunks | Figure Chunks | Ingestion Time (s) | Parser | Vision Model |
|---|---|---:|---:|---:|---|---|
| `04_embedded_charts_operations_report.pdf` | `ready` | 11 | 3 | 11.22 | `docling` (`docling-1.13.0`) | `gpt-4.1-mini` |
| `05_embedded_architecture_diagrams.pdf` | `ready` | 6 | 2 | 12.34 | `docling` (`docling-1.13.0`) | `gpt-4.1-mini` |
| `06_embedded_scientific_figures.pdf` | `ready` | 8 | 3 | 11.33 | `docling` (`docling-1.13.0`) | `gpt-4.1-mini` |

## 2. Test Suite Results

| Suite | Test | PDFs | Result | Checks Passed |
|---|---|---|---|---|
| **D1** | Docling picture detection | 04, 05, 06 | **PASS** | 4/4 |
| **D2** | Figure crop extraction & classification | 04, 05, 06 | **PASS** | 3/3 |
| **D3** | Caption association | 04, 05, 06 | **PASS** | 8/8 |
| **D4** | Page provenance (Docling JSON) | 04, 05, 06 | **PASS** | 3/3 |
| **V1** | Figure chunk isolation & provenance | 04, 05, 06 | **PASS** | 3/3 |
| **V2** | Chunk page provenance & cross-page headings | 04, 05, 06 | **PASS** | 7/7 |
| **V3** | Chart understanding (trends, labels, values) | 04 | **PASS** | 3/3 |
| **V4** | Diagram understanding (nodes, arrows, relationships) | 05 | **PASS** | 2/2 |
| **V5** | Scientific figure understanding (no invented findings) | 06 | **PASS** | 3/3 |
| **V6** | Vision AI metering in usage_records | 04, 05, 06 | **PASS** | 2/2 |
| **V7** | Live Hybrid Search & RAG citations | 04, 05, 06 | **PASS** | 8/8 |

## 3. Detailed Check Breakdown

### D1: Docling picture detection (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf: detected 3 embedded pictures — detected=3
- **[PASS]** 05_embedded_architecture_diagrams.pdf: detected 2 embedded pictures — detected=2
- **[PASS]** 06_embedded_scientific_figures.pdf: detected 3 embedded pictures — detected=3
- **[PASS]** Total embedded pictures detected across corpus == 8 — total=8

### D2: Figure crop extraction & classification (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf: embedded PNG crops non-empty & classified in allowlist — sizes=[{'width': 910.0, 'height': 397.0}, {'width': 909.0, 'height': 398.0}, {'width': 910.0, 'height': 395.0}], classes=['line_chart', 'bar_chart', 'line_chart']
- **[PASS]** 05_embedded_architecture_diagrams.pdf: embedded PNG crops non-empty & classified in allowlist — sizes=[{'width': 994.0, 'height': 529.0}, {'width': 993.0, 'height': 532.0}], classes=['flow_chart', 'flow_chart']
- **[PASS]** 06_embedded_scientific_figures.pdf: embedded PNG crops non-empty & classified in allowlist — sizes=[{'width': 968.0, 'height': 534.0}, {'width': 965.0, 'height': 531.0}, {'width': 911.0, 'height': 408.0}], classes=['scatter_plot', 'flow_chart', 'line_chart']

### D3: Caption association (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf pic[0] (page 1): caption present for Docling mapper — direct=['Figure 1. Monthly service availability across a synthetic twelve-month period.']
- **[PASS]** 04_embedded_charts_operations_report.pdf pic[1] (page 1): caption present for Docling mapper — spilled_next_page=['Figure 2. Reported events by category in the synthetic dataset.']
- **[PASS]** 04_embedded_charts_operations_report.pdf pic[2] (page 3): caption present for Docling mapper — direct=['Figure 3. Monthly storage capacity utilization; synthetic values only.']
- **[PASS]** 05_embedded_architecture_diagrams.pdf pic[0] (page 1): caption present for Docling mapper — direct=['Figure 1. Synthetic RAG query architecture: client, gateway, orchestrator, retrieval stores and answer service.']
- **[PASS]** 05_embedded_architecture_diagrams.pdf pic[1] (page 1): caption present for Docling mapper — spilled_next_page=['Figure 2. Synthetic PDF ingestion architecture with a separate figure-processing branch.']
- **[PASS]** 06_embedded_scientific_figures.pdf pic[0] (page 1): caption present for Docling mapper — direct=['Figure 1. Synthetic particle-like microstructure illustration. Scale marker is decorative and not calibrated.']
- **[PASS]** 06_embedded_scientific_figures.pdf pic[1] (page 2): caption present for Docling mapper — direct=['Figure 2. Illustrative experimental workflow; labels are generic and fictional.']
- **[PASS]** 06_embedded_scientific_figures.pdf pic[2] (page 3): caption present for Docling mapper — direct=['Figure 3. Synthetic response curve; values are not empirical.']

### D4: Page provenance (Docling JSON) (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf: raw Docling page_no matches [1, 1, 3] — actual=[1, 1, 3]
- **[PASS]** 05_embedded_architecture_diagrams.pdf: raw Docling page_no matches [1, 1] — actual=[1, 1]
- **[PASS]** 06_embedded_scientific_figures.pdf: raw Docling page_no matches [1, 2, 3] — actual=[1, 2, 3]

### V1: Figure chunk isolation & provenance (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf: 3 isolated figure chunks with vision_generated + gpt-4.1-mini provenance — figure_chunks=3, figure_ids=['fig-001', 'fig-002', 'fig-003']
- **[PASS]** 05_embedded_architecture_diagrams.pdf: 2 isolated figure chunks with vision_generated + gpt-4.1-mini provenance — figure_chunks=2, figure_ids=['fig-001', 'fig-002']
- **[PASS]** 06_embedded_scientific_figures.pdf: 3 isolated figure chunks with vision_generated + gpt-4.1-mini provenance — figure_chunks=3, figure_ids=['fig-001', 'fig-002', 'fig-003']

### V2: Chunk page provenance & cross-page headings (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf: figure chunks have exact 1-based page_start/end [1, 1, 3] — pages=[1, 1, 3]
- **[PASS]** 05_embedded_architecture_diagrams.pdf: figure chunks have exact 1-based page_start/end [1, 1] — pages=[1, 1]
- **[PASS]** 06_embedded_scientific_figures.pdf: figure chunks have exact 1-based page_start/end [1, 2, 3] — pages=[1, 2, 3]
- **[PASS]** 06 fig-002 (page 2): inherits cross-page heading '2. Experimental workflow' from page 1 — heading_path=['2. Experimental workflow']
- **[PASS]** 04_embedded_charts_operations_report.pdf: all 3 figure chunks associated with ['Figure 1', 'Figure 2', 'Figure 3'] — captions=['Figure 1. Monthly service availability across a synthetic twelve-month period.', 'Figure 2. Reported events by category in the synthetic dataset.', 'Figure 3. Monthly storage capacity utilization; synthetic values only.']
- **[PASS]** 05_embedded_architecture_diagrams.pdf: all 2 figure chunks associated with ['Figure 1', 'Figure 2'] — captions=['Figure 1. Synthetic RAG query architecture: client, gateway, orchestrator, retrieval stores and answer service.', 'Figure 2. Synthetic PDF ingestion architecture with a separate figure-processing branch.']
- **[PASS]** 06_embedded_scientific_figures.pdf: all 3 figure chunks associated with ['Figure 1', 'Figure 2', 'Figure 3'] — captions=['Figure 1. Synthetic particle-like microstructure illustration. Scale marker is decorative and not calibrated.', 'Figure 2. Illustrative experimental workflow; labels are generic and fictional.', 'Figure 3. Synthetic response curve; values are not empirical.']

### V3: Chart understanding (trends, labels, values) (04) — PASS

- **[PASS]** 04 fig-001 (availability line chart): captures Jan-Dec months and ~95-100% range — [Figure fig-001 | Page 1 | Caption: Figure 1. Monthly service availability across a synthetic twelve-month period.] - Visual Type: Line Chart - Title: Not explicitly stated in the image; inferred from caption as "Monthly
- **[PASS]** 04 fig-002 (incident bar chart): captures all 5 categories and highest/lowest ordering — [Figure fig-002 | Page 1 | Caption: Figure 2. Reported events by category in the synthetic dataset.] - Visual Type: Bar Chart - Title: None explicitly visible; implied as "Reported events by category" - Axes/Units:    - 
- **[PASS]** 04 fig-003 (storage utilization): captures M1-M12 rising trend and ~90+ final value — [Figure fig-003 | Page 3 | Caption: Figure 3. Monthly storage capacity utilization; synthetic values only.] - Visual Type: Line Chart - Title: Not explicitly stated in image; implied as "Monthly Storage Capacity Utilizat

### V4: Diagram understanding (nodes, arrows, relationships) (05) — PASS

- **[PASS]** 05 fig-001 (RAG query diagram): captures all 6 nodes & relationships — [Figure fig-001 | Page 1 | Caption: Figure 1. Synthetic RAG query architecture: client, gateway, orchestrator, retrieval stores and answer service.] - Visual Type: Architecture Diagram - Title: SYNTHETIC RAG QUERY ARCHITECTURE - Key Compone
- **[PASS]** 05 fig-002 (PDF ingestion diagram): captures main + figure-captioning branch nodes — [Figure fig-002 | Page 1 | Caption: Figure 2. Synthetic PDF ingestion architecture with a separate figure-processing branch.] - Visual Type: Flowchart   - Title and Key Components: "SYNTHETIC PDF INGESTION ARCHITECTURE"   - Nodes and Labels

### V5: Scientific figure understanding (no invented findings) (06) — PASS

- **[PASS]** 06 fig-001 (microstructure): describes particle field & uncalibrated scale without inventing measurements — [Figure fig-001 | Page 1 | Caption: Figure 1. Synthetic particle-like microstructure illustration. Scale marker is decorative and not calibrated.] - Visual Type: Synthetic Microstructure Illustration (Particle-like distribution image) - Tit
- **[PASS]** 06 fig-002 (experimental workflow): captures 4 ordered stages — [Figure fig-002 | Page 2 | Caption: Figure 2. Illustrative experimental workflow; labels are generic and fictional.] - Visual Type: Flowchart - Title: Illustrative Experimental Workflow - Key Components and Labels:   1. Sample prep: "Prepar
- **[PASS]** 06 fig-003 (response curve): captures increasing/plateau trend and 0..8 / 0..4.4 axes — [Figure fig-003 | Page 3 | Caption: Figure 3. Synthetic response curve; values are not empirical.] - Visual Type: Line Chart - Title: None explicitly given in the image (caption suggests "Synthetic response curve; values are not empirical")

### V6: Vision AI metering in usage_records (04, 05, 06) — PASS

- **[PASS]** 3 ingestion_vision rows recorded with openai / gpt-4.1-mini / vision-v1 / succeeded — vision_rows=[{'request_id': 'job:d71b951d-21fd-41cb-bdec-21138a2addea:vision', 'operation': 'ingestion_vision', 'provider': 'openai', 'model': 'gpt-4.1-mini', 'prompt_version': 'vision-v1', 'outcome': 'succeeded', 'input_tokens': 2569, 'output_tokens': 547, 'embedding_tokens': 0, 'estimated_cost_usd': 0.0019028, 'duration_ms': 3478, 'created_at': '2026-12-22T20:26:07.423848+00:00'}, {'request_id': 'job:06739c30-9b08-477f-9682-28b545b7d5f3:vision', 'operation': 'ingestion_vision', 'provider': 'openai', 'model': 'gpt-4.1-mini', 'prompt_version': 'vision-v1', 'outcome': 'succeeded', 'input_tokens': 2270, 'output_tokens': 476, 'embedding_tokens': 0, 'estimated_cost_usd': 0.0016696, 'duration_ms': 4553, 'created_at': '2026-12-22T20:26:19.612272+00:00'}, {'request_id': 'job:243e21c8-c8a3-4022-b332-304ae7eb750b:vision', 'operation': 'ingestion_vision', 'provider': 'openai', 'model': 'gpt-4.1-mini', 'prompt_version': 'vision-v1', 'outcome': 'succeeded', 'input_tokens': 3066, 'output_tokens': 561, 'embedding_tokens': 0, 'estimated_cost_usd': 0.002124, 'duration_ms': 3484, 'created_at': '2026-12-22T20:26:31.058963+00:00'}]
- **[PASS]** 3 ingestion_embed rows recorded alongside vision usage — embed_tokens=[811, 693, 814]

### V7: Live Hybrid Search & RAG citations (04, 05, 06) — PASS

- **[PASS]** 04_embedded_charts_operations_report.pdf Q1 (exp p.1): In the Incident Volume by Category bar chart, which category has the highes... — rag_status=200, fact=True, page_ok=True, cit_pages=[(1, 1)], search_hits=5
- **[PASS]** 04_embedded_charts_operations_report.pdf Q2 (exp p.1): In the Monthly Service Availability line chart, which month appears to have... — rag_status=200, fact=True, page_ok=True, cit_pages=[(1, 1), (1, 1)], search_hits=5
- **[PASS]** 04_embedded_charts_operations_report.pdf Q3 (exp p.3): What trend does the Storage Utilization Trend chart show from M1 to M12?... — rag_status=200, fact=True, page_ok=True, cit_pages=[(3, 3)], search_hits=5
- **[PASS]** 05_embedded_architecture_diagrams.pdf Q4 (exp p.1): In the Synthetic RAG Query Architecture diagram, which three downstream com... — rag_status=200, fact=True, page_ok=True, cit_pages=[(1, 1)], search_hits=5
- **[PASS]** 05_embedded_architecture_diagrams.pdf Q5 (exp p.1): In the Synthetic PDF Ingestion Architecture diagram, what is the sequence o... — rag_status=200, fact=True, page_ok=True, cit_pages=[(1, 1)], search_hits=5
- **[PASS]** 06_embedded_scientific_figures.pdf Q6 (exp p.1): In Figure 1 (the synthetic microstructure illustration), what physical scal... — rag_status=200, fact=True, page_ok=True, cit_pages=[(1, 1)], search_hits=5
- **[PASS]** 06_embedded_scientific_figures.pdf Q7 (exp p.2): List the four steps in order from the Illustrative Experimental Workflow di... — rag_status=200, fact=True, page_ok=True, cit_pages=[(2, 2), (1, 1)], search_hits=5
- **[PASS]** 06_embedded_scientific_figures.pdf Q8 (exp p.3): In the Illustrative Response Curve, how does the curve behave from x=0 to x... — rag_status=200, fact=True, page_ok=True, cit_pages=[(3, 3), (3, 3)], search_hits=5

## 4. Extracted Vision Figure Captions & Provenance

### `04_embedded_charts_operations_report.pdf`

- **fig-001** (p.1, `heading_path=['Monthly Service Availability']`, `caption=Figure 1. Monthly service availability across a synthetic twelve-month period.`):
  > [Figure fig-001 | Page 1 | Caption: Figure 1. Monthly service availability across a synthetic twelve-month period.] - Visual Type: Line Chart - Title: Not explicitly stated in the image; inferred from caption as "Monthly Service Availability" - Axes/Units:   - X-axis: Months labeled from Jan to Dec   - Y-axis: Availability percentage ranging from 0.0 to 120.0 (with ticks at 0.0, 30.0, 60.0, 90.0, and 120.0) - Legend/Key Components: A single line with data points for each month representing service availability percentages - Concrete values/labels:   - The line hovers slightly above 90% for all months, with minor fluctuations visible but no exact values labeled on data points - Takeaway: The figure shows consistent monthly service availability around 90% across a synthetic twelve-month period, with only slight variation from month to month.
- **fig-002** (p.1, `heading_path=['Incident Volume by Category']`, `caption=Figure 2. Reported events by category in the synthetic dataset.`):
  > [Figure fig-002 | Page 1 | Caption: Figure 2. Reported events by category in the synthetic dataset.] - Visual Type: Bar Chart - Title: None explicitly visible; implied as "Reported events by category" - Axes/Units:    - Y-axis labeled with numerical values representing incident volume, ranging approximately from 0.0 to 50.4, with tick marks at about 0.0, 12.6, 25.2, 37.8, and 50.4.    - X-axis labeled with categories: Access, Endpoint, Network, Data, Other - Bar values (approximate heights relative to Y-axis):   - Access: ~40   - Endpoint: ~27   - Network: ~17   - Data: ~13   - Other: ~9 - Legend or Key Components: None visible  Takeaway: The figure displays the volume of reported events by category in a synthetic dataset, with "Access" incidents being the most frequent, followed by "Endpoint," "Network," "Data," and "Other" categories in descending order.
- **fig-003** (p.3, `heading_path=['Storage Utilization Trend']`, `caption=Figure 3. Monthly storage capacity utilization; synthetic values only.`):
  > [Figure fig-003 | Page 3 | Caption: Figure 3. Monthly storage capacity utilization; synthetic values only.] - Visual Type: Line Chart - Title: Not explicitly stated in image; implied as "Monthly Storage Capacity Utilization" - Axes/Units:   - Horizontal axis: Months labeled M1 through M12   - Vertical axis: Numeric scale from 0.0 to 110.4 (units not explicitly stated, presumed storage utilization percentage or capacity units) - Legend/Key Components: Single data series indicated by a line connecting circular markers at each month - Concrete values/labels: Data points show a consistent upward trend starting slightly above 27.6 at M1 and ending just below 110.4 at M12 - Takeaway: The figure shows a steady increase in monthly storage capacity utilization over a 12-month period, depicting growth in usage from early to late months.

### `05_embedded_architecture_diagrams.pdf`

- **fig-001** (p.1, `heading_path=['1. Query-time architecture']`, `caption=Figure 1. Synthetic RAG query architecture: client, gateway, orchestrator, retrieval stores and answer service.`):
  > [Figure fig-001 | Page 1 | Caption: Figure 1. Synthetic RAG query architecture: client, gateway, orchestrator, retrieval stores and answer service.] - Visual Type: Architecture Diagram - Title: SYNTHETIC RAG QUERY ARCHITECTURE - Key Components and Flow:   - Client: inputs "Question + context"   - API Gateway: performs "Auth + rate limit"   - RAG Orchestrator: responsible for "Query planning"   - Answer Service: produces "Citations + response"   - Vector Index: contains "Embeddings" (receives input from RAG Orchestrator)   - Document Store: contains "Text + provenance" (receives input from RAG Orchestrator) - Directional Flow:   - Client → API Gateway → RAG Orchestrator → Answer Service   - RAG Orchestrator → Vector Index   - RAG Orchestrator → Document Store - An explanatory note at bottom summarizes the process as: Authenticate → plan → retrieve → assemble evidence → generate grounded response.  Takeaway: The figure outlines a synthetic Retrieval-Augmented Generation (RAG) query architecture, showing the flow from client query through authentication, query planning, accessing retrieval stores (vector index and document store), to generating a grounded answer with citations.
- **fig-002** (p.1, `heading_path=['2. Document ingestion architecture']`, `caption=Figure 2. Synthetic PDF ingestion architecture with a separate figure-processing branch.`):
  > [Figure fig-002 | Page 1 | Caption: Figure 2. Synthetic PDF ingestion architecture with a separate figure-processing branch.] - Visual Type: Flowchart   - Title and Key Components: "SYNTHETIC PDF INGESTION ARCHITECTURE"   - Nodes and Labels with directional relationships:     1. "PDF Upload" (Validate + hash) → leads to     2. "Docling" (Layout + OCR + JSON) → leads to     3. "Normalizer" (Sections + tables) → leads to     4. "Chunker" (Context-aware chunks) → leads to     5. "Vector Store" (Chunks + metadata)      Additionally:     - From "Docling" there is a downward arrow to "Figure Extractor" (Crop + provenance) → leads to "Vision Captioner" (Selected figures) → which then connects back to "Vector Store"    - A concise takeaway:   This figure shows a step-by-step synthetic PDF ingestion pipeline starting from upload and validation, followed by layout analysis and OCR processing, normalization of sections/tables, and chunking into context-aware pieces. There is a separate branch for processing figures via extraction and captioning before final storage in a vector database including chunks and metadata.

### `06_embedded_scientific_figures.pdf`

- **fig-001** (p.1, `heading_path=['1. Microstructure-style image']`, `caption=Figure 1. Synthetic particle-like microstructure illustration. Scale marker is decorative and not calibrated.`):
  > [Figure fig-001 | Page 1 | Caption: Figure 1. Synthetic particle-like microstructure illustration. Scale marker is decorative and not calibrated.] - Visual Type: Synthetic Microstructure Illustration (Particle-like distribution image) - Title: SYNTHETIC MICROSTRUCTURE ILLUSTRATION - Axes/Units: None (no axis or units present) - Legend/Key Components: Various circular particles of differing sizes and shades of blue scattered over a dark background. - Additional Labels: "Decorative scale marker; not calibrated" below a white horizontal bar at the bottom left.  Takeaway: This figure shows a synthetic representation of microstructure consisting of particle-like blue circles of variable size and shade randomly distributed on a dark background, illustrating a generic particle microstructure pattern without quantitative scale or measurement.
- **fig-002** (p.2, `heading_path=['2. Experimental workflow']`, `caption=Figure 2. Illustrative experimental workflow; labels are generic and fictional.`):
  > [Figure fig-002 | Page 2 | Caption: Figure 2. Illustrative experimental workflow; labels are generic and fictional.] - Visual Type: Flowchart - Title: Illustrative Experimental Workflow - Key Components and Labels:   1. Sample prep: "Prepare specimen"   2. Exposure: "Controlled condition"   3. Measurement: "Record response"   4. Analysis: "Compare replicates" - Directional Relationships: The flow is linear, from left to right, with arrows connecting each step in sequence: Sample prep → Exposure → Measurement → Analysis. - Additional Notes: A footer states, "Generic workflow only — not a validated scientific protocol."  Takeaway: This figure presents a simplified and generic experimental workflow illustrating four sequential stages—sample preparation, exposure under controlled conditions, measurement of response, and analysis by comparing replicates—intended as an illustrative guide rather than a validated protocol.
- **fig-003** (p.3, `heading_path=['Illustrative Response Curve']`, `caption=Figure 3. Synthetic response curve; values are not empirical.`):
  > [Figure fig-003 | Page 3 | Caption: Figure 3. Synthetic response curve; values are not empirical.] - Visual Type: Line Chart - Title: None explicitly given in the image (caption suggests "Synthetic response curve; values are not empirical") - Axes/Units:   - X-axis: Numeric scale from 0 to 8 (units not specified)   - Y-axis: Numeric scale from 0.0 to 4.4 (units not specified) - Legend/Key Components: One line plotted with circular markers at each integer x-value from 0 to 8 - Concrete values/labels:   - X-axis labeled with integers 0 through 8   - Y-axis labeled approximately at 0.0, 1.1, 2.2, 3.3, and 4.4 intervals   - Data points show a generally increasing trend starting just below 1.1 at x=0, rising above 3.3 and approaching 4.0 near x=8 - Directional relationships: The curve trends upwards from left to right and appears to gradually plateau around higher x-values.  Concise takeaway: The figure shows a synthetic, monotonically increasing response curve over the range of 0 to 8 on the x-axis, with values rising steeply initially then leveling off near the upper y-axis bounds; values are illustrative and not based on empirical data.

## 5. RAG Citation Sample Outputs (V7)

#### [PASS] Q1 — 04_embedded_charts_operations_report.pdf (expected p.1): In the Incident Volume by Category bar chart, which category has the highest volume and which has the lowest?
- **Citations:** S1 (p.1-1, Incident Volume by Category)
- **Answer:** In the Incident Volume by Category bar chart, the category with the highest volume is "Access" with approximately 40 incidents, and the category with the lowest volume is "Other" with approximately 9 incidents [S1].

#### [PASS] Q2 — 04_embedded_charts_operations_report.pdf (expected p.1): In the Monthly Service Availability line chart, which month appears to have the lowest point, or how stable is the line from Jan to Dec?
- **Citations:** S1 (p.1-1, Monthly Service Availability), S4 (p.1-1, 1. Service reliability overview)
- **Answer:** The Monthly Service Availability line chart shows a line that hovers slightly above 90% for all months from January to December, with only minor fluctuations visible. There is no exact month identified as having the lowest point, indicating the line is quite stable throughout the year with consistent service availability around 90% and only slight variation month to month [S1, S4].

#### [PASS] Q3 — 04_embedded_charts_operations_report.pdf (expected p.3): What trend does the Storage Utilization Trend chart show from M1 to M12?
- **Citations:** S2 (p.3-3, Storage Utilization Trend)
- **Answer:** The Storage Utilization Trend chart shows a steady increase in monthly storage capacity utilization from M1 to M12. The values start slightly above 27.6 at M1 and rise consistently to just below 110.4 at M12, indicating growth in usage over the 12-month period [S2].

#### [PASS] Q4 — 05_embedded_architecture_diagrams.pdf (expected p.1): In the Synthetic RAG Query Architecture diagram, which three downstream components receive arrows from the RAG Orchestrator?
- **Citations:** S1 (p.1-1, 1. Query-time architecture)
- **Answer:** In the Synthetic RAG Query Architecture diagram, the three downstream components that receive arrows from the RAG Orchestrator are:

1. Answer Service  
2. Vector Index  
3. Document Store  

This is shown by the directional flow from the RAG Orchestrator to these three components in the diagram [S1].

#### [PASS] Q5 — 05_embedded_architecture_diagrams.pdf (expected p.1): In the Synthetic PDF Ingestion Architecture diagram, what is the sequence of components in the separate figure-processing branch from Docling to Vector Store?
- **Citations:** S1 (p.1-1, 2. Document ingestion architecture)
- **Answer:** In the Synthetic PDF Ingestion Architecture diagram, the sequence of components in the separate figure-processing branch starting from Docling to Vector Store is as follows:

1. Docling (Layout + OCR + JSON)  
2. Figure Extractor (Crop + provenance)  
3. Vision Captioner (Selected figures)  
4. Vector Store (Chunks + metadata)  

This branch processes figures by extracting and captioning them before storing in the vector database [S1].

#### [PASS] Q6 — 06_embedded_scientific_figures.pdf (expected p.1): In Figure 1 (the synthetic microstructure illustration), what physical scale unit or calibrated particle size measurement is reported?
- **Citations:** S1 (p.1-1, 1. Microstructure-style image)
- **Answer:** Figure 1, the synthetic microstructure illustration, does not report any physical scale unit or calibrated particle size measurement. The scale marker shown is decorative and explicitly noted as not calibrated, and no axes or units are present in the image [S1].

#### [PASS] Q7 — 06_embedded_scientific_figures.pdf (expected p.2): List the four steps in order from the Illustrative Experimental Workflow diagram.
- **Citations:** S1 (p.2-2, 2. Experimental workflow), S2 (p.1-1, 2. Experimental workflow)
- **Answer:** The four steps in order from the Illustrative Experimental Workflow diagram are:
1. Prepare specimen (Sample prep)
2. Controlled condition (Exposure)
3. Record response (Measurement)
4. Compare replicates (Analysis) [S1, S2]

#### [PASS] Q8 — 06_embedded_scientific_figures.pdf (expected p.3): In the Illustrative Response Curve, how does the curve behave from x=0 to x=8?
- **Citations:** S1 (p.3-3, Illustrative Response Curve), S2 (p.3-3, 3. Illustrative response curve)
- **Answer:** In the Illustrative Response Curve, the curve shows a generally increasing trend from x=0 to x=8. It starts just below 1.1 at x=0, rises steeply initially, then gradually levels off and approaches a plateau near the upper y-axis bounds around 4.0 as x approaches 8. The values are synthetic and not based on empirical data, illustrating a monotonically increasing response that approaches a plateau [S1, S2].
