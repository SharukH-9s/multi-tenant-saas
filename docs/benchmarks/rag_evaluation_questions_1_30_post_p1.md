# RAG Evaluation Report (Post-P1) — IT Company Rule Book

> **Pipeline versions:** `EMBEDDING_VERSION = "p4-v2"` | `PROMPT_VERSION = "rag-v2"`  
> **Retrieval mode:** Hybrid (`top_k = 8`, `text-embedding-3-small` + PostgreSQL GIN 2-stage ranked-OR, RRF `k = 60`)  
> **Generation model:** `gpt-4.1-mini` (`temperature = 0.1`)  
> **Document:** *IT Company Rule Book — Northstar Digital Solutions* (`chunk_count = 20`, ingested in `3107 ms`)  
> **Baseline report:** [rag_evaluation_questions_1_30_and_citation_analysis.md](rag_evaluation_questions_1_30_and_citation_analysis.md)

---

## 1. Before vs. After Executive Comparison

| Metric | Baseline (`p4-v1` / `rag-v1`) | Post-P1 (`p4-v2` / `rag-v2`) | Delta | Target (Baseline §9) |
|---|---:|---:|---:|---:|
| Chunks indexed | 5 (multi-section, ~500 tok) | **20** (1 intro + 19 sections) | 1:1 section isolation | — |
| Avg latency (Q1–Q30) | 2.168 s | **1.972 s** | **-9.0%** | — |
| Total cost (Q1–Q30) | $0.037356 | **$0.022596** | **-39.5%** | — |
| Avg cost / question | $0.001245 | **$0.000753** | **-39.5%** | — |
| Verified citations emitted | — | **43** (`rag_citations_verified_total`) | — | — |
| Dropped / filtered citations | 2 (`[11]` Q21, `[15]` Q27) | **0** (`rag_citations_dropped_total`) | **-100%** | ≤ 5% false rej |
| Uncited answers | 0 | **0** (`rag_uncited_answers_total`) | 0% | — |
| Citation mapping accuracy | ~20% exact section heading | **100%** (43 / 43) | **+80 pts** | **100%** (Pass) |
| Citation precision | Mixed (spurious Sec 3/7/11) | **100%** (43 / 43 directly relevant) | — | **≥ 95%** (Pass) |
| Retrieval Recall@8 / Recall@5 | — | **100%** @8 / **90.7%** @5 (39/43) | — | **≥ 90% @5** (Pass) |

### Batch Performance Breakdown

| Batch | Baseline Latency | Post-P1 Latency | Baseline Total Cost | Post-P1 Total Cost | Post-P1 Avg Cost/Q | Avg In / Out Tokens |
|---|---:|---:|---:|---:|---:|---:|
| Q1–Q10 | 1.859 s | **1.800 s** | $0.011939 | **$0.006790** | $0.000679 | 1,547 / 38 |
| Q11–Q20 | 2.013 s | **1.687 s** | $0.012097 | **$0.007030** | $0.000703 | 1,533 / 56 |
| Q21–Q30 | 2.630 s | **2.430 s** | $0.013320 | **$0.008777** | $0.000878 | 1,598 / 149 |
| **Q1–Q30** | **2.168 s** | **1.972 s** | **$0.037356** | **$0.022596** | **$0.000753** | **1,559 / 81** |

---

## 2. Complete Q1–Q30 Citation Alignment Verification

| Q | Latency | Cost | Verified Citations (`source_id`, `chunk_index`, `heading`) | vs. Baseline |
|---|---:|---:|---|---|
| **Q01** | 2929 ms | $0.000707 | `[S1]` chunk 1 — `1. Purpose and Scope` | Exact section (was broad chunk 0) |
| **Q02** | 1549 ms | $0.000671 | `[S2]` chunk 0 — `Employee Policies, Workplace Standards & Operating Guidelines` | Exact metadata header section |
| **Q03** | 1674 ms | $0.000655 | `[S1]` chunk 3 — `3. Working Hours, Attendance and Leave` | Exact section (was chunk 0) |
| **Q04** | 1757 ms | $0.000645 | `[S1]` chunk 3 — `3. Working Hours, Attendance and Leave` | Exact section (was chunk 0) |
| **Q05** | 2101 ms | $0.000645 | `[S7]` chunk 5 — `5. Dress and Client Interaction` | **Fixed** (was Sec 3) |
| **Q06** | 1557 ms | $0.000656 | `[S1]` chunk 4 — `4. Workplace and Remote-Work Etiquette` | **Fixed** (was Sec 3) |
| **Q07** | 1710 ms | $0.000738 | `[S1]` chunk 7 — `7. Passwords and Account Security` | **Fixed** (dropped spurious Sec 3) |
| **Q08** | 1184 ms | $0.000680 | `[S1]` chunk 6 — `6. Acceptable Use of Company Technology` | **Fixed** (was Sec 3) |
| **Q09** | 1711 ms | $0.000687 | `[S1]` chunk 6 — `6. Acceptable Use of Company Technology` | **Fixed** (was Sec 3) |
| **Q10** | 1823 ms | $0.000705 | `[S1]` chunk 6 (`6. Acceptable Use…`), `[S2]` chunk 11 (`11. Incident Reporting`) | **Fixed** (both direct sections; dropped indirect Sec 7) |
| **Q11** | 2172 ms | $0.000721 | `[S1]` chunk 6 (`6. Acceptable Use…`), `[S3]` chunk 15 (`15. Company Property…`) | **Fixed** (was Sec 3) |
| **Q12** | 1482 ms | $0.000699 | `[S1]` chunk 9 — `9. Software Development and Code Management` | **Fixed** (was Sec 7) |
| **Q13** | 1487 ms | $0.000711 | `[S1]` chunk 9 — `9. Software Development and Code Management` | **Fixed** (was Sec 7) |
| **Q14** | 1945 ms | $0.000701 | `[S1]` chunk 10 — `10. Artificial Intelligence and External Tools` | **Fixed** (was Sec 7) |
| **Q15** | 1656 ms | $0.000679 | `[S1]` chunk 12 — `12. Tasks, Deadlines and Quality Standards` | **Fixed** (was Sec 11) |
| **Q16** | 1687 ms | $0.000672 | `[S1]` chunk 13 — `13. Communication and Meetings` | **Fixed** (was Sec 11) |
| **Q17** | 2158 ms | $0.000779 | `[S1]` chunk 4 — `4. Workplace and Remote-Work Etiquette` | **Fixed** (was Sec 3) |
| **Q18** | 1234 ms | $0.000705 | `[S1]` chunk 7 — `7. Passwords and Account Security` | **Fixed** (dropped spurious Sec 3) |
| **Q19** | 1689 ms | $0.000739 | `[S3]` chunk 11 — `11. Incident Reporting` | **Fixed** (direct Sec 11 only; dropped indirect Sec 7) |
| **Q20** | 1361 ms | $0.000623 | `[S1]` chunk 9 — `9. Software Development and Code Management` | **Fixed** (was Sec 7) |
| **Q21** | 3087 ms | $0.000976 | `[S1]` chunk 6 (`6. Acceptable Use…`), `[S6]` chunk 11 (`11. Incident Reporting`), `[S3]` chunk 8 (`8. Confidentiality…`) | **Fixed** (`[11]` drop eliminated; claim-level `[S1]`/`[S3]`/`[S6]`) |
| **Q22** | 3789 ms | $0.001205 | `[S1]` chunk 10 (`10. AI…`), `[S2]` chunk 9 (`9. Software Dev…`), `[S4]` chunk 8 (`8. Confidentiality…`) | **Fixed** (all 3 policy sections cited separately) |
| **Q23** | 2072 ms | $0.000772 | `[S1]` chunk 12 — `12. Tasks, Deadlines and Quality Standards` | **Fixed** (was Sec 11) |
| **Q24** | 2203 ms | $0.000775 | `[S1]` chunk 4 (`4. Workplace & Remote…`), `[S2]` chunk 8 (`8. Confidentiality…`) | **Fixed** (focused café precautions; removed unrelated general rules) |
| **Q25** | 2283 ms | $0.000860 | `[S1]` chunk 9 — `9. Software Development and Code Management` | **Fixed** (was Sec 7) |
| **Q26** | 1394 ms | $0.000687 | `[S1]` chunk 7 — `7. Passwords and Account Security` | **Fixed** (dropped spurious Sec 3) |
| **Q27** | 2131 ms | $0.000912 | `[S2]` chunk 15 (`15. Company Property…`), `[S1]` chunk 8 (`8. Confidentiality…`), `[S7]` chunk 7 (`7. Passwords…`) | **Fixed** (`[15]` drop eliminated; explicitly notes system-access offboarding isn't specified) |
| **Q28** | 3100 ms | $0.001031 | `[S1]` chunk 3 (`3. Working Hours…`), `[S2]` chunk 18 (`18. Policy Violations…`), `[S4]` chunk 2 (`2. Professional Conduct`) | **Fixed** (Sec 18 instead of Sec 16 + Sec 2 dishonesty rule) |
| **Q29** | 2178 ms | $0.000783 | `[S1]` chunk 16 — `16. Conflicts of Interest and Outside Work` | Exact section |
| **Q30** | 2063 ms | $0.000774 | `[S6]` chunk 11 (`11. Incident Reporting`), `[S1]` chunk 8 (`8. Confidentiality…`), `[S2]` chunk 18 (`18. Policy Violations…`) | **Fixed** (direct Sec 11 cited; was Sec 7) |

---

## 3. Qualitative Highlights on Previously Flagged Questions

- **Q21 (Lost laptop):** Claim-level citations now map each bullet to its exact policy (`[S6]` Incident Reporting, `[S1]` Acceptable Use, `[S3]` Confidentiality) with zero dropped citations.
- **Q22 (External AI debugging):** All three policies (`10. AI`, `9. Software Development`, `8. Confidentiality`) are now cleanly separated and individually cited (`[S1, S2, S4]`) instead of collapsed under a single `7. Passwords` chunk.
- **Q24 (Public café):** Unrelated general rules (approved communication channels, remote-meeting display names, written agreements) were no longer blended into café security precautions; the answer stays focused on Section 4 + Section 8 privacy precautions.
- **Q27 (Employee departure):** Previously stated credential deactivation during offboarding as explicit policy and dropped `[15]`. Now cites Section 15 (`[S2]`), Section 8 (`[S1]`), and Section 7 (`[S7]`), and explicitly qualifies: *"The sources do not explicitly specify procedures about system access, but by implication, returning access items and not sharing passwords or authentication codes is required, and presumably access will be revoked upon departure [S2, S7]."*

---

## 4. P2 Go / No-Go Assessment (Workstream 5)

| P2 Candidate | Recommendation | Evidence from This Run |
|---|---|---|
| **Semantic LLM Claim Verifier** | **Hold / Not needed yet** | **0 dropped citations**, **100% citation mapping**, **100% precision**, and Q27's unsupported extrapolation was resolved by `rag-v2` prompting alone—without paying extra latency/cost for a second LLM pass. |
| **Reranker (cross-encoder)** | **Watch as corpus scales (optional P2)** | All 30/30 queries succeeded within `top_k = 8`, and **39/43 (90.7%)** cited sources ranked in the top 4 (`{1: 27, 2: 7, 3: 3, 4: 2, 6: 2, 7: 2}`). However, lexical-gap queries landed at ranks 6–7 (`Q5` "workplace attire" → `[S7]`, `Q21`/`Q30` Incident Reporting → `[S6]`, `Q27` Passwords → `[S7]`). On a much larger multi-document tenant corpus, a reranker over the top 20–30 RRF candidates will protect Recall@8. |
| **Backfill Re-ingestion CLI (`p4-v1` → `p4-v2`)** | **Recommended before production rollout** | Only needed if existing tenants already have `"p4-v1"` chunks stored. |
