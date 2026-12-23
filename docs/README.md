# Documentation Index

All project documentation lives under `docs/`, organized by purpose. Only the repository [`README.md`](../README.md) remains at the root.

## Categories

### [Architecture](architecture/)
End-to-end backend, pipeline designs, deep-dive analyses, and future improvement backlogs.
- [`backend.md`](architecture/backend.md) — end-to-end backend architecture (crates, layers, `AppState`, middleware, auth/cookie mode, RLS + Option B.1, DB migrations `001..017`, shutdown)
- [`roles-and-access.md`](architecture/roles-and-access.md) — tenant RBAC roles (`Owner`/`Admin`/`Member`/`Viewer`), PostgreSQL DB roles (`postgres`/`db_owner`/`app_runtime`), workspaces, and onboarding lifecycle
- [`ingestion.md`](architecture/ingestion.md) — document ingestion pipeline, Docling layout-aware PDF parsing, selective vision enrichment (`vision-v2`), and outbox worker
- [`search.md`](architecture/search.md) — hybrid search architecture (pgvector HNSW + PostgreSQL GIN + RRF + Option B.1 schema routing)
- [`rag.md`](architecture/rag.md) — RAG pipeline architecture (`rag-v4`: retrieval, context assembly, `[S#]` citations, claim audit, risk-triggered verifier, SSE streaming)
- [`multi_tenant_ai_saas_system_design.md`](architecture/multi_tenant_ai_saas_system_design.md) — original Phase 1–7 master system design specification
- [`dedicated-schema-redesign-analysis.md`](architecture/dedicated-schema-redesign-analysis.md) — analysis for dedicated-schema tenant promotion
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
