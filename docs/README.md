# Documentation Index

All project documentation lives under `docs/`, organized by purpose. Only the repository [`README.md`](../README.md) remains at the root.

## Categories

### [Architecture](architecture/)
System design, deep-dive analyses, and post-phase reviews.
- [`multi_tenant_ai_saas_system_design.md`](architecture/multi_tenant_ai_saas_system_design.md) — master system design specification
- [`ingestion.md`](architecture/ingestion.md) — document ingestion pipeline & outbox worker
- [`search.md`](architecture/search.md) — hybrid search architecture (FTS + pgvector + RRF)
- [`dedicated-schema-redesign-analysis.md`](architecture/dedicated-schema-redesign-analysis.md) — historical analysis for dedicated-schema tenant promotion
- [`hnsw-recall-analysis-and-option-b.md`](architecture/hnsw-recall-analysis-and-option-b.md) — HNSW recall analysis & Option B trade-offs
- [`phase1-4-hardening-review.md`](architecture/phase1-4-hardening-review.md) — Phases 1–4 hardening review
- [`phase1-4-p2-future-improvements.md`](architecture/phase1-4-p2-future-improvements.md) — deferred P2 improvements (Phases 1–4)
- [`rag-p2-future-improvements.md`](architecture/rag-p2-future-improvements.md) — deferred P2 improvements (RAG)

### [Architecture Decision Records (ADRs)](adr/)
Numbered records capturing key architectural decisions (`ADR-001` through `ADR-010`).
- [`ADR-001-modular-monolith.md`](adr/ADR-001-modular-monolith.md)
- [`ADR-002-rust-axum-tokio.md`](adr/ADR-002-rust-axum-tokio.md)
- [`ADR-003-shared-postgres-schema.md`](adr/ADR-003-shared-postgres-schema.md)
- [`ADR-004-identity-and-rls-for-global-tables.md`](adr/ADR-004-identity-and-rls-for-global-tables.md)
- [`ADR-005-object-storage-abstraction.md`](adr/ADR-005-object-storage-abstraction.md)
- [`ADR-006-upload-ordering-deduplication-orphans.md`](adr/ADR-006-upload-ordering-deduplication-orphans.md)
- [`ADR-007-ingestion-outbox-worker.md`](adr/ADR-007-ingestion-outbox-worker.md)
- [`ADR-008-hybrid-search.md`](adr/ADR-008-hybrid-search.md)
- [`ADR-009-rag-streaming-and-usage.md`](adr/ADR-009-rag-streaming-and-usage.md)
- [`ADR-010-production-hardening.md`](adr/ADR-010-production-hardening.md)

### [API Reference](api/)
Endpoint contracts, request/response schemas, and error semantics.
- [`documents.md`](api/documents.md)
- [`search.md`](api/search.md)
- [`rag.md`](api/rag.md)
- [`audit.md`](api/audit.md)

### [Runbooks](runbooks/)
Operational procedures, recovery guides, and maintenance tasks.
- [`backup-and-restore.md`](runbooks/backup-and-restore.md)
- [`ingestion-recovery.md`](runbooks/ingestion-recovery.md)
- [`orphan-cleanup.md`](runbooks/orphan-cleanup.md)
- [`search-indexes.md`](runbooks/search-indexes.md)
- [`tenant-promotion.md`](runbooks/tenant-promotion.md)

### [Benchmarks & Evaluations](benchmarks/)
Performance baselines and RAG/citation evaluation reports.
- [`phase5-search.md`](benchmarks/phase5-search.md)
- [`phase7-hardening.md`](benchmarks/phase7-hardening.md)
- [`rag_evaluation_questions_1_30_and_citation_analysis.md`](benchmarks/rag_evaluation_questions_1_30_and_citation_analysis.md)
- [`rag_evaluation_questions_1_30_post_p1.md`](benchmarks/rag_evaluation_questions_1_30_post_p1.md)

### [Plans & Implementation Notes](plans/)
Historical phase plans, audit plans, and per-task implementation notes kept for traceability.
- [`frontend_implementation_plan.md`](plans/frontend_implementation_plan.md) — proposed React/Vite frontend scope, milestones, API integration, security, and acceptance criteria
- [`implementation_plan.md`](plans/implementation_plan.md)
- [`phase1_4_audit_and_upgrade_plan.md`](plans/phase1_4_audit_and_upgrade_plan.md)
- [`phase1_implementation_plan.md`](plans/phase1_implementation_plan.md)
- [`phase2_implementation_plan.md`](plans/phase2_implementation_plan.md)
- [`phase2_task6_plan.md`](plans/phase2_task6_plan.md)
- [`phase2_task7_plan.md`](plans/phase2_task7_plan.md)
- [`phase2_task8_plan.md`](plans/phase2_task8_plan.md)
- [`phase2_task9_plan.md`](plans/phase2_task9_plan.md)
- [`phase3_implementation_plan.md`](plans/phase3_implementation_plan.md)
- [`phase4_implementation_plan.md`](plans/phase4_implementation_plan.md)
- [`phase5_implementation_plan.md`](plans/phase5_implementation_plan.md)
- [`phase-6-implementation_plan.md`](plans/phase-6-implementation_plan.md)
- [`phase7_implementation_plan.md`](plans/phase7_implementation_plan.md)
- [`phase-7-implementation-details.md`](plans/phase-7-implementation-details.md)
- [`task-10-11-implementation-details.md`](plans/task-10-11-implementation-details.md)
- [`task-12-implementation-details.md`](plans/task-12-implementation-details.md)
- [`task-13-implementation-details.md`](plans/task-13-implementation-details.md)
