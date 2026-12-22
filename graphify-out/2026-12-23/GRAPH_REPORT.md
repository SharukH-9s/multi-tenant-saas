# Graph Report - portfolio-engine  (2026-12-23)

## Corpus Check
- 379 files · ~419,750 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 11 file(s) not represented in the graph (top: (none) 6, .conf 2, .example 1)

## Summary
- 4818 nodes · 12007 edges · 228 communities (207 shown, 21 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 500 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `c2df5626`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- RAG Service & Usage Accounting
- Auth Handlers & Client IP
- integration/auth.rs
- promotion.rs
- search_eval.rs
- Ingestion RLS & Pool Security Tests
- Document & PDF Parsing Engine
- document_repo.rs
- OpenAI LLM Client & Streaming
- Phase Implementation & Upgrade Plans
- Tenant Schema Promotion Service
- Multi-Tenant System Design Architecture
- Audit Domain & Service
- Configuration Loading & Validation Tests
- Ingestion, Search & Promotion Plans
- Ingestion Pipeline Integration Tests
- OpenAI Embeddings HTTP Client
- Document Storage Integration Tests
- Auth Service & Refresh Tokens
- LLM Provider Trait & Fakes
- rag_stream.rs
- ai/mod.rs
- Real E2E Corpus Generator
- Embedding Provider & Batch Engine
- Document HTTP Handlers
- Tenant Quotas Domain & Enforcement
- JWT Access Token Service
- Promote-Tenant Operator CLI
- Step 1: Hardened Docling Layout-Aware Parsing & Table-Aware Chunking
- rag_support.rs
- Document Chunker Core & Tests
- docling
- openai_vision.rs
- HTTP Middleware, Timeouts & Metrics
- Transactional Outbox Publisher Worker
- Ingestion Pipeline Service
- HTTP Router & Route Wiring
- Common Application Error Handling
- Storage Error & Test Fakes
- E2E Chaos, Observability & DR Runner
- domain/rag.rs
- statuscode
- Rate Limiter & Config Wiring
- AppConfig & Sub-Config Validation
- Membership Service & Transactional Audit
- Document Filenames & Title Domain
- Telemetry, OTLP & Prometheus Setup
- Cross-Tenant RAG Security Tests
- Tenant Management HTTP Handlers
- Text Normalization & Markdown Parsing
- Tenant Repository & Service
- Circuit Breaker State Machine
- Common Storage Trait & Local Tests
- RAG & Search HTTP Handlers
- Search Domain & RRF Fusion
- Ingestion Job Claim Integration Tests
- E2E Quotas, Cache & Audit Runner
- Application State & API v1 Routers
- Database Scoped Transaction Helpers
- Object Store Storage Backend
- router.tsx
- Ingestion Failure Codes & Kinds
- E2E Security & Promotion Runner
- k6 Search & RAG Load Scripts
- OpenTelemetry Collector Configuration
- E2E Documents & Ingestion Runner
- Integration TestApp Harness
- Worker Task Supervisor & Heartbeats
- GatedEmbedder
- Redis Query Embedding Cache
- Validated Chunk Schema Routing
- Outbox Publisher Integration Tests
- Tenant Access Resolver Middleware
- Streaming Upload Hash & Validator
- deserialize
- Ingestion Job Repository
- Test Harness HTTP & Log Capture
- figure_filter.rs
- Tenant Resolver Integration Tests
- Embedding Output & Vector Validation
- Member Management HTTP Handlers
- Per-Tenant Rate Limiting & Fallback
- orphans.rs
- E2E Search & RAG Quality Runner
- rate_limit.rs
- Argon2id Password Hashing Service
- Redis Streams Ingestion Consumer
- Redis Streams Messaging Client
- handlers/usage.rs
- docling_mapper.rs
- auth_service.rs
- Search HTTP Contract Tests
- Ingestion Stream Event Schema
- 3. Detailed Check Breakdown
- DocumentsPage.tsx
- refreshCoordinator.ts
- Chunked Upload Validator State Machine
- Redis Streams Integration Tests
- Ingestion Enqueue Integration Tests
- Per-Tenant Concurrent SSE Stream Slots
- Invitation HTTP Handlers
- Document Chunk Persistence Repository
- Document Status & Text Sanitization
- Stream Client Transport Constants
- PostgreSQL RLS, Worker & Search ADRs
- Search Latency & Recall Benchmark
- Live Promotion Load Benchmark
- Deterministic Fake Embedder
- Auth HTTP Request Extractors
- Audit Log Query HTTP Handlers
- client_ip.rs
- Embedding Cache Integration Tests
- Section
- 4. Citation Verification Sample Outputs (T7)
- Document Format & Domain Primitives
- search_service.rs
- ProcessOutcome
- Project Documentation Index
- E2E Ingestion Reports & Recovery Runbooks
- E2E Foundation, Auth & RBAC Runner
- Auth & Grounded RAG Streaming ADRs
- Option B.1 Dedicated Schema & RRF ADRs
- json
- CI Environment Variables
- Docker Compose Grafana Service
- Prometheus Alerting Rules
- Prometheus Scrape Configuration
- Eval Corpus: Compliance & Site Ops
- Grafana Dashboard Provisioning
- Eval Corpus: DR, RTO & Incident Runbooks
- Storage Backend Factory
- ParseError
- package.json
- Phase 7 Real-World E2E Verification Master Report
- Grafana Prometheus Datasource Config
- Eval Corpus: Marlowe Product & Pricing
- types.ts
- FailureCode
- PDF Corruption Error Taxonomy
- cross_tenant_search.rs
- Docker Compose PostgreSQL Service
- Cargo Workspace Crate Manifests
- Eval Corpus: Security & Remote Handbooks
- RBAC Privilege Escalation Security Tests
- ingestion_retry.rs
- OpenAI Embedder Test Log Buffer
- domain/mod.rs
- Liveness & Readiness Health Handlers
- integration/search.rs
- E2E Python Deps & PDF Fixtures
- compilerOptions
- RAG Citation Analysis & Post-P1 Eval
- ci.yml
- CI Workflow Toolchain Steps
- CI PostgreSQL Service Config
- Docker Compose MinIO Service
- Eval Corpus: Dataset Harness & Retention
- PostgreSQL RLS Policy Security Tests
- pdf_parser.rs
- Ingestion Test Fixture Generator
- document_service.rs
- Permission
- CI Integration Test Job Config
- ProcessOutcome
- services
- Docker Compose Service Healthchecks
- Docker Compose Prometheus Service
- Eval Corpus: API v2.1 & Roadmap
- TenantContext
- cross_tenant_api.rs
- user.rs
- compilerOptions
- LlmStreamEvent
- types.ts
- Docker Compose OTel Collector Service
- volumes
- Eval Corpus: Platform Error Catalog
- CI Workflow Trigger Events
- Micro-Scoped RAG and SSE Streaming Pipeline
- Eval Corpus: Employee Leave Policy
- failure_injection.rs
- pgpooloptions
- Bash Backup & Restore Drill Script
- Eval Corpus: Conduct & Whistleblower Rules
- Eval Corpus: Pump & Valve SKU Specs
- Hardening Probes & Graceful Drain ADRs
- RagOutcome
- Text Encoding & CRLF Fixtures
- Eval Benchmarks & Chunker Fast-Path
- Phase 7 Shutdown & Telemetry Plan
- Eval Corpus: Shipping FAQ
- Markdown Headings Test Fixture
- Simple Plain Text Fixture
- cross_tenant_documents.rs
- Phase 7 Stream Slot Concurrency Plan
- refresh
- rag_stream.rs
- repositories/search_repo.rs
- phase 1 works.md
- depends_on
- map_db_error
- LeaseExpiringEmbedder
- Implementation
- Implementation
- worker
- integration/usage.rs
- api
- duration
- Fixture
- Implementation
- RagOperation
- Frontend Implementation Plan
- FailingEmbedder
- .oxlintrc.json
- multi_tenant_membership.rs
- web
- single_header_str
- 2. Test Matrix & Acceptance Criteria
- FigureCaptionOutcome
- with
- tsconfig.json
- build
- WrongDimEmbedder

## God Nodes (most connected - your core abstractions)
1. `AppError` - 309 edges
2. `AppState` - 173 edges
3. `Tx` - 76 edges
4. `StorageError` - 60 edges
5. `TenantContext` - 57 edges
6. `load()` - 46 edges
7. `LlmError` - 43 edges
8. `mock_env()` - 43 edges
9. `EmbeddingError` - 38 edges
10. `IngestionDeps` - 36 edges

## Surprising Connections (you probably didn't know these)
- `API and auth infrastructure` --references--> `ApiError`  [INFERRED]
  frontend_phases/phase 1 works.md → apps/web/src/lib/api/errors.ts
- `Ask workspace` --references--> `ApiError`  [INFERRED]
  frontend_phases/phase 4 works.md → apps/web/src/lib/api/errors.ts
- `Tenant-keyed document API` --references--> `applyPageLimit()`  [INFERRED]
  frontend_phases/phase 3 works.md → apps/web/src/lib/api/documents.ts
- `[MODIFY] [format.ts](file:///e:/projects/anti/portfolio-engine/apps/web/src/lib/format.ts)` --references--> `formatFailureCode()`  [INFERRED]
  docs/architecture/implementation_plan.md → apps/web/src/lib/format.ts
- `Typed API contracts` --references--> `ErrorEnvelope`  [INFERRED]
  frontend_phases/phase 1 works.md → apps/web/src/lib/api/types.ts

## Import Cycles
- 1-file cycle: `crates/common-auth/src/permission.rs -> crates/common-auth/src/permission.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/chunk.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/chunk.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/tenant.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/user.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/quota.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/document.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/document.rs`
- 2-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 2-file cycle: `crates/common-storage/src/lib.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/refresh.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/token.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/role.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/password.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/ai/embedding.rs -> apps/tenant-saas/src/ai/mod.rs -> apps/tenant-saas/src/ai/embedding.rs`
- 2-file cycle: `apps/tenant-saas/src/workers/ingestion_consumer.rs -> apps/tenant-saas/src/workers/supervisor.rs -> apps/tenant-saas/src/workers/ingestion_consumer.rs`
- 2-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/event.rs`
- 3-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 3-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 3-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/streams.rs -> crates/common-messaging/src/event.rs`

## Hyperedges (group relationships)
- **Browser Cookie Auth, CSRF Defense and Single-Use Refresh Rotation** — docs_plans_phase2_task6_plan_auth_endpoints, docs_plans_frontend_implementation_plan_cookie_auth_mode, docs_plans_frontend_implementation_plan_refresh_coordinator, frontend_phases_phase_0_works_cookie_session_impl [EXTRACTED 1.00]
- **Option B.1 Dedicated Schema Scaling and Live Promotion Architecture** — docs_plans_task_10_11_implementation_details_validated_schema_and_chunk_target, docs_plans_task_10_11_implementation_details_dynamic_table_routing, docs_plans_task_12_implementation_details_two_phase_provisioning_protocol, docs_plans_task_13_implementation_details_five_phase_promotion_protocol, docs_plans_task_13_implementation_details_advisory_lock_write_fence, docs_plans_task_13_implementation_details_promote_tenant_cli [EXTRACTED 1.00]
- **End-to-End Document Upload to Chunk Ingestion Pipeline** — docs_plans_phase3_implementation_plan_upload_deduplication_protocol, docs_plans_phase4_implementation_plan_ingestion_schema, docs_plans_phase4_implementation_plan_outbox_publisher, docs_plans_phase4_implementation_plan_stream_client, docs_plans_phase4_implementation_plan_claim_process_persist, docs_plans_phase4_implementation_plan_ingestion_sweeper [EXTRACTED 1.00]
- **Dual Multi-Tenant Isolation Architecture (RLS, GUCs, Dedicated Schemas, Append-Only Tables)** — docs_adr_adr_003_shared_postgres_schema_decision, docs_adr_adr_003_shared_postgres_schema_db_roles, docs_adr_adr_004_identity_and_rls_for_global_tables_dual_gucs_and_global_rls, docs_adr_adr_007_ingestion_outbox_worker_system_tenant_tx, docs_adr_adr_008_hybrid_search_option_b1_dedicated_schema, docs_adr_adr_010_production_hardening_audit_logs [EXTRACTED 1.00]
- **End-to-End Document Upload, Ingestion, Hybrid Search, and Streaming RAG Pipeline** — docs_api_documents_upload_endpoint, docs_adr_adr_006_upload_ordering_deduplication_orphans_storage_first_ordering, docs_architecture_ingestion_pipeline, docs_architecture_search_request_flow, docs_api_rag_ask_stream_endpoint [EXTRACTED 1.00]
- **Hybrid Search & Micro-Scoped RAG Pipeline** — docs_architecture_multi_tenant_ai_saas_system_design_pgvector_hnsw_iterative_scan, docs_architecture_multi_tenant_ai_saas_system_design_adaptive_ranked_or_lexical_search, docs_architecture_multi_tenant_ai_saas_system_design_reciprocal_rank_fusion, docs_architecture_multi_tenant_ai_saas_system_design_micro_scoped_transactions, docs_architecture_multi_tenant_ai_saas_system_design_context_assembly_prompt_fencing, docs_architecture_multi_tenant_ai_saas_system_design_llm_provider_adapter [EXTRACTED 1.00]
- **Layered Tenant Isolation Defense-in-Depth** — docs_architecture_multi_tenant_ai_saas_system_design_tenant_context, docs_architecture_multi_tenant_ai_saas_system_design_begin_tenant_tx, docs_architecture_multi_tenant_ai_saas_system_design_postgresql_rls, docs_architecture_multi_tenant_ai_saas_system_design_database_roles, docs_architecture_multi_tenant_ai_saas_system_design_composite_foreign_keys [EXTRACTED 1.00]
- **Multi-Tenant RLS and Dedicated Schema Isolation Architecture** — docs_plans_phase1_implementation_plan_db_role_separation, docs_plans_phase2_implementation_plan_migration_002, docs_plans_phase2_implementation_plan_scoped_tx, docs_plans_phase2_task7_plan_tenant_resolver, docs_plans_implementation_plan_option_b1_schema, docs_plans_implementation_plan_parallel_safe_rls [EXTRACTED 1.00]
- **Option B.1 Dedicated-Schema Scaling and Live Tenant Promotion Architecture** — docs_architecture_hnsw_recall_analysis_and_option_b_planner_dilemma_btree_vs_hnsw, docs_architecture_hnsw_recall_analysis_and_option_b_five_phase_promotion_protocol, docs_architecture_dedicated_schema_redesign_analysis_chunk_target_routing, docs_adr_adr_008_hybrid_search_option_b1_dedicated_schema, docs_architecture_search_no_search_path_mutation [EXTRACTED 1.00]
- **Production-Hardened Hybrid Search Request Path** — docs_plans_phase7_implementation_plan_per_tenant_rate_limiter, docs_plans_phase7_implementation_plan_tenant_quotas, docs_plans_phase7_implementation_plan_query_embedding_cache, docs_plans_phase5_implementation_plan_search_repo_service, docs_plans_phase5_implementation_plan_rrf_fusion, docs_plans_phase7_implementation_plan_telemetry_observability [EXTRACTED 1.00]
- **Grounded SSE RAG Streaming, Verified Citations and AI Quota Metering** — docs_plans_phase_6_implementation_plan_rag_pipeline, docs_plans_phase_6_implementation_plan_verified_citations, docs_plans_phase_6_implementation_plan_usage_records, docs_plans_phase_7_implementation_details_quotas_rate_limits, docs_plans_phase1_4_audit_and_upgrade_plan_ingestion_metering, docs_plans_frontend_implementation_plan_rag_sse_transport [EXTRACTED 1.00]
- **Real E2E Test Dependency Stack** — tests_real_e2e_requirements_reportlab, tests_real_e2e_requirements_pypdf, tests_real_e2e_requirements_cryptography, tests_real_e2e_requirements_pillow, tests_real_e2e_requirements_httpx [EXTRACTED 1.00]
- **Reliable Asynchronous Document Ingestion Pipeline** — docs_architecture_multi_tenant_ai_saas_system_design_file_storage_abstraction, docs_architecture_multi_tenant_ai_saas_system_design_outbox_events_table, docs_architecture_multi_tenant_ai_saas_system_design_outbox_publisher, docs_architecture_multi_tenant_ai_saas_system_design_redis_streams_transport, docs_architecture_multi_tenant_ai_saas_system_design_document_parser_normalizer, docs_architecture_multi_tenant_ai_saas_system_design_token_aware_chunker, docs_architecture_multi_tenant_ai_saas_system_design_embedding_provider, docs_architecture_multi_tenant_ai_saas_system_design_atomic_chunk_persistence [EXTRACTED 1.00]
- **Marlowe Platform API v2.1 Ecosystem** — tests_eval_search_corpus_product_overview_public_rest_api, tests_eval_search_corpus_spec_api_v21_api_v21, tests_eval_search_corpus_spec_api_v20_migration_api_v20_migration, tests_eval_search_corpus_errors_catalog_err_429r, tests_eval_search_corpus_meeting_q3_roadmap_q3_roadmap [INFERRED 0.85]
- **Marlowe Works Corporate Compliance and Governance** — tests_eval_search_corpus_guide_long_compliance_compliance_handbook, tests_eval_search_corpus_handbook_conduct_code_of_conduct, tests_eval_search_corpus_policy_data_retention_v1_retention_policy_v1, tests_eval_search_corpus_policy_data_retention_v2_retention_policy_v2, tests_eval_search_corpus_handbook_expenses_expense_reports [INFERRED 0.85]
- **Service Reliability and Disaster Recovery Framework** — tests_eval_search_corpus_runbook_incident_recovery_targets, tests_eval_search_corpus_runbook_backup_pitr, tests_eval_search_corpus_glossary_acronyms_rto, tests_eval_search_corpus_glossary_acronyms_rpo, tests_eval_search_corpus_pricing_plans_enterprise_plan [INFERRED 0.85]
- **Production Hardening, Self-Healing Fallbacks & Disaster Recovery Architecture** — docs_benchmarks_phase7_hardening_k6_mixed_load, docs_benchmarks_real_e2e_reports_04_quotas_ratelimits_cache_audit_quotas_ratelimits, docs_benchmarks_real_e2e_reports_06_observability_chaos_dr_load_chaos_dr, docs_runbooks_backup_and_restore_verification_drill, docs_runbooks_ingestion_recovery_self_healing_triage, docs_runbooks_orphan_cleanup_three_pass_reconciler [INFERRED 0.85]
- **Tenant SaaS Document Ingestion Test Fixtures** — apps_tenant_saas_tests_fixtures_ingestion_bom_control_chars_fixture, apps_tenant_saas_tests_fixtures_ingestion_crlf_fixture, apps_tenant_saas_tests_fixtures_ingestion_headings_fixture, apps_tenant_saas_tests_fixtures_ingestion_simple_fixture, apps_tenant_saas_tests_fixtures_ingestion_empty_text_layer_fixture, apps_tenant_saas_tests_fixtures_ingestion_two_pages_fixture [INFERRED 0.85]
- **Option B.1 Dedicated-Schema Promotion, Reindexing & Multi-Schema DR Lifecycle** — docs_benchmarks_phase5_search_live_promotion_bench, docs_runbooks_tenant_promotion_five_phase_cli, docs_runbooks_tenant_promotion_phase5_cleanup, docs_runbooks_search_indexes_concurrent_reindex_shm, docs_benchmarks_real_e2e_reports_05_security_and_schema_promotion_live_promotion, docs_runbooks_backup_and_restore_rpo_rto_tiers [INFERRED 0.95]
- **End-to-End p4-v2 Section Chunking & rag-v2 Verified Citation Pipeline** — docs_benchmarks_rag_evaluation_questions_1_30_and_citation_analysis_architecture, docs_benchmarks_rag_evaluation_questions_1_30_post_p1_section_isolation, docs_benchmarks_real_e2e_reports_02_documents_ingestion_parsing_p4v2_resilience, docs_benchmarks_real_e2e_reports_03_search_and_rag_quality_grounded_rag, docs_benchmarks_real_e2e_reports_03_search_and_rag_quality_prompt_injection [INFERRED 0.95]

## Communities (228 total, 21 thin omitted)

### Community 0 - "RAG Service & Usage Accounting"
Cohesion: 0.12
Nodes (29): RagQuery, ask(), ask_stream(), DEFAULT_RETRY_BACKOFF, emit_stream_error(), enforce_ai_quota(), estimate_fallback_usage(), finish_cancelled() (+21 more)

### Community 1 - "Auth Handlers & Client IP"
Cohesion: 0.10
Nodes (31): ClientIp, clear_refresh_cookie(), cookie_mode_requires_the_exact_opt_in_header(), CredentialsRequest, csrf_validation_configured_origin_is_authoritative_and_checks_scheme(), csrf_validation_gates_forwarded_host_and_enforces_https_when_cookie_secure(), csrf_validation_rejects_cross_site_mismatched_duplicate_and_missing_signals(), is_cookie_mode() (+23 more)

### Community 2 - "integration/auth.rs"
Cohesion: 0.14
Nodes (33): cookie_mode_login_refresh_and_logout_rotates_and_revokes_without_bearer(), cookie_mode_refresh_and_logout_reject_csrf_requests(), error_shape(), every_login_failure_looks_the_same(), get_me(), LOGIN, login_returns_tokens(), LOGOUT (+25 more)

### Community 3 - "promotion.rs"
Cohesion: 0.14
Nodes (27): acquire_chunk_write_target_observes_post_cutover_schema_after_waiting(), drop_schema(), fenced_tenant_blocks_ingestion_and_document_delete(), phase5_cleanup_guards_dry_run_and_batched_delete(), phase5_cleanup_tolerates_reingest_and_supports_fence_and_reindex_public(), promote_drains_in_flight_writers_and_prunes_soft_deletes(), promote_error_mapping_and_lock_timeout(), promote_full_lifecycle_preserves_search_and_routes_new_writes() (+19 more)

### Community 4 - "search_eval.rs"
Cohesion: 0.16
Nodes (23): eval_dir(), EvalQuery, f(), Found, ideal_grades_for_corpus(), ingest_corpus(), Label, load_queries() (+15 more)

### Community 5 - "Ingestion RLS & Pool Security Tests"
Cohesion: 0.11
Nodes (43): app_runtime_cannot_delete_jobs_or_update_chunks(), backfill_gives_a_pending_document_one_job_and_one_event(), CHECK_VIOLATION, chunk_embedding_must_have_1536_dimensions(), chunk_position_is_unique_per_document(), chunk_with_unknown_tenant_document_pair_violates_composite_fk(), chunks_are_isolated_between_tenants(), chunks_fail_closed_without_tenant_context() (+35 more)

### Community 6 - "Document & PDF Parsing Engine"
Cohesion: 0.07
Nodes (46): BOM, bom_and_control_chars_are_removed(), build_minimal_pdf(), CORRUPT, corrupt_pdf_is_corrupt(), CRLF, crlf_is_normalized(), EMPTY_PDF (+38 more)

### Community 7 - "document_repo.rs"
Cohesion: 0.08
Nodes (43): claim_due_orphans(), claim_stuck_deleting_documents(), clear_orphan(), Cursor, dead_letter_orphan(), defer_orphan(), DocumentStorageTotals, dummy_row() (+35 more)

### Community 8 - "OpenAI LLM Client & Streaming"
Cohesion: 0.08
Nodes (24): api_version_appended_when_set(), ApiUsage, auth_failure_logs_env_var_never_secret(), build_request_body_omits_temperature_when_none(), client(), complete_parses_content_finish_reason_and_usage(), CompleteChoice, CompleteMessage (+16 more)

### Community 9 - "Phase Implementation & Upgrade Plans"
Cohesion: 0.11
Nodes (13): Same-Origin Nginx Reverse Proxy, Phase 5 Hardening and Cleanup Plan (Option B.1), Search Eval nDCG@10 Deduplication Fix, Phases 1-4 Lean Hardening and Upgrade Implementation Plan, Migration 016 Identity, Tenancy and Document Hardening, Phase 2 Identity and Tenancy Implementation Plan, Migration 002 Identity Schema, RLS and Definer Functions, Cross-Tenant Isolation and Pool-Reuse Security Test Suite (+5 more)

### Community 10 - "Tenant Schema Promotion Service"
Cohesion: 0.08
Nodes (52): acquire_exclusive_lock(), batched_keyset_copy(), CatchupSummary, CHUNK_COPY_COLUMNS, CHUNK_COPY_COLUMNS_D, CHUNK_COPY_COLUMNS_P, classify_preflight(), cleanup_public_chunks() (+44 more)

### Community 11 - "Multi-Tenant System Design Architecture"
Cohesion: 0.05
Nodes (30): Architecture Decision Records (ADR-001 through ADR-010), Append-Only Audit Logs (audit_logs), Authentication & Secrets Controls (Argon2id, JWT/OIDC, API Keys), ChunkTarget Dynamic Schema Routing, Least-Privilege Database Roles (db_owner, app_runtime), Document Chunks & Vector Embeddings Data Model, Resource-Limited Document Parser & Normalizer, Documents Data Model & SHA-256 Deduplication (+22 more)

### Community 12 - "Audit Domain & Service"
Cohesion: 0.05
Nodes (25): all_audit_actions_roundtrip_str_and_serde(), AuditAction, .ALL, DocumentDeleted, DocumentRetried, DocumentUploaded, MemberInvited, MemberJoined (+17 more)

### Community 13 - "Configuration Loading & Validation Tests"
Cohesion: 0.13
Nodes (44): auth_cookie_config_rejects_invalid_values(), auth_cookie_secure_can_be_overridden_in_production(), auth_overrides_are_applied(), custom_env_overrides_defaults(), docling_and_vision_config_validation(), fails_when_chunk_overlap_not_less_than_target(), fails_when_database_url_is_missing(), fails_when_embedding_dim_is_not_1536() (+36 more)

### Community 14 - "Ingestion, Search & Promotion Plans"
Cohesion: 0.07
Nodes (32): Document Management HTTP Endpoints and Private Object Key Invariant, Migration 003_documents.sql (documents Table and Partial Dedup Index), FileStorage and ObjectWriter Streaming Traits, ObjectStoreBackend and Part-Buffering ObjectStoreWriter, storage_orphans Table and storage_reconciler, UploadValidator Streaming Validation and SHA-256 Hashing, POST /documents/{id}/retry Endpoint and Closed FailureCode Taxonomy, EmbeddingProvider Trait, FakeEmbedder and OpenAiCompatibleProvider (+24 more)

### Community 15 - "Ingestion Pipeline Integration Tests"
Cohesion: 0.09
Nodes (19): corrupt_pdf_fixture(), create_fixture(), document_deleted_after_claim_before_persist(), duplicate_after_forced_reprocess(), empty_text_layer_pdf(), event_cross_tenant_mismatch_poison(), FIXTURE_CORRUPT_PDF, FIXTURE_EMPTY_PDF (+11 more)

### Community 16 - "OpenAI Embeddings HTTP Client"
Cohesion: 0.15
Nodes (32): api_version_is_appended_as_query_param(), auth_failure_logs_the_env_var_name_but_never_the_key(), bad_bodies_are_invalid_responses(), BODY_SLACK_BYTES, BYTES_PER_VALUE, connect_error_is_transient(), CONNECT_TIMEOUT, DEFAULT_BASE_URL (+24 more)

### Community 17 - "Document Storage Integration Tests"
Cohesion: 0.09
Nodes (7): happy_path_upload_per_format_and_metadata(), InternalErrorStorage, sha256_hex(), SlowBeginStorage, VALID_MD, VALID_PDF, VALID_TXT

### Community 18 - "Auth Service & Refresh Tokens"
Cohesion: 0.25
Nodes (9): logout(), AuthenticatedPrincipal, debug_output_hides_the_token(), generate_refresh_token(), hash_refresh_token(), RefreshToken, stored_hash_matches_rehashing_the_plain_token(), token_is_43_url_safe_characters() (+1 more)

### Community 19 - "LLM Provider Trait & Fakes"
Cohesion: 0.12
Nodes (15): fake_llm_cites_present_sources_and_streams_identical_text(), FakeLlm, LlmCompletion, LlmError, InvalidResponse, Permanent, Transient, LlmProvider (+7 more)

### Community 20 - "rag_stream.rs"
Cohesion: 0.09
Nodes (6): audit_trail_records_lifecycle_actions_supports_filters_and_cursor_pagination(), per_tenant_sse_stream_cap_blocks_noisy_tenant_without_starving_other_tenants(), pro_plan_receives_scaled_rate_limit_capacity(), redis_is_live(), tenant_search_rate_limit_isolates_tenants_and_sets_headers(), metrics_endpoint_exposes_core_series_without_high_cardinality_labels()

### Community 21 - "ai/mod.rs"
Cohesion: 0.11
Nodes (20): fake_vision_generates_deterministic_description_and_usage(), FakeVision, build_embedder(), build_llm(), build_vision(), build_vision_handles_disabled_fake_and_openai_fallbacks(), builds_fake_by_default(), builds_fake_llm_by_default_and_requires_key_for_openai() (+12 more)

### Community 22 - "Real E2E Corpus Generator"
Cohesion: 0.11
Nodes (18): build_pdf(), _build_raw_pdf(), generate_a1(), generate_a2(), generate_a3(), generate_a4(), generate_a5(), generate_a6() (+10 more)

### Community 23 - "Embedding Provider & Batch Engine"
Cohesion: 0.09
Nodes (23): BatchEmbedError, BatchEmbedOutcome, Complete, Stopped, BatchEmbedOutput, batches_are_sequential_ordered_and_reported(), batches_respect_per_request_token_budget(), EMBED_BATCH_TOKEN_BUDGET (+15 more)

### Community 24 - "Document HTTP Handlers"
Cohesion: 0.14
Nodes (17): TenantCtx, BODY_LIMIT_HEADROOM, delete_document(), doc_response(), document_list_response_exposes_safe_failure_code(), DocumentResponse, DocumentStatusResponse, get_document() (+9 more)

### Community 25 - "Tenant Quotas Domain & Enforcement"
Cohesion: 0.08
Nodes (24): check_monthly_ai_quota(), check_storage_quota(), monthly_ai_quota_enforces_tokens_and_optional_usd_cap(), MonthlyAiUsage, PlanLimits, QuotaDecision, Allowed, Denied (+16 more)

### Community 26 - "JWT Access Token Service"
Cohesion: 0.10
Nodes (26): ACCESS_TOKEN_TYPE, AccessClaims, alg_none_token_is_rejected(), AuthenticatedPrincipal, debug_output_hides_the_secret(), every_token_gets_a_unique_id(), expired_token_is_rejected(), garbage_is_rejected() (+18 more)

### Community 27 - "Promote-Tenant Operator CLI"
Cohesion: 0.14
Nodes (27): Args, build_owner_pool(), cleanup_with_dry_run_and_custom_knobs_parses(), conflicting_modes_and_misplaced_flags_are_rejected(), default_promote_uses_tenant_uuid_schema_name(), describe_app_error(), do_cleanup(), do_fence() (+19 more)

### Community 28 - "Step 1: Hardened Docling Layout-Aware Parsing & Table-Aware Chunking"
Cohesion: 0.05
Nodes (40): 1.1 Dependencies & Hardened Infrastructure, 1.2 Configuration & Domain Error Codes, 1.3 Rust Pre-Flight Reuse, Richer Provenance Model, `PdfParser` & Docling Mapper, 1.4 Table-Header-Preserving & Figure-Isolated Chunker (`p4-v3`), 1.5 Worker & `AppState` Wiring for Step 1, 2.1 Database Migration & Usage Accounting, 2.2 Smart Selective Figure Filtering (Pure Domain Logic), 2.3 Vision Provider Abstraction & Azure/OpenAI Client (+32 more)

### Community 29 - "rag_support.rs"
Cohesion: 0.09
Nodes (13): graceful_shutdown_flips_readiness_drains_http_cancels_sse_and_closes_db_pool(), CompleteStep, GatedOk, Ok, Transient, drop_schema(), GuardedReceiverStream, ScriptedLlm (+5 more)

### Community 30 - "Document Chunker Core & Tests"
Cohesion: 0.15
Nodes (31): atomic_markdown_table_stays_intact_with_table_element_type(), big_text(), bpe(), chunker(), ChunkerConfig, distinct_sections_never_merge_and_overlap_never_crosses_sections(), doc(), EMBEDDING_VERSION (+23 more)

### Community 31 - "docling"
Cohesion: 0.13
Nodes (15): cap_drop, cpus, environment, image, mem_limit, ports, security_opt, tmpfs (+7 more)

### Community 32 - "openai_vision.rs"
Cohesion: 0.09
Nodes (13): build_chat_completions_url(), MAX_COMPLETE_BODY_BYTES, auth_failure_logs_vision_env_var_never_secret_or_body(), caption_sends_multimodal_payload_and_parses_usage(), client(), decorative_response_is_flagged(), Handler, KEY (+5 more)

### Community 33 - "HTTP Middleware, Timeouts & Metrics"
Cohesion: 0.10
Nodes (13): app(), app_error_bodies_gain_request_id(), body_json(), enforce_route_timeout(), fail(), from_llm_timeout_covers_retry_and_floor(), InFlightGuard, inject_request_id() (+5 more)

### Community 34 - "Transactional Outbox Publisher Worker"
Cohesion: 0.14
Nodes (18): backlog(), claim_batch(), dead_letter(), insert(), mark_published(), OutboxRow, purge_published(), release() (+10 more)

### Community 35 - "Ingestion Pipeline Service"
Cohesion: 0.18
Nodes (38): estimate_cost_and_formatting_are_exact(), estimate_cost_usd(), format_cost_numeric(), ClaimedJob, backoff(), begin_failure_tx(), caption_figures(), check_pre_embed_quota() (+30 more)

### Community 36 - "HTTP Router & Route Wiring"
Cohesion: 0.11
Nodes (17): build_router(), build_router_with_timeouts(), cookie_logout_does_not_require_a_bearer_token(), cookie_refresh_rejects_cross_site_requests_before_database_access(), dependencies_is_503_without_database(), document_routes_exist_and_require_auth(), get_status(), invitation_routes_exist_and_require_auth() (+9 more)

### Community 37 - "Common Application Error Handling"
Cohesion: 0.07
Nodes (24): ApiJson<T>, AppError, BadRequest, Conflict, Database, ExternalService, Forbidden, Internal (+16 more)

### Community 38 - "Storage Error & Test Fakes"
Cohesion: 0.15
Nodes (10): StorageError, Backend, InvalidKey, NotFound, Unavailable, WriterClosed, FailingDeleteStorage, OffsetStorage (+2 more)

### Community 39 - "E2E Chaos, Observability & DR Runner"
Cohesion: 0.11
Nodes (20): wait_for_health(), wait_for_health(), auth_headers(), clear_rate_limits(), load_dotenv(), parse_prometheus_gauge(), psql(), record() (+12 more)

### Community 40 - "domain/rag.rs"
Cohesion: 0.19
Nodes (24): assemble_context(), assemble_context_deduplicates_and_enforces_token_budget(), assemble_context_truncates_oversized_first_chunk_instead_of_dropping_all(), AssembledContext, AssembledSource, build_prompts(), CitationExtraction, ContextChunk (+16 more)

### Community 41 - "statuscode"
Cohesion: 0.31
Nodes (14): embedding_429_and_timeout_degrade_to_lexical_only_and_llm_429_opens_breaker(), ask_end_to_end_dedicated_schema_routes_retrieval_and_cites_correctly(), ask_end_to_end_shared_schema_returns_verified_citations_and_persists_usage(), ask_path(), citations_drop_hallucinated_indices_and_return_empty_when_uncited(), HANDBOOK_TEXT, micro_scoped_tx_releases_db_connection_during_llm_io(), multi_section_markdown_cites_exact_section_heading_and_ignores_section_numbers() (+6 more)

### Community 42 - "Rate Limiter & Config Wiring"
Cohesion: 0.14
Nodes (16): AUTH_TOKEN_BUCKET_SCRIPT, dead_redis_fails_open_and_trips_circuit_breaker(), disconnected_limiter_allows_auth_but_enforces_local_tenant_fallback(), hash_email(), hash_email_contains_no_raw_email_parts(), hash_email_is_case_insensitive_and_trimmed(), HEADER_RL_LIMIT, HEADER_RL_REMAINING (+8 more)

### Community 43 - "AppConfig & Sub-Config Validation"
Cohesion: 0.12
Nodes (11): AppConfig, AppSettings, ConfigError, Missing, Validation, is_valid_http_base_url(), is_valid_http_origin(), RagConfig (+3 more)

### Community 44 - "Membership Service & Transactional Audit"
Cohesion: 0.21
Nodes (21): AuditRequestMeta, accept_invitation(), delete_member(), find_member_for_update(), insert_owner(), InvitationRow, list_invited_for_user(), list_members() (+13 more)

### Community 45 - "Document Filenames & Title Domain"
Cohesion: 0.08
Nodes (12): document_status_round_trips(), DocumentTitle, filename_extension_is_extracted(), filename_keeps_last_component_on_unix_path(), filename_keeps_last_component_on_windows_path(), filename_strips_control_characters(), is_bidi_or_separator(), OriginalFilename (+4 more)

### Community 46 - "Telemetry, OTLP & Prometheus Setup"
Cohesion: 0.12
Nodes (11): build_tracer_provider(), init_prometheus(), init_telemetry(), init_telemetry_is_idempotent_and_renders_prometheus(), init_tracing(), normalize_otlp_endpoint_appends_v1_traces_once(), normalize_otlp_traces_endpoint(), PROMETHEUS_HANDLE (+3 more)

### Community 47 - "Cross-Tenant RAG Security Tests"
Cohesion: 0.22
Nodes (9): cross_tenant_rag_dedicated_schema_never_leaks(), cross_tenant_rag_shared_schema_never_leaks_context_or_calls_llm(), cross_tenant_usage_isolated_over_http_and_rls(), drop_schema(), ingest_for_tenant(), rag_logs_never_leak_question_chunk_content_or_answer(), SpyLlm, tenant_with_doc() (+1 more)

### Community 48 - "Tenant Management HTTP Handlers"
Cohesion: 0.21
Nodes (12): AuthUser, create_tenant(), CreateTenantRequest, get_tenant(), list_tenants(), ListTenantsQuery, MAX_BODY_BYTES, PatchTenantRequest (+4 more)

### Community 49 - "Text Normalization & Markdown Parsing"
Cohesion: 0.15
Nodes (25): clean_table_cell(), collapse_newlines(), collapses_three_or_more_newlines(), converts_crlf_and_cr(), decompose_pdf_ligatures(), hyphen_join_chains(), hyphen_join_requires_lowercase_both_sides(), is_idempotent() (+17 more)

### Community 50 - "Tenant Repository & Service"
Cohesion: 0.17
Nodes (19): acquire_chunk_write_target(), ChunkWriteTarget, Fenced, Ready, count_owned(), get_by_id(), get_plan_in_tx(), insert() (+11 more)

### Community 51 - "Circuit Breaker State Machine"
Cohesion: 0.14
Nodes (13): CircuitBreaker, EPOCH, FAILURE_THRESHOLD, HALF_OPEN_BIT, half_opens_for_single_probe_and_snapshot_is_readonly(), Inner, now_ms(), OPEN_DURATION_MS (+5 more)

### Community 52 - "Common Storage Trait & Local Tests"
Cohesion: 0.21
Nodes (20): abort_before_first_write_leaves_key_absent(), abort_leaves_key_absent(), begin_write_multipart_two_boundaries(), begin_write_one_byte_chunk(), begin_write_small_chunk_uses_single_put(), delete_existing_key_removes_object(), delete_missing_key_is_ok(), dotdot_key_begin_write_is_rejected() (+12 more)

### Community 53 - "RAG & Search HTTP Handlers"
Cohesion: 0.28
Nodes (7): rag_query_validation_enforces_bounds_and_dedupes_doc_ids(), ask(), ask_stream(), extract_request_id(), RagAskRequest, SSE_KEEP_ALIVE, ApiJson

### Community 54 - "Search Domain & RRF Fusion"
Cohesion: 0.12
Nodes (25): both_empty_gives_empty(), both_lists_at_rank_two_beat_rank_one_in_one_list(), build_ranked_or_query(), cfg(), chunk_in_both_lists_at_rank_one_scores_double_and_wins(), duplicate_within_one_list_keeps_best_rank_once(), empty_vector_list_gives_lexical_order(), equal_scores_break_by_chunk_id() (+17 more)

### Community 55 - "Ingestion Job Claim Integration Tests"
Cohesion: 0.18
Nodes (13): another_tenants_transaction_cannot_claim(), claims_a_pending_job(), concurrent_claims_yield_exactly_one_winner(), deleted_document_cancels_the_job(), expired_lease_can_be_claimed_again_with_a_new_token(), extend_lease_only_works_with_the_current_token(), Fixture, fixture() (+5 more)

### Community 56 - "E2E Quotas, Cache & Audit Runner"
Cohesion: 0.15
Nodes (18): auth_headers(), clear_embedding_cache(), clear_rate_limits(), load_dotenv(), minio_count_prefix(), parse_prometheus_counter(), psql(), record() (+10 more)

### Community 57 - "Application State & API v1 Routers"
Cohesion: 0.08
Nodes (14): EmbeddingProvider, AppState, router(), router(), router(), router(), prometheus(), PROMETHEUS_CONTENT_TYPE (+6 more)

### Community 58 - "Database Scoped Transaction Helpers"
Cohesion: 0.20
Nodes (18): DatabaseConfig, begin_system_tenant_tx(), begin_tenant_tx(), begin_user_tx(), create_pool(), create_pool_fails_gracefully_with_invalid_host(), dropping_an_uncommitted_tx_clears_settings(), ping() (+10 more)

### Community 59 - "Object Store Storage Backend"
Cohesion: 0.13
Nodes (5): StoredObject, map_os_error(), ObjectStoreBackend, ObjectStoreWriter, parse_path()

### Community 60 - "router.tsx"
Cohesion: 0.09
Nodes (41): AppShell(), AppShellProps, EmptyState(), ErrorBanner(), submit(), AuthContext, AuthContextValue, AuthProvider() (+33 more)

### Community 61 - "Ingestion Failure Codes & Kinds"
Cohesion: 0.08
Nodes (35): ALL_STATUSES, failure_codes_match_the_column_regex_and_are_unique(), Internal, job_status_round_trips(), JobStatus, Cancelled, Failed, Pending (+27 more)

### Community 62 - "E2E Security & Promotion Runner"
Cohesion: 0.17
Nodes (16): auth_headers(), clear_rate_limits(), load_dotenv(), poll_doc_status(), psql(), record(), refresh_tokens(), run_all() (+8 more)

### Community 63 - "k6 Search & RAG Load Scripts"
Cohesion: 0.08
Nodes (16): ADR-0010, authHeaders, healthTrend, options, QUERIES, ragAskTrend, ragStreamTrend, rateLimitHits (+8 more)

### Community 64 - "OpenTelemetry Collector Configuration"
Cohesion: 0.08
Nodes (23): send_batch_size, timeout, verbosity, exporters, debug, endpoint, endpoint, check_interval (+15 more)

### Community 65 - "E2E Documents & Ingestion Runner"
Cohesion: 0.17
Nodes (14): auth_headers(), clear_rate_limits(), minio_count_objects(), minio_stat(), poll_status(), psql(), record(), refresh_all_tokens() (+6 more)

### Community 67 - "Worker Task Supervisor & Heartbeats"
Cohesion: 0.16
Nodes (18): heartbeat_alerts(), heartbeat_alerts_thresholds(), HEARTBEAT_EVERY, heartbeat_loop(), HeartbeatAlerts, MAX_RESTART_DELAY, OUTBOX_AGE_WARN_SECS, PENDING_WARN_FACTOR (+10 more)

### Community 69 - "Redis Query Embedding Cache"
Cohesion: 0.13
Nodes (14): cache_key(), cache_key_normalizes_whitespace_case_isolates_tenants_and_hides_query(), CacheLookup, Disabled, Error, Hit, Miss, dead_redis_fails_open_and_trips_breaker() (+6 more)

### Community 70 - "Validated Chunk Schema Routing"
Cohesion: 0.09
Nodes (17): as_str_round_trips(), Dedicated, dedicated_target_returns_schema_qualified_table(), default_for_tenant_produces_valid_39_byte_schema(), from_db_opt_some_invalid_is_internal_error(), from_db_opt_some_valid_gives_dedicated(), is_valid_schema(), MAX_SCHEMA_SUFFIX_LEN (+9 more)

### Community 71 - "Outbox Publisher Integration Tests"
Cohesion: 0.25
Nodes (12): concurrent_publishers_publish_each_event_once(), crash_between_publish_and_mark_publishes_twice(), dead_redis_releases_rows_and_recovery_drains_them(), drain_with(), Harness, insert_event(), OutboxState, payload() (+4 more)

### Community 72 - "Tenant Access Resolver Middleware"
Cohesion: 0.17
Nodes (20): RequestContext, ACTIVE, active_member_of_active_tenant_gets_a_context(), active_member_with_invisible_tenant_is_not_found(), corrupted_schema_name_is_an_internal_error(), decide(), dedicated_schema_is_forwarded_to_chunk_target(), every_role_is_carried_through() (+12 more)

### Community 73 - "Streaming Upload Hash & Validator"
Cohesion: 0.15
Nodes (17): ContentHash, EURO, hash_of_known_fixture_matches_external_tool(), invalid_utf8_lone_0xff_in_txt_is_415(), MAX_BYTES, MINIMAL_PDF, nul_byte_in_md_is_415(), pdf_extension_with_text_body_is_415() (+9 more)

### Community 74 - "deserialize"
Cohesion: 0.13
Nodes (8): ParseRoleError, rank_orders_roles_from_owner_down(), TenantRole, Admin, .ALL, Member, Owner, Viewer

### Community 75 - "Ingestion Job Repository"
Cohesion: 0.16
Nodes (17): cancel_for_document(), claim(), ClaimedRow, ClaimResult, Claimed, DocumentGone, Mismatch, NotClaimable (+9 more)

### Community 76 - "Test Harness HTTP & Log Capture"
Cohesion: 0.13
Nodes (6): capture_logs(), INGEST_GLOBAL, LogCapture, LOGS, PASSWORD, TestAppOptions

### Community 77 - "figure_filter.rs"
Cohesion: 0.13
Nodes (21): cfg(), CLASSIFICATION_ALLOWLIST, CLASSIFICATION_SKIP_LIST, COMPACT_DIMENSION_PX, COMPACT_PAGE_AREA_BPS, CONTEXT_KEYWORDS, drops_invalid_oversized_micro_and_hairline_images(), drops_repeated_logo_across_three_or_more_pages_and_deduplicates_two_page_dup() (+13 more)

### Community 78 - "Tenant Resolver Integration Tests"
Cohesion: 0.23
Nodes (15): a_disabled_user_is_unauthorized_even_as_a_member(), a_suspended_tenant_is_forbidden_for_its_members(), a_user_in_two_tenants_gets_the_role_of_the_tenant_in_the_url(), call(), every_role_resolves_with_the_right_role_and_database_scope(), handlers_can_check_permissions_on_the_resolved_role(), invited_and_suspended_members_are_forbidden(), manage_members() (+7 more)

### Community 79 - "Embedding Output & Vector Validation"
Cohesion: 0.14
Nodes (6): EmbeddingError, InvalidResponse, Permanent, Transient, EmbedOutput, OpenAiEmbedder

### Community 80 - "Member Management HTTP Handlers"
Cohesion: 0.28
Nodes (8): RequestAuditMeta, list_members(), MAX_BODY_BYTES, MemberResponse, MembershipResponse, remove_member(), update_member(), UpdateMemberRequest

### Community 81 - "Per-Tenant Rate Limiting & Fallback"
Cohesion: 0.11
Nodes (11): LocalBucket, LocalBucketStore, RateLimitClass, Invite, Rag, Search, Upload, RateLimiter (+3 more)

### Community 82 - "orphans.rs"
Cohesion: 0.22
Nodes (7): reconcile_runtime(), orphan_row_with_missing_key_is_cleared(), pass1_skips_live_keys_and_dead_letters_at_max_attempts(), pending_document_object_survives_pass(), RECONCILE_GLOBAL, referenced_object_survives_deep_pass(), stuck_deleting_document_is_finalized()

### Community 83 - "E2E Search & RAG Quality Runner"
Cohesion: 0.21
Nodes (12): auth_headers(), clear_rate_limits(), do_rag_ask(), do_search(), no_canary_leak(), psql(), RagTranscript, record() (+4 more)

### Community 84 - "rate_limit.rs"
Cohesion: 0.34
Nodes (13): unique(), concurrent_requests_do_not_exceed_capacity(), endpoint_buckets_are_isolated(), ip_bucket_exhaustion_returns_429_with_retry_after(), ip_email_bucket_exhaustion_blocks_specific_email(), LOGIN, no_victim_lockout_when_attacker_exhausts_email_from_another_ip(), redis_is_live() (+5 more)

### Community 85 - "Argon2id Password Hashing Service"
Cohesion: 0.16
Nodes (8): correct_password_verifies_and_wrong_one_does_not(), garbage_stored_hash_does_not_verify_or_panic(), length_limits_are_enforced(), PasswordService, PasswordSettings, same_password_gets_a_different_salt_each_time(), service(), unknown_user_never_verifies()

### Community 86 - "Redis Streams Ingestion Consumer"
Cohesion: 0.18
Nodes (11): BACKOFF, dispatch_deliveries(), drain_join_result(), IN_FLIGHT, in_flight_guard_counts_up_and_down(), InFlightGuard, jobs_in_flight(), run() (+3 more)

### Community 87 - "Redis Streams Messaging Client"
Cohesion: 0.18
Nodes (6): StreamError, NoGroup, Protocol, Unavailable, StreamClient, StreamConfig

### Community 88 - "handlers/usage.rs"
Cohesion: 0.23
Nodes (10): get_usage(), UsageQuery, UsageResponse, insert(), ModelUsageRow, monthly_totals(), MonthlyUsageTotals, NewUsageRecord (+2 more)

### Community 89 - "docling_mapper.rs"
Cohesion: 0.09
Nodes (42): BoundingBox, clean_inline_text(), compute_page_area_bps(), decode_data_uri(), DoclingBbox, DoclingConvertResponse, DoclingDocument, DoclingExportedDocument (+34 more)

### Community 90 - "auth_service.rs"
Cohesion: 0.15
Nodes (18): Email, email_is_trimmed_and_lowercased(), Credentials, find_by_id(), find_credentials(), insert(), list_active_memberships(), MembershipSummary (+10 more)

### Community 91 - "Search HTTP Contract Tests"
Cohesion: 0.26
Nodes (12): ingested(), invalid_requests_are_422(), malformed_json_is_400(), missing_token_is_401(), no_match_is_an_empty_200(), non_member_and_unknown_tenant_are_404(), path(), post() (+4 more)

### Community 92 - "Ingestion Stream Event Schema"
Cohesion: 0.20
Nodes (12): bad_uuid_is_malformed_and_error_hides_the_value(), EVENT_VERSION, EventError, Malformed, UnsupportedVersion, extra_field_is_accepted(), ids(), INGESTION_REQUESTED (+4 more)

### Community 93 - "3. Detailed Check Breakdown"
Cohesion: 0.07
Nodes (28): `04_embedded_charts_operations_report.pdf`, `05_embedded_architecture_diagrams.pdf`, `06_embedded_scientific_figures.pdf`, 1. Ingestion & Vision Summary, 2. Test Suite Results, 3. Detailed Check Breakdown, 4. Extracted Vision Figure Captions & Provenance, 5. RAG Citation Sample Outputs (V7) (+20 more)

### Community 94 - "DocumentsPage.tsx"
Cohesion: 0.12
Nodes (30): ConfirmDialog(), StatusBadge(), styles, documentsListPrefix(), pickerKey(), canManageDocument(), DocumentRow(), refresh() (+22 more)

### Community 95 - "refreshCoordinator.ts"
Cohesion: 0.10
Nodes (25): msw@^3.0.13, @testing-library/react@^16.3.3, @testing-library/user-event@^14.6.15, server, sourceS1, server, tenantA, tenantB (+17 more)

### Community 96 - "Chunked Upload Validator State Machine"
Cohesion: 0.29
Nodes (8): exactly_at_max_is_ok(), one_byte_over_max_is_413_raised_on_crossing_chunk(), pdf_header_spans_two_chunks(), trailing_incomplete_utf8_at_end_of_stream_is_415(), truncated_pdf_three_bytes_is_415(), UploadValidator, utf8_three_byte_char_split_at_every_offset(), zero_bytes_is_422_from_finish()

### Community 97 - "Redis Streams Integration Tests"
Cohesion: 0.35
Nodes (12): ack_removes_message_from_pending(), blocking_read_on_empty_stream_returns_empty_not_timeout(), dead_redis_is_unavailable_and_health_is_false(), ensure_group_is_idempotent(), event(), fast_client(), Fixture, garbage_entries_do_not_poison_the_batch() (+4 more)

### Community 98 - "Ingestion Enqueue Integration Tests"
Cohesion: 0.35
Nodes (12): assert_one_job_and_event(), delete_removes_chunks_in_the_same_commit(), doc_id(), duplicate_upload_enqueues_nothing(), enqueue_failure_rolls_back_document_and_removes_object(), events_for(), JobRow, jobs_for() (+4 more)

### Community 99 - "Per-Tenant Concurrent SSE Stream Slots"
Cohesion: 0.33
Nodes (4): enforces_per_tenant_cap_without_starving_other_tenants(), pro_and_enterprise_plans_get_scaled_caps(), TenantStreamPermit, TenantStreamSlots

### Community 100 - "Invitation HTTP Handlers"
Cohesion: 0.20
Nodes (8): accept_invitation(), InvitationResponse, invitations_router(), invite_member(), InviteRequest, list_invitations(), MAX_BODY_BYTES, tenant_invitations_router()

### Community 101 - "Document Chunk Persistence Repository"
Cohesion: 0.22
Nodes (9): ChunkTarget, Shared, count_for_document(), delete_for_document(), NewChunk, replace_for_document(), vector_literal(), complete() (+1 more)

### Community 102 - "Document Status & Text Sanitization"
Cohesion: 0.18
Nodes (8): DocumentStatus, Deleted, Deleting, Failed, Pending, Processing, Ready, RetryScheduled

### Community 103 - "Stream Client Transport Constants"
Cohesion: 0.13
Nodes (6): BLOCK_MS, CMD_TIMEOUT, delivery(), EVENT_FIELD, MAX_LEN, OUTBOX_FIELD

### Community 104 - "PostgreSQL RLS, Worker & Search ADRs"
Cohesion: 0.10
Nodes (9): Separated PostgreSQL Roles (db_owner vs app_runtime), Narrow SECURITY DEFINER Identity Functions, sweep_ingestion_jobs() Audited SECURITY DEFINER Sweeper, Audit Logs API Contract (GET /audit-logs), Documents API Contract (/documents), Tenant Usage Summary API Contract (GET /usage), Document Ingestion Pipeline Architecture, reconcile-orphans CLI and Deep CronJob (+1 more)

### Community 105 - "Search Latency & Recall Benchmark"
Cohesion: 0.21
Nodes (7): DIM, main(), parse_vector(), pct(), perturbed_vec(), print_dist(), Rng

### Community 106 - "Live Promotion Load Benchmark"
Cohesion: 0.21
Nodes (13): l2_normalize(), LEXICAL_QUERY, main(), parse_vector_text(), percentile(), run_one_search(), run_one_write(), SearchStats (+5 more)

### Community 107 - "Deterministic Fake Embedder"
Cohesion: 0.23
Nodes (7): cosine(), different_texts_are_near_orthogonal(), embed_one(), FakeEmbedder, model_name_changes_the_vector(), same_text_gives_identical_vectors(), vectors_are_unit_norm_with_requested_dim()

### Community 108 - "Auth HTTP Request Extractors"
Cohesion: 0.24
Nodes (5): bearer_token(), headers(), reads_a_bearer_token(), rejects_missing_or_malformed_headers(), TENANT_PARAM

### Community 109 - "Audit Log Query HTTP Handlers"
Cohesion: 0.33
Nodes (5): AuditCursor, AuditLogItem, AuditLogsQuery, AuditLogsResponse, list_audit_logs()

### Community 110 - "client_ip.rs"
Cohesion: 0.16
Nodes (17): collect_xff_header(), hops_one_picks_from_right(), hops_two_picks_further_left(), hops_zero_ignores_xff(), invalid_xff_entry_falls_back_to_peer(), ipv4_mapped_ipv6_unwraps_to_ipv4(), ipv6_is_keyed_by_64_prefix(), ipv6_prefix_64() (+9 more)

### Community 111 - "Embedding Cache Integration Tests"
Cohesion: 0.23
Nodes (4): CountingEmbedder, query_embedding_cache_fails_open_when_redis_is_unreachable(), query_embedding_cache_hits_on_repeat_isolates_tenants_and_stores_zero_raw_query(), redis_conn()

### Community 112 - "Section"
Cohesion: 0.16
Nodes (19): Chunk, Chunker, ChunkError, Empty, TooMany, is_pipe_row(), is_pipe_separator_row(), join() (+11 more)

### Community 113 - "4. Citation Verification Sample Outputs (T7)"
Cohesion: 0.07
Nodes (26): 1. Test Corpus, 2. Test Matrix & Acceptance Criteria, 3. Execution Procedure, Docling Layout-Aware PDF Parser — Verification Test Plan, 1. Ingestion Summary, 2. Test Suite Results, 3. Detailed Check Breakdown, 4. Citation Verification Sample Outputs (T7) (+18 more)

### Community 114 - "Document Format & Domain Primitives"
Cohesion: 0.29
Nodes (4): SupportedFormat, Markdown, Pdf, Text

### Community 115 - "search_service.rs"
Cohesion: 0.18
Nodes (13): SearchQuery, ResultItem, search(), SearchRequest, SearchResponse, embed_query(), meta_string_vec(), meta_u32() (+5 more)

### Community 116 - "ProcessOutcome"
Cohesion: 0.19
Nodes (6): claim_and_crash(), crash_on_the_final_attempt_fails_the_job(), duplicate_events_after_a_publisher_crash_are_harmless(), sql_built_event_parses_as_an_ingestion_event(), succeeded(), worker_crash_is_requeued_and_finished()

### Community 117 - "Project Documentation Index"
Cohesion: 0.17
Nodes (19): Hybrid Search API Contract (POST /search), Dedicated Schema Redesign Gap Analysis and Plan, Phases 1-4 Hardening Review (Migration 016, Bite 1 & Bite 2), Phases 1-4 P2 Future Improvements Backlog (Bite 3), Hybrid Search and Option B.1 End-to-End Request Flow, T8 Multi-Tenant HNSW Benchmark & Fact F5, Phase 5 Search Benchmark Report, Phase 3: Document Management Implementation Plan (+11 more)

### Community 118 - "E2E Ingestion Reports & Recovery Runbooks"
Cohesion: 0.20
Nodes (6): D9 Upload Validation, Private MinIO & SHA-256 Deduplication, Single-Document API Retry & Bulk db_owner Re-Drive, Runbook: Ingestion Recovery, Runbook: Orphan Object Cleanup, S3 Incomplete Multipart Upload Lifecycle Rule, Multi-Tenant AI SaaS Platform (portfolio-engine)

### Community 119 - "E2E Foundation, Auth & RBAC Runner"
Cohesion: 0.23
Nodes (5): auth_headers(), psql(), record(), run_all(), TestResult

### Community 120 - "Auth & Grounded RAG Streaming ADRs"
Cohesion: 0.13
Nodes (7): Last Active Owner Trigger and Privilege Escalation Safeguards, Pluggable EmbeddingProvider Trait (Fake and OpenAI-Compatible), Direct LlmProvider Trait (OpenAiLlm and FakeLlm), TenantStreamSlots Per-Tenant Concurrent SSE Cap, Non-Streaming RAG API Contract (POST /rag/ask), Streaming SSE RAG API Contract (POST /rag/ask/stream), p4-v1 to p4-v2 Backfill CLI, 422 CONTENT_FILTERED Mapping, and Plain-Text Banner Folding

### Community 121 - "Option B.1 Dedicated Schema & RRF ADRs"
Cohesion: 0.12
Nodes (3): Versioned Redis Streams IngestionEvent (v1 Doorbell), Verified Backup/Restore Drill, Failure Injection, and Load Baseline, provision_dedicated_schema() and promote-tenant Operator CLI

### Community 122 - "json"
Cohesion: 0.14
Nodes (33): CheckResult, chunk_page_covers(), count_pipe_cols(), extract_markdown_table_blocks(), fetch_chunks_from_db(), http_json(), is_pipe_separator(), main() (+25 more)

### Community 123 - "CI Environment Variables"
Cohesion: 0.17
Nodes (12): DATABASE_MIGRATION_URL, DATABASE_URL, EMBEDDING_PROVIDER, EVAL_MODE, OBJECT_STORAGE_ACCESS_KEY, OBJECT_STORAGE_BACKEND, OBJECT_STORAGE_BUCKET, OBJECT_STORAGE_ENDPOINT (+4 more)

### Community 124 - "Docker Compose Grafana Service"
Cohesion: 0.17
Nodes (12): GF_AUTH_ANONYMOUS_ENABLED, GF_AUTH_ANONYMOUS_ORG_ROLE, GF_SECURITY_ADMIN_PASSWORD, GF_SECURITY_ADMIN_USER, GF_USERS_ALLOW_SIGN_UP, depends_on, environment, image (+4 more)

### Community 125 - "Prometheus Alerting Rules"
Cohesion: 0.17
Nodes (11): description, summary, groups, name, rules, severity, alert, annotations (+3 more)

### Community 126 - "Prometheus Scrape Configuration"
Cohesion: 0.17
Nodes (11): global, evaluation_interval, scrape_interval, service, rule_files, scrape_configs, job_name, metrics_path (+3 more)

### Community 128 - "Eval Corpus: Compliance & Site Ops"
Cohesion: 0.17
Nodes (11): Compliance Handbook, Rule: Annual Compliance Training, Rule: Software Licences, Rule: Supplier Audits, Rule: Travel Approvals, Rule: Vendor Onboarding, Rule: Visitor Access, Site Operations Guide (+3 more)

### Community 129 - "Grafana Dashboard Provisioning"
Cohesion: 0.18
Nodes (10): apiVersion, path, providers, disableDeletion, editable, folder, name, options (+2 more)

### Community 130 - "Eval Corpus: DR, RTO & Incident Runbooks"
Cohesion: 0.20
Nodes (11): Glossary of Acronyms, KPI (Key Performance Indicator), RPO (Recovery Point Objective), RTO (Recovery Time Objective), Backup and Restore Runbook, Point-in-Time Recovery (14-Day Window), Quarterly Restore Drill, Incident Response Runbook (+3 more)

### Community 131 - "Storage Backend Factory"
Cohesion: 0.28
Nodes (6): StorageConfig, build_local(), build_s3(), build_storage(), FileStorage, in_memory_storage()

### Community 132 - "ParseError"
Cohesion: 0.27
Nodes (17): check_xobject_do_graph(), decode(), deref_obj(), load_and_preflight_pdf(), page_ancestors(), ParseError, Corrupt, Empty (+9 more)

### Community 133 - "package.json"
Cohesion: 0.04
Nodes (62): MockDoc, dependencies, eventsource-parser@^4.1.3, react@^19.3.1, react-dom@^19.3.1, react-router-dom@^7.18.8, tailwindcss@^4.3.5, @tailwindcss/vite@^4.3.5 (+54 more)

### Community 134 - "Phase 7 Real-World E2E Verification Master Report"
Cohesion: 0.07
Nodes (25): RAG P2 Future Improvements Backlog (p4-v2 / rag-v2 Baseline), T7 Hybrid RRF Search Relevance Evaluation, Task 13 Live 5-Phase Promotion & Reclaim Benchmark, k6 Multi-Scenario Platform Load Baseline (rag_load.js), Low-Cardinality Prometheus Hardening Signals, Phase 7 Production Hardening Benchmark Report, Phases 1-7 E2E Scorecard & Azure AI Foundry Spend, Phase 7 Real-World E2E Verification Master Report (+17 more)

### Community 135 - "Grafana Prometheus Datasource Config"
Cohesion: 0.20
Nodes (9): apiVersion, datasources, access, editable, isDefault, name, type, uid (+1 more)

### Community 136 - "Eval Corpus: Marlowe Product & Pricing"
Cohesion: 0.24
Nodes (10): Brunner Metalworks Case Study, Billing FAQ, Annual Plan Refund Policy, SLA (Service Level Agreement), Enterprise Plan, Marlowe Pricing Plans, Inventory Module, Marlowe Platform Overview (+2 more)

### Community 137 - "types.ts"
Cohesion: 0.09
Nodes (30): AnswerView(), AskPage(), AskWorkspace(), isStreamErrorPayload(), SourceCardList(), initialState, RagStreamState, StreamPhase (+22 more)

### Community 138 - "FailureCode"
Cohesion: 0.10
Nodes (20): FailureCode, .ALL, AttemptsExhausted, DatabaseUnavailable, DocumentEmpty, DocumentTooLarge, EmbeddingInvalid, EmbeddingRejected (+12 more)

### Community 139 - "PDF Corruption Error Taxonomy"
Cohesion: 0.22
Nodes (9): CorruptReason, EncryptedPdf, InvalidUtf8, MissingMediaBox, NestedStreamFilters, PageTreeCycle, PdfParseError, XObjectCycle (+1 more)

### Community 140 - "cross_tenant_search.rs"
Cohesion: 0.25
Nodes (15): deleted_document_is_never_returned(), document_ids(), every_role_can_search(), foreign_document_id_filter_returns_empty_200(), lexical_search_chunks_fn_fails_closed_across_tenants_and_schemas(), rls_stops_repository_queries_even_with_the_wrong_tenant_bound(), same_file_in_two_tenants_returns_only_the_callers_document(), search() (+7 more)

### Community 141 - "Docker Compose PostgreSQL Service"
Cohesion: 0.22
Nodes (9): POSTGRES_DB, POSTGRES_PASSWORD, POSTGRES_USER, environment, image, ports, shm_size, volumes (+1 more)

### Community 142 - "Cargo Workspace Crate Manifests"
Cohesion: 0.56
Nodes (9): common-auth, common-config, common-database, common-errors, common-messaging, common-storage, common-telemetry, integration-tests (+1 more)

### Community 143 - "Eval Corpus: Security & Remote Handbooks"
Cohesion: 0.22
Nodes (9): MFA (Multi-Factor Authentication), Onboarding Guide, Six-Month Probation Period, Home Office Stipend, Remote and Hybrid Work Policy, Working from Abroad Approval, Device Full-Disk Encryption and Incident Reporting, Mandatory Multi-Factor Authentication Policy (+1 more)

### Community 144 - "RBAC Privilege Escalation Security Tests"
Cohesion: 0.42
Nodes (7): documents_role_matrix_retry(), documents_role_matrix_upload_and_delete(), member_and_viewer_cannot_manage_members(), multiple_owners_can_remove_each_other_down_to_one(), sole_owner_cannot_be_removed(), spawn(), user_cannot_change_own_role()

### Community 145 - "ingestion_retry.rs"
Cohesion: 0.07
Nodes (20): concurrent_retries_create_one_job(), hidden_documents_look_like_missing_ones(), member_cannot_retry_another_members_document(), only_failed_documents_can_be_retried(), owner_admin_and_own_member_can_retry(), retry_after_hint_delays_the_retry(), Team, team() (+12 more)

### Community 147 - "domain/mod.rs"
Cohesion: 0.11
Nodes (8): ActiveOrSuspended, Active, Suspended, MAX_NAME_CHARS, MAX_SLUG_CHARS, MIN_SLUG_CHARS, Slug, TenantName

### Community 148 - "Liveness & Readiness Health Handlers"
Cohesion: 0.61
Nodes (3): dependencies(), liveness(), readiness()

### Community 149 - "integration/search.rs"
Cohesion: 0.21
Nodes (15): BadEmbedder, Behaviour, Fail, Sleep, WrongDim, closed_database_pool_is_service_unavailable(), ctx(), failing_and_wrong_dimension_providers_degrade_to_lexical_only() (+7 more)

### Community 150 - "E2E Python Deps & PDF Fixtures"
Cohesion: 0.25
Nodes (8): Empty Text Layer PDF Fixture, Two-Page Text PDF Fixture, cryptography (>=42.0.0), Real E2E Test Dependencies, httpx (>=0.27.0), pillow (>=10.0.0), pypdf (>=5.0.0), reportlab (>=4.2.0)

### Community 151 - "compilerOptions"
Cohesion: 0.09
Nodes (21): compilerOptions, allowArbitraryExtensions, allowImportingTsExtensions, erasableSyntaxOnly, jsx, lib, module, moduleDetection (+13 more)

### Community 152 - "RAG Citation Analysis & Post-P1 Eval"
Cohesion: 0.29
Nodes (4): Citation Quality Taxonomy (Alignment, Accuracy, Verification), Baseline RAG Evaluation & Citation Analysis Report (Q1-Q30), Post-P1 RAG Evaluation Report (p4-v2 / rag-v2), Grounded RAG Synthesis, Abstention & SSE Cancellation (TS-06)

### Community 153 - "ci.yml"
Cohesion: 0.25
Nodes (7): name, runs-on, env, CARGO_TERM_COLOR, jobs, check, name

### Community 154 - "CI Workflow Toolchain Steps"
Cohesion: 0.43
Nodes (8): steps, steps, name, run, uses, working-directory, steps, steps

### Community 155 - "CI PostgreSQL Service Config"
Cohesion: 0.25
Nodes (8): POSTGRES_DB, POSTGRES_PASSWORD, POSTGRES_USER, env, image, options, ports, postgres

### Community 156 - "Docker Compose MinIO Service"
Cohesion: 0.25
Nodes (8): MINIO_ROOT_PASSWORD, MINIO_ROOT_USER, command, environment, image, ports, volumes, minio

### Community 157 - "Eval Corpus: Dataset Harness & Retention"
Cohesion: 0.29
Nodes (6): Workspace Account Closure, Account FAQ, Data Retention Policy v1, Data Retention Policy v2, Search Evaluation Harness, Search Evaluation Dataset v1

### Community 158 - "PostgreSQL RLS Policy Security Tests"
Cohesion: 0.46
Nodes (6): app_runtime_permission_restrictions(), guc_scoped_to_tenant_a_cannot_read_or_modify_tenant_b(), invalid_guc_format_fails_safely_never_leaks(), no_guc_set_fails_closed_zero_rows_and_insert_blocked(), parallel_safe_rls_helpers_preserve_isolation_in_parallel_workers(), spawn()

### Community 159 - "pdf_parser.rs"
Cohesion: 0.08
Nodes (29): apply_rlimit(), IsolatedParseError, Parse, Subprocess, Timeout, parse_pdf_isolated(), ParsedDocument, build_pdf_parser() (+21 more)

### Community 161 - "document_service.rs"
Cohesion: 0.16
Nodes (16): find_by_id(), begin_upload_stream(), cleanup_object_or_orphan(), delete(), finalize_upload(), get(), record_orphan_logged(), retry() (+8 more)

### Community 162 - "Permission"
Cohesion: 0.12
Nodes (14): full_role_permission_matrix(), Permission, .ALL, AuditView, DocumentsDeleteAny, DocumentsDeleteOwn, DocumentsSearch, DocumentsUpload (+6 more)

### Community 163 - "CI Integration Test Job Config"
Cohesion: 0.17
Nodes (12): BOOTSTRAP_URL, MIGRATION_URL, RUNTIME_URL, test, image, options, ports, redis (+4 more)

### Community 164 - "ProcessOutcome"
Cohesion: 0.09
Nodes (20): claim(), process(), ProcessOutcome, Cancelled, Failed, Poison, RetryScheduled, Skipped (+12 more)

### Community 165 - "services"
Cohesion: 0.14
Nodes (14): entrypoint, image, restart, command, image, ports, volumes, services (+6 more)

### Community 166 - "Docker Compose Service Healthchecks"
Cohesion: 0.47
Nodes (9): healthcheck, interval, retries, start_period, test, timeout, healthcheck, healthcheck (+1 more)

### Community 167 - "Docker Compose Prometheus Service"
Cohesion: 0.29
Nodes (7): command, extra_hosts, image, ports, profiles, volumes, prometheus

### Community 168 - "Eval Corpus: API v2.1 & Roadmap"
Cohesion: 0.38
Nodes (7): Rule: Customer Data Exports, Bulk Export Feature, Q3 Roadmap Meeting Notes, API v2.0 to v2.1 Migration Guide, API v2.0 Deprecation Timeline, Platform API v2.1 Specification, Cursor Pagination

### Community 169 - "TenantContext"
Cohesion: 0.12
Nodes (12): AuditFilter, AuditLogRow, insert(), list(), list(), record_best_effort(), record_quota_exceeded_best_effort(), context() (+4 more)

### Community 170 - "cross_tenant_api.rs"
Cohesion: 0.18
Nodes (10): accept_nonexistent_invitation_returns_404(), invitation_lifecycle_full_flow(), invite_already_active_member_returns_202_and_leaves_membership_intact(), invite_unregistered_email_returns_202_without_enumeration(), spawn(), cross_tenant_access_returns_identical_404_no_existence_oracle(), disabled_user_is_unauthorized_across_tenants_immediately(), revoked_membership_terminates_access_immediately() (+2 more)

### Community 171 - "user.rs"
Cohesion: 0.15
Nodes (5): MAX_EMAIL_CHARS, Password, password_debug_is_redacted(), MAX_PASSWORD_CHARS, MIN_PASSWORD_CHARS

### Community 172 - "compilerOptions"
Cohesion: 0.12
Nodes (16): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, lib, module, moduleDetection, noEmit, noFallthroughCasesInSwitch (+8 more)

### Community 173 - "LlmStreamEvent"
Cohesion: 0.12
Nodes (11): LlmStreamEvent, Delta, Done, Usage, drive_sse_stream(), LineAction, Closed, Continue (+3 more)

### Community 174 - "types.ts"
Cohesion: 0.11
Nodes (24): DocumentFilterPicker(), searchDocuments(), SearchPage(), SearchWorkspace(), SearchResultCard(), acceptInvitation(), createTenant(), handleSubmit() (+16 more)

### Community 175 - "Docker Compose OTel Collector Service"
Cohesion: 0.33
Nodes (6): command, image, ports, profiles, volumes, otel-collector

### Community 176 - "volumes"
Cohesion: 0.09
Nodes (19): Development, Portfolio Engine Web, Production container & Docker Compose, Verification, Browser and accessibility testing, CI, Developer documentation, Docker Compose (+11 more)

### Community 177 - "Eval Corpus: Platform Error Catalog"
Cohesion: 0.33
Nodes (6): ERR-404Q Queue Not Found, ERR-409D Duplicate Request, ERR-429R Rate Limited, ERR-503X Upstream Unavailable, Error Catalog, API v2.1 Rate Limits

### Community 178 - "CI Workflow Trigger Events"
Cohesion: 0.40
Nodes (5): on, pull_request, push, branches, branches

### Community 179 - "Micro-Scoped RAG and SSE Streaming Pipeline"
Cohesion: 0.17
Nodes (9): Axum App Skeleton, Request-ID Middleware and Health Probes, Phase 1 Foundation Implementation Plan, Automated Local Docker Stack and CI Pipeline, Cargo Workspace and Shared Crates, Phase 6 RAG, SSE Streaming, Citations and Usage Tracking Details, Append-Only usage_records Table and Usage API, Append-Only audit_logs Migration and Audit API, Phase 7 Production Hardening Implementation Details (+1 more)

### Community 180 - "Eval Corpus: Employee Leave Policy"
Cohesion: 0.40
Nodes (5): PTO (Paid Time Off), Annual Leave and Carryover, Leave Policy, Parental Leave Policy, Sick Leave Policy

### Community 181 - "failure_injection.rs"
Cohesion: 0.14
Nodes (4): FailingStorage, FailingWriter, redis_is_live(), redis_outage_degrades_gracefully_and_outbox_recovers_when_redis_returns()

### Community 182 - "pgpooloptions"
Cohesion: 0.15
Nodes (5): async_main(), BACKGROUND_CONNECTIONS, main(), main(), run_migrations()

### Community 184 - "Eval Corpus: Conduct & Whistleblower Rules"
Cohesion: 0.50
Nodes (4): Rule: Whistleblower Reports, Code of Conduct, Conflicts of Interest Policy, Speaking Up and Ethics Line

### Community 185 - "Eval Corpus: Pump & Valve SKU Specs"
Cohesion: 0.50
Nodes (4): SKU-5120 Blocked Rotor Diagnostic, SKU-5120 Circulation Pump Specification, SKU-4471 Sealing Ring Maintenance Policy, SKU-4471 Pressure Relief Valve Specification

### Community 187 - "RagOutcome"
Cohesion: 0.29
Nodes (5): RagOutcome, Cancelled, Failed, NoContext, Succeeded

### Community 196 - "cross_tenant_documents.rs"
Cohesion: 0.24
Nodes (10): captured_logs(), logs_contain_no_object_key_or_content(), concurrent_claims_completions_deletes_and_sweeps_do_not_deadlock(), cross_tenant_access_returns_identical_404_no_existence_oracle(), cross_tenant_doc_id_in_own_tenant_path_returns_404(), direct_sql_with_tenant_b_context_cannot_touch_tenant_a_documents(), direct_sql_without_guc_fails_closed(), forged_context_cannot_reach_another_tenant_rows() (+2 more)

### Community 198 - "refresh"
Cohesion: 0.47
Nodes (8): find_rotated(), insert(), revoke_family(), revoke_family_by_token_hash(), revoke_family_of_token(), rotate(), TokenOwner, refresh()

### Community 199 - "rag_stream.rs"
Cohesion: 0.33
Nodes (10): NO_CONTEXT_ANSWER, PROMPT_VERSION, DOC_TEXT, stream_client_disconnect_cancels_upstream_and_records_cancelled(), stream_concurrency_cap_returns_429_with_retry_after(), stream_emits_ordered_sse_frames_with_sources_preview_and_verified_citations(), stream_mid_stream_provider_error_emits_safe_error_and_records_failed(), stream_path() (+2 more)

### Community 202 - "repositories/search_repo.rs"
Cohesion: 0.45
Nodes (9): Candidate, RankedOrQuery, HitRow, hydrate(), hydrate_parsed(), lexical_candidates(), lexical_candidates_parsed(), to_candidates() (+1 more)

### Community 203 - "phase 1 works.md"
Cohesion: 0.08
Nodes (23): DocumentUploadCard(), handleDrop(), upload(), fallbackMessage(), parseApiError(), ErrorEnvelope, headersFromXhr(), sendUpload() (+15 more)

### Community 204 - "depends_on"
Cohesion: 0.19
Nodes (13): depends_on, docling, minio, minio-init, postgres, redis, condition, condition (+5 more)

### Community 205 - "map_db_error"
Cohesion: 0.33
Nodes (7): classify_sqlx_error(), is_unavailable_sqlstate(), map_db_error(), pool_closed_stays_database_error(), pool_timed_out_becomes_external_service(), row_not_found_stays_not_found(), transient_sqlstates_are_unavailable()

### Community 207 - "Implementation"
Cohesion: 0.20
Nodes (10): Document library, Failure codes and role actions, Frontend Phase 3 - Completed Work, Implementation, Routing, Status polling, Tenant-keyed document API, Tests Added (+2 more)

### Community 208 - "Implementation"
Cohesion: 0.20
Nodes (10): Ask workspace, Citation verification, Frontend Phase 4 - Completed Work, Implementation, Ready-document filter, Search, SSE RAG transport, Streaming state machine (+2 more)

### Community 209 - "worker"
Cohesion: 0.22
Nodes (11): env_file, environment, ports, profiles, AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS, DATABASE_URL, DOCLING_BASE_URL, OBJECT_STORAGE_ENDPOINT (+3 more)

### Community 210 - "integration/usage.rs"
Cohesion: 0.42
Nodes (8): app_runtime_cannot_update_or_delete_usage_records(), ask_path(), DOC_TEXT, url_encode(), usage_date_range_filtering_and_validation(), usage_path(), usage_rbac_matrix_owner_admin_member_viewer(), usage_summary_aggregates_tokens_models_and_cost_accurately()

### Community 211 - "api"
Cohesion: 0.28
Nodes (9): build, context, dockerfile, worker, build, build, entrypoint, env_file (+1 more)

### Community 212 - "duration"
Cohesion: 0.32
Nodes (5): log_sweep(), PURGE_AFTER_DAYS, PURGE_BATCH, run(), SWEEP_BATCH

### Community 213 - "Fixture"
Cohesion: 0.36
Nodes (6): Fixture, sample_figure(), seed_pending_pdf_without_outbox(), vision_captioning_aborts_with_partial_usage_when_lease_lost_between_waves(), vision_captioning_persists_figure_chunks_usage_and_is_searchable(), vision_captioning_retries_transient_errors_and_fails_open_on_outage()

### Community 214 - "Implementation"
Cohesion: 0.25
Nodes (8): Auth context, Frontend Phase 2 - Completed Work, Implementation, Login and registration forms, Multi-tab auth coordination, Tenant onboarding, Tests Added, Verification

### Community 215 - "RagOperation"
Cohesion: 0.29
Nodes (5): RagOperation, Ask, IngestionEmbed, IngestionVision, Stream

### Community 216 - "Frontend Implementation Plan"
Cohesion: 0.38
Nodes (3): Frontend Implementation Plan, Frontend Phase 0 Completed Work, DocumentResponse failure_code Contract

### Community 217 - "FailingEmbedder"
Cohesion: 0.29
Nodes (4): FailEmbedMode, RateLimited429, SlowTimeout, FailingEmbedder

### Community 218 - ".oxlintrc.json"
Cohesion: 0.33
Nodes (5): plugins, rules, react/only-export-components, react/rules-of-hooks, $schema

### Community 219 - "multi_tenant_membership.rs"
Cohesion: 0.52
Nodes (5): admin_permissions_and_escalation_rules(), member_cannot_update_tenant_settings_but_owner_can(), membership_and_tenant_hardening_regressions(), spawn(), user_can_belong_to_multiple_tenants_with_different_roles()

### Community 220 - "web"
Cohesion: 0.33
Nodes (6): run, web, working-directory, defaults, name, runs-on

### Community 221 - "single_header_str"
Cohesion: 0.40
Nodes (5): single_header_str(), SingleHeader, InvalidOrMultiple, Missing, Present

### Community 222 - "2. Test Matrix & Acceptance Criteria"
Cohesion: 0.33
Nodes (5): 1. Test Corpus, 2. Test Matrix & Acceptance Criteria, Part A — Direct Docling Conversion Inspection (`http://127.0.0.1:5001/v1/convert/file`), Part B — Live End-to-End Ingestion, Vision Captioning, Metering & RAG, Selective Vision Captioning — Verification Test Plan

### Community 223 - "FigureCaptionOutcome"
Cohesion: 0.40
Nodes (5): FigureCaptionOutcome, Captioned, Decorative, Failed, SkippedCircuitOpen

### Community 224 - "with"
Cohesion: 0.40
Nodes (5): with, cache, cache-dependency-path, components, node-version

### Community 226 - "build"
Cohesion: 0.50
Nodes (4): name, needs, runs-on, build

## Knowledge Gaps
- **259 isolated node(s):** `Cell`, `Ref`, `Ask`, `IngestionEmbed`, `IngestionVision` (+254 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1300 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **21 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppError` connect `Common Application Error Handling` to `RAG Service & Usage Accounting`, `Auth Handlers & Client IP`, `document_repo.rs`, `Tenant Schema Promotion Service`, `Auth Service & Refresh Tokens`, `ai/mod.rs`, `Document HTTP Handlers`, `Tenant Quotas Domain & Enforcement`, `JWT Access Token Service`, `Promote-Tenant Operator CLI`, `HTTP Middleware, Timeouts & Metrics`, `Transactional Outbox Publisher Worker`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `domain/rag.rs`, `Rate Limiter & Config Wiring`, `Membership Service & Transactional Audit`, `Document Filenames & Title Domain`, `Tenant Management HTTP Handlers`, `Tenant Repository & Service`, `RAG & Search HTTP Handlers`, `Search Domain & RRF Fusion`, `Application State & API v1 Routers`, `Database Scoped Transaction Helpers`, `Validated Chunk Schema Routing`, `Tenant Access Resolver Middleware`, `Streaming Upload Hash & Validator`, `Ingestion Job Repository`, `Tenant Resolver Integration Tests`, `Member Management HTTP Handlers`, `Per-Tenant Rate Limiting & Fallback`, `orphans.rs`, `Argon2id Password Hashing Service`, `handlers/usage.rs`, `auth_service.rs`, `Chunked Upload Validator State Machine`, `Invitation HTTP Handlers`, `Document Chunk Persistence Repository`, `Audit Log Query HTTP Handlers`, `search_service.rs`, `domain/mod.rs`, `pdf_parser.rs`, `document_service.rs`, `Permission`, `TenantContext`, `user.rs`, `refresh`, `repositories/search_repo.rs`, `map_db_error`?**
  _High betweenness centrality (0.125) - this node is a cross-community bridge._
- **What connects `Cell`, `Ref`, `Ask` to the rest of the system?**
  _259 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `RAG Service & Usage Accounting` be split into smaller, more focused modules?**
  _Cohesion score 0.11846689895470383 - nodes in this community are weakly interconnected._
- **Why does `AppState` connect `Application State & API v1 Routers` to `RAG Service & Usage Accounting`, `Auth Handlers & Client IP`, `document_repo.rs`, `Auth Service & Refresh Tokens`, `LLM Provider Trait & Fakes`, `ai/mod.rs`, `Document HTTP Handlers`, `JWT Access Token Service`, `Document Chunker Core & Tests`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `AppConfig & Sub-Config Validation`, `Membership Service & Transactional Audit`, `Tenant Management HTTP Handlers`, `Tenant Repository & Service`, `Circuit Breaker State Machine`, `RAG & Search HTTP Handlers`, `Integration TestApp Harness`, `Worker Task Supervisor & Heartbeats`, `Redis Query Embedding Cache`, `Tenant Access Resolver Middleware`, `Test Harness HTTP & Log Capture`, `Tenant Resolver Integration Tests`, `Member Management HTTP Handlers`, `Per-Tenant Rate Limiting & Fallback`, `orphans.rs`, `Argon2id Password Hashing Service`, `handlers/usage.rs`, `auth_service.rs`, `Per-Tenant Concurrent SSE Stream Slots`, `Invitation HTTP Handlers`, `Auth HTTP Request Extractors`, `Audit Log Query HTTP Handlers`, `client_ip.rs`, `search_service.rs`, `Storage Backend Factory`, `Liveness & Readiness Health Handlers`, `pdf_parser.rs`, `document_service.rs`, `TenantContext`, `refresh`, `duration`?**
  _High betweenness centrality (0.080) - this node is a cross-community bridge._
- **Should `Auth Handlers & Client IP` be split into smaller, more focused modules?**
  _Cohesion score 0.10017730496453901 - nodes in this community are weakly interconnected._
- **Why does `TenantContext` connect `TenantContext` to `RAG Service & Usage Accounting`, `promotion.rs`, `search_eval.rs`, `document_repo.rs`, `Auth Service & Refresh Tokens`, `Tenant Quotas Domain & Enforcement`, `Membership Service & Transactional Audit`, `Cross-Tenant RAG Security Tests`, `Tenant Repository & Service`, `Database Scoped Transaction Helpers`, `Ingestion Failure Codes & Kinds`, `Tenant Access Resolver Middleware`, `Search Latency & Recall Benchmark`, `Live Promotion Load Benchmark`, `cross_tenant_search.rs`, `integration/search.rs`, `document_service.rs`, `Permission`, `ProcessOutcome`, `integration/usage.rs`?**
  _High betweenness centrality (0.018) - this node is a cross-community bridge._
- **Should `integration/auth.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13765182186234817 - nodes in this community are weakly interconnected._