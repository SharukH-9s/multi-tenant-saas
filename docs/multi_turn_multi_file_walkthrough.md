# Multi-Turn Memory + Multi-Document RAG: Complete Real-Life Walkthrough

This walkthrough traces a realistic multi-turn, multi-PDF workspace chat in Portfolio Engine from **Turn 1** through **Turn 6**, showing exactly how database queries, `select_balanced_fused`, `CoreBPE` token accounting, `RAG_REWRITE_MAX_TOKENS`, `RAG_HISTORY_MAX_TOKENS`, `RAG_MIN_RECENT_MESSAGES`, and `RAG_SUMMARY_MAX_TOKENS` work together.

---

## 1. Workspace Setup & Configuration

Suppose a workspace contains **3 uploaded & indexed PDFs**:
1. **`Vendor_Proposal_2026.pdf` (`Doc A`)** — 40 pages (pricing tables, VAT terms, payment milestones, standard SLA).
2. **`Contract_Addendum_Contractors.pdf` (`Doc B`)** — 6 pages (contractor rates, onboarding rules, contractor SLA, optional support).
3. **`Employee_Handbook.pdf` (`Doc C`)** — 20 pages (annual leave, sick leave, expense policy).

Relevant configuration defaults (`crates/common-config/src/lib.rs`, `.env.example`):

| Variable | Default | Purpose |
|---|---:|---|
| `SEARCH_VECTOR_CANDIDATES` | `30` | Top vector-branch `(chunk_id, document_id)` pairs fetched per search |
| `SEARCH_LEXICAL_CANDIDATES` | `30` | Top lexical-branch `(chunk_id, document_id)` pairs fetched per search |
| `RAG_DEFAULT_TOP_K` | `8` | Final number of chunks hydrated & passed to context assembly |
| `RAG_MAX_CONTEXT_TOKENS` | `3000` | Token budget reserved **exclusively** for freshly retrieved `<sources>` |
| `RAG_HISTORY_MAX_TOKENS` | `3000` | Separate `CoreBPE` token budget for `<conversation_summary>` + `<conversation_history>` |
| `RAG_MIN_RECENT_MESSAGES` | `6` | Minimum newest messages always retained verbatim (3 full user+assistant pairs) |
| `RAG_REWRITE_MAX_TOKENS` | `150` | `max_output_tokens` cap for follow-up query condensation (`rag_rewrite`) |
| `RAG_SUMMARY_MAX_TOKENS` | `500` | `max_output_tokens` cap for cumulative structured summarization (`rag_summarize`) |

---

## 2. Step-by-Step Walkthrough

### Turn 1 — Initial Question (Unfiltered Workspace Search)

**User action:** Leaves `DocumentFilterPicker` empty (searching all 3 files) and submits:
> *"Compare the contractor SLA response time with the standard vendor proposal SLA."*

1. **Conversation Auto-Creation (`AskPage.tsx`):**
   - No `?c=<id>` is active in the URL.
   - Calls `POST /api/v1/tenants/{tenant_id}/conversations` with `{ title: "Compare the contractor SLA response time with the standard vendor proposal SLA." }`.
   - Sets `?c=<conv_id>` in the URL and calls `POST /api/v1/tenants/{tenant_id}/rag/ask/stream` with `{ question, top_k: 8, conversation_id }`.
2. **Load Bounded Memory (`conversation_service::load_memory_snapshot`):**
   - Short read transaction (`begin_tenant_tx`, dual RLS on `tenant_id` + `user_id`) fetches the new conversation (`summary = None`, `summary_up_to_seq = 0`, `messages = []`) and commits immediately.
   - Memory is empty.
3. **Follow-Up Query Condensation (`condense_followup_query`):**
   - **Skipped** because `memory.is_empty()` is `true` (**0 extra LLM calls**; `RAG_REWRITE_MAX_TOKENS` is not used on Turn 1).
4. **Hybrid Search & Unfiltered Balanced Selection (`search_service` → `search_repo` → `select_balanced_fused`):**
   - Embeds the question once (outside any DB transaction).
   - Inside one short read transaction:
     - `vector_candidates`: HNSW index scan fetches up to **30** `(chunk_id, document_id)` UUID pairs.
     - `lexical_candidates_parsed`: GIN index helper fetches up to **30** `(chunk_id, document_id)` UUID pairs.
     - `rrf_all` merges both lists by `1 / (60 + rank)` in Rust (~microseconds).
   - Suppose the dense 40-page **Doc A** holds RRF ranks `1..=6` and **Doc B** holds ranks `7..=9`.
   - Because `document_ids` is `None` (**unfiltered mode**) and `2+` distinct documents appear in the RRF pool, `select_balanced_fused` applies a **soft per-document cap of `ceil(8 / 2) = 4`**:
     - **Pass 1:** Admits Doc A's top 4 chunks + Doc B's 3 chunks = 7 chunks.
     - **Pass 2 (backfill):** 1 slot remains (`8 - 7 = 1`), so it backfills Doc A's rank-5 chunk.
   - **Hydration (`hydrate_parsed`):** PostgreSQL reads full text + metadata **only for those 8 winning `chunk_id`s** (`WHERE id = ANY(...)`), then commits and releases the connection.
5. **Context Packing & Streaming (`rag_service::ask_stream`):**
   - `assemble_context` packs the 8 chunks under `RAG_MAX_CONTEXT_TOKENS = 3000`.
   - Emits `message_start` (metadata-only source preview), streams `token` deltas, emits verified `citation` frames (`[S1]` from Doc A, `[S5]` from Doc B), `usage`, and `message_end(stop)`.
6. **Persist Turn (`conversation_service::persist_turn_and_maybe_summarize`):**
   - Counts exact `CoreBPE` tokens for the user question and assistant answer.
   - Short write transaction locks the conversation row `FOR UPDATE`, increments `next_seq` to `2`, and inserts:
     - `seq = 1`, `role = 'user'`, `token_count = 14`
     - `seq = 2`, `role = 'assistant'`, `token_count = 180`, `citations = [...]`
   - Total unsummarized messages = `2`, `evicted_messages = []` → no summarization runs.

**LLM calls on Turn 1:** **1** (`rag_stream`).

---

### Turn 2 — Pronoun Follow-Up + Multi-Document Filter

**User action:** Picks **Doc A + Doc B** in `DocumentFilterPicker` (`document_ids = [Doc A, Doc B]`) and asks:
> *"What about their pricing and optional add-ons?"*

1. **Load Memory (`load_memory_snapshot`):**
   - Loads `summary = None`, `summary_up_to_seq = 0`, and `seq > 0` (`seq 1..=2`, ~210 tokens total including `<turn>` XML overhead).
   - Both messages fit easily inside `RAG_HISTORY_MAX_TOKENS = 3000`.
2. **Follow-Up Rewrite (`RAG_REWRITE_MAX_TOKENS = 150` fires):**
   - Memory is non-empty, so `enforce_ai_quota` checks monthly quota first, then `condense_followup_query` calls the LLM (no DB connection held) with:
     - `<conversation_history>` (`seq 1..=2`)
     - `<follow_up_question>` (*"What about their pricing and optional add-ons?"*)
     - `max_output_tokens = 150` (`RAG_REWRITE_MAX_TOKENS`)
   - LLM returns a standalone search query (~12 tokens):
     > *"Pricing and optional add-ons in vendor proposal and contractor addendum"*
   - Usage is logged in `usage_records` under `operation = 'rag_rewrite'`. (If the LLM times out or fails, it fails open to the raw question.)
3. **Multi-File Balanced Retrieval (`select_balanced_fused` with 2+ selected PDFs):**
   - Hybrid search embeds the **rewritten query** and fetches `30` vector + `30` lexical `(chunk_id, document_id)` pairs filtered by `document_id = ANY([Doc A, Doc B])`.
   - Because `document_ids.len() >= 2`, `select_balanced_fused` uses **full round-robin interleaving** ordered by each document's best RRF rank:
     `[DocA_1, DocB_1, DocA_2, DocB_2, DocA_3, DocB_3, DocA_4, DocB_4]`
   - Why interleaving matters: `assemble_context` packs chunks sequentially up to `RAG_MAX_CONTEXT_TOKENS = 3000`. Even if Doc A has dense multi-table chunks that consume the 3,000-token budget before slot 8, Doc B already received slots 2, 4, 6.
4. **Memory-Aware Prompt & Streaming (`build_prompts_with_memory`):**
   - Prepends `<conversation_history>` (`seq 1..=2`) before `<sources>` and `<question>`.
   - System Rule 6 enforces **grounding priority**: `<conversation_history>` resolves *"their"* and preserves continuity, while `<sources>` is the **sole authoritative basis** for numbers, prices, and `[S#]` citations.
5. **Persist Turn:**
   - Appends `seq = 3` (user) and `seq = 4` (assistant).
   - Total messages = `4` (`<= RAG_MIN_RECENT_MESSAGES = 6`) → `evicted_messages = []`.

**LLM calls on Turn 2:** **2** (`rag_rewrite` ≤150 tokens + `rag_stream`).

---

### Turns 3–5 — Deepening Conversation Until Budget Overflow

The user asks 3 more detailed questions (payment schedules, VAT applicability, termination penalties), receiving rich answers (~650 tokens per Q&A pair):
- **After Turn 3:** `6` messages (`seq 1..=6`, ~1,950 tokens) → fits in `3000`.
- **After Turn 4:** `8` messages (`seq 1..=8`, ~2,600 tokens) → `RAG_MIN_RECENT_MESSAGES=6` plus `seq 1..=2` still fit inside `3000`.
- **Turn 5:** User asks: *"Apply the 5% VAT rule to the optional add-ons we listed earlier."*
  - During Turn 5 retrieval/generation, `seq 1..=8` (~2,600 tokens) all fit in `3000`.
  - `rag_rewrite` uses `seq 1..=8` to expand *"optional add-ons we listed earlier"* into a standalone search query.
  - Turn 5 finishes streaming, sends `message_end(stop)`, and appends `seq = 9` and `seq = 10` (~750 more tokens → **~3,350 total history tokens across 10 messages**).

---

### Right After Turn 5 — Sliding-Window Eviction & Cumulative Summarization

Inside `persist_turn_and_maybe_summarize` (running *after* `message_end` was sent to the client):

1. **Post-Turn Memory Assembly (0 extra DB reads):**
   - Re-runs `assemble_conversation_memory` over `seq 1..=10` (~3,350 tokens) against `RAG_HISTORY_MAX_TOKENS = 3000` and `RAG_MIN_RECENT_MESSAGES = 6`:
     - Walks newest-first: keeps **`seq 5..=10`** (~2,150 tokens, satisfying the minimum `6` verbatim messages).
     - Checks `seq = 4` (~550 tokens): `2,150 + 550 = 2,700 <= 3,000` → keeps `seq 4`.
     - Checks `seq = 3` (~380 tokens): `2,700 + 380 = 3,080 > 3,000` → **stops!**
     - **Evicted unsummarized messages:** `seq 1, 2, 3` (`3` messages `>= 2` threshold).
2. **Cumulative Structured Summarization (`RAG_SUMMARY_MAX_TOKENS = 500` fires):**
   - Calls `build_summary_prompts(previous_summary: None, newly_evicted: [seq 1, 2, 3], max_tokens: 500)`.
   - LLM (`rag_summarize`, capped at `500` output tokens) produces the 6-section summary:
     1. *Entities & Documents Referenced:* `Vendor_Proposal_2026.pdf`, `Contract_Addendum_Contractors.pdf`
     2. *User Requirements & Constraints:* Comparing standard vendor vs. contractor SLA and pricing
     3. *Decisions & Conclusions Made:* SLA differences and optional add-on catalog identified
     4. *Key Numerical Details & Dates:* Exact verbatim SLA hours and base/add-on figures
     5. *Unresolved Questions:* None
     6. *Earlier Topics & References:* Initial SLA comparison (Turns 1–2)
   - Records `rag_summarize` usage in `usage_records`.
   - Applies an **optimistic CAS update** in a short write transaction:
     ```sql
     UPDATE public.conversations
        SET summary = $new_summary,
            summary_up_to_seq = 3
      WHERE id = $conv_id
        AND tenant_id = $tenant_id
        AND user_id = $user_id
        AND summary_up_to_seq = 0;
     ```
   - `AskPage` invalidates the conversation query and renders the **"Long-chat memory active"** badge.

**LLM calls on Turn 5:** **3** (`rag_rewrite` ≤150 tokens + `rag_stream` + periodic `rag_summarize` ≤500 tokens).

---

### Turn 6 — Long Chat With Bounded Memory & Full Source Budget

**User asks:** *"Remind me of the SLA numbers from the beginning, and do they conflict with the termination clause?"*

1. **Load Memory (`load_memory_snapshot`):**
   - DB loads `conv.summary` (covering `seq 1..=3`), `summary_up_to_seq = 3`, and **only messages with `seq > 3`** (`seq 4..=10`). Old messages `1..=3` are never loaded into prompts again.
   - `assemble_conversation_memory` reserves `<conversation_summary>` first (say `310` tokens), leaving `verbatim_budget = 3000 - 310 = 2690` tokens, which fits `seq 4..=10` (or the newest ≥6 messages).
   - Meanwhile, **`RAG_MAX_CONTEXT_TOKENS = 3000` remains 100% untouched** for retrieved document `<sources>`.
2. **Rewrite (`RAG_REWRITE_MAX_TOKENS = 150`):**
   - Because `<conversation_summary>` is included in `build_rewrite_prompts`, `rag_rewrite` sees the Turn 1 SLA context and rewrites the follow-up into a standalone query targeting both SLA numbers and termination clauses.
3. **Retrieve & Answer:**
   - Balanced multi-file retrieval pulls fresh SLA + termination chunks from `Doc A` and `Doc B`, cites `[S#]` strictly from `<sources>`, and saves `seq 11..=12`.
4. **Next Cumulative Fold:**
   - After Turn 6 (or Turn 7 once ≥2 more messages age out past the `3000`-token window), `rag_summarize` receives `<previous_summary>` (covering `seq 1..=3`) + `<newly_evicted_messages>` (e.g., `seq 4..=5`) and merges them cumulatively — never losing Turn 1 facts — advancing `summary_up_to_seq` from `3` → `5`.

---

## 3. Edge Cases & Safety Guarantees

- **Cancelled or mid-stream error turns:** Never saved to `conversation_messages` and never folded into `summary`, preventing broken half-answers from poisoning future turns.
- **Concurrent requests on the same conversation:** `append_turn` locks the conversation row `FOR UPDATE` for monotonic `seq`, and `update_summary_if_cursor_matches` uses `WHERE summary_up_to_seq = expected_seq` so two turns can never overwrite or rewind the summary.
- **Fail-open auxiliary calls:** If `rag_rewrite` fails, retrieval uses the raw question; if `rag_summarize` fails, the previous `summary` and `summary_up_to_seq` remain intact.
- **Dual isolation (PostgreSQL RLS + SQL predicates):** Both `conversations` and `conversation_messages` enforce `tenant_id = app_tenant_id() AND user_id = app_user_id()`, so another user in the **same** workspace gets `404 Not Found`.
