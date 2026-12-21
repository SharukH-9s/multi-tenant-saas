# RAG Future Improvements (P2 Backlog)

> **Status:** Deferred (not required after P1)  
> **Baseline:** `EMBEDDING_VERSION = "p4-v2"` | `PROMPT_VERSION = "rag-v2"`  
> **Reference evaluation:** [rag_evaluation_questions_1_30_post_p1.md](../benchmarks/rag_evaluation_questions_1_30_post_p1.md)

After P1 (section-preserving chunking, hierarchical `heading_path` metadata, `[S1]` collision-free source IDs, and `rag-v2` claim-level prompting), the Q1–Q30 evaluation achieved **100% citation mapping**, **100% citation precision (43/43)**, **0 dropped citations**, **100% Recall@8**, and **90.7% Recall@5** while lowering latency by 9.0% and cost by 39.5%.

The items below are recorded for future iterations as tenant corpora scale from single documents to large multi-document knowledge bases.

---

## 1. Stage-2 Cross-Encoder Reranker

### Why it is not needed today — and when to enable it
Currently, [search_service.rs](../../apps/tenant-saas/src/services/search_service.rs) fuses up to 30 `pgvector` HNSW candidates and 30 PostgreSQL GIN lexical candidates via Reciprocal Rank Fusion ([domain/search.rs](../../apps/tenant-saas/src/domain/search.rs)) and hands the top `top_k = 8` chunks directly to the LLM.

In the post-P1 evaluation (20 chunks total), 39/43 cited sources ranked in the top 4, while 4 lexical-gap matches landed at ranks 6–7 (e.g., `"workplace attire"` → `5. Dress and Client Interaction` at `[S7]`; `"lost laptop"` / `"wrong recipient"` → `11. Incident Reporting` at `[S6]`). On a small corpus, rank 6–7 still fits inside `top_k = 8`. On a large multi-document corpus (hundreds of documents / thousands of chunks), similar lexical-gap hits can be pushed past rank 8 and dropped before generation.

**Trigger criteria:** Implement when multi-document evaluation shows `Retrieval Recall@5 < 90%` or direct policy chunks begin missing `top_k = 8`.

### How it works
```text
All tenant chunks
   │  Stage 1: Hybrid Retrieval (pgvector HNSW + Postgres GIN + RRF)  [~5–20 ms, in short DB tx]
   ▼
Top 20–30 hydrated candidates (DB tx committed & connection released)
   │  Stage 2: Cross-Encoder Reranker scoring (question, chunk_text)  [~50–200 ms, no DB tx]
   ▼
Top 5–8 highest-scoring chunks → assemble_context() → LLM
```

Unlike bi-encoder embeddings (which encode query and chunk independently) and lexical search (which relies on term overlap), a cross-encoder scores `(query, chunk_text)` jointly with full token-level attention, sharply lifting synonymous or indirect matches into the top 5 and often allowing a smaller `top_k` to be sent to the LLM.

### Planned integration in `portfolio-engine`
- **Provider abstraction:** Add a `Reranker` trait under `apps/tenant-saas/src/ai/` mirroring `Embedder` and `LlmProvider`, with a `NoopReranker` / `FakeReranker` for offline tests and an HTTP or ONNX implementation (e.g., Cohere Rerank, Voyage Rerank, Jina Rerank, or self-hosted `bge-reranker`).
- **Micro-scoped transaction boundary:** Invoke the reranker inside [rag_service.rs](../../apps/tenant-saas/src/services/rag_service.rs) (`retrieve_and_assemble`) **after** `search_service::search_with_options` commits its transaction and returns `rerank_candidates` (e.g., 25) hydrated chunks, and **before** `assemble_context()` truncates to `query.top_k`. Zero DB connections are held during reranker I/O.
- **Resilience & safety:**
  - Strict timeout (`RERANK_TIMEOUT_MS`, e.g., `500 ms`) + circuit breaker; **fail open** to existing RRF ordering on timeout or provider error so search/RAG availability never degrades.
  - Never log raw question text or chunk contents.
  - Expose `ai_rerank_requests_total{provider,outcome}` and `ai_rerank_duration_seconds` Prometheus metrics.
- **Configuration (`RagConfig` / `SearchConfig`):**
  - `RERANK_PROVIDER=none` (default off)
  - `RERANK_CANDIDATES=25`
  - `RERANK_TIMEOUT_MS=500`
  - `RERANK_API_KEY` / `RERANK_BASE_URL` / `RERANK_MODEL`

---

## 2. Optional Claim-Level Semantic Verifier

**Trigger criteria:** Only enable if unsupported claim rate exceeds `2%` on production/multi-document evaluations despite `rag-v2` prompting.

- Config-gated (`RAG_VERIFY_CLAIMS=false` by default).
- Evaluates `(claim, cited_source_texts)` outside any DB transaction, classifying each claim as `explicit | inferred | unsupported | contradicted`.
- For SSE (`ask_stream`), emit as a post-stream event rather than buffering tokens so TTFT stays unaffected.
- Must be benchmarked on a labeled ground-truth set tracking both **false rejection rate** (target ≤ 5%) and **false acceptance rate** (target ≤ 2%) before enabling by default.

---

## 3. `p4-v1` → `p4-v2` Re-Ingestion Backfill CLI

Legacy `"p4-v1"` chunks continue to work safely (hydrating `heading_path: []` and falling back to `heading` in `<source section="...">`), but existing documents uploaded before P1 will not gain section-preserving chunk boundaries until re-ingested.

- Add an operator CLI (or admin batch job) that queries live documents with `embedding_version <> 'p4-v2'` and enqueues standard `ingestion_jobs` through the existing outbox pipeline so tenants migrate incrementally without downtime.

---

## 4. Distinguish LLM Content-Filter Blocks from Provider Outages

> **Source:** Category 3 real-world E2E testing ([03-search-and-rag-quality.md](../benchmarks/real-e2e-reports/03-search-and-rag-quality.md#L320-L323))

- **Relevant files:** [openai_llm.rs](../../apps/tenant-saas/src/ai/openai_llm.rs), [common-errors/src/lib.rs](../../crates/common-errors/src/lib.rs)
- **Current behavior:** When an upstream provider (such as Azure AI Foundry Prompt Shield) blocks a prompt or retrieved document containing prompt-injection / policy-violating text with `HTTP 400`, `openai_llm.rs` maps it to the generic `503 SERVICE_UNAVAILABLE` error.
- **Planned integration:** Inspect the upstream `400` error payload/code in `openai_llm.rs` — when it indicates `content_filter` or `ResponsibleAIPolicyViolation`, map it to a dedicated safe client error (e.g., `422 CONTENT_FILTERED`: `"The AI provider refused this request due to unsafe content in the prompt or retrieved documents"`) without leaking upstream response bodies. This lets clients distinguish content-safety blocks from provider outages and avoid pointless retries (and avoids tripping the LLM availability circuit breaker on content-policy blocks).

---

## 5. Carry Plain-Text (`.txt`) Document Title/Banner Context into Sections

> **Source:** Category 3 real-world E2E testing ([03-search-and-rag-quality.md](../benchmarks/real-e2e-reports/03-search-and-rag-quality.md#L324-L326))

- **Relevant files:** [parser.rs](../../apps/tenant-saas/src/ingestion/parser.rs), [chunker.rs](../../apps/tenant-saas/src/ingestion/chunker.rs)
- **Current behavior:** Unlike Markdown (where a top-level `# Title` automatically folds into the `heading_path` of child sections), plain `.txt` files that open with a short unheaded title banner (e.g., `NORTHSTAR RELEASE NOTES — VERSION 4.8.2` followed by `===` and `1. Highlights`) emit the banner as an unheaded `chunk 0`, so subsequent section chunks do not inherit the document/version context.
- **Planned integration:** In `parser.rs` (`parse_text` / `split_plain_sections`), detect a short leading unheaded title banner at the top of plain `.txt` documents and fold it into the root of `heading_path` (mirroring Markdown `# Title`), or prepend the document title during chunking so every section chunk inherits the document and version context.
