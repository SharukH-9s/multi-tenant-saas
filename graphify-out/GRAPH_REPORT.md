# Graph Report - portfolio-engine  (2026-12-23)

## Corpus Check
- 296 files · ~233,720 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 12 file(s) not represented in the graph (top: (none) 7, .conf 2, .example 1)

## Summary
- 4335 nodes · 11583 edges · 180 communities (163 shown, 17 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 481 edges (avg confidence: 0.86)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `21e01dc2`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- domain/rag.rs
- Auth Handlers & Client IP
- integration/auth.rs
- seed_search.rs
- ChunkTarget
- Ingestion RLS & Pool Security Tests
- Document & PDF Parsing Engine
- document_repo.rs
- OpenAI LLM Client & Streaming
- AppConfig
- Tenant Schema Promotion Service
- TenantContext
- audit_service.rs
- Configuration Loading & Validation Tests
- integration/search_repo.rs
- Ingestion Pipeline Integration Tests
- OpenAI Embeddings HTTP Client
- Document Storage Integration Tests
- rag_service.rs
- LlmError
- rag_support.rs
- ai/mod.rs
- ErrorBanner
- 1. Shared Core (`apps/web/src/lib/`)
- handlers/documents.rs
- quota.rs
- JWT Access Token Service
- Promote-Tenant Operator CLI
- search_service.rs
- client.ts
- Document Chunker Core & Tests
- docling
- AppState
- HTTP Middleware, Timeouts & Metrics
- Transactional Outbox Publisher Worker
- Ingestion Pipeline Service
- HTTP Router & Route Wiring
- common-errors/src/lib.rs
- orphans.rs
- client_ip.rs
- ingestion.rs
- .handle_table
- Rate Limiter & Config Wiring
- search_eval.rs
- tenant_repo.rs
- Document Filenames & Title Domain
- Telemetry, OTLP & Prometheus Setup
- cross_tenant_search.rs
- ParseError
- Text Normalization & Markdown Parsing
- ingestion_support.rs
- Circuit Breaker State Machine
- Common Storage Trait & Local Tests
- handlers/rag.rs
- domain/search.rs
- ingestion_repo.rs
- extractors.rs
- tenants.rs
- Database Scoped Transaction Helpers
- Object Store Storage Backend
- router.tsx
- members.rs
- handlers/invitations.rs
- k6 Search & RAG Load Scripts
- OpenTelemetry Collector Configuration
- provision_dedicated_schema.rs
- Method
- Worker Task Supervisor & Heartbeats
- ingestion_retry.rs
- Redis Query Embedding Cache
- Validated Chunk Schema Routing
- Outbox Publisher Integration Tests
- Tenant Access Resolver Middleware
- Streaming Upload Hash & Validator
- deserialize
- bench_promotion.rs
- stream_slots.rs
- bench_search.rs
- devDependencies
- integration/tenant_resolver.rs
- promotion.rs
- Per-Tenant Rate Limiting & Fallback
- auth_service.rs
- TenantPlan
- eslint.config.js
- Argon2id Password Hashing Service
- Redis Streams Ingestion Consumer
- Redis Streams Messaging Client
- handlers/usage.rs
- docling_mapper.rs
- user_repo.rs
- Search HTTP Contract Tests
- Ingestion Stream Event Schema
- common/mod.rs
- DocumentsPage.tsx
- refreshCoordinator.ts
- .finish
- Redis Streams Integration Tests
- figure_filter.rs
- refresh_token_repo.rs
- map_db_error
- LeaseExpiringEmbedder
- Document Status & Text Sanitization
- common-auth/src/lib.rs
- reconcile-orphans CLI and Deep CronJob
- core-journey.spec.ts
- scripts
- EmbeddingError
- Audit Log Query HTTP Handlers
- MockXMLHttpRequest
- Implementation
- Section
- Implementation
- Document Format & Domain Primitives
- RagOperation
- cross_tenant_documents.rs
- FailingEmbedder
- Multi-Tenant AI SaaS Platform (portfolio-engine)
- Fixture
- usage_repo.rs
- RagConfig
- volumes
- CI Environment Variables
- Docker Compose Grafana Service
- Prometheus Alerting Rules
- Prometheus Scrape Configuration
- with
- Frontend Phase 0 - Completed Work
- Grafana Dashboard Provisioning
- Implementation
- arc
- parse_pdf_isolated
- package.json
- handlers/health.rs
- Grafana Prometheus Datasource Config
- vite.config.ts
- types.ts
- FailureCode
- parse_verification_outcome
- jobs
- Docker Compose PostgreSQL Service
- Cargo Workspace Crate Manifests
- statuscode
- tenant-saas-worker Supervised Tasks
- ProcessOutcome
- redis
- integration/search.rs
- compilerOptions
- build
- CI Workflow Toolchain Steps
- CI PostgreSQL Service Config
- Docker Compose MinIO Service
- Search Evaluation Dataset v1
- PostgreSQL RLS Policy Security Tests
- pdf_parser.rs
- CI Integration Test Job Config
- CorruptReason
- services
- Docker Compose Service Healthchecks
- Docker Compose Prometheus Service
- compilerOptions
- AskPage.tsx
- CI Workflow Trigger Events
- failure_injection.rs
- Bash Backup & Restore Drill Script
- GroupedFilterReport<'a>
- SettingsPage.tsx
- depends_on
- worker
- integration/usage.rs
- api
- .oxlintrc.json
- web
- tsconfig.json

## God Nodes (most connected - your core abstractions)
1. `AppError` - 308 edges
2. `AppState` - 174 edges
3. `Tx` - 75 edges
4. `StorageError` - 60 edges
5. `TenantContext` - 57 edges
6. `load()` - 46 edges
7. `mock_env()` - 43 edges
8. `LlmError` - 42 edges
9. `EmbeddingError` - 38 edges
10. `ParseError` - 36 edges

## Surprising Connections (you probably didn't know these)
- `Tenant-keyed document API` --references--> `applyPageLimit()`  [INFERRED]
  frontend_phases/phase 3 works.md → apps/web/src/lib/api/documents.ts
- `Document list contract` --references--> `DocumentResponse`  [INFERRED]
  frontend_phases/phase 0 works.md → apps/web/src/lib/api/types.ts
- `Ask workspace` --references--> `ApiError`  [INFERRED]
  frontend_phases/phase 4 works.md → apps/web/src/lib/api/errors.ts
- `5. Document Detail, Search Limit & Standard Verified RAG (`apps/web/src/features/documents/`, `search/`, `ask/`)` --references--> `askRag()`  [INFERRED]
  frontend_phases/phase 6 plan.md → apps/web/src/features/ask/api.ts
- `7. Audit Logs (`apps/web/src/features/audit/`)` --references--> `listAuditLogs()`  [INFERRED]
  frontend_phases/phase 6 plan.md → apps/web/src/features/audit/api.ts

## Import Cycles
- 1-file cycle: `crates/common-auth/src/permission.rs -> crates/common-auth/src/permission.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/token.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/role.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/refresh.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/password.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/ai/embedding.rs -> apps/tenant-saas/src/ai/mod.rs -> apps/tenant-saas/src/ai/embedding.rs`
- 2-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/quota.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/tenant.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/user.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/document.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/document.rs`
- 2-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 2-file cycle: `crates/common-storage/src/lib.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/workers/ingestion_consumer.rs -> apps/tenant-saas/src/workers/supervisor.rs -> apps/tenant-saas/src/workers/ingestion_consumer.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/chunk.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/chunk.rs`
- 2-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/event.rs`
- 3-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 3-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 3-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/streams.rs -> crates/common-messaging/src/event.rs`

## Communities (180 total, 17 thin omitted)

### Community 0 - "domain/rag.rs"
Cohesion: 0.13
Nodes (39): assemble_context(), assemble_context_deduplicates_and_enforces_token_budget(), assemble_context_truncates_oversized_first_chunk_instead_of_dropping_all(), AssembledContext, AssembledSource, assess_grounding_risk(), assess_grounding_risk_triggers_on_high_risk_patterns_and_skips_simple_lookups(), build_prompts() (+31 more)

### Community 1 - "Auth Handlers & Client IP"
Cohesion: 0.09
Nodes (33): ClientIp, clear_refresh_cookie(), cookie_mode_requires_the_exact_opt_in_header(), CredentialsRequest, csrf_validation_configured_origin_is_authoritative_and_checks_scheme(), csrf_validation_gates_forwarded_host_and_enforces_https_when_cookie_secure(), csrf_validation_rejects_cross_site_mismatched_duplicate_and_missing_signals(), is_cookie_mode() (+25 more)

### Community 2 - "integration/auth.rs"
Cohesion: 0.14
Nodes (33): cookie_mode_login_refresh_and_logout_rotates_and_revokes_without_bearer(), cookie_mode_refresh_and_logout_reject_csrf_requests(), error_shape(), every_login_failure_looks_the_same(), get_me(), LOGIN, login_returns_tokens(), LOGOUT (+25 more)

### Community 3 - "seed_search.rs"
Cohesion: 0.21
Nodes (15): begin_tenant_tx(), DIM, insert_chunks(), insert_document(), insert_tenant_and_membership(), insert_user(), l2_normalize_f64(), main() (+7 more)

### Community 4 - "ChunkTarget"
Cohesion: 0.17
Nodes (18): ChunkTarget, Shared, Candidate, RankedOrQuery, count_for_document(), delete_for_document(), NewChunk, replace_for_document() (+10 more)

### Community 5 - "Ingestion RLS & Pool Security Tests"
Cohesion: 0.11
Nodes (43): app_runtime_cannot_delete_jobs_or_update_chunks(), backfill_gives_a_pending_document_one_job_and_one_event(), CHECK_VIOLATION, chunk_embedding_must_have_1536_dimensions(), chunk_position_is_unique_per_document(), chunk_with_unknown_tenant_document_pair_violates_composite_fk(), chunks_are_isolated_between_tenants(), chunks_fail_closed_without_tenant_context() (+35 more)

### Community 6 - "Document & PDF Parsing Engine"
Cohesion: 0.07
Nodes (46): BOM, bom_and_control_chars_are_removed(), build_minimal_pdf(), CORRUPT, corrupt_pdf_is_corrupt(), CRLF, crlf_is_normalized(), EMPTY_PDF (+38 more)

### Community 7 - "document_repo.rs"
Cohesion: 0.08
Nodes (45): claim_due_orphans(), claim_stuck_deleting_documents(), clear_orphan(), Cursor, dead_letter_orphan(), defer_orphan(), DocumentRow, DocumentStorageTotals (+37 more)

### Community 8 - "OpenAI LLM Client & Streaming"
Cohesion: 0.07
Nodes (32): ReceiverStream, api_version_appended_when_set(), ApiUsage, auth_failure_logs_env_var_never_secret(), build_chat_completions_url(), build_request_body_omits_temperature_when_none(), client(), complete_parses_content_finish_reason_and_usage() (+24 more)

### Community 9 - "AppConfig"
Cohesion: 0.12
Nodes (12): AppConfig, AppSettings, CacheConfig, ConfigError, Missing, Validation, is_valid_http_base_url(), is_valid_http_origin() (+4 more)

### Community 10 - "Tenant Schema Promotion Service"
Cohesion: 0.08
Nodes (52): acquire_exclusive_lock(), batched_keyset_copy(), CatchupSummary, CHUNK_COPY_COLUMNS, CHUNK_COPY_COLUMNS_D, CHUNK_COPY_COLUMNS_P, classify_preflight(), cleanup_public_chunks() (+44 more)

### Community 11 - "TenantContext"
Cohesion: 0.27
Nodes (5): context(), getters_return_what_was_given(), require_allows_what_the_role_has(), require_returns_forbidden_otherwise(), TenantContext

### Community 12 - "audit_service.rs"
Cohesion: 0.05
Nodes (54): all_audit_actions_roundtrip_str_and_serde(), AuditAction, .ALL, DocumentDeleted, DocumentRetried, DocumentUploaded, MemberInvited, MemberJoined (+46 more)

### Community 13 - "Configuration Loading & Validation Tests"
Cohesion: 0.13
Nodes (44): auth_cookie_config_rejects_invalid_values(), auth_cookie_secure_can_be_overridden_in_production(), auth_overrides_are_applied(), custom_env_overrides_defaults(), docling_and_vision_config_validation(), fails_when_chunk_overlap_not_less_than_target(), fails_when_database_url_is_missing(), fails_when_embedding_dim_is_not_1536() (+36 more)

### Community 14 - "integration/search_repo.rs"
Cohesion: 0.28
Nodes (19): apply_settings_enables_relaxed_order_iterative_scan(), chunk_id(), ctx(), document_filter_limits_both_branches_and_does_not_leak(), embed(), hydrate_extracts_snippet_around_partial_match_in_long_chunk(), hydrate_returns_plain_snippet_and_drops_deleted_documents(), ingest_extra() (+11 more)

### Community 15 - "Ingestion Pipeline Integration Tests"
Cohesion: 0.07
Nodes (19): corrupt_pdf_fixture(), create_fixture(), document_deleted_after_claim_before_persist(), duplicate_after_forced_reprocess(), empty_text_layer_pdf(), event_cross_tenant_mismatch_poison(), FIXTURE_CORRUPT_PDF, FIXTURE_EMPTY_PDF (+11 more)

### Community 16 - "OpenAI Embeddings HTTP Client"
Cohesion: 0.09
Nodes (34): api_version_is_appended_as_query_param(), auth_failure_logs_the_env_var_name_but_never_the_key(), bad_bodies_are_invalid_responses(), BODY_SLACK_BYTES, BYTES_PER_VALUE, connect_error_is_transient(), CONNECT_TIMEOUT, DEFAULT_BASE_URL (+26 more)

### Community 17 - "Document Storage Integration Tests"
Cohesion: 0.09
Nodes (7): happy_path_upload_per_format_and_metadata(), InternalErrorStorage, sha256_hex(), SlowBeginStorage, VALID_MD, VALID_PDF, VALID_TXT

### Community 18 - "rag_service.rs"
Cohesion: 0.11
Nodes (32): RequestContext, estimate_cost_and_formatting_are_exact(), estimate_cost_usd(), format_cost_numeric(), RagQuery, ask(), ask_stream(), DEFAULT_RETRY_BACKOFF (+24 more)

### Community 19 - "LlmError"
Cohesion: 0.06
Nodes (25): fake_llm_cites_present_sources_and_streams_identical_text(), FakeLlm, LlmCompletion, LlmError, InvalidResponse, Permanent, Transient, LlmProvider (+17 more)

### Community 20 - "rag_support.rs"
Cohesion: 0.06
Nodes (44): LlmStreamEvent, Delta, Done, Usage, PROMPT_VERSION, embedding_429_and_timeout_degrade_to_lexical_only_and_llm_429_opens_breaker(), graceful_shutdown_flips_readiness_drains_http_cancels_sse_and_closes_db_pool(), ask_end_to_end_dedicated_schema_routes_retrieval_and_cites_correctly() (+36 more)

### Community 21 - "ai/mod.rs"
Cohesion: 0.06
Nodes (36): fake_vision_generates_deterministic_description_and_usage(), FakeVision, LlmUsage, build_embedder(), build_llm(), build_vision(), build_vision_handles_disabled_fake_and_openai_fallbacks(), builds_fake_by_default() (+28 more)

### Community 22 - "ErrorBanner"
Cohesion: 0.10
Nodes (39): AccessRestricted(), EmptyState(), ErrorBanner(), AuditLogsPage(), useAuth(), LoginPage(), RegisterPage(), inviteMember() (+31 more)

### Community 23 - "1. Shared Core (`apps/web/src/lib/`)"
Cohesion: 0.09
Nodes (39): AppShell(), AppShellProps, AUDIT_ACTIONS, AUDIT_RESOURCE_TYPES, AuditLogFilters, auditLogsKey(), listAuditLogs(), ListAuditLogsParams (+31 more)

### Community 24 - "handlers/documents.rs"
Cohesion: 0.14
Nodes (17): RequestAuditMeta, TenantCtx, BODY_LIMIT_HEADROOM, delete_document(), doc_response(), document_list_response_exposes_safe_failure_code(), DocumentResponse, DocumentStatusResponse (+9 more)

### Community 25 - "quota.rs"
Cohesion: 0.08
Nodes (33): check_monthly_ai_quota(), check_storage_quota(), monthly_ai_quota_enforces_tokens_and_optional_usd_cap(), MonthlyAiUsage, PlanLimits, QuotaDecision, Allowed, Denied (+25 more)

### Community 26 - "JWT Access Token Service"
Cohesion: 0.10
Nodes (26): ACCESS_TOKEN_TYPE, AccessClaims, alg_none_token_is_rejected(), AuthenticatedPrincipal, debug_output_hides_the_secret(), every_token_gets_a_unique_id(), expired_token_is_rejected(), garbage_is_rejected() (+18 more)

### Community 27 - "Promote-Tenant Operator CLI"
Cohesion: 0.14
Nodes (27): Args, build_owner_pool(), cleanup_with_dry_run_and_custom_knobs_parses(), conflicting_modes_and_misplaced_flags_are_rejected(), default_promote_uses_tenant_uuid_schema_name(), describe_app_error(), do_cleanup(), do_fence() (+19 more)

### Community 28 - "search_service.rs"
Cohesion: 0.22
Nodes (10): ResultItem, SearchResponse, embed_query(), meta_string_vec(), meta_u32(), search(), search_with_options(), SearchHit (+2 more)

### Community 29 - "client.ts"
Cohesion: 0.10
Nodes (25): apiRequestOnce(), ApiRequestOptions, isRefreshablePath(), NON_REFRESHABLE_PATHS, responseToApiError(), ApiError, fallbackMessage(), parseApiError() (+17 more)

### Community 30 - "Document Chunker Core & Tests"
Cohesion: 0.15
Nodes (31): atomic_markdown_table_stays_intact_with_table_element_type(), big_text(), bpe(), chunker(), ChunkerConfig, distinct_sections_never_merge_and_overlap_never_crosses_sections(), doc(), EMBEDDING_VERSION (+23 more)

### Community 31 - "docling"
Cohesion: 0.13
Nodes (15): cap_drop, cpus, environment, image, mem_limit, ports, security_opt, tmpfs (+7 more)

### Community 32 - "AppState"
Cohesion: 0.12
Nodes (13): AppState, router(), router(), router(), invitations_router(), tenant_invitations_router(), router(), router() (+5 more)

### Community 33 - "HTTP Middleware, Timeouts & Metrics"
Cohesion: 0.10
Nodes (13): app(), app_error_bodies_gain_request_id(), body_json(), enforce_route_timeout(), fail(), from_llm_timeout_covers_retry_and_floor(), InFlightGuard, inject_request_id() (+5 more)

### Community 34 - "Transactional Outbox Publisher Worker"
Cohesion: 0.15
Nodes (18): backlog(), claim_batch(), dead_letter(), insert(), mark_published(), OutboxRow, purge_published(), release() (+10 more)

### Community 35 - "Ingestion Pipeline Service"
Cohesion: 0.18
Nodes (33): ParsedDocument, ClaimedJob, caption_figure_with_retry(), caption_figures(), check_pre_embed_quota(), chunk_document(), download(), embed() (+25 more)

### Community 36 - "HTTP Router & Route Wiring"
Cohesion: 0.11
Nodes (16): build_router(), cookie_logout_does_not_require_a_bearer_token(), cookie_refresh_rejects_cross_site_requests_before_database_access(), dependencies_is_503_without_database(), document_routes_exist_and_require_auth(), get_status(), invitation_routes_exist_and_require_auth(), liveness_is_ok_without_database() (+8 more)

### Community 37 - "common-errors/src/lib.rs"
Cohesion: 0.07
Nodes (24): ApiJson<T>, AppError, BadRequest, Conflict, Database, ExternalService, Forbidden, Internal (+16 more)

### Community 38 - "orphans.rs"
Cohesion: 0.22
Nodes (7): reconcile_runtime(), orphan_row_with_missing_key_is_cleared(), pass1_skips_live_keys_and_dead_letters_at_max_attempts(), pending_document_object_survives_pass(), RECONCILE_GLOBAL, referenced_object_survives_deep_pass(), stuck_deleting_document_is_finalized()

### Community 39 - "client_ip.rs"
Cohesion: 0.16
Nodes (17): collect_xff_header(), hops_one_picks_from_right(), hops_two_picks_further_left(), hops_zero_ignores_xff(), invalid_xff_entry_falls_back_to_peer(), ipv4_mapped_ipv6_unwraps_to_ipv4(), ipv6_is_keyed_by_64_prefix(), ipv6_prefix_64() (+9 more)

### Community 40 - "ingestion.rs"
Cohesion: 0.11
Nodes (15): ALL_STATUSES, job_status_round_trips(), JobStatus, Cancelled, Failed, Pending, Processing, RetryScheduled (+7 more)

### Community 41 - ".handle_table"
Cohesion: 0.22
Nodes (11): clean_inline_text(), DoclingPicture, DoclingProv, DoclingRef, DoclingTable, DoclingText, infer_heading_level(), is_furniture() (+3 more)

### Community 42 - "Rate Limiter & Config Wiring"
Cohesion: 0.10
Nodes (16): AUTH_TOKEN_BUCKET_SCRIPT, dead_redis_fails_open_and_trips_circuit_breaker(), disconnected_limiter_allows_auth_but_enforces_local_tenant_fallback(), hash_email(), hash_email_contains_no_raw_email_parts(), hash_email_is_case_insensitive_and_trimmed(), HEADER_RL_LIMIT, HEADER_RL_REMAINING (+8 more)

### Community 43 - "search_eval.rs"
Cohesion: 0.16
Nodes (23): eval_dir(), EvalQuery, f(), Found, ideal_grades_for_corpus(), ingest_corpus(), Label, load_queries() (+15 more)

### Community 44 - "tenant_repo.rs"
Cohesion: 0.17
Nodes (19): acquire_chunk_write_target(), ChunkWriteTarget, Fenced, Ready, count_owned(), get_by_id(), get_plan_in_tx(), insert() (+11 more)

### Community 45 - "Document Filenames & Title Domain"
Cohesion: 0.08
Nodes (12): document_status_round_trips(), DocumentTitle, filename_extension_is_extracted(), filename_keeps_last_component_on_unix_path(), filename_keeps_last_component_on_windows_path(), filename_strips_control_characters(), is_bidi_or_separator(), OriginalFilename (+4 more)

### Community 46 - "Telemetry, OTLP & Prometheus Setup"
Cohesion: 0.12
Nodes (11): build_tracer_provider(), init_prometheus(), init_telemetry(), init_telemetry_is_idempotent_and_renders_prometheus(), init_tracing(), normalize_otlp_endpoint_appends_v1_traces_once(), normalize_otlp_traces_endpoint(), PROMETHEUS_HANDLE (+3 more)

### Community 47 - "cross_tenant_search.rs"
Cohesion: 0.25
Nodes (15): deleted_document_is_never_returned(), document_ids(), every_role_can_search(), foreign_document_id_filter_returns_empty_200(), lexical_search_chunks_fn_fails_closed_across_tenants_and_schemas(), rls_stops_repository_queries_even_with_the_wrong_tenant_bound(), same_file_in_two_tenants_returns_only_the_callers_document(), search() (+7 more)

### Community 48 - "ParseError"
Cohesion: 0.31
Nodes (16): check_xobject_do_graph(), decode(), deref_obj(), load_and_preflight_pdf(), page_ancestors(), ParseError, Corrupt, Empty (+8 more)

### Community 49 - "Text Normalization & Markdown Parsing"
Cohesion: 0.17
Nodes (24): collapse_newlines(), collapses_three_or_more_newlines(), converts_crlf_and_cr(), decompose_pdf_ligatures(), hyphen_join_chains(), hyphen_join_requires_lowercase_both_sides(), is_idempotent(), join_hyphenated() (+16 more)

### Community 50 - "ingestion_support.rs"
Cohesion: 0.11
Nodes (4): Fixture, fixture(), ScriptedEmbedder, unique_worker()

### Community 51 - "Circuit Breaker State Machine"
Cohesion: 0.14
Nodes (13): CircuitBreaker, EPOCH, FAILURE_THRESHOLD, HALF_OPEN_BIT, half_opens_for_single_probe_and_snapshot_is_readonly(), Inner, now_ms(), OPEN_DURATION_MS (+5 more)

### Community 52 - "Common Storage Trait & Local Tests"
Cohesion: 0.21
Nodes (20): abort_before_first_write_leaves_key_absent(), abort_leaves_key_absent(), begin_write_multipart_two_boundaries(), begin_write_one_byte_chunk(), begin_write_small_chunk_uses_single_put(), delete_existing_key_removes_object(), delete_missing_key_is_ok(), dotdot_key_begin_write_is_rejected() (+12 more)

### Community 53 - "handlers/rag.rs"
Cohesion: 0.11
Nodes (12): prometheus(), PROMETHEUS_CONTENT_TYPE, refresh_live_gauges(), ask(), ask_stream(), extract_request_id(), RagAskRequest, SSE_KEEP_ALIVE (+4 more)

### Community 54 - "domain/search.rs"
Cohesion: 0.12
Nodes (26): both_empty_gives_empty(), both_lists_at_rank_two_beat_rank_one_in_one_list(), build_ranked_or_query(), cfg(), chunk_in_both_lists_at_rank_one_scores_double_and_wins(), duplicate_within_one_list_keeps_best_rank_once(), empty_vector_list_gives_lexical_order(), equal_scores_break_by_chunk_id() (+18 more)

### Community 55 - "ingestion_repo.rs"
Cohesion: 0.05
Nodes (48): cancel_for_document(), claim(), ClaimedRow, ClaimResult, Claimed, DocumentGone, Mismatch, NotClaimable (+40 more)

### Community 56 - "extractors.rs"
Cohesion: 0.20
Nodes (5): bearer_token(), headers(), reads_a_bearer_token(), rejects_missing_or_malformed_headers(), TENANT_PARAM

### Community 57 - "tenants.rs"
Cohesion: 0.09
Nodes (19): ActiveOrSuspended, Active, Suspended, MAX_NAME_CHARS, MAX_SLUG_CHARS, MIN_SLUG_CHARS, Slug, TenantName (+11 more)

### Community 58 - "Database Scoped Transaction Helpers"
Cohesion: 0.20
Nodes (18): DatabaseConfig, begin_system_tenant_tx(), begin_tenant_tx(), begin_user_tx(), create_pool(), create_pool_fails_gracefully_with_invalid_host(), dropping_an_uncommitted_tx_clears_settings(), ping() (+10 more)

### Community 59 - "Object Store Storage Backend"
Cohesion: 0.13
Nodes (5): StoredObject, map_os_error(), ObjectStoreBackend, ObjectStoreWriter, parse_path()

### Community 60 - "router.tsx"
Cohesion: 0.06
Nodes (34): dependencies, eventsource-parser@^4.1.3, react@^19.3.1, react-dom@^19.3.1, react-router-dom@^7.18.8, @tanstack/react-query@^5.108.9, AuthContext, AuthContextValue (+26 more)

### Community 61 - "members.rs"
Cohesion: 0.27
Nodes (7): list_members(), MAX_BODY_BYTES, MemberResponse, MembershipResponse, remove_member(), update_member(), UpdateMemberRequest

### Community 62 - "handlers/invitations.rs"
Cohesion: 0.27
Nodes (7): AuthUser, accept_invitation(), InvitationResponse, invite_member(), InviteRequest, list_invitations(), MAX_BODY_BYTES

### Community 63 - "k6 Search & RAG Load Scripts"
Cohesion: 0.08
Nodes (16): ADR-0010, authHeaders, healthTrend, options, QUERIES, ragAskTrend, ragStreamTrend, rateLimitHits (+8 more)

### Community 64 - "OpenTelemetry Collector Configuration"
Cohesion: 0.08
Nodes (23): send_batch_size, timeout, verbosity, exporters, debug, endpoint, endpoint, check_interval (+15 more)

### Community 65 - "provision_dedicated_schema.rs"
Cohesion: 0.19
Nodes (7): DEDICATED_DOC_TEXT, dedicated_schema_end_to_end_and_rls(), DOC_TEXT, drop_schema(), provision_error_mapping_and_non_empty_sql_guard(), provision_full_lifecycle_security_and_e2e_routing(), provision_max_63_byte_schema_is_not_truncated_and_is_idempotent()

### Community 67 - "Worker Task Supervisor & Heartbeats"
Cohesion: 0.10
Nodes (23): heartbeat_alerts(), heartbeat_alerts_thresholds(), HEARTBEAT_EVERY, heartbeat_loop(), HeartbeatAlerts, MAX_RESTART_DELAY, OUTBOX_AGE_WARN_SECS, PENDING_WARN_FACTOR (+15 more)

### Community 68 - "ingestion_retry.rs"
Cohesion: 0.13
Nodes (16): concurrent_retries_create_one_job(), hidden_documents_look_like_missing_ones(), member_cannot_retry_another_members_document(), only_failed_documents_can_be_retried(), owner_admin_and_own_member_can_retry(), retry_after_hint_delays_the_retry(), Team, team() (+8 more)

### Community 69 - "Redis Query Embedding Cache"
Cohesion: 0.13
Nodes (14): cache_key(), cache_key_normalizes_whitespace_case_isolates_tenants_and_hides_query(), CacheLookup, Disabled, Error, Hit, Miss, dead_redis_fails_open_and_trips_breaker() (+6 more)

### Community 70 - "Validated Chunk Schema Routing"
Cohesion: 0.13
Nodes (13): as_str_round_trips(), Dedicated, dedicated_target_returns_schema_qualified_table(), default_for_tenant_produces_valid_39_byte_schema(), from_db_opt_some_invalid_is_internal_error(), from_db_opt_some_valid_gives_dedicated(), is_valid_schema(), MAX_SCHEMA_SUFFIX_LEN (+5 more)

### Community 71 - "Outbox Publisher Integration Tests"
Cohesion: 0.25
Nodes (12): concurrent_publishers_publish_each_event_once(), crash_between_publish_and_mark_publishes_twice(), dead_redis_releases_rows_and_recovery_drains_them(), drain_with(), Harness, insert_event(), OutboxState, payload() (+4 more)

### Community 72 - "Tenant Access Resolver Middleware"
Cohesion: 0.18
Nodes (19): ACTIVE, active_member_of_active_tenant_gets_a_context(), active_member_with_invisible_tenant_is_not_found(), corrupted_schema_name_is_an_internal_error(), decide(), dedicated_schema_is_forwarded_to_chunk_target(), every_role_is_carried_through(), good_row() (+11 more)

### Community 73 - "Streaming Upload Hash & Validator"
Cohesion: 0.14
Nodes (17): ContentHash, EURO, hash_of_known_fixture_matches_external_tool(), invalid_utf8_lone_0xff_in_txt_is_415(), MAX_BYTES, MINIMAL_PDF, nul_byte_in_md_is_415(), pdf_extension_with_text_body_is_415() (+9 more)

### Community 74 - "deserialize"
Cohesion: 0.10
Nodes (10): full_role_permission_matrix(), role_permissions(), ParseRoleError, rank_orders_roles_from_owner_down(), TenantRole, Admin, .ALL, Member (+2 more)

### Community 75 - "bench_promotion.rs"
Cohesion: 0.21
Nodes (13): l2_normalize(), LEXICAL_QUERY, main(), parse_vector_text(), percentile(), run_one_search(), run_one_write(), SearchStats (+5 more)

### Community 76 - "stream_slots.rs"
Cohesion: 0.24
Nodes (4): enforces_per_tenant_cap_without_starving_other_tenants(), pro_and_enterprise_plans_get_scaled_caps(), TenantStreamPermit, TenantStreamSlots

### Community 77 - "bench_search.rs"
Cohesion: 0.23
Nodes (7): DIM, main(), parse_vector(), pct(), perturbed_vec(), print_dist(), Rng

### Community 78 - "devDependencies"
Cohesion: 0.13
Nodes (15): devDependencies, eslint@^10.17.0, jsdom@^29.1.1, msw@^3.0.13, @testing-library/react@^16.3.3, @testing-library/user-event@^14.6.15, @types/react@^19.3.4, @types/react-dom@^19.3.0 (+7 more)

### Community 79 - "integration/tenant_resolver.rs"
Cohesion: 0.11
Nodes (27): Permission, .ALL, AuditView, DocumentsDeleteAny, DocumentsDeleteOwn, DocumentsSearch, DocumentsUpload, MembersManage (+19 more)

### Community 80 - "promotion.rs"
Cohesion: 0.36
Nodes (12): acquire_chunk_write_target_observes_post_cutover_schema_after_waiting(), drop_schema(), fenced_tenant_blocks_ingestion_and_document_delete(), phase5_cleanup_guards_dry_run_and_batched_delete(), phase5_cleanup_tolerates_reingest_and_supports_fence_and_reindex_public(), promote_drains_in_flight_writers_and_prunes_soft_deletes(), promote_error_mapping_and_lock_timeout(), promote_full_lifecycle_preserves_search_and_routes_new_writes() (+4 more)

### Community 81 - "Per-Tenant Rate Limiting & Fallback"
Cohesion: 0.20
Nodes (9): LocalBucket, LocalBucketStore, RateLimitClass, Invite, Rag, Search, Upload, RateLimitInfo (+1 more)

### Community 82 - "auth_service.rs"
Cohesion: 0.16
Nodes (17): token_response_preserves_json_contract_and_omits_cookie_token(), TokenResponse, ACTIVE, build_pair(), login(), logout(), logout_by_refresh_token(), refresh() (+9 more)

### Community 83 - "TenantPlan"
Cohesion: 0.17
Nodes (4): TenantPlan, Enterprise, Free, Pro

### Community 84 - "eslint.config.js"
Cohesion: 0.18
Nodes (10): @eslint/js@^10.0.1, eslint-plugin-react-hooks@^7.1.1, eslint-plugin-react-refresh@^0.5.8, globals@^17.15.1, typescript-eslint@^8.77.0, @eslint/js, eslint-plugin-react-hooks, eslint-plugin-react-refresh (+2 more)

### Community 85 - "Argon2id Password Hashing Service"
Cohesion: 0.16
Nodes (8): correct_password_verifies_and_wrong_one_does_not(), garbage_stored_hash_does_not_verify_or_panic(), length_limits_are_enforced(), PasswordService, PasswordSettings, same_password_gets_a_different_salt_each_time(), service(), unknown_user_never_verifies()

### Community 86 - "Redis Streams Ingestion Consumer"
Cohesion: 0.17
Nodes (10): BACKOFF, dispatch_deliveries(), drain_join_result(), IN_FLIGHT, in_flight_guard_counts_up_and_down(), InFlightGuard, jobs_in_flight(), run() (+2 more)

### Community 87 - "Redis Streams Messaging Client"
Cohesion: 0.09
Nodes (14): StreamError, NoGroup, Protocol, Unavailable, BLOCK_MS, CMD_TIMEOUT, Delivery, delivery() (+6 more)

### Community 88 - "handlers/usage.rs"
Cohesion: 0.18
Nodes (6): async_main(), BACKGROUND_CONNECTIONS, main(), get_usage(), UsageQuery, UsageResponse

### Community 89 - "docling_mapper.rs"
Cohesion: 0.07
Nodes (55): attaches_table_footnotes_and_extracts_picture_children_embedded_text(), BodyItemGeom, BoundingBox, build_header_cells(), clean_table_cell(), compute_page_area_bps(), count_explicit_header_rows(), decode_data_uri() (+47 more)

### Community 90 - "user_repo.rs"
Cohesion: 0.24
Nodes (11): Credentials, find_by_id(), find_credentials(), insert(), list_active_memberships(), MembershipSummary, UserProfile, UserRecord (+3 more)

### Community 91 - "Search HTTP Contract Tests"
Cohesion: 0.26
Nodes (12): ingested(), invalid_requests_are_422(), malformed_json_is_400(), missing_token_is_401(), no_match_is_an_empty_200(), non_member_and_unknown_tenant_are_404(), path(), post() (+4 more)

### Community 92 - "Ingestion Stream Event Schema"
Cohesion: 0.21
Nodes (11): bad_uuid_is_malformed_and_error_hides_the_value(), EVENT_VERSION, EventError, Malformed, UnsupportedVersion, extra_field_is_accepted(), ids(), INGESTION_REQUESTED (+3 more)

### Community 93 - "common/mod.rs"
Cohesion: 0.11
Nodes (6): capture_logs(), INGEST_GLOBAL, LogCapture, LOGS, PASSWORD, TestAppOptions

### Community 94 - "DocumentsPage.tsx"
Cohesion: 0.11
Nodes (42): ConfirmDialog(), StatusBadge(), styles, documentDetailKey(), documentsListPrefix(), pageKey(), pickerKey(), DocumentDetailPage() (+34 more)

### Community 95 - "refreshCoordinator.ts"
Cohesion: 0.09
Nodes (28): server, sourceS1, server, server, tenantA, tenantB, server, server (+20 more)

### Community 96 - ".finish"
Cohesion: 0.29
Nodes (8): exactly_at_max_is_ok(), one_byte_over_max_is_413_raised_on_crossing_chunk(), pdf_header_spans_two_chunks(), trailing_incomplete_utf8_at_end_of_stream_is_415(), truncated_pdf_three_bytes_is_415(), UploadValidator, utf8_three_byte_char_split_at_every_offset(), zero_bytes_is_422_from_finish()

### Community 97 - "Redis Streams Integration Tests"
Cohesion: 0.35
Nodes (12): ack_removes_message_from_pending(), blocking_read_on_empty_stream_returns_empty_not_timeout(), dead_redis_is_unavailable_and_health_is_false(), ensure_group_is_idempotent(), event(), fast_client(), Fixture, garbage_entries_do_not_poison_the_batch() (+4 more)

### Community 98 - "figure_filter.rs"
Cohesion: 0.11
Nodes (34): bboxes_share_horizontal_row(), cap_by_score(), cfg(), CLASSIFICATION_ALLOWLIST, CLASSIFICATION_SKIP_LIST, collect_scored_candidates(), COMPACT_DIMENSION_PX, COMPACT_PAGE_AREA_BPS (+26 more)

### Community 99 - "refresh_token_repo.rs"
Cohesion: 0.49
Nodes (7): find_rotated(), insert(), revoke_family(), revoke_family_by_token_hash(), revoke_family_of_token(), rotate(), TokenOwner

### Community 100 - "map_db_error"
Cohesion: 0.33
Nodes (7): classify_sqlx_error(), is_unavailable_sqlstate(), map_db_error(), pool_closed_stays_database_error(), pool_timed_out_becomes_external_service(), row_not_found_stays_not_found(), transient_sqlstates_are_unavailable()

### Community 102 - "Document Status & Text Sanitization"
Cohesion: 0.18
Nodes (8): DocumentStatus, Deleted, Deleting, Failed, Pending, Processing, Ready, RetryScheduled

### Community 103 - "common-auth/src/lib.rs"
Cohesion: 0.11
Nodes (8): Email, email_is_trimmed_and_lowercased(), MAX_EMAIL_CHARS, Password, password_debug_is_redacted(), MAX_PASSWORD_CHARS, MIN_PASSWORD_CHARS, AuthenticatedPrincipal

### Community 105 - "core-journey.spec.ts"
Cohesion: 0.20
Nodes (5): MockDoc, @axe-core/playwright@^4.14.1, @playwright/test@^1.66.1, @axe-core/playwright, @playwright/test

### Community 106 - "scripts"
Cohesion: 0.22
Nodes (9): scripts, build, dev, lint, preview, test, test:e2e, test:watch (+1 more)

### Community 107 - "EmbeddingError"
Cohesion: 0.04
Nodes (42): BatchEmbedError, BatchEmbedOutcome, Complete, Stopped, BatchEmbedOutput, batches_are_sequential_ordered_and_reported(), batches_respect_per_request_token_budget(), EMBED_BATCH_TOKEN_BUDGET (+34 more)

### Community 109 - "Audit Log Query HTTP Handlers"
Cohesion: 0.30
Nodes (5): AuditCursor, AuditLogItem, AuditLogsQuery, AuditLogsResponse, list_audit_logs()

### Community 111 - "Implementation"
Cohesion: 0.20
Nodes (10): Document library, Failure codes and role actions, Frontend Phase 3 - Completed Work, Implementation, Routing, Status polling, Tenant-keyed document API, Tests Added (+2 more)

### Community 112 - "Section"
Cohesion: 0.16
Nodes (19): Chunk, Chunker, ChunkError, Empty, TooMany, is_pipe_row(), is_pipe_separator_row(), join() (+11 more)

### Community 113 - "Implementation"
Cohesion: 0.20
Nodes (10): Ask workspace, Citation verification, Frontend Phase 4 - Completed Work, Implementation, Ready-document filter, Search, SSE RAG transport, Streaming state machine (+2 more)

### Community 114 - "Document Format & Domain Primitives"
Cohesion: 0.29
Nodes (4): SupportedFormat, Markdown, Pdf, Text

### Community 115 - "RagOperation"
Cohesion: 0.25
Nodes (6): RagOperation, Ask, IngestionEmbed, IngestionVision, Stream, record_citation_metrics()

### Community 116 - "cross_tenant_documents.rs"
Cohesion: 0.24
Nodes (10): captured_logs(), logs_contain_no_object_key_or_content(), concurrent_claims_completions_deletes_and_sweeps_do_not_deadlock(), cross_tenant_access_returns_identical_404_no_existence_oracle(), cross_tenant_doc_id_in_own_tenant_path_returns_404(), direct_sql_with_tenant_b_context_cannot_touch_tenant_a_documents(), direct_sql_without_guc_fails_closed(), forged_context_cannot_reach_another_tenant_rows() (+2 more)

### Community 117 - "FailingEmbedder"
Cohesion: 0.13
Nodes (8): main(), run_migrations(), FailEmbedMode, RateLimited429, SlowTimeout, FailingEmbedder, redis_is_live(), redis_outage_degrades_gracefully_and_outbox_recovers_when_redis_returns()

### Community 119 - "Fixture"
Cohesion: 0.36
Nodes (6): Fixture, sample_figure(), seed_pending_pdf_without_outbox(), vision_captioning_aborts_with_partial_usage_when_lease_lost_between_waves(), vision_captioning_persists_figure_chunks_usage_and_is_searchable(), vision_captioning_retries_transient_errors_and_fails_open_on_outage()

### Community 120 - "usage_repo.rs"
Cohesion: 0.20
Nodes (12): RagOutcome, Cancelled, Failed, NoContext, Succeeded, insert(), ModelUsageRow, monthly_totals() (+4 more)

### Community 122 - "volumes"
Cohesion: 0.14
Nodes (11): Development, Portfolio Engine Web, Production container & Docker Compose, Verification, volumes, docling_cache, grafana_data, minio_data (+3 more)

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

### Community 127 - "with"
Cohesion: 0.40
Nodes (5): with, cache, cache-dependency-path, components, node-version

### Community 128 - "Frontend Phase 0 - Completed Work"
Cohesion: 0.25
Nodes (7): Cookie configuration, Cookie-mode authentication, Document list contract, Frontend Phase 0 - Completed Work, Implementation, Tests Added, Verification

### Community 129 - "Grafana Dashboard Provisioning"
Cohesion: 0.18
Nodes (10): apiVersion, path, providers, disableDeletion, editable, folder, name, options (+2 more)

### Community 130 - "Implementation"
Cohesion: 0.25
Nodes (8): Browser and accessibility testing, CI, Developer documentation, Docker Compose, Frontend Phase 5 - Completed Work, Implementation, Production container, Verification

### Community 131 - "arc"
Cohesion: 0.32
Nodes (6): StorageConfig, build_local(), build_s3(), build_storage(), FileStorage, in_memory_storage()

### Community 132 - "parse_pdf_isolated"
Cohesion: 0.38
Nodes (6): apply_rlimit(), IsolatedParseError, Parse, Subprocess, Timeout, parse_pdf_isolated()

### Community 133 - "package.json"
Cohesion: 0.13
Nodes (14): tailwindcss@^4.3.5, oxlint@^1.98.0, prettier@^3.10.3, @types/node@^26.6.12, typescript@~5.9.3, name, private, type (+6 more)

### Community 134 - "handlers/health.rs"
Cohesion: 0.61
Nodes (3): dependencies(), liveness(), readiness()

### Community 135 - "Grafana Prometheus Datasource Config"
Cohesion: 0.20
Nodes (9): apiVersion, datasources, access, editable, isDefault, name, type, uid (+1 more)

### Community 136 - "vite.config.ts"
Cohesion: 0.40
Nodes (4): @tailwindcss/vite@^4.3.5, @vitejs/plugin-react@^6.3.1, @tailwindcss/vite, @vitejs/plugin-react

### Community 137 - "types.ts"
Cohesion: 0.15
Nodes (27): askRag(), AskOptions, initialState, RagStreamState, StreamPhase, useRagStream(), isMessageStartPayload(), isObject() (+19 more)

### Community 138 - "FailureCode"
Cohesion: 0.07
Nodes (26): failure_codes_match_the_column_regex_and_are_unique(), FailureCode, .ALL, AttemptsExhausted, DatabaseUnavailable, DocumentEmpty, DocumentTooLarge, EmbeddingInvalid (+18 more)

### Community 139 - "parse_verification_outcome"
Cohesion: 0.67
Nodes (4): parse_verification_outcome(), VerificationOutcome, Revised, Verified

### Community 140 - "jobs"
Cohesion: 0.25
Nodes (7): name, runs-on, env, CARGO_TERM_COLOR, jobs, check, name

### Community 141 - "Docker Compose PostgreSQL Service"
Cohesion: 0.22
Nodes (9): POSTGRES_DB, POSTGRES_PASSWORD, POSTGRES_USER, environment, image, ports, shm_size, volumes (+1 more)

### Community 142 - "Cargo Workspace Crate Manifests"
Cohesion: 0.56
Nodes (9): common-auth, common-config, common-database, common-errors, common-messaging, common-storage, common-telemetry, integration-tests (+1 more)

### Community 144 - "statuscode"
Cohesion: 0.05
Nodes (40): unique(), audit_trail_records_lifecycle_actions_supports_filters_and_cursor_pagination(), accept_nonexistent_invitation_returns_404(), invitation_lifecycle_full_flow(), invite_already_active_member_returns_202_and_leaves_membership_intact(), invite_unregistered_email_returns_202_without_enumeration(), spawn(), admin_permissions_and_escalation_rules() (+32 more)

### Community 146 - "ProcessOutcome"
Cohesion: 0.13
Nodes (18): begin_failure_tx(), claim(), finish_failure_tx(), mark_failed(), park_for_retry(), process(), ProcessOutcome, Cancelled (+10 more)

### Community 147 - "redis"
Cohesion: 0.40
Nodes (5): command, image, ports, volumes, redis

### Community 149 - "integration/search.rs"
Cohesion: 0.20
Nodes (15): BadEmbedder, Behaviour, Fail, Sleep, WrongDim, closed_database_pool_is_service_unavailable(), ctx(), failing_and_wrong_dimension_providers_degrade_to_lexical_only() (+7 more)

### Community 151 - "compilerOptions"
Cohesion: 0.09
Nodes (21): compilerOptions, allowArbitraryExtensions, allowImportingTsExtensions, erasableSyntaxOnly, jsx, lib, module, moduleDetection (+13 more)

### Community 152 - "build"
Cohesion: 0.50
Nodes (4): name, needs, runs-on, build

### Community 154 - "CI Workflow Toolchain Steps"
Cohesion: 0.43
Nodes (8): steps, steps, name, run, uses, working-directory, steps, steps

### Community 155 - "CI PostgreSQL Service Config"
Cohesion: 0.25
Nodes (8): POSTGRES_DB, POSTGRES_PASSWORD, POSTGRES_USER, env, image, options, ports, postgres

### Community 156 - "Docker Compose MinIO Service"
Cohesion: 0.25
Nodes (8): MINIO_ROOT_PASSWORD, MINIO_ROOT_USER, command, environment, image, ports, volumes, minio

### Community 158 - "PostgreSQL RLS Policy Security Tests"
Cohesion: 0.46
Nodes (6): app_runtime_permission_restrictions(), guc_scoped_to_tenant_a_cannot_read_or_modify_tenant_b(), invalid_guc_format_fails_safely_never_leaks(), no_guc_set_fails_closed_zero_rows_and_insert_blocked(), parallel_safe_rls_helpers_preserve_isolation_in_parallel_workers(), spawn()

### Community 159 - "pdf_parser.rs"
Cohesion: 0.08
Nodes (28): CappedReadError, TooLarge, Transport, read_capped_bytes(), max_pdf_decompressed_budget(), ParseLimits, preflight_pdf(), build_pdf_parser() (+20 more)

### Community 163 - "CI Integration Test Job Config"
Cohesion: 0.17
Nodes (12): BOOTSTRAP_URL, MIGRATION_URL, RUNTIME_URL, test, image, options, ports, redis (+4 more)

### Community 164 - "CorruptReason"
Cohesion: 0.22
Nodes (9): CorruptReason, EncryptedPdf, InvalidUtf8, MissingMediaBox, NestedStreamFilters, PageTreeCycle, PdfParseError, XObjectCycle (+1 more)

### Community 165 - "services"
Cohesion: 0.13
Nodes (15): entrypoint, image, restart, command, image, ports, profiles, volumes (+7 more)

### Community 166 - "Docker Compose Service Healthchecks"
Cohesion: 0.47
Nodes (9): healthcheck, interval, retries, start_period, test, timeout, healthcheck, healthcheck (+1 more)

### Community 167 - "Docker Compose Prometheus Service"
Cohesion: 0.29
Nodes (7): command, extra_hosts, image, ports, profiles, volumes, prometheus

### Community 172 - "compilerOptions"
Cohesion: 0.12
Nodes (16): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, lib, module, moduleDetection, noEmit, noFallthroughCasesInSwitch (+8 more)

### Community 174 - "AskPage.tsx"
Cohesion: 0.11
Nodes (26): DocumentFilterPicker(), AnswerView(), AskPage(), AskWorkspace(), submit(), isStreamErrorPayload(), SourceCardList(), AskMode (+18 more)

### Community 178 - "CI Workflow Trigger Events"
Cohesion: 0.40
Nodes (5): on, pull_request, push, branches, branches

### Community 181 - "failure_injection.rs"
Cohesion: 0.09
Nodes (12): StorageError, Backend, InvalidKey, NotFound, Unavailable, WriterClosed, FailingStorage, FailingWriter (+4 more)

### Community 203 - "SettingsPage.tsx"
Cohesion: 0.13
Nodes (31): SettingsContent(), exitWorkspace(), handleLeave(), handleSave(), handleSuspend(), SettingsPage(), acceptInvitation(), applyTenantPageLimit() (+23 more)

### Community 204 - "depends_on"
Cohesion: 0.19
Nodes (13): depends_on, docling, minio, minio-init, postgres, redis, condition, condition (+5 more)

### Community 209 - "worker"
Cohesion: 0.20
Nodes (12): env_file, environment, ports, profiles, AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS, DATABASE_MIGRATION_URL, DATABASE_URL, DOCLING_BASE_URL (+4 more)

### Community 210 - "integration/usage.rs"
Cohesion: 0.42
Nodes (8): app_runtime_cannot_update_or_delete_usage_records(), ask_path(), DOC_TEXT, url_encode(), usage_date_range_filtering_and_validation(), usage_path(), usage_rbac_matrix_owner_admin_member_viewer(), usage_summary_aggregates_tokens_models_and_cost_accurately()

### Community 211 - "api"
Cohesion: 0.28
Nodes (9): build, context, dockerfile, worker, build, build, entrypoint, env_file (+1 more)

### Community 218 - ".oxlintrc.json"
Cohesion: 0.33
Nodes (5): plugins, rules, react/only-export-components, react/rules-of-hooks, $schema

### Community 220 - "web"
Cohesion: 0.33
Nodes (6): run, web, working-directory, defaults, name, runs-on

## Knowledge Gaps
- **196 isolated node(s):** `Verified`, `InvalidOrMultiple`, `Missing`, `Deleted`, `Deleting` (+191 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1121 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **17 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppError` connect `common-errors/src/lib.rs` to `domain/rag.rs`, `Auth Handlers & Client IP`, `ChunkTarget`, `document_repo.rs`, `Tenant Schema Promotion Service`, `TenantContext`, `audit_service.rs`, `rag_service.rs`, `ai/mod.rs`, `handlers/documents.rs`, `quota.rs`, `JWT Access Token Service`, `Promote-Tenant Operator CLI`, `search_service.rs`, `AppState`, `HTTP Middleware, Timeouts & Metrics`, `Transactional Outbox Publisher Worker`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `orphans.rs`, `Rate Limiter & Config Wiring`, `tenant_repo.rs`, `Document Filenames & Title Domain`, `handlers/rag.rs`, `domain/search.rs`, `ingestion_repo.rs`, `tenants.rs`, `Database Scoped Transaction Helpers`, `members.rs`, `handlers/invitations.rs`, `Validated Chunk Schema Routing`, `Tenant Access Resolver Middleware`, `Streaming Upload Hash & Validator`, `integration/tenant_resolver.rs`, `auth_service.rs`, `Argon2id Password Hashing Service`, `handlers/usage.rs`, `user_repo.rs`, `.finish`, `refresh_token_repo.rs`, `map_db_error`, `common-auth/src/lib.rs`, `Audit Log Query HTTP Handlers`, `usage_repo.rs`, `ProcessOutcome`, `pdf_parser.rs`?**
  _High betweenness centrality (0.276) - this node is a cross-community bridge._
- **What connects `Verified`, `InvalidOrMultiple`, `Missing` to the rest of the system?**
  _196 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `domain/rag.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.1285024154589372 - nodes in this community are weakly interconnected._
- **Should `Auth Handlers & Client IP` be split into smaller, more focused modules?**
  _Cohesion score 0.0946938775510204 - nodes in this community are weakly interconnected._
- **Should `integration/auth.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13765182186234817 - nodes in this community are weakly interconnected._
- **Should `Ingestion RLS & Pool Security Tests` be split into smaller, more focused modules?**
  _Cohesion score 0.11090225563909774 - nodes in this community are weakly interconnected._
- **Should `Document & PDF Parsing Engine` be split into smaller, more focused modules?**
  _Cohesion score 0.06753246753246753 - nodes in this community are weakly interconnected._