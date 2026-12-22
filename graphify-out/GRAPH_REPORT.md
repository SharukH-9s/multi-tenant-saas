# Graph Report - portfolio-engine  (2026-12-23)

## Corpus Check
- 312 files · ~255,090 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 12 file(s) not represented in the graph (top: (none) 7, .conf 2, .example 1)

## Summary
- 4386 nodes · 11337 edges · 201 communities (180 shown, 21 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 456 edges (avg confidence: 0.85)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `88dea65f`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- rag_service.rs
- Auth Handlers & Client IP
- integration/auth.rs
- promotion.rs
- search_eval.rs
- Ingestion RLS & Pool Security Tests
- Document & PDF Parsing Engine
- document_service.rs
- OpenAI LLM Client & Streaming
- ingestion_repo.rs
- Tenant Schema Promotion Service
- integration/search_repo.rs
- audit_service.rs
- Configuration Loading & Validation Tests
- rate_limiter.rs
- Ingestion Pipeline Integration Tests
- OpenAI Embeddings HTTP Client
- Document Storage Integration Tests
- Auth Service & Refresh Tokens
- duration
- duration
- ai/mod.rs
- Real E2E Corpus Generator
- Embedding Provider & Batch Engine
- Document HTTP Handlers
- Tenant Quotas Domain & Enforcement
- JWT Access Token Service
- Promote-Tenant Operator CLI
- search_service.rs
- provision_service.rs
- Document Chunker Core & Tests
- docling
- repositories/search_repo.rs
- HTTP Middleware, Timeouts & Metrics
- Transactional Outbox Publisher Worker
- Ingestion Pipeline Service
- HTTP Router & Route Wiring
- Common Application Error Handling
- Storage Error & Test Fakes
- E2E Chaos, Observability & DR Runner
- ingestion_support.rs
- .handle_picture
- Rate Limiter & Config Wiring
- AppConfig & Sub-Config Validation
- Membership Service & Transactional Audit
- Document Filenames & Title Domain
- Telemetry, OTLP & Prometheus Setup
- Cross-Tenant RAG Security Tests
- tenants.rs
- Text Normalization & Markdown Parsing
- Tenant Repository & Service
- Circuit Breaker State Machine
- Common Storage Trait & Local Tests
- RAG & Search HTTP Handlers
- domain/search.rs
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
- documents.integration.test.tsx
- Redis Query Embedding Cache
- Validated Chunk Schema Routing
- Outbox Publisher Integration Tests
- Tenant Access Resolver Middleware
- Streaming Upload Hash & Validator
- deserialize
- bench_promotion.rs
- Test Harness HTTP & Log Capture
- figure_filter.rs
- bench_search.rs
- ChunkTarget
- Member Management HTTP Handlers
- Per-Tenant Rate Limiting & Fallback
- auth_service.rs
- E2E Search & RAG Quality Runner
- SearchPage.tsx
- Argon2id Password Hashing Service
- Redis Streams Ingestion Consumer
- Redis Streams Messaging Client
- handlers/usage.rs
- docling_mapper.rs
- user_repo.rs
- Search HTTP Contract Tests
- Ingestion Stream Event Schema
- eslint.config.js
- DocumentsPage.tsx
- refreshCoordinator.ts
- Chunked Upload Validator State Machine
- Redis Streams Integration Tests
- Ingestion Enqueue Integration Tests
- core-journey.spec.ts
- Invitation HTTP Handlers
- dependencies
- Document Status & Text Sanitization
- metrics.rs
- reconcile-orphans CLI and Deep CronJob
- promotion_adversarial.rs
- scripts
- Deterministic Fake Embedder
- Auth HTTP Request Extractors
- Audit Log Query HTTP Handlers
- MockXMLHttpRequest
- src/streams.rs
- Section
- Mode
- Document Format & Domain Primitives
- Implementation
- ProcessOutcome
- pgpooloptions
- Multi-Tenant AI SaaS Platform (portfolio-engine)
- E2E Foundation, Auth & RBAC Runner
- vite.config.ts
- with
- uuid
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
- ContentHash
- Grafana Prometheus Datasource Config
- Eval Corpus: Marlowe Product & Pricing
- types.ts
- FailureCode
- PDF Corruption Error Taxonomy
- build
- Docker Compose PostgreSQL Service
- Cargo Workspace Crate Manifests
- Eval Corpus: Security & Remote Handbooks
- RBAC Privilege Escalation Security Tests
- tenant-saas-worker Supervised Tasks
- parse_pdf_isolated
- object_key.rs
- integration/search.rs
- E2E Python Deps & PDF Fixtures
- compilerOptions
- ci.yml
- CI Workflow Toolchain Steps
- CI PostgreSQL Service Config
- Docker Compose MinIO Service
- Eval Corpus: Dataset Harness & Retention
- PostgreSQL RLS Policy Security Tests
- pdf_parser.rs
- Ingestion Test Fixture Generator
- Permission
- CI Integration Test Job Config
- services
- Docker Compose Service Healthchecks
- Docker Compose Prometheus Service
- Eval Corpus: API v2.1 & Roadmap
- user.rs
- compilerOptions
- AskPage.tsx
- Docker Compose OTel Collector Service
- volumes
- Eval Corpus: Platform Error Catalog
- CI Workflow Trigger Events
- Eval Corpus: Employee Leave Policy
- failure_injection.rs
- failure_injection.rs
- Bash Backup & Restore Drill Script
- Eval Corpus: Conduct & Whistleblower Rules
- Eval Corpus: Pump & Valve SKU Specs
- TelemetryConfig
- Text Encoding & CRLF Fixtures
- Eval Corpus: Shipping FAQ
- Markdown Headings Test Fixture
- Simple Plain Text Fixture
- refresh
- Implementation
- depends_on
- map_db_error
- Implementation
- Implementation
- worker
- integration/usage.rs
- api
- Implementation
- Frontend Phase 0 Completed Work
- .oxlintrc.json
- web
- tsconfig.json

## God Nodes (most connected - your core abstractions)
1. `AppError` - 308 edges
2. `AppState` - 173 edges
3. `Tx` - 75 edges
4. `StorageError` - 60 edges
5. `TenantContext` - 57 edges
6. `load()` - 46 edges
7. `LlmError` - 43 edges
8. `mock_env()` - 43 edges
9. `EmbeddingError` - 38 edges
10. `ParseError` - 35 edges

## Surprising Connections (you probably didn't know these)
- `Tenant-keyed document API` --references--> `applyPageLimit()`  [INFERRED]
  frontend_phases/phase 3 works.md → apps/web/src/lib/api/documents.ts
- `API and auth infrastructure` --references--> `ApiError`  [INFERRED]
  frontend_phases/phase 1 works.md → apps/web/src/lib/api/errors.ts
- `Ask workspace` --references--> `ApiError`  [INFERRED]
  frontend_phases/phase 4 works.md → apps/web/src/lib/api/errors.ts
- `orphan_row_with_missing_key_is_cleared()` --calls--> `reconcile_runtime()`  [INFERRED]
  tests/integration/orphans.rs → apps/tenant-saas/src/services/storage_reconciler.rs
- `pass1_skips_live_keys_and_dead_letters_at_max_attempts()` --calls--> `reconcile_runtime()`  [INFERRED]
  tests/integration/orphans.rs → apps/tenant-saas/src/services/storage_reconciler.rs

## Import Cycles
- 1-file cycle: `crates/common-auth/src/permission.rs -> crates/common-auth/src/permission.rs`
- 2-file cycle: `apps/tenant-saas/src/ai/embedding.rs -> apps/tenant-saas/src/ai/mod.rs -> apps/tenant-saas/src/ai/embedding.rs`
- 2-file cycle: `apps/tenant-saas/src/ai/mod.rs -> apps/tenant-saas/src/ai/vision.rs -> apps/tenant-saas/src/ai/mod.rs`
- 2-file cycle: `crates/common-storage/src/lib.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/chunk.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/chunk.rs`
- 2-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/quota.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/tenant.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/user.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/document.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/document.rs`
- 2-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/event.rs`
- 2-file cycle: `apps/tenant-saas/src/workers/ingestion_consumer.rs -> apps/tenant-saas/src/workers/supervisor.rs -> apps/tenant-saas/src/workers/ingestion_consumer.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/password.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/refresh.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/role.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/token.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 3-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 3-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`

## Hyperedges (group relationships)
- **Real E2E Test Dependency Stack** — tests_real_e2e_requirements_reportlab, tests_real_e2e_requirements_pypdf, tests_real_e2e_requirements_cryptography, tests_real_e2e_requirements_pillow, tests_real_e2e_requirements_httpx [EXTRACTED 1.00]
- **Marlowe Platform API v2.1 Ecosystem** — tests_eval_search_corpus_product_overview_public_rest_api, tests_eval_search_corpus_spec_api_v21_api_v21, tests_eval_search_corpus_spec_api_v20_migration_api_v20_migration, tests_eval_search_corpus_errors_catalog_err_429r, tests_eval_search_corpus_meeting_q3_roadmap_q3_roadmap [INFERRED 0.85]
- **Marlowe Works Corporate Compliance and Governance** — tests_eval_search_corpus_guide_long_compliance_compliance_handbook, tests_eval_search_corpus_handbook_conduct_code_of_conduct, tests_eval_search_corpus_policy_data_retention_v1_retention_policy_v1, tests_eval_search_corpus_policy_data_retention_v2_retention_policy_v2, tests_eval_search_corpus_handbook_expenses_expense_reports [INFERRED 0.85]
- **Service Reliability and Disaster Recovery Framework** — tests_eval_search_corpus_runbook_incident_recovery_targets, tests_eval_search_corpus_runbook_backup_pitr, tests_eval_search_corpus_glossary_acronyms_rto, tests_eval_search_corpus_glossary_acronyms_rpo, tests_eval_search_corpus_pricing_plans_enterprise_plan [INFERRED 0.85]
- **Tenant SaaS Document Ingestion Test Fixtures** — apps_tenant_saas_tests_fixtures_ingestion_bom_control_chars_fixture, apps_tenant_saas_tests_fixtures_ingestion_crlf_fixture, apps_tenant_saas_tests_fixtures_ingestion_headings_fixture, apps_tenant_saas_tests_fixtures_ingestion_simple_fixture, apps_tenant_saas_tests_fixtures_ingestion_empty_text_layer_fixture, apps_tenant_saas_tests_fixtures_ingestion_two_pages_fixture [INFERRED 0.85]

## Communities (201 total, 21 thin omitted)

### Community 0 - "rag_service.rs"
Cohesion: 0.06
Nodes (66): assemble_context(), assemble_context_deduplicates_and_enforces_token_budget(), assemble_context_truncates_oversized_first_chunk_instead_of_dropping_all(), AssembledContext, AssembledSource, build_prompts(), CitationExtraction, ContextChunk (+58 more)

### Community 1 - "Auth Handlers & Client IP"
Cohesion: 0.09
Nodes (35): ClientIp, clear_refresh_cookie(), cookie_mode_requires_the_exact_opt_in_header(), CredentialsRequest, csrf_validation_configured_origin_is_authoritative_and_checks_scheme(), csrf_validation_gates_forwarded_host_and_enforces_https_when_cookie_secure(), csrf_validation_rejects_cross_site_mismatched_duplicate_and_missing_signals(), is_cookie_mode() (+27 more)

### Community 2 - "integration/auth.rs"
Cohesion: 0.08
Nodes (51): unique(), cookie_mode_login_refresh_and_logout_rotates_and_revokes_without_bearer(), cookie_mode_refresh_and_logout_reject_csrf_requests(), error_shape(), every_login_failure_looks_the_same(), get_me(), LOGIN, login_returns_tokens() (+43 more)

### Community 3 - "promotion.rs"
Cohesion: 0.05
Nodes (64): DEDICATED_DOC_TEXT, dedicated_schema_end_to_end_and_rls(), acquire_chunk_write_target_observes_post_cutover_schema_after_waiting(), drop_schema(), fenced_tenant_blocks_ingestion_and_document_delete(), phase5_cleanup_guards_dry_run_and_batched_delete(), phase5_cleanup_tolerates_reingest_and_supports_fence_and_reindex_public(), promote_drains_in_flight_writers_and_prunes_soft_deletes() (+56 more)

### Community 4 - "search_eval.rs"
Cohesion: 0.16
Nodes (23): eval_dir(), EvalQuery, f(), Found, ideal_grades_for_corpus(), ingest_corpus(), Label, load_queries() (+15 more)

### Community 5 - "Ingestion RLS & Pool Security Tests"
Cohesion: 0.11
Nodes (43): app_runtime_cannot_delete_jobs_or_update_chunks(), backfill_gives_a_pending_document_one_job_and_one_event(), CHECK_VIOLATION, chunk_embedding_must_have_1536_dimensions(), chunk_position_is_unique_per_document(), chunk_with_unknown_tenant_document_pair_violates_composite_fk(), chunks_are_isolated_between_tenants(), chunks_fail_closed_without_tenant_context() (+35 more)

### Community 6 - "Document & PDF Parsing Engine"
Cohesion: 0.06
Nodes (48): BOM, bom_and_control_chars_are_removed(), build_minimal_pdf(), CORRUPT, corrupt_pdf_is_corrupt(), CRLF, crlf_is_normalized(), EMPTY_PDF (+40 more)

### Community 7 - "document_service.rs"
Cohesion: 0.11
Nodes (34): Cursor, DocumentRow, DocumentStorageTotals, dummy_row(), find_by_id(), find_live_by_content_hash(), insert_outcome_created_is_debug(), insert_outcome_duplicate_is_debug() (+26 more)

### Community 8 - "OpenAI LLM Client & Streaming"
Cohesion: 0.05
Nodes (40): LlmError, InvalidResponse, Permanent, Transient, api_version_appended_when_set(), ApiUsage, auth_failure_logs_env_var_never_secret(), build_chat_completions_url() (+32 more)

### Community 9 - "ingestion_repo.rs"
Cohesion: 0.12
Nodes (22): cancel_for_document(), claim(), ClaimedRow, ClaimResult, Claimed, DocumentGone, Mismatch, NotClaimable (+14 more)

### Community 10 - "Tenant Schema Promotion Service"
Cohesion: 0.10
Nodes (41): acquire_exclusive_lock(), batched_keyset_copy(), CatchupSummary, CHUNK_COPY_COLUMNS, CHUNK_COPY_COLUMNS_D, CHUNK_COPY_COLUMNS_P, classify_preflight(), cleanup_public_chunks() (+33 more)

### Community 11 - "integration/search_repo.rs"
Cohesion: 0.28
Nodes (19): apply_settings_enables_relaxed_order_iterative_scan(), chunk_id(), ctx(), document_filter_limits_both_branches_and_does_not_leak(), embed(), hydrate_extracts_snippet_around_partial_match_in_long_chunk(), hydrate_returns_plain_snippet_and_drops_deleted_documents(), ingest_extra() (+11 more)

### Community 12 - "audit_service.rs"
Cohesion: 0.05
Nodes (33): all_audit_actions_roundtrip_str_and_serde(), AuditAction, .ALL, DocumentDeleted, DocumentRetried, DocumentUploaded, MemberInvited, MemberJoined (+25 more)

### Community 13 - "Configuration Loading & Validation Tests"
Cohesion: 0.12
Nodes (44): auth_cookie_config_rejects_invalid_values(), auth_cookie_secure_can_be_overridden_in_production(), auth_overrides_are_applied(), custom_env_overrides_defaults(), docling_and_vision_config_validation(), fails_when_chunk_overlap_not_less_than_target(), fails_when_database_url_is_missing(), fails_when_embedding_dim_is_not_1536() (+36 more)

### Community 14 - "rate_limiter.rs"
Cohesion: 0.15
Nodes (10): AUTH_TOKEN_BUCKET_SCRIPT, hash_email(), hash_email_contains_no_raw_email_parts(), hash_email_is_case_insensitive_and_trimmed(), HEADER_RL_LIMIT, HEADER_RL_REMAINING, HEADER_RL_RESET, REDIS_TIMEOUT_MS (+2 more)

### Community 15 - "Ingestion Pipeline Integration Tests"
Cohesion: 0.07
Nodes (28): corrupt_pdf_fixture(), create_fixture(), DeletingEmbedder, document_deleted_after_claim_before_persist(), duplicate_after_forced_reprocess(), empty_text_layer_pdf(), event_cross_tenant_mismatch_poison(), Fixture (+20 more)

### Community 16 - "OpenAI Embeddings HTTP Client"
Cohesion: 0.06
Nodes (49): api_version_is_appended_as_query_param(), auth_failure_logs_the_env_var_name_but_never_the_key(), bad_bodies_are_invalid_responses(), BODY_SLACK_BYTES, BYTES_PER_VALUE, connect_error_is_transient(), CONNECT_TIMEOUT, DEFAULT_BASE_URL (+41 more)

### Community 17 - "Document Storage Integration Tests"
Cohesion: 0.09
Nodes (7): happy_path_upload_per_format_and_metadata(), InternalErrorStorage, sha256_hex(), SlowBeginStorage, VALID_MD, VALID_PDF, VALID_TXT

### Community 18 - "Auth Service & Refresh Tokens"
Cohesion: 0.36
Nodes (7): debug_output_hides_the_token(), generate_refresh_token(), hash_refresh_token(), RefreshToken, stored_hash_matches_rehashing_the_plain_token(), token_is_43_url_safe_characters(), tokens_are_unique()

### Community 19 - "duration"
Cohesion: 0.06
Nodes (26): fake_llm_cites_present_sources_and_streams_identical_text(), FakeLlm, LlmCompletion, LlmProvider, LlmRequest, LlmStreamEvent, Delta, Done (+18 more)

### Community 20 - "duration"
Cohesion: 0.09
Nodes (30): PROMPT_VERSION, serve_with_shutdown(), embedding_429_and_timeout_degrade_to_lexical_only_and_llm_429_opens_breaker(), graceful_shutdown_flips_readiness_drains_http_cancels_sse_and_closes_db_pool(), ask_end_to_end_dedicated_schema_routes_retrieval_and_cites_correctly(), ask_end_to_end_shared_schema_returns_verified_citations_and_persists_usage(), ask_path(), citations_drop_hallucinated_indices_and_return_empty_when_uncited() (+22 more)

### Community 21 - "ai/mod.rs"
Cohesion: 0.06
Nodes (32): fake_vision_generates_deterministic_description_and_usage(), FakeVision, LlmUsage, build_embedder(), build_llm(), build_vision(), build_vision_handles_disabled_fake_and_openai_fallbacks(), builds_fake_by_default() (+24 more)

### Community 22 - "Real E2E Corpus Generator"
Cohesion: 0.11
Nodes (18): build_pdf(), _build_raw_pdf(), generate_a1(), generate_a2(), generate_a3(), generate_a4(), generate_a5(), generate_a6() (+10 more)

### Community 23 - "Embedding Provider & Batch Engine"
Cohesion: 0.05
Nodes (31): BatchEmbedError, BatchEmbedOutcome, Complete, Stopped, BatchEmbedOutput, batches_are_sequential_ordered_and_reported(), batches_respect_per_request_token_budget(), EMBED_BATCH_TOKEN_BUDGET (+23 more)

### Community 24 - "Document HTTP Handlers"
Cohesion: 0.14
Nodes (17): RequestAuditMeta, TenantCtx, BODY_LIMIT_HEADROOM, delete_document(), doc_response(), document_list_response_exposes_safe_failure_code(), DocumentResponse, DocumentStatusResponse (+9 more)

### Community 25 - "Tenant Quotas Domain & Enforcement"
Cohesion: 0.06
Nodes (33): check_monthly_ai_quota(), check_storage_quota(), monthly_ai_quota_enforces_tokens_and_optional_usd_cap(), MonthlyAiUsage, PlanLimits, QuotaDecision, Allowed, Denied (+25 more)

### Community 26 - "JWT Access Token Service"
Cohesion: 0.10
Nodes (26): ACCESS_TOKEN_TYPE, AccessClaims, alg_none_token_is_rejected(), AuthenticatedPrincipal, debug_output_hides_the_secret(), every_token_gets_a_unique_id(), expired_token_is_rejected(), garbage_is_rejected() (+18 more)

### Community 27 - "Promote-Tenant Operator CLI"
Cohesion: 0.20
Nodes (20): Args, build_owner_pool(), cleanup_with_dry_run_and_custom_knobs_parses(), conflicting_modes_and_misplaced_flags_are_rejected(), default_promote_uses_tenant_uuid_schema_name(), describe_app_error(), do_cleanup(), do_fence() (+12 more)

### Community 28 - "search_service.rs"
Cohesion: 0.22
Nodes (11): SearchQuery, ResultItem, SearchResponse, embed_query(), meta_string_vec(), meta_u32(), search(), search_with_options() (+3 more)

### Community 29 - "provision_service.rs"
Cohesion: 0.24
Nodes (10): begin_owner_tenant_tx(), build_concurrent_index(), build_gin_index(), build_hnsw_index(), DEDICATED_HNSW_INDEX_NAME, DEDICATED_TSV_INDEX_NAME, get_tenant_provision_state(), index_state() (+2 more)

### Community 30 - "Document Chunker Core & Tests"
Cohesion: 0.15
Nodes (31): atomic_markdown_table_stays_intact_with_table_element_type(), big_text(), bpe(), chunker(), ChunkerConfig, distinct_sections_never_merge_and_overlap_never_crosses_sections(), doc(), EMBEDDING_VERSION (+23 more)

### Community 31 - "docling"
Cohesion: 0.13
Nodes (15): cap_drop, cpus, environment, image, mem_limit, ports, security_opt, tmpfs (+7 more)

### Community 32 - "repositories/search_repo.rs"
Cohesion: 0.28
Nodes (14): build_ranked_or_query(), Candidate, ranked_or_handles_unbalanced_and_embedded_quotes_safely(), ranked_or_joins_natural_language_words_and_deduplicates(), ranked_or_preserves_quoted_phrases_identifiers_and_negations(), ranked_or_skips_standalone_or_and_separator_dashes(), RankedOrQuery, HitRow (+6 more)

### Community 33 - "HTTP Middleware, Timeouts & Metrics"
Cohesion: 0.10
Nodes (13): app(), app_error_bodies_gain_request_id(), body_json(), enforce_route_timeout(), fail(), from_llm_timeout_covers_retry_and_floor(), InFlightGuard, inject_request_id() (+5 more)

### Community 34 - "Transactional Outbox Publisher Worker"
Cohesion: 0.13
Nodes (19): backlog(), claim_batch(), dead_letter(), insert(), mark_published(), OutboxRow, purge_published(), release() (+11 more)

### Community 35 - "Ingestion Pipeline Service"
Cohesion: 0.10
Nodes (51): format_figure_section_text(), ParsedDocument, ClaimedJob, backoff(), begin_failure_tx(), caption_figures(), check_pre_embed_quota(), chunk_document() (+43 more)

### Community 36 - "HTTP Router & Route Wiring"
Cohesion: 0.12
Nodes (15): build_router(), cookie_logout_does_not_require_a_bearer_token(), cookie_refresh_rejects_cross_site_requests_before_database_access(), dependencies_is_503_without_database(), document_routes_exist_and_require_auth(), get_status(), invitation_routes_exist_and_require_auth(), liveness_is_ok_without_database() (+7 more)

### Community 37 - "Common Application Error Handling"
Cohesion: 0.06
Nodes (46): claim_due_orphans(), claim_stuck_deleting_documents(), clear_orphan(), dead_letter_orphan(), defer_orphan(), finalize_deleted_document(), is_object_key_live(), record_orphan() (+38 more)

### Community 38 - "Storage Error & Test Fakes"
Cohesion: 0.10
Nodes (11): StoredObject, FailingDeleteStorage, OffsetStorage, orphan_inside_retention_window_survives(), orphan_past_retention_window_is_removed_by_deep_pass(), orphan_row_with_missing_key_is_cleared(), pass1_skips_live_keys_and_dead_letters_at_max_attempts(), pending_document_object_survives_pass() (+3 more)

### Community 39 - "E2E Chaos, Observability & DR Runner"
Cohesion: 0.11
Nodes (20): wait_for_health(), wait_for_health(), auth_headers(), clear_rate_limits(), load_dotenv(), parse_prometheus_gauge(), psql(), record() (+12 more)

### Community 40 - "ingestion_support.rs"
Cohesion: 0.11
Nodes (4): Fixture, fixture(), ScriptedEmbedder, unique_worker()

### Community 41 - ".handle_picture"
Cohesion: 0.26
Nodes (7): decode_data_uri(), image_dimensions(), is_furniture(), is_numbered_figure_caption(), MapperState<'a>, parse_ref_index(), prov_page()

### Community 42 - "Rate Limiter & Config Wiring"
Cohesion: 0.16
Nodes (7): dead_redis_fails_open_and_trips_circuit_breaker(), disconnected_limiter_allows_auth_but_enforces_local_tenant_fallback(), local_bucket_store_bounds_memory_to_max_entries(), plan_multipliers_and_degraded_capacities_scale_correctly(), RateLimiter, test_auth_config(), test_tenant_rl_config()

### Community 43 - "AppConfig & Sub-Config Validation"
Cohesion: 0.13
Nodes (12): AppConfig, AppSettings, CacheConfig, ConfigError, Missing, Validation, is_valid_http_base_url(), is_valid_http_origin() (+4 more)

### Community 44 - "Membership Service & Transactional Audit"
Cohesion: 0.21
Nodes (21): AuditRequestMeta, accept_invitation(), delete_member(), find_member_for_update(), insert_owner(), InvitationRow, list_invited_for_user(), list_members() (+13 more)

### Community 45 - "Document Filenames & Title Domain"
Cohesion: 0.10
Nodes (8): filename_extension_is_extracted(), filename_keeps_last_component_on_unix_path(), filename_keeps_last_component_on_windows_path(), filename_strips_control_characters(), OriginalFilename, title_from_filename_keeps_up_to_200_chars(), title_from_filename_no_extension(), title_from_filename_removes_extension()

### Community 46 - "Telemetry, OTLP & Prometheus Setup"
Cohesion: 0.12
Nodes (11): build_tracer_provider(), init_prometheus(), init_telemetry(), init_telemetry_is_idempotent_and_renders_prometheus(), init_tracing(), normalize_otlp_endpoint_appends_v1_traces_once(), normalize_otlp_traces_endpoint(), PROMETHEUS_HANDLE (+3 more)

### Community 47 - "Cross-Tenant RAG Security Tests"
Cohesion: 0.19
Nodes (10): NO_CONTEXT_ANSWER, cross_tenant_rag_dedicated_schema_never_leaks(), cross_tenant_rag_shared_schema_never_leaks_context_or_calls_llm(), cross_tenant_usage_isolated_over_http_and_rls(), drop_schema(), ingest_for_tenant(), rag_logs_never_leak_question_chunk_content_or_answer(), SpyLlm (+2 more)

### Community 48 - "tenants.rs"
Cohesion: 0.09
Nodes (19): ActiveOrSuspended, Active, Suspended, MAX_NAME_CHARS, MAX_SLUG_CHARS, MIN_SLUG_CHARS, Slug, TenantName (+11 more)

### Community 49 - "Text Normalization & Markdown Parsing"
Cohesion: 0.16
Nodes (25): clean_inline_text(), clean_table_cell(), collapse_newlines(), collapses_three_or_more_newlines(), converts_crlf_and_cr(), decompose_pdf_ligatures(), hyphen_join_chains(), hyphen_join_requires_lowercase_both_sides() (+17 more)

### Community 50 - "Tenant Repository & Service"
Cohesion: 0.17
Nodes (19): acquire_chunk_write_target(), ChunkWriteTarget, Fenced, Ready, count_owned(), get_by_id(), get_plan_in_tx(), insert() (+11 more)

### Community 51 - "Circuit Breaker State Machine"
Cohesion: 0.14
Nodes (13): CircuitBreaker, EPOCH, FAILURE_THRESHOLD, HALF_OPEN_BIT, half_opens_for_single_probe_and_snapshot_is_readonly(), Inner, now_ms(), OPEN_DURATION_MS (+5 more)

### Community 52 - "Common Storage Trait & Local Tests"
Cohesion: 0.22
Nodes (19): abort_before_first_write_leaves_key_absent(), abort_leaves_key_absent(), begin_write_multipart_two_boundaries(), begin_write_one_byte_chunk(), begin_write_small_chunk_uses_single_put(), delete_existing_key_removes_object(), delete_missing_key_is_ok(), dotdot_key_begin_write_is_rejected() (+11 more)

### Community 53 - "RAG & Search HTTP Handlers"
Cohesion: 0.17
Nodes (10): rag_query_validation_enforces_bounds_and_dedupes_doc_ids(), ask(), ask_stream(), extract_request_id(), RagAskRequest, SSE_KEEP_ALIVE, router(), search() (+2 more)

### Community 54 - "domain/search.rs"
Cohesion: 0.14
Nodes (20): both_empty_gives_empty(), both_lists_at_rank_two_beat_rank_one_in_one_list(), cfg(), chunk_in_both_lists_at_rank_one_scores_double_and_wins(), duplicate_within_one_list_keeps_best_rank_once(), empty_vector_list_gives_lexical_order(), equal_scores_break_by_chunk_id(), Fused (+12 more)

### Community 55 - "Ingestion Job Claim Integration Tests"
Cohesion: 0.18
Nodes (13): another_tenants_transaction_cannot_claim(), claims_a_pending_job(), concurrent_claims_yield_exactly_one_winner(), deleted_document_cancels_the_job(), expired_lease_can_be_claimed_again_with_a_new_token(), extend_lease_only_works_with_the_current_token(), Fixture, fixture() (+5 more)

### Community 56 - "E2E Quotas, Cache & Audit Runner"
Cohesion: 0.15
Nodes (18): auth_headers(), clear_embedding_cache(), clear_rate_limits(), load_dotenv(), minio_count_prefix(), parse_prometheus_counter(), psql(), record() (+10 more)

### Community 57 - "Application State & API v1 Routers"
Cohesion: 0.13
Nodes (14): AppState, router(), router(), router(), dependencies(), liveness(), readiness(), invitations_router() (+6 more)

### Community 58 - "Database Scoped Transaction Helpers"
Cohesion: 0.20
Nodes (17): DatabaseConfig, begin_system_tenant_tx(), begin_user_tx(), create_pool(), create_pool_fails_gracefully_with_invalid_host(), dropping_an_uncommitted_tx_clears_settings(), ping(), read_setting() (+9 more)

### Community 59 - "Object Store Storage Backend"
Cohesion: 0.16
Nodes (4): map_os_error(), ObjectStoreBackend, ObjectStoreWriter, parse_path()

### Community 60 - "router.tsx"
Cohesion: 0.09
Nodes (41): AppShell(), AppShellProps, ErrorBanner(), AuthContext, AuthContextValue, AuthProvider(), AuthStatus, RegisterOutcome (+33 more)

### Community 61 - "Ingestion Failure Codes & Kinds"
Cohesion: 0.06
Nodes (33): collect_xff_header(), hops_one_picks_from_right(), hops_two_picks_further_left(), hops_zero_ignores_xff(), invalid_xff_entry_falls_back_to_peer(), ipv4_mapped_ipv6_unwraps_to_ipv4(), ipv6_is_keyed_by_64_prefix(), ipv6_prefix_64() (+25 more)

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
Cohesion: 0.15
Nodes (19): heartbeat_alerts(), heartbeat_alerts_thresholds(), HEARTBEAT_EVERY, heartbeat_loop(), HeartbeatAlerts, MAX_RESTART_DELAY, OUTBOX_AGE_WARN_SECS, panic_payload_message() (+11 more)

### Community 68 - "documents.integration.test.tsx"
Cohesion: 0.19
Nodes (11): server, sourceS1, server, tenantA, tenantB, server, appRoutes, renderApp() (+3 more)

### Community 69 - "Redis Query Embedding Cache"
Cohesion: 0.15
Nodes (14): cache_key(), cache_key_normalizes_whitespace_case_isolates_tenants_and_hides_query(), CacheLookup, Disabled, Error, Hit, Miss, dead_redis_fails_open_and_trips_breaker() (+6 more)

### Community 70 - "Validated Chunk Schema Routing"
Cohesion: 0.11
Nodes (14): as_str_round_trips(), Dedicated, dedicated_target_returns_schema_qualified_table(), default_for_tenant_produces_valid_39_byte_schema(), from_db_opt_some_invalid_is_internal_error(), from_db_opt_some_valid_gives_dedicated(), is_valid_schema(), MAX_SCHEMA_SUFFIX_LEN (+6 more)

### Community 71 - "Outbox Publisher Integration Tests"
Cohesion: 0.25
Nodes (12): concurrent_publishers_publish_each_event_once(), crash_between_publish_and_mark_publishes_twice(), dead_redis_releases_rows_and_recovery_drains_them(), drain_with(), Harness, insert_event(), OutboxState, payload() (+4 more)

### Community 72 - "Tenant Access Resolver Middleware"
Cohesion: 0.17
Nodes (20): RequestContext, ACTIVE, active_member_of_active_tenant_gets_a_context(), active_member_with_invisible_tenant_is_not_found(), corrupted_schema_name_is_an_internal_error(), decide(), dedicated_schema_is_forwarded_to_chunk_target(), every_role_is_carried_through() (+12 more)

### Community 73 - "Streaming Upload Hash & Validator"
Cohesion: 0.16
Nodes (18): EURO, hash_of_known_fixture_matches_external_tool(), invalid_utf8_lone_0xff_in_txt_is_415(), MAX_BYTES, MINIMAL_PDF, nul_byte_in_md_is_415(), pdf_extension_with_text_body_is_415(), pdf_header_spans_two_chunks() (+10 more)

### Community 74 - "deserialize"
Cohesion: 0.10
Nodes (10): full_role_permission_matrix(), role_permissions(), ParseRoleError, rank_orders_roles_from_owner_down(), TenantRole, Admin, .ALL, Member (+2 more)

### Community 75 - "bench_promotion.rs"
Cohesion: 0.21
Nodes (13): l2_normalize(), LEXICAL_QUERY, main(), parse_vector_text(), percentile(), run_one_search(), run_one_write(), SearchStats (+5 more)

### Community 76 - "Test Harness HTTP & Log Capture"
Cohesion: 0.15
Nodes (6): capture_logs(), INGEST_GLOBAL, LogCapture, LOGS, PASSWORD, TestAppOptions

### Community 77 - "figure_filter.rs"
Cohesion: 0.12
Nodes (20): cfg(), CLASSIFICATION_ALLOWLIST, CLASSIFICATION_SKIP_LIST, COMPACT_DIMENSION_PX, COMPACT_PAGE_AREA_BPS, CONTEXT_KEYWORDS, drops_invalid_oversized_micro_and_hairline_images(), drops_repeated_logo_across_three_or_more_pages_and_deduplicates_two_page_dup() (+12 more)

### Community 78 - "bench_search.rs"
Cohesion: 0.23
Nodes (7): DIM, main(), parse_vector(), pct(), perturbed_vec(), print_dist(), Rng

### Community 79 - "ChunkTarget"
Cohesion: 0.26
Nodes (9): ChunkTarget, Shared, count_for_document(), delete_for_document(), NewChunk, replace_for_document(), vector_literal(), complete() (+1 more)

### Community 80 - "Member Management HTTP Handlers"
Cohesion: 0.27
Nodes (7): list_members(), MAX_BODY_BYTES, MemberResponse, MembershipResponse, remove_member(), update_member(), UpdateMemberRequest

### Community 81 - "Per-Tenant Rate Limiting & Fallback"
Cohesion: 0.20
Nodes (9): LocalBucket, LocalBucketStore, RateLimitClass, Invite, Rag, Search, Upload, RateLimitInfo (+1 more)

### Community 82 - "auth_service.rs"
Cohesion: 0.21
Nodes (9): ACTIVE, build_pair(), login(), logout(), logout_by_refresh_token(), Me, start_session(), TokenPair (+1 more)

### Community 83 - "E2E Search & RAG Quality Runner"
Cohesion: 0.20
Nodes (12): auth_headers(), clear_rate_limits(), do_rag_ask(), do_search(), no_canary_leak(), psql(), RagTranscript, record() (+4 more)

### Community 84 - "SearchPage.tsx"
Cohesion: 0.26
Nodes (9): EmptyState(), searchDocuments(), SearchPage(), SearchWorkspace(), submit(), SearchResultCard(), SearchRequest, SearchResponse (+1 more)

### Community 85 - "Argon2id Password Hashing Service"
Cohesion: 0.16
Nodes (8): correct_password_verifies_and_wrong_one_does_not(), garbage_stored_hash_does_not_verify_or_panic(), length_limits_are_enforced(), PasswordService, PasswordSettings, same_password_gets_a_different_salt_each_time(), service(), unknown_user_never_verifies()

### Community 86 - "Redis Streams Ingestion Consumer"
Cohesion: 0.18
Nodes (10): BACKOFF, dispatch_deliveries(), drain_join_result(), IN_FLIGHT, in_flight_guard_counts_up_and_down(), InFlightGuard, jobs_in_flight(), run() (+2 more)

### Community 87 - "Redis Streams Messaging Client"
Cohesion: 0.18
Nodes (6): StreamError, NoGroup, Protocol, Unavailable, StreamClient, StreamConfig

### Community 88 - "handlers/usage.rs"
Cohesion: 0.16
Nodes (8): async_main(), BACKGROUND_CONNECTIONS, main(), get_usage(), router(), UsageQuery, UsageResponse, ModelUsageRow

### Community 89 - "docling_mapper.rs"
Cohesion: 0.12
Nodes (31): BoundingBox, compute_page_area_bps(), DoclingBbox, DoclingConvertResponse, DoclingDocument, DoclingExportedDocument, DoclingGroup, DoclingImageRef (+23 more)

### Community 90 - "user_repo.rs"
Cohesion: 0.30
Nodes (10): Credentials, find_by_id(), find_credentials(), insert(), list_active_memberships(), MembershipSummary, UserProfile, UserRecord (+2 more)

### Community 91 - "Search HTTP Contract Tests"
Cohesion: 0.26
Nodes (12): ingested(), invalid_requests_are_422(), malformed_json_is_400(), missing_token_is_401(), no_match_is_an_empty_200(), non_member_and_unknown_tenant_are_404(), path(), post() (+4 more)

### Community 92 - "Ingestion Stream Event Schema"
Cohesion: 0.20
Nodes (12): bad_uuid_is_malformed_and_error_hides_the_value(), EVENT_VERSION, EventError, Malformed, UnsupportedVersion, extra_field_is_accepted(), ids(), INGESTION_REQUESTED (+4 more)

### Community 93 - "eslint.config.js"
Cohesion: 0.18
Nodes (10): @eslint/js@^10.0.1, eslint-plugin-react-hooks@^7.1.1, eslint-plugin-react-refresh@^0.5.8, globals@^17.15.1, typescript-eslint@^8.77.0, @eslint/js, eslint-plugin-react-hooks, eslint-plugin-react-refresh (+2 more)

### Community 94 - "DocumentsPage.tsx"
Cohesion: 0.13
Nodes (32): ConfirmDialog(), StatusBadge(), styles, documentsListPrefix(), pageKey(), pickerKey(), canManageDocument(), DocumentRow() (+24 more)

### Community 95 - "refreshCoordinator.ts"
Cohesion: 0.09
Nodes (29): DocumentUploadCard(), handleDrop(), upload(), apiRequest(), apiRequestOnce(), ApiRequestOptions, isRefreshablePath(), NON_REFRESHABLE_PATHS (+21 more)

### Community 96 - "Chunked Upload Validator State Machine"
Cohesion: 0.32
Nodes (6): exactly_at_max_is_ok(), one_byte_over_max_is_413_raised_on_crossing_chunk(), trailing_incomplete_utf8_at_end_of_stream_is_415(), truncated_pdf_three_bytes_is_415(), UploadValidator, zero_bytes_is_422_from_finish()

### Community 97 - "Redis Streams Integration Tests"
Cohesion: 0.35
Nodes (12): ack_removes_message_from_pending(), blocking_read_on_empty_stream_returns_empty_not_timeout(), dead_redis_is_unavailable_and_health_is_false(), ensure_group_is_idempotent(), event(), fast_client(), Fixture, garbage_entries_do_not_poison_the_batch() (+4 more)

### Community 98 - "Ingestion Enqueue Integration Tests"
Cohesion: 0.35
Nodes (12): assert_one_job_and_event(), delete_removes_chunks_in_the_same_commit(), doc_id(), duplicate_upload_enqueues_nothing(), enqueue_failure_rolls_back_document_and_removes_object(), events_for(), JobRow, jobs_for() (+4 more)

### Community 99 - "core-journey.spec.ts"
Cohesion: 0.20
Nodes (5): MockDoc, @axe-core/playwright@^4.14.1, @playwright/test@^1.66.1, @axe-core/playwright, @playwright/test

### Community 100 - "Invitation HTTP Handlers"
Cohesion: 0.27
Nodes (7): AuthUser, accept_invitation(), InvitationResponse, invite_member(), InviteRequest, list_invitations(), MAX_BODY_BYTES

### Community 101 - "dependencies"
Cohesion: 0.20
Nodes (10): dependencies, eventsource-parser@^4.1.3, react@^19.3.1, react-dom@^19.3.1, react-router-dom@^7.18.8, tailwindcss@^4.3.5, @tanstack/react-query@^5.108.9, eventsource-parser (+2 more)

### Community 102 - "Document Status & Text Sanitization"
Cohesion: 0.12
Nodes (11): document_status_round_trips(), DocumentStatus, Deleted, Deleting, Failed, Pending, Processing, Ready (+3 more)

### Community 103 - "metrics.rs"
Cohesion: 0.33
Nodes (3): prometheus(), PROMETHEUS_CONTENT_TYPE, refresh_live_gauges()

### Community 105 - "promotion_adversarial.rs"
Cohesion: 0.36
Nodes (3): app_runtime_is_denied_writing_tenant_routing_columns_and_collision_cannot_wipe_victim(), cross_tenant_isolation_holds_during_promotion_fence_on_dedicated_schema_and_after_rollback(), drop_schema()

### Community 106 - "scripts"
Cohesion: 0.22
Nodes (9): scripts, build, dev, lint, preview, test, test:e2e, test:watch (+1 more)

### Community 107 - "Deterministic Fake Embedder"
Cohesion: 0.13
Nodes (11): cosine(), different_texts_are_near_orthogonal(), embed_one(), FakeEmbedder, model_name_changes_the_vector(), same_text_gives_identical_vectors(), vectors_are_unit_norm_with_requested_dim(), CountingEmbedder (+3 more)

### Community 108 - "Auth HTTP Request Extractors"
Cohesion: 0.24
Nodes (5): bearer_token(), headers(), reads_a_bearer_token(), rejects_missing_or_malformed_headers(), TENANT_PARAM

### Community 109 - "Audit Log Query HTTP Handlers"
Cohesion: 0.30
Nodes (5): AuditCursor, AuditLogItem, AuditLogsQuery, AuditLogsResponse, list_audit_logs()

### Community 111 - "src/streams.rs"
Cohesion: 0.13
Nodes (6): BLOCK_MS, CMD_TIMEOUT, delivery(), EVENT_FIELD, MAX_LEN, OUTBOX_FIELD

### Community 112 - "Section"
Cohesion: 0.16
Nodes (19): Chunk, Chunker, ChunkError, Empty, TooMany, is_pipe_row(), is_pipe_separator_row(), join() (+11 more)

### Community 113 - "Mode"
Cohesion: 0.29
Nodes (7): Mode, Cleanup, Fence, Promote, Rollback, Status, Unfence

### Community 114 - "Document Format & Domain Primitives"
Cohesion: 0.18
Nodes (5): DocumentTitle, SupportedFormat, Markdown, Pdf, Text

### Community 115 - "Implementation"
Cohesion: 0.13
Nodes (12): Development, Portfolio Engine Web, Production container & Docker Compose, Verification, Browser and accessibility testing, CI, Developer documentation, Docker Compose (+4 more)

### Community 116 - "ProcessOutcome"
Cohesion: 0.09
Nodes (16): captured_logs(), claim_and_crash(), concurrent_claims_completions_deletes_and_sweeps_do_not_deadlock(), crash_on_the_final_attempt_fails_the_job(), duplicate_events_after_a_publisher_crash_are_harmless(), sql_built_event_parses_as_an_ingestion_event(), succeeded(), worker_crash_is_requeued_and_finished() (+8 more)

### Community 119 - "E2E Foundation, Auth & RBAC Runner"
Cohesion: 0.21
Nodes (5): auth_headers(), psql(), record(), run_all(), TestResult

### Community 120 - "vite.config.ts"
Cohesion: 0.40
Nodes (4): @tailwindcss/vite@^4.3.5, @vitejs/plugin-react@^6.3.1, @tailwindcss/vite, @vitejs/plugin-react

### Community 121 - "with"
Cohesion: 0.40
Nodes (5): with, cache, cache-dependency-path, components, node-version

### Community 122 - "uuid"
Cohesion: 0.43
Nodes (5): accept_nonexistent_invitation_returns_404(), invitation_lifecycle_full_flow(), invite_already_active_member_returns_202_and_leaves_membership_intact(), invite_unregistered_email_returns_202_without_enumeration(), spawn()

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
Cohesion: 0.36
Nodes (6): StorageConfig, build_local(), build_s3(), build_storage(), FileStorage, in_memory_storage()

### Community 132 - "ParseError"
Cohesion: 0.29
Nodes (16): check_xobject_do_graph(), deref_obj(), load_and_preflight_pdf(), page_ancestors(), ParseError, Corrupt, Empty, TooLarge (+8 more)

### Community 133 - "package.json"
Cohesion: 0.10
Nodes (27): devDependencies, eslint@^10.17.0, jsdom@^29.1.1, msw@^3.0.13, oxlint@^1.98.0, prettier@^3.10.3, @testing-library/react@^16.3.3, @testing-library/user-event@^14.6.15 (+19 more)

### Community 135 - "Grafana Prometheus Datasource Config"
Cohesion: 0.20
Nodes (9): apiVersion, datasources, access, editable, isDefault, name, type, uid (+1 more)

### Community 136 - "Eval Corpus: Marlowe Product & Pricing"
Cohesion: 0.24
Nodes (10): Brunner Metalworks Case Study, Billing FAQ, Annual Plan Refund Policy, SLA (Service Level Agreement), Enterprise Plan, Marlowe Pricing Plans, Inventory Module, Marlowe Platform Overview (+2 more)

### Community 137 - "types.ts"
Cohesion: 0.16
Nodes (24): initialState, RagStreamState, StreamPhase, isMessageStartPayload(), isObject(), isSourceCitation(), isUsagePayload(), parseJson() (+16 more)

### Community 138 - "FailureCode"
Cohesion: 0.08
Nodes (24): FailureCode, .ALL, AttemptsExhausted, DatabaseUnavailable, DocumentEmpty, DocumentTooLarge, EmbeddingInvalid, EmbeddingRejected (+16 more)

### Community 139 - "PDF Corruption Error Taxonomy"
Cohesion: 0.22
Nodes (9): CorruptReason, EncryptedPdf, InvalidUtf8, MissingMediaBox, NestedStreamFilters, PageTreeCycle, PdfParseError, XObjectCycle (+1 more)

### Community 140 - "build"
Cohesion: 0.50
Nodes (4): name, needs, runs-on, build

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

### Community 146 - "parse_pdf_isolated"
Cohesion: 0.38
Nodes (6): apply_rlimit(), IsolatedParseError, Parse, Subprocess, Timeout, parse_pdf_isolated()

### Community 147 - "object_key.rs"
Cohesion: 0.48
Nodes (5): begin_upload_stream(), for_document(), key_does_not_contain_path_traversal(), key_format_matches_expected_pattern(), key_starts_with_tenants_prefix()

### Community 149 - "integration/search.rs"
Cohesion: 0.20
Nodes (15): BadEmbedder, Behaviour, Fail, Sleep, WrongDim, closed_database_pool_is_service_unavailable(), ctx(), failing_and_wrong_dimension_providers_degrade_to_lexical_only() (+7 more)

### Community 150 - "E2E Python Deps & PDF Fixtures"
Cohesion: 0.25
Nodes (8): Empty Text Layer PDF Fixture, Two-Page Text PDF Fixture, cryptography (>=42.0.0), Real E2E Test Dependencies, httpx (>=0.27.0), pillow (>=10.0.0), pypdf (>=5.0.0), reportlab (>=4.2.0)

### Community 151 - "compilerOptions"
Cohesion: 0.09
Nodes (21): compilerOptions, allowArbitraryExtensions, allowImportingTsExtensions, erasableSyntaxOnly, jsx, lib, module, moduleDetection (+13 more)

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
Cohesion: 0.09
Nodes (24): map_docling_document(), max_pdf_decompressed_budget(), ParseLimits, build_pdf_parser(), BuiltinPdfParser, CONNECT_TIMEOUT, CORRUPT, docling_parser() (+16 more)

### Community 162 - "Permission"
Cohesion: 0.12
Nodes (17): context(), getters_return_what_was_given(), require_allows_what_the_role_has(), require_returns_forbidden_otherwise(), TenantContext, Permission, .ALL, AuditView (+9 more)

### Community 163 - "CI Integration Test Job Config"
Cohesion: 0.17
Nodes (12): BOOTSTRAP_URL, MIGRATION_URL, RUNTIME_URL, test, image, options, ports, redis (+4 more)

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

### Community 171 - "user.rs"
Cohesion: 0.12
Nodes (7): Email, email_is_trimmed_and_lowercased(), MAX_EMAIL_CHARS, Password, password_debug_is_redacted(), MAX_PASSWORD_CHARS, MIN_PASSWORD_CHARS

### Community 172 - "compilerOptions"
Cohesion: 0.12
Nodes (16): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, lib, module, moduleDetection, noEmit, noFallthroughCasesInSwitch (+8 more)

### Community 174 - "AskPage.tsx"
Cohesion: 0.18
Nodes (11): DocumentFilterPicker(), AnswerView(), AskPage(), AskWorkspace(), submit(), isStreamErrorPayload(), SourceCardList(), useRagStream() (+3 more)

### Community 175 - "Docker Compose OTel Collector Service"
Cohesion: 0.33
Nodes (6): command, image, ports, profiles, volumes, otel-collector

### Community 176 - "volumes"
Cohesion: 0.29
Nodes (7): volumes, docling_cache, grafana_data, minio_data, postgres_data, prometheus_data, redis_data

### Community 177 - "Eval Corpus: Platform Error Catalog"
Cohesion: 0.33
Nodes (6): ERR-404Q Queue Not Found, ERR-409D Duplicate Request, ERR-429R Rate Limited, ERR-503X Upstream Unavailable, Error Catalog, API v2.1 Rate Limits

### Community 178 - "CI Workflow Trigger Events"
Cohesion: 0.40
Nodes (5): on, pull_request, push, branches, branches

### Community 180 - "Eval Corpus: Employee Leave Policy"
Cohesion: 0.40
Nodes (5): PTO (Paid Time Off), Annual Leave and Carryover, Leave Policy, Parental Leave Policy, Sick Leave Policy

### Community 181 - "failure_injection.rs"
Cohesion: 0.13
Nodes (9): StorageError, Backend, InvalidKey, NotFound, Unavailable, WriterClosed, ObjectWriter, FailingStorage (+1 more)

### Community 182 - "failure_injection.rs"
Cohesion: 0.07
Nodes (12): audit_trail_records_lifecycle_actions_supports_filters_and_cursor_pagination(), FailEmbedMode, RateLimited429, SlowTimeout, FailingEmbedder, redis_is_live(), redis_outage_degrades_gracefully_and_outbox_recovers_when_redis_returns(), cross_tenant_access_returns_identical_404_no_existence_oracle() (+4 more)

### Community 184 - "Eval Corpus: Conduct & Whistleblower Rules"
Cohesion: 0.50
Nodes (4): Rule: Whistleblower Reports, Code of Conduct, Conflicts of Interest Policy, Speaking Up and Ethics Line

### Community 185 - "Eval Corpus: Pump & Valve SKU Specs"
Cohesion: 0.50
Nodes (4): SKU-5120 Blocked Rotor Diagnostic, SKU-5120 Circulation Pump Specification, SKU-4471 Sealing Ring Maintenance Policy, SKU-4471 Pressure Relief Valve Specification

### Community 198 - "refresh"
Cohesion: 0.47
Nodes (8): find_rotated(), insert(), revoke_family(), revoke_family_by_token_hash(), revoke_family_of_token(), rotate(), TokenOwner, refresh()

### Community 203 - "Implementation"
Cohesion: 0.17
Nodes (12): ErrorEnvelope, API and auth infrastructure, App scaffold, Frontend Phase 1 - Completed Work, Implementation, Remediation Applied, Routing and shared UI, Tests Added (+4 more)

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
Cohesion: 0.36
Nodes (8): app_runtime_cannot_update_or_delete_usage_records(), ask_path(), DOC_TEXT, url_encode(), usage_date_range_filtering_and_validation(), usage_path(), usage_rbac_matrix_owner_admin_member_viewer(), usage_summary_aggregates_tokens_models_and_cost_accurately()

### Community 211 - "api"
Cohesion: 0.28
Nodes (9): build, context, dockerfile, worker, build, build, entrypoint, env_file (+1 more)

### Community 214 - "Implementation"
Cohesion: 0.25
Nodes (8): Auth context, Frontend Phase 2 - Completed Work, Implementation, Login and registration forms, Multi-tab auth coordination, Tenant onboarding, Tests Added, Verification

### Community 218 - ".oxlintrc.json"
Cohesion: 0.33
Nodes (5): plugins, rules, react/only-export-components, react/rules-of-hooks, $schema

### Community 220 - "web"
Cohesion: 0.33
Nodes (6): run, web, working-directory, defaults, name, runs-on

## Knowledge Gaps
- **228 isolated node(s):** `Transient`, `Permanent`, `InvalidResponse`, `Stopped`, `Transient` (+223 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1160 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **21 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppError` connect `Common Application Error Handling` to `rag_service.rs`, `Auth Handlers & Client IP`, `promotion.rs`, `document_service.rs`, `ingestion_repo.rs`, `Tenant Schema Promotion Service`, `audit_service.rs`, `rate_limiter.rs`, `ai/mod.rs`, `Document HTTP Handlers`, `Tenant Quotas Domain & Enforcement`, `JWT Access Token Service`, `Promote-Tenant Operator CLI`, `search_service.rs`, `provision_service.rs`, `repositories/search_repo.rs`, `HTTP Middleware, Timeouts & Metrics`, `Transactional Outbox Publisher Worker`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `Rate Limiter & Config Wiring`, `Membership Service & Transactional Audit`, `Document Filenames & Title Domain`, `tenants.rs`, `Tenant Repository & Service`, `RAG & Search HTTP Handlers`, `domain/search.rs`, `Database Scoped Transaction Helpers`, `Validated Chunk Schema Routing`, `Tenant Access Resolver Middleware`, `Streaming Upload Hash & Validator`, `ChunkTarget`, `Member Management HTTP Handlers`, `auth_service.rs`, `Argon2id Password Hashing Service`, `handlers/usage.rs`, `user_repo.rs`, `Chunked Upload Validator State Machine`, `Invitation HTTP Handlers`, `Document Status & Text Sanitization`, `metrics.rs`, `Audit Log Query HTTP Handlers`, `Document Format & Domain Primitives`, `ContentHash`, `object_key.rs`, `pdf_parser.rs`, `Permission`, `user.rs`, `refresh`, `map_db_error`?**
  _High betweenness centrality (0.150) - this node is a cross-community bridge._
- **What connects `Transient`, `Permanent`, `InvalidResponse` to the rest of the system?**
  _228 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `rag_service.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.059244126659857 - nodes in this community are weakly interconnected._
- **Why does `AppState` connect `Application State & API v1 Routers` to `rag_service.rs`, `Auth Handlers & Client IP`, `promotion.rs`, `document_service.rs`, `ingestion_repo.rs`, `audit_service.rs`, `duration`, `duration`, `ai/mod.rs`, `Embedding Provider & Batch Engine`, `Document HTTP Handlers`, `Tenant Quotas Domain & Enforcement`, `JWT Access Token Service`, `search_service.rs`, `Document Chunker Core & Tests`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `Common Application Error Handling`, `Rate Limiter & Config Wiring`, `AppConfig & Sub-Config Validation`, `Membership Service & Transactional Audit`, `tenants.rs`, `Tenant Repository & Service`, `Circuit Breaker State Machine`, `RAG & Search HTTP Handlers`, `Ingestion Failure Codes & Kinds`, `Integration TestApp Harness`, `Worker Task Supervisor & Heartbeats`, `Redis Query Embedding Cache`, `Tenant Access Resolver Middleware`, `Test Harness HTTP & Log Capture`, `Member Management HTTP Handlers`, `auth_service.rs`, `Argon2id Password Hashing Service`, `handlers/usage.rs`, `user_repo.rs`, `Invitation HTTP Handlers`, `metrics.rs`, `Auth HTTP Request Extractors`, `Audit Log Query HTTP Handlers`, `Storage Backend Factory`, `object_key.rs`, `pdf_parser.rs`, `refresh`?**
  _High betweenness centrality (0.106) - this node is a cross-community bridge._
- **Should `Auth Handlers & Client IP` be split into smaller, more focused modules?**
  _Cohesion score 0.08853410740203194 - nodes in this community are weakly interconnected._
- **Why does `EmbeddingProvider` connect `Embedding Provider & Batch Engine` to `Ingestion Pipeline Integration Tests`, `OpenAI Embeddings HTTP Client`, `ai/mod.rs`, `ingestion_support.rs`, `Application State & API v1 Routers`, `Deterministic Fake Embedder`, `integration/search.rs`, `failure_injection.rs`?**
  _High betweenness centrality (0.012) - this node is a cross-community bridge._
- **Should `integration/auth.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.08418079096045197 - nodes in this community are weakly interconnected._