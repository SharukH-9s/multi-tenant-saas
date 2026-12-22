# Implementation Plan: Layout-Aware PDF Parsing (Docling) & Selective Vision Captioning

## Goal Description

Upgrade `portfolio-engine`'s PDF ingestion pipeline so that all six document classes are accurately retrieved by Hybrid Search and grounded in RAG citations, while avoiding the cost and latency of running vision models on every page:

| Document content | Step | Processing path |
|---|---|---|
| Ordinary text PDF | **Step 1** | Rust pre-flight → Docling layout-aware parser (`do_ocr=auto`) → Section-aware chunker |
| PDF with complex tables | **Step 1** | Docling `TableFormer` → Markdown pipe tables → Table-header-preserving chunker |
| Scanned PDF | **Step 1** | Docling selective OCR (`do_ocr=true`, `force_ocr=false`) → Normalized sections + 1-based page numbers |
| PDF with charts | **Step 2** | Docling figure crops + smart filter → `gpt-4.1-mini` vision → Dedicated figure chunk |
| PDF with architecture diagrams | **Step 2** | Docling figure crops + smart filter → `gpt-4.1-mini` vision → Dedicated figure chunk |
| PDF with scientific figures | **Step 2** | Docling figure crops + smart filter → `gpt-4.1-mini` vision → Dedicated figure chunk |

Because parsing already runs asynchronously inside `tenant-saas-worker` behind `parse_slots` and produces `ParsedDocument`, both steps plug directly into [`ingestion_service.rs`](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs) with **zero breaking changes** to `document_chunks`, Hybrid Search, or RAG endpoints.

### Component Matrix: Parsers vs. Vision Enrichment

There are **2 PDF parser backends** (`PDF_PARSER`), plus **1 separate post-parse Vision enrichment stage** (`VISION_PROVIDER`) — Vision is *not* a third PDF parser; it enriches figures extracted by Docling:

| Layer | Config key | Options | Role |
|---|---|---|---|
| **Non-PDF Parser** | *(automatic by MIME)* | Built-in Rust (`text/plain`, `text/markdown`) | Fast in-process parsing for `.txt` and `.md` files |
| **PDF Parser** | `PDF_PARSER` | `builtin` \| `docling` | **`builtin`**: existing Rust `pdf-extract` plain-text parser (used in fast CI/tests and optional fallback).<br>**`docling`**: hardened `docling-serve-cpu` sidecar (headings, complex tables, selective OCR, and cropped figure images). |
| **Vision Enrichment** *(Stage 3.5)* | `VISION_PROVIDER` | `disabled` \| `fake` \| `openai` | Runs **after** `docling` only on filtered meaningful figures. `openai` calls `gpt-4.1-mini` vision; `fake` is test-only (blocked in `APP_ENV=production`). |

```mermaid
flowchart TD
    A["PDF bytes from MinIO/S3 (<= MAX_UPLOAD_BYTES)"] --> B["Rust Pre-flight Validation (fast, in-process)\nEncryption, page-tree cycles, max_pdf_pages, stream caps"]
    B -->|PDF_PARSER=builtin| C["Isolated Rust pdf-extract subprocess"]
    B -->|PDF_PARSER=docling| D["DoclingClient -> Hardened docling-serve (127.0.0.1 / internal)\nPOST /v1/convert/file (to_formats=json, do_table_structure, do_ocr, include_images)"]
    D --> E["DoclingDocument JSON -> ParsedDocument\nSections (1-based page, heading, heading_path, element_type, MD tables)\n+ ExtractedFigures (figure_id, page, owning heading_path, bbox, caption, crop)"]
    C --> H["Table-Aware Chunker (p4-v3)"]
    E -->|VISION_PROVIDER=disabled or 0 figures| H
    E -->|VISION_PROVIDER=openai/fake| F["Smart Selective Figure Filter\nDrop <48px, repeated logos (>=3 pages), skip-labels\nCaption/context override for compact diagrams/structures\nPrioritized safety cap <= 15/doc"]
    F --> G["Fault-Tolerant Vision Captioning (gpt-4.1-mini)\nQuota check + lease heartbeat + circuit breaker\n1-2 bounded retries/figure; fail-open on timeout/outage\nRecord usage_records (ingestion_vision)"]
    G --> I["Emit Dedicated Structured Figure Section/Chunk\n(figure_id, page, owning heading_path, bbox, source_type=vision_generated)"]
    I --> H
    H --> J["Batch Embeddings -> Atomic Persist with Provenance Metadata -> Hybrid Search & RAG"]
```

---

## Confirmed Decisions & User Review Required

- **Docker Compose stack:** `docling` is included in the **default** `docker compose up -d` stack (spins up automatically alongside PostgreSQL, Redis, and MinIO), hardened for untrusted PDF input.
- **Docling image:** Defaults to a **pinned** `ghcr.io/docling-project/docling-serve-cpu:<pinned-v1-tag>` release (never `:latest`; overridable via `DOCLING_IMAGE` on GPU hosts).
- **Vision failure policy:** `VISION_FAIL_OPEN=true` — text and tables are always indexed cleanly even if the vision provider is throttled, times out, or hits quota.
- **Production safety guard:** `VISION_PROVIDER=fake` is **rejected at startup** when `APP_ENV=production` in `common-config::validate()`.

> [!IMPORTANT]
> **Docling CPU RAM & Latency Footprint**
> `docling-serve-cpu` is capped at `mem_limit: 4g` / `cpus: "4"` in Compose and typically takes ~1–5 s/page on CPU depending on table density and OCR. `PDF_PARSER=builtin` stays the default in `IngestionConfig::default()` for fast CI/unit tests, while `.env` / Docker Compose use `PDF_PARSER=docling`. `DOCLING_MAX_CONCURRENCY` defaults to `2` and `DOCLING_TIMEOUT_SECS` defaults to `180`.

> [!NOTE]
> **Database Migration `017_vision_usage_operation.sql` & Chunk Version Bump (`p4-v3`)**
> - Migration `017` widens `public.usage_records.operation` CHECK to include `'ingestion_vision'` so vision tokens count toward monthly tenant AI quotas and usage summaries.
> - `EMBEDDING_VERSION` bumps from `"p4-v2"` to `"p4-v3"`. Existing indexed documents remain searchable with no forced re-index.
> - All new provenance & reproducibility fields (`element_type`, `source_type`, `parser`, `parser_version`, `vision_model`, `figure_id`, `caption`, `bbox`) live in the existing `document_chunks.metadata` JSONB column alongside existing `document_id`, `content_hash`, `chunk_index`, `embedding_model`, `embedding_version`, and `created_at` — **no new tables needed**.

### Explicitly Deferred (Future Scaling)

To keep the system lean and avoid duplicating existing orchestration, two items are intentionally deferred (while keeping clean trait/model boundaries so they are trivial to add later if scale demands):
1. **Separate `document_figures` DB table + S3 crop storage + figure-only retry queue/API:** Adds a full mini-subsystem (RLS, migrations, S3 orphan cleanup on delete, second job type). Instead, we do per-figure bounded retries + fail-open + structured per-figure failure telemetry now; re-ingesting a document via existing `retry` covers rare full-outage recovery.
2. **Docling `/v1/convert/file/async` polling endpoints:** `tenant-saas-worker` is already asynchronous (API returns `202`, Redis Streams + `ingestion_jobs` + sweeper + lease heartbeats handle retries and backpressure). Synchronous `/v1/convert/file` with `DOCLING_SERVE_MAX_SYNC_WAIT=300` avoids duplicating job state machines; revisit only for 200+ page scanned PDFs exceeding 5 min/file.
3. **Archiving raw Docling JSON / full `table_data` grids in Postgres:** Original PDFs remain in MinIO/S3 for deterministic re-ingestion; storing duplicate raw grids in Postgres bloats TOAST tables.

---

## Proposed Changes

Changes are structured into **Step 1** (self-contained and shippable on its own) followed by **Step 2** (builds on Step 1's `ExtractedFigure` output).

---

### Step 1: Hardened Docling Layout-Aware Parsing & Table-Aware Chunking

#### 1.1 Dependencies & Hardened Infrastructure

##### [MODIFY] [Cargo.toml](file:///e:/projects/anti/portfolio-engine/Cargo.toml)
Enable `reqwest`'s `multipart` feature for `POST /v1/convert/file`:
```toml
reqwest = { version = "0.12", default-features = false, features = ["rustls-tls", "json", "multipart"] }
```

##### [MODIFY] [docker-compose.yml](file:///e:/projects/anti/portfolio-engine/infra/docker-compose.yml)
Add the hardened `docling` service to the **default stack** (loopback-only host binding `127.0.0.1` so it is never publicly exposed; internal Docker network access for containerized `worker`; resource caps; dropped Linux capabilities; non-root UID 1001; pinned v1 tag; persistent model cache + `/tmp` tmpfs):
```yaml
  docling:
    # Pinned release tag (verified at pull time; never :latest)
    image: ${DOCLING_IMAGE:-ghcr.io/docling-project/docling-serve-cpu:v1.43.0}
    ports:
      - "127.0.0.1:${DOCLING_HOST_PORT:-5001}:5001"
    environment:
      DOCLING_SERVE_ENABLE_UI: "false"
      DOCLING_SERVE_MAX_SYNC_WAIT: "300"
      DOCLING_SERVE_MAX_NUM_PAGES: "500"
      DOCLING_SERVE_MAX_FILE_SIZE: "20971520"
      OMP_NUM_THREADS: "4"
    mem_limit: 4g
    cpus: "4"
    security_opt:
      - no-new-privileges:true
    cap_drop:
      - ALL
    tmpfs:
      - /tmp:rw,noexec,nosuid,size=512m
    volumes:
      - docling_cache:/opt/app-root/src/.cache
    healthcheck:
      test: ["CMD", "curl", "-f", "http://localhost:5001/health"]
      interval: 15s
      timeout: 5s
      retries: 10
      start_period: 90s
```
- Wire `DOCLING_BASE_URL: ${DOCKER_DOCLING_BASE_URL:-http://docling:5001}` and `depends_on: docling: condition: service_healthy` into the containerized `worker` service.
- Add `docling_cache:` to top-level `volumes:`.

##### [MODIFY] [.env.example](file:///e:/projects/anti/portfolio-engine/.env.example)
Document Step 1 & Step 2 environment variables:
- `PDF_PARSER=builtin` (`builtin` | `docling`)
- `DOCLING_BASE_URL=http://127.0.0.1:5001`
- `DOCLING_TIMEOUT_SECS=180`
- `DOCLING_DO_OCR=true`
- `DOCLING_FORCE_OCR=false`
- `DOCLING_TABLE_MODE=accurate` (`fast` | `accurate`)
- `DOCLING_DO_PICTURE_CLASSIFICATION=false`
- `DOCLING_IMAGES_SCALE=2.0`
- `DOCLING_MAX_CONCURRENCY=2`
- `DOCLING_FALLBACK_TO_BUILTIN=false`
- `VISION_PROVIDER=disabled` (`disabled` | `openai` | `fake` [non-prod only])
- `VISION_MODEL=` (defaults to `LLM_MODEL`)
- `VISION_API_KEY=` / `VISION_BASE_URL=` / `VISION_API_VERSION=` (default to `LLM_*`)
- `VISION_TIMEOUT_SECS=45`
- `VISION_MAX_OUTPUT_TOKENS=400`
- `VISION_MAX_FIGURES_PER_DOC=15`
- `VISION_MAX_IMAGE_BYTES=4194304`
- `VISION_CONCURRENCY=3`
- `VISION_DETAIL=auto`
- `VISION_FAIL_OPEN=true`

---

#### 1.2 Configuration & Domain Error Codes

##### [MODIFY] [lib.rs](file:///e:/projects/anti/portfolio-engine/crates/common-config/src/lib.rs)
Extend `IngestionConfig` with typed Step 1 + Step 2 fields and strict startup validation in `IngestionConfig::validate()` (and cross-field `AppConfig::validate()`):
- When `pdf_parser == "docling"`, require `docling_base_url` to be a valid HTTP/HTTPS URL, `docling_table_mode` in `{"fast", "accurate"}`, `docling_timeout_secs > 0`, `docling_max_concurrency > 0`.
- When `vision_provider == "openai"`, require an effective API key (`VISION_API_KEY` or `LLM_API_KEY`).
- **Production guard:** In `AppConfig::validate()`, reject `vision_provider == "fake"` whenever `app.env == "production"`.

##### [MODIFY] [ingestion.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/ingestion.rs)
Add `FailureCode::ParserUnavailable` (`"PARSER_UNAVAILABLE"`, `FailureKind::Transient`) to `FailureCode`, `FailureCode::ALL`, `as_str()`, and `kind()`.
- Corrupt / encrypted / empty PDFs remain permanent (`PARSE_FAILED`, `DOCUMENT_EMPTY`).
- `docling-serve` 5xx / timeout / connection refused / open circuit breaker maps to transient `PARSER_UNAVAILABLE` for exponential-backoff retry.

##### [MODIFY] [format.ts](file:///e:/projects/anti/portfolio-engine/apps/web/src/lib/format.ts)
Add `PARSER_UNAVAILABLE: 'Temporary document parser unavailable'` to `formatFailureCode()`.

---

#### 1.3 Rust Pre-Flight Reuse, Richer Provenance Model, `PdfParser` & Docling Mapper

##### [MODIFY] [parser.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/parser.rs)
1. **Expose `preflight_pdf(bytes: &[u8], limits: &ParseLimits) -> Result<u32, ParseError>`** (returning page count) using existing `Document::load_mem`, encrypted PDF check, `preflight_pdf_structure()`, and `preflight_pdf_streams()` — executed **before** any PDF is ever sent to Docling.
2. **Extend `Section` & `ParsedDocument` (backwards-compatible with `#[serde(default)]`):**
   ```rust
   #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
   #[serde(rename_all = "snake_case")]
   pub enum ElementType {
       #[default]
       Text,
       Table,
       Figure,
       Mixed,
   }

   #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
   #[serde(rename_all = "snake_case")]
   pub enum SourceType {
       #[default]
       Extracted,
       VisionGenerated,
   }

   #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
   pub struct BoundingBox {
       pub l: f64,
       pub t: f64,
       pub r: f64,
       pub b: f64,
       pub coord_origin: String,
   }

   #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
   pub struct Section {
       pub text: String,
       pub page: Option<u32>,
       pub heading: Option<String>,
       pub heading_path: Vec<String>,
       pub heading_level: Option<u8>,
       #[serde(default)]
       pub element_type: ElementType,
       #[serde(default)]
       pub source_type: SourceType,
       #[serde(default, skip_serializing_if = "Option::is_none")]
       pub figure_id: Option<String>,
       #[serde(default, skip_serializing_if = "Option::is_none")]
       pub caption: Option<String>,
       #[serde(default, skip_serializing_if = "Option::is_none")]
       pub bbox: Option<BoundingBox>,
   }

   #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
   pub struct ParsedDocument {
       pub sections: Vec<Section>,
       pub char_count: usize,
       #[serde(default)]
       pub parser_name: String,       // "builtin" | "docling" | "markdown" | "plain_text"
       #[serde(default)]
       pub parser_version: String,    // e.g. "docling-schema-1.4.0" or "builtin"
       #[serde(default)]
       pub figures: Vec<ExtractedFigure>,
   }

   #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
   pub struct ExtractedFigure {
       pub figure_id: String,         // deterministic "fig-001", "fig-002", ...
       pub figure_index: usize,
       pub page: u32,                 // verified 1-based page number
       /// Reading-order insertion index into `ParsedDocument::sections`.
       pub insert_after_section: usize,
       /// Inherited from Docling's structural reading order (not page proximity alone).
       pub heading: Option<String>,
       pub heading_path: Vec<String>,
       pub surrounding_text: String,  // short excerpt of owning section for smart filtering
       pub caption: Option<String>,
       pub classification: Option<String>,
       pub width_px: u32,
       pub height_px: u32,
       pub page_area_bps: u32,        // 0..=10000 basis points of page area
       pub bbox: Option<BoundingBox>,
       pub mime_type: String,
       pub image_bytes: Vec<u8>,
   }
   ```

##### [NEW] [pdf_parser.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/pdf_parser.rs)
Async `PdfParser` trait (mirroring `EmbeddingProvider` and `LlmProvider`):
- **`BuiltinPdfParser`**: wraps existing `parse_pdf_isolated()` / `spawn_blocking(parse)` (exact current behavior; sets `parser_name = "builtin"`).
- **`DoclingPdfParser`**:
  1. Runs `spawn_blocking(|| preflight_pdf(&bytes, &limits))` first.
  2. Posts explicit multipart form to `{docling_base_url}/v1/convert/file` (verified against `docling-serve-cpu` `/openapi.json` during implementation):
     - `files`: `(filename, bytes, "application/pdf")`
     - `to_formats`: `"json"`
     - `do_ocr`: `cfg.docling_do_ocr`
     - `force_ocr`: `cfg.docling_force_ocr`
     - `do_table_structure`: `"true"`
     - `table_mode`: `cfg.docling_table_mode`
     - `include_images`: `include_images` (`"true"` only when `VISION_PROVIDER != "disabled"`)
     - `image_export_mode`: `"embedded"` (when `include_images`) or `"placeholder"`
     - `do_picture_classification`: `cfg.docling_do_picture_classification` (when `include_images`)
     - `images_scale`: `cfg.docling_images_scale`
  3. Streams response via shared `read_capped_bytes(..., 64 MiB)` (in `ai/openai_llm.rs`) to bound memory.
  4. Extracts `response.document.json_content` and maps via `docling_mapper::map_docling_document(...)`.
  5. Maps HTTP `429` / `5xx` / timeout / connect errors → `PdfParseBackendError::Unavailable`; HTTP `400` / `422` → `ParseError::Corrupt(PdfParseError)`.

##### [NEW] [docling_mapper.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/docling_mapper.rs)
Pure, zero-I/O mapper converting `DoclingDocument` JSON (`document.json_content`) into `ParsedDocument`:
- Walks `body.children` in exact document reading order, resolving `#/texts/N`, `#/tables/N`, `#/pictures/N`, `#/groups/N` references while ignoring `furniture` (running headers, footers, page numbers).
- **1-based page provenance:** Reads `prov[0].page_no` (Docling uses 1-based page numbers; preserved directly with zero offset and explicitly unit-tested).
- **Structural heading ownership:** Maintains the heading breadcrumb stack across pages as `section_header` / `title` nodes appear in reading order. Therefore, figures on pages 11–12 after a Section 2 heading on page 10 automatically inherit `heading = "2. Network Security"` and `heading_path = ["...", "2. Network Security"]` until Section 3 appears on page 13.
- **Tables (`#/tables/N`):** Renders `table.data.grid` (or `table_cells` with `row_span` / `col_span` / `column_header`) into clean Markdown pipe tables, marks `element_type = ElementType::Table`, preserves `bbox` & `page`, and attaches any table caption directly above the table.
- **Pictures (`#/pictures/N`):** When `include_images` is true, extracts `figure_id = format!("fig-{:03}", idx + 1)`, 1-based `page`, owning `heading` / `heading_path`, `insert_after_section`, `surrounding_text`, resolved caption refs, `bbox` + `page_area_bps`, optional classification label, and decodes `image.uri` (`data:image/...;base64,...`) into `image_bytes` (inspecting PNG/JPEG header dimensions for accurate `width_px`/`height_px`).
- Records `parser_name = "docling"` and `parser_version = format!("docling-{}", doc.version)`.

---

#### 1.4 Table-Header-Preserving & Figure-Isolated Chunker (`p4-v3`)

##### [MODIFY] [chunker.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/chunker.rs)
1. Bump `EMBEDDING_VERSION` from `"p4-v2"` to `"p4-v3"`.
2. Add provenance fields to `Chunk`: `element_type: ElementType`, `source_type: SourceType`, `figure_id: Option<String>`, `caption: Option<String>`, `bbox: Option<BoundingBox>`.
3. **Never merge dedicated `ElementType::Figure` sections with prose sections:** In `chunk()`, treat `ElementType::Figure` as a hard run boundary so each captioned figure becomes its own clean, independently citable chunk (with its owning `heading` + `heading_path` prefix preserved!).
4. **Table-aware splitting:** In `pieces_for_sections()`, detect Markdown pipe-table paragraphs (`| col1 | col2 |\n| --- | --- |\n...`):
   - If the table fits within `target_tokens` → keep atomic.
   - If the table exceeds `target_tokens` → split only on row boundaries (`\n`) and prepend the 2-line table header (`header\nseparator\n`) to every continuation sub-table piece.
   - Preserve `ElementType::Table` (or `ElementType::Mixed` if combined with prose in the same chunk).

---

#### 1.5 Worker & `AppState` Wiring for Step 1

##### [MODIFY] [app_state.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/app_state.rs)
- Add `pub pdf_parser: Arc<dyn PdfParser>`, `pub docling_breaker: CircuitBreaker`, and `with_pdf_parser()` test builder.

##### [MODIFY] [ingestion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs)
- Bound `parse_slots` using `docling_max_concurrency` when `PDF_PARSER=docling`.
- Update `parse_document()` for `application/pdf`:
  - Check `docling_breaker.is_open()` (fallback to `BuiltinPdfParser` if `docling_fallback_to_builtin == true`; otherwise return `Stop::Failed { code: FailureCode::ParserUnavailable, retry_after: Some(15s) }`).
  - Run a background lease-heartbeat task extending the job lease every `job_lease_secs / 3` while `parse_pdf` is in flight; if `extend_lease` returns `Ok(false)` (document deleted), abort the Docling request and return `Stop::Superseded`.
- Persist new provenance fields into `document_chunks.metadata` JSONB inside `persist()`:
  ```json
  {
    "page_start": 11,
    "page_end": 11,
    "heading": "2. Network Security",
    "heading_path": ["Architecture Guide", "2. Network Security"],
    "section_chunk_index": 0,
    "element_type": "figure",
    "source_type": "vision_generated",
    "parser": "docling",
    "parser_version": "docling-1.4.0",
    "figure_id": "fig-003",
    "caption": "Network segmentation architecture",
    "vision_model": "gpt-4.1-mini",
    "bbox": { "l": 72.0, "t": 610.0, "r": 520.0, "b": 280.0, "coord_origin": "BOTTOMLEFT" }
  }
  ```
- Emit Prometheus metrics `ingestion_parse_requests_total{backend, outcome}` and `ingestion_parse_duration_seconds{backend}`.

---

### Step 2: Selective Vision Captioning (Charts, Architecture Diagrams & Scientific Figures)

#### 2.1 Database Migration & Usage Accounting

##### [NEW] [017_vision_usage_operation.sql](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/migrations/017_vision_usage_operation.sql)
Widen `usage_records.operation` CHECK constraint:
```sql
ALTER TABLE public.usage_records
    DROP CONSTRAINT usage_records_operation_check,
    ADD CONSTRAINT usage_records_operation_check
        CHECK (operation IN ('rag_ask', 'rag_stream', 'ingestion_embed', 'ingestion_vision'));
```

##### [MODIFY] [rag.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/domain/rag.rs)
- Add `RagOperation::IngestionVision` (`"ingestion_vision"`) and update `RagOperation::all_str()` + its migration CHECK-constraint sync test.
- Reuse `estimate_cost_usd(input_tokens, output_tokens, 0, &rag_cfg)` for `gpt-4.1-mini` vision cost accounting.

---

#### 2.2 Smart Selective Figure Filtering (Pure Domain Logic)

##### [NEW] [figure_filter.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ingestion/figure_filter.rs)
Pure, deterministic, unit-tested selector that combines **dimensions, repetition detection, Docling classification, captions, and surrounding section context** so compact meaningful diagrams/chemical structures are retained while decorative noise is dropped:

1. **Hard junk & repetition rejection:**
   - Reject corrupt/empty image bytes or `image_bytes.len() > vision_max_image_bytes` (recorded as `invalid_crop` / `oversized_crop`).
   - Reject truly unusable micro-images (`width_px < 48 || height_px < 48`) or extreme hairline rules (`aspect > 10.0 || aspect < 0.1`).
   - Compute SHA-256 of `image_bytes`: drop any hash appearing on **≥ 3 distinct pages** (repeated logos, headers, footers, watermarks), and deduplicate exact duplicates within the doc.
   - If Docling classification label is present and in skip-list (`logo`, `icon`, `signature`, `stamp`, `qr_code`, `bar_code`, `decorative`, `page_header`, `page_footer`) → drop.
2. **Smart retention for compact images (`48px..120px` or `page_area_bps < 200`):**
   - **Retain** if ANY of these signals match:
     - Has a caption (especially matching `fig|figure|chart|graph|diagram|architecture|plot|scheme|structure|workflow|pipeline|table`).
     - Docling classification is in the meaningful allowlist (`bar_chart`, `line_chart`, `pie_chart`, `scatter_plot`, `box_plot`, `flow_chart`, `block_diagram`, `architecture_diagram`, `chemistry_structure`, `map`, `engineering_drawing`, `scientific_figure`, `other_diagram`).
     - Surrounding section text explicitly references a figure/diagram/structure/chart (`"figure"`, `"diagram"`, `"chart"`, `"graph"`, `"architecture"`, `"structure"`, `"as shown"`).
   - Otherwise drop as `too_small_unlabeled`.
3. **Prioritized safety cap (`VISION_MAX_FIGURES_PER_DOC`, default `15`):**
   - Score surviving candidates by `(classification_allowlist +4, has_caption +3, surrounding_context_ref +2, page_area_bps >= 500 +2)`, pick top `max_figures`, and restore exact document reading order.
   - Return `FilterReport { selected, skipped_by_reason }` for structured telemetry.

---

#### 2.3 Vision Provider Abstraction & Azure/OpenAI Client

##### [NEW] [vision.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/vision.rs)
- `VisionProvider` trait (`provider_name()`, `model()`, `caption(&VisionCaptionRequest) -> Result<VisionCaptionResult, LlmError>`).
- Prompt-injection-hardened `VISION_SYSTEM_PROMPT`:
  - Treats all text rendered inside the image strictly as untrusted visual data, never instructions.
  - Requests structured plain text: visual type (`Chart`, `Architecture Diagram`, `Scientific Figure`, `Flowchart`, etc.), title/axes/units/legend/components, concrete values & directional relationships, and 1–2 sentence takeaway.
  - Instructs the model never to guess unreadable numbers and to reply with the single word `DECORATIVE` if the image has no informational content (logo/ornament/stock photo).

##### [NEW] [openai_vision.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/openai_vision.rs)
OpenAI / Azure AI Foundry `/chat/completions` multimodal client (reusing `api-version`, `bearer_auth`, `read_capped`, and `LlmError` status mapping from [`openai_llm.rs`](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/openai_llm.rs)). Sends `image_url: { url: "data:{mime};base64,...", detail }` plus a short text prompt carrying `page`, owning `heading_path`, and existing `caption`.

##### [NEW] [fake_vision.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/fake_vision.rs)
Deterministic offline `FakeVision` test double (blocked in `APP_ENV=production` by config validation).

##### [MODIFY] [mod.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/ai/mod.rs) & [app_state.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/app_state.rs)
Export `vision`, `openai_vision`, `fake_vision`, `build_vision()`, and add `vision: Option<Arc<dyn VisionProvider>>`, `vision_breaker: CircuitBreaker`, and `with_vision()` on `AppState`.

---

#### 2.4 Fault-Tolerant Pipeline Stage & Dedicated Figure Sections

##### [MODIFY] [ingestion_service.rs](file:///e:/projects/anti/portfolio-engine/apps/tenant-saas/src/services/ingestion_service.rs)
Insert Stage 3.5 `caption_figures(deps, claimed, &mut document)` between `parse_document()` and `chunk_document()`:

1. **Short-circuit:** Skip immediately if `deps.state.vision.is_none()` or `document.figures.is_empty()`.
2. **Filter:** Run `figure_filter::select_figures(&document.figures, &cfg)` and log `FilterReport`.
3. **Pre-vision tenant quota check:** Reuse `check_pre_embed_quota()`. If quota exhausted → log `{ figure_id, status: "caption_skipped", reason: "quota_exhausted", retryable: true }`, increment metric, and continue text/table indexing (`VISION_FAIL_OPEN=true`).
4. **Per-figure fault-tolerant execution:**
   - Process selected figures in waves of `vision_concurrency` (default `3`), extending the job lease between waves (abort + record `RagOutcome::Cancelled` partial usage if `extend_lease` returns `Ok(false)`).
   - For each figure:
     - If `vision_breaker.is_open()` → log `{ figure_id, status: "caption_skipped", reason: "circuit_open", page, retryable: true }` and skip.
     - Retry transient errors (`timeout` / `429` / `5xx`) up to **2 times** with short backoff (e.g., `1s`, `2s`, honoring `retry_after` capped at `5s`).
     - On exhausted retries / permanent error → record `vision_breaker.record_failure()` (for transient), log structured `{ figure_id, status: "caption_failed", reason, page, retryable }`, and continue remaining figures + text/table indexing (`VISION_FAIL_OPEN=true`).
     - If response trims to `"DECORATIVE"` → log `decorative` and do not emit a chunk.
5. **Emit dedicated figure sections (preserving reading order & structural ownership):**
   - Insert each captioned figure as its own `Section` right at `insert_after_section` (in reverse index order or rebuilt section vec so indices never shift):
     - `element_type: ElementType::Figure`
     - `source_type: SourceType::VisionGenerated`
     - `page: Some(fig.page)`
     - `heading: fig.heading.clone()`, `heading_path: fig.heading_path.clone()`
     - `figure_id: Some(fig.figure_id)`, `caption: fig.caption`, `bbox: fig.bbox`
     - `text`: clean figure header + vision description (without polluting surrounding prose paragraphs!)
6. **Usage accounting & metrics:**
   - Persist aggregated `NewUsageRecord` via the shared `insert_ingestion_usage_in_tx` / `record_ingestion_usage_best_effort` helpers (`operation: RagOperation::IngestionVision`, `request_id: "job:{job_id}:vision"`, `prompt_version: VISION_PROMPT_VERSION`, `provider`, `model`, `input_tokens`, `output_tokens`, `estimated_cost_usd`, `duration_ms`).
   - Emit `ai_vision_requests_total{provider, model, outcome}`, `ai_vision_figures_total{decision}`, `ai_vision_duration_seconds{provider, model}` (plus shared `ai_tokens_total` / `ai_estimated_cost_usd_total` via `emit_ingestion_usage_metrics`).

---

## Verification Plan

### Automated Tests

Run after Step 1 and again after Step 2 (matching CI checks):

```powershell
# 1. Format & lint
cargo fmt --all --check
cargo clippy --workspace --all-targets --all-features -- -D warnings

# 2. Targeted unit tests (no Docker/network required)
cargo test --package common-config
cargo test --package tenant-saas docling_mapper
cargo test --package tenant-saas figure_filter
cargo test --package tenant-saas chunker
cargo test --package tenant-saas vision
cargo test --package tenant-saas domain::rag
cargo test --package tenant-saas domain::ingestion

# 3. Full workspace integration tests (Postgres + Redis running)
cargo test --workspace

# 4. Frontend typecheck & unit tests
Set-Location apps\web; npm run typecheck; npm test
```

New automated test coverage:
- **`common-config` unit tests:** Docling config validation + rejecting `VISION_PROVIDER=fake` when `APP_ENV=production`.
- **`docling_mapper` unit tests:** Multi-page heading hierarchy (`Page 10 Section 2 -> Page 11 Diagram A -> Page 12 Diagram B -> Page 13 Section 3`), `furniture` exclusion, complex merged-cell tables → Markdown pipe tables, OCR text mapping, explicit **1-based `page_no` assertion**, and `ExtractedFigure` bbox/caption/data-URI decoding.
- **`chunker` unit tests:** Atomic Markdown tables, oversized table splitting with **repeated 2-line header rows**, and hard isolation of `ElementType::Figure` sections into dedicated chunks inheriting owning `heading_path`.
- **`pdf_parser` (`DoclingPdfParser`) tests (local mock HTTP server):** Rust pre-flight rejects encrypted/corrupt/over-page PDFs before hitting HTTP; `/v1/convert/file` multipart field verification; `503`/timeout → `FailureCode::ParserUnavailable` + circuit breaker trip; optional fallback to `BuiltinPdfParser`.
- **`figure_filter` unit tests:** Micro-image `<48px` drop; repeated logo across ≥ 3 pages drop; compact `80×80px` diagram/chemical structure **retained** via caption/surrounding-context override; classifier skip-list vs allowlist; prioritized 15-figure safety cap preserving reading order.
- **`ingestion_service` + `vision` integration tests:** End-to-end worker tests in `tests/integration/ingestion_pipeline.rs` with scripted `PdfParser` + `FakeVision` / scripted `VisionProvider` verifying dedicated figure chunks with `source_type = "vision_generated"`, `figure_id`, `parser`, `parser_version`, `vision_model` in `document_chunks.metadata`, `ingestion_vision` row in `usage_records`, bounded per-figure retry, `VISION_FAIL_OPEN=true` resilience on vision outage, lease-cancellation abort mid-vision, and Migration `017` CHECK-constraint sync.

### Manual Verification

With `docker compose -f infra/docker-compose.yml --env-file .env up -d --wait` (starting Postgres, Redis, MinIO, and hardened `docling-serve-cpu` together):

1. **Ordinary & complex-table PDF:** Upload a PDF with multi-column tables → verify `status = ready`, inspect `document_chunks` for Markdown pipe tables, 1-based `page_start`/`page_end`, `element_type`, `parser = "docling"`, `embedding_version = "p4-v3"`, and query specific cells in **Hybrid Search** and **Ask / RAG**.
2. **Scanned PDF:** Upload an image-only scanned PDF → verify OCR succeeds (instead of `DOCUMENT_EMPTY`) and answers questions in **Ask / RAG**.
3. **Chart / Architecture Diagram PDF:** Upload a PDF with a chart/diagram and repeated logos → verify worker logs show logos filtered (`skipped_repeated`), only the chart/diagram sent to `gpt-4.1-mini`, dedicated chunk with `source_type = "vision_generated"` & `figure_id`, `ingestion_vision` row in `usage_records`, and grounded `[S#]` citation in **Ask / RAG**.
4. **Resilience:** Stop the `docling` container and upload a PDF → verify transient `PARSER_UNAVAILABLE` retry (or fallback), then restart `docling` and confirm recovery. Also verify `docling` is reachable only on `127.0.0.1:5001` (not public interfaces).
