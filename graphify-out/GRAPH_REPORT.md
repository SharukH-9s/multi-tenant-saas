# Graph Report - portfolio-engine  (2026-12-23)

## Corpus Check
- 271 files · ~219,157 words
- Verdict: corpus is large enough that graph structure adds value.
- Unclassified: 12 file(s) not represented in the graph (top: (none) 7, .conf 2, .example 1)

## Summary
- 4143 nodes · 10924 edges · 184 communities (163 shown, 21 thin omitted)
- Extraction: 96% EXTRACTED · 4% INFERRED · 0% AMBIGUOUS · INFERRED: 427 edges (avg confidence: 0.84)
- Token cost: 0 input · 0 output

## Graph Freshness
- Built from commit: `96705427`
- Run `git rev-parse HEAD` and compare to check if the graph is stale.
- Run `graphify update .` after code changes (no API cost).

## Community Hubs (Navigation)
- domain/rag.rs
- Auth Handlers & Client IP
- integration/auth.rs
- promotion.rs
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
- ingestion_repo.rs
- Embedding Provider & Batch Engine
- AppState
- quota.rs
- JWT Access Token Service
- Promote-Tenant Operator CLI
- search_service.rs
- openai_vision.rs
- Document Chunker Core & Tests
- docling
- object_key.rs
- HTTP Middleware, Timeouts & Metrics
- Transactional Outbox Publisher Worker
- Ingestion Pipeline Service
- HTTP Router & Route Wiring
- common-errors/src/lib.rs
- orphans.rs
- provision_service.rs
- rate_limit.rs
- .handle_table
- Rate Limiter & Config Wiring
- search_eval.rs
- AppError
- Document Filenames & Title Domain
- Telemetry, OTLP & Prometheus Setup
- Cross-Tenant RAG Security Tests
- rate_limiter.rs
- Text Normalization & Markdown Parsing
- ingestion_support.rs
- Circuit Breaker State Machine
- Common Storage Trait & Local Tests
- handlers/rag.rs
- domain/search.rs
- ingestion_claim.rs
- assemble_context
- tenants.rs
- Database Scoped Transaction Helpers
- Object Store Storage Backend
- router.tsx
- ingestion_enqueue.rs
- DoclingTableCell
- k6 Search & RAG Load Scripts
- OpenTelemetry Collector Configuration
- ingestion_recovery.rs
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
- documents.integration.test.tsx
- integration/tenant_resolver.rs
- ScriptedEmbedder
- Per-Tenant Rate Limiting & Fallback
- common-auth/src/lib.rs
- duration
- repositories/search_repo.rs
- Argon2id Password Hashing Service
- Redis Streams Ingestion Consumer
- Redis Streams Messaging Client
- pgpooloptions
- docling_mapper.rs
- auth_service.rs
- Search HTTP Contract Tests
- Ingestion Stream Event Schema
- common/mod.rs
- DocumentsPage.tsx
- refreshCoordinator.ts
- Chunked Upload Validator State Machine
- Redis Streams Integration Tests
- figure_filter.rs
- AccessClaims
- map_db_error
- LeaseExpiringEmbedder
- Document Status & Text Sanitization
- user.rs
- reconcile-orphans CLI and Deep CronJob
- TokenService
- scripts
- EmbeddingError
- Audit Log Query HTTP Handlers
- MockXMLHttpRequest
- src/streams.rs
- Section
- fake.rs
- Document Format & Domain Primitives
- metrics.rs
- cross_tenant_documents.rs
- FailingEmbedder
- Multi-Tenant AI SaaS Platform (portfolio-engine)
- Fixture
- usage_repo.rs
- services
- volumes
- CI Environment Variables
- Docker Compose Grafana Service
- Prometheus Alerting Rules
- Prometheus Scrape Configuration
- with
- Mode
- Grafana Dashboard Provisioning
- RagOutcome
- arc
- deserialize
- package.json
- handlers/health.rs
- Grafana Prometheus Datasource Config
- search_schema.rs
- types.ts
- FailureCode
- classify_preflight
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
- MpscStream
- CI Workflow Toolchain Steps
- CI PostgreSQL Service Config
- Docker Compose MinIO Service
- Search Evaluation Dataset v1
- PostgreSQL RLS Policy Security Tests
- pdf_parser.rs
- StoredObject
- CI Integration Test Job Config
- CorruptReason
- otel-collector
- Docker Compose Service Healthchecks
- Docker Compose Prometheus Service
- LogBuf
- compilerOptions
- SearchPage.tsx
- Portfolio Engine Web
- CI Workflow Trigger Events
- failure_injection.rs
- json
- Bash Backup & Restore Drill Script
- GroupedFilterReport<'a>
- react
- depends_on
- worker
- ingest_doc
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
- `fail()` --references--> `AppError`  [EXTRACTED]
  apps/tenant-saas/src/middleware.rs → crates/common-errors/src/lib.rs
- `not_found()` --references--> `AppError`  [EXTRACTED]
  apps/tenant-saas/src/routes.rs → crates/common-errors/src/lib.rs
- `refresh()` --calls--> `generate_refresh_token()`  [INFERRED]
  apps/tenant-saas/src/services/auth_service.rs → crates/common-auth/src/refresh.rs
- `refresh()` --calls--> `set_user_scope()`  [INFERRED]
  apps/tenant-saas/src/services/auth_service.rs → crates/common-database/src/lib.rs
- `list()` --calls--> `begin_tenant_tx()`  [INFERRED]
  apps/tenant-saas/src/services/audit_service.rs → crates/common-database/src/lib.rs

## Import Cycles
- 1-file cycle: `crates/common-auth/src/permission.rs -> crates/common-auth/src/permission.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/chunk.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/chunk.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/user.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/quota.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/tenant.rs -> apps/tenant-saas/src/domain/mod.rs`
- 2-file cycle: `apps/tenant-saas/src/ai/embedding.rs -> apps/tenant-saas/src/ai/mod.rs -> apps/tenant-saas/src/ai/embedding.rs`
- 2-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/token.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/role.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/refresh.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `crates/common-auth/src/lib.rs -> crates/common-auth/src/password.rs -> crates/common-auth/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/domain/document.rs -> apps/tenant-saas/src/domain/mod.rs -> apps/tenant-saas/src/domain/document.rs`
- 2-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 2-file cycle: `crates/common-storage/src/lib.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs`
- 2-file cycle: `apps/tenant-saas/src/workers/ingestion_consumer.rs -> apps/tenant-saas/src/workers/supervisor.rs -> apps/tenant-saas/src/workers/ingestion_consumer.rs`
- 2-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/event.rs`
- 3-file cycle: `crates/common-auth/src/context.rs -> crates/common-auth/src/permission.rs -> crates/common-auth/src/lib.rs -> crates/common-auth/src/context.rs`
- 3-file cycle: `crates/common-storage/src/factory.rs -> crates/common-storage/src/object_store_backend.rs -> crates/common-storage/src/lib.rs -> crates/common-storage/src/factory.rs`
- 3-file cycle: `crates/common-messaging/src/event.rs -> crates/common-messaging/src/lib.rs -> crates/common-messaging/src/streams.rs -> crates/common-messaging/src/event.rs`

## Communities (184 total, 21 thin omitted)

### Community 0 - "domain/rag.rs"
Cohesion: 0.15
Nodes (29): AssembledContext, AssembledSource, assess_grounding_risk(), assess_grounding_risk_triggers_on_high_risk_patterns_and_skips_simple_lookups(), build_verification_prompts(), CitationExtraction, ClaimVerificationReport, collect_valid_source_indices() (+21 more)

### Community 1 - "Auth Handlers & Client IP"
Cohesion: 0.06
Nodes (52): ClientIp, collect_xff_header(), hops_one_picks_from_right(), hops_two_picks_further_left(), hops_zero_ignores_xff(), invalid_xff_entry_falls_back_to_peer(), ipv4_mapped_ipv6_unwraps_to_ipv4(), ipv6_is_keyed_by_64_prefix() (+44 more)

### Community 2 - "integration/auth.rs"
Cohesion: 0.14
Nodes (33): cookie_mode_login_refresh_and_logout_rotates_and_revokes_without_bearer(), cookie_mode_refresh_and_logout_reject_csrf_requests(), error_shape(), every_login_failure_looks_the_same(), get_me(), LOGIN, login_returns_tokens(), LOGOUT (+25 more)

### Community 3 - "promotion.rs"
Cohesion: 0.07
Nodes (49): DEDICATED_DOC_TEXT, dedicated_schema_end_to_end_and_rls(), acquire_chunk_write_target_observes_post_cutover_schema_after_waiting(), drop_schema(), fenced_tenant_blocks_ingestion_and_document_delete(), phase5_cleanup_guards_dry_run_and_batched_delete(), phase5_cleanup_tolerates_reingest_and_supports_fence_and_reindex_public(), promote_drains_in_flight_writers_and_prunes_soft_deletes() (+41 more)

### Community 4 - "ChunkTarget"
Cohesion: 0.22
Nodes (9): ChunkTarget, Shared, count_for_document(), delete_for_document(), NewChunk, replace_for_document(), vector_literal(), complete() (+1 more)

### Community 5 - "Ingestion RLS & Pool Security Tests"
Cohesion: 0.11
Nodes (43): app_runtime_cannot_delete_jobs_or_update_chunks(), backfill_gives_a_pending_document_one_job_and_one_event(), CHECK_VIOLATION, chunk_embedding_must_have_1536_dimensions(), chunk_position_is_unique_per_document(), chunk_with_unknown_tenant_document_pair_violates_composite_fk(), chunks_are_isolated_between_tenants(), chunks_fail_closed_without_tenant_context() (+35 more)

### Community 6 - "Document & PDF Parsing Engine"
Cohesion: 0.06
Nodes (63): BOM, bom_and_control_chars_are_removed(), build_minimal_pdf(), check_xobject_do_graph(), CORRUPT, corrupt_pdf_is_corrupt(), CRLF, crlf_is_normalized() (+55 more)

### Community 7 - "document_repo.rs"
Cohesion: 0.06
Nodes (57): claim_due_orphans(), claim_stuck_deleting_documents(), clear_orphan(), Cursor, dead_letter_orphan(), defer_orphan(), DocumentRow, DocumentStorageTotals (+49 more)

### Community 8 - "OpenAI LLM Client & Streaming"
Cohesion: 0.07
Nodes (34): api_version_appended_when_set(), ApiUsage, auth_failure_logs_env_var_never_secret(), build_request_body_omits_temperature_when_none(), CappedReadError, TooLarge, Transport, client() (+26 more)

### Community 9 - "AppConfig"
Cohesion: 0.13
Nodes (12): AppConfig, AppSettings, CacheConfig, ConfigError, Missing, Validation, is_valid_http_base_url(), is_valid_http_origin() (+4 more)

### Community 10 - "Tenant Schema Promotion Service"
Cohesion: 0.12
Nodes (32): acquire_exclusive_lock(), batched_keyset_copy(), CatchupSummary, CHUNK_COPY_COLUMNS, CHUNK_COPY_COLUMNS_D, CHUNK_COPY_COLUMNS_P, cleanup_public_chunks(), CleanupReport (+24 more)

### Community 11 - "TenantContext"
Cohesion: 0.11
Nodes (17): context(), getters_return_what_was_given(), require_allows_what_the_role_has(), require_returns_forbidden_otherwise(), TenantContext, Permission, .ALL, AuditView (+9 more)

### Community 12 - "audit_service.rs"
Cohesion: 0.05
Nodes (31): all_audit_actions_roundtrip_str_and_serde(), AuditAction, .ALL, DocumentDeleted, DocumentRetried, DocumentUploaded, MemberInvited, MemberJoined (+23 more)

### Community 13 - "Configuration Loading & Validation Tests"
Cohesion: 0.13
Nodes (44): auth_cookie_config_rejects_invalid_values(), auth_cookie_secure_can_be_overridden_in_production(), auth_overrides_are_applied(), custom_env_overrides_defaults(), docling_and_vision_config_validation(), fails_when_chunk_overlap_not_less_than_target(), fails_when_database_url_is_missing(), fails_when_embedding_dim_is_not_1536() (+36 more)

### Community 14 - "integration/search_repo.rs"
Cohesion: 0.28
Nodes (19): apply_settings_enables_relaxed_order_iterative_scan(), chunk_id(), ctx(), document_filter_limits_both_branches_and_does_not_leak(), embed(), hydrate_extracts_snippet_around_partial_match_in_long_chunk(), hydrate_returns_plain_snippet_and_drops_deleted_documents(), ingest_extra() (+11 more)

### Community 15 - "Ingestion Pipeline Integration Tests"
Cohesion: 0.08
Nodes (19): corrupt_pdf_fixture(), create_fixture(), document_deleted_after_claim_before_persist(), duplicate_after_forced_reprocess(), empty_text_layer_pdf(), event_cross_tenant_mismatch_poison(), FIXTURE_CORRUPT_PDF, FIXTURE_EMPTY_PDF (+11 more)

### Community 16 - "OpenAI Embeddings HTTP Client"
Cohesion: 0.15
Nodes (32): api_version_is_appended_as_query_param(), auth_failure_logs_the_env_var_name_but_never_the_key(), bad_bodies_are_invalid_responses(), BODY_SLACK_BYTES, BYTES_PER_VALUE, connect_error_is_transient(), CONNECT_TIMEOUT, DEFAULT_BASE_URL (+24 more)

### Community 17 - "Document Storage Integration Tests"
Cohesion: 0.09
Nodes (7): happy_path_upload_per_format_and_metadata(), InternalErrorStorage, sha256_hex(), SlowBeginStorage, VALID_MD, VALID_PDF, VALID_TXT

### Community 18 - "rag_service.rs"
Cohesion: 0.11
Nodes (32): estimate_cost_and_formatting_are_exact(), estimate_cost_usd(), format_cost_numeric(), RagQuery, ask(), ask_stream(), complete_with_retry(), DEFAULT_RETRY_BACKOFF (+24 more)

### Community 19 - "LlmError"
Cohesion: 0.09
Nodes (15): fake_llm_cites_present_sources_and_streams_identical_text(), FakeLlm, LlmCompletion, LlmError, InvalidResponse, Permanent, Transient, LlmProvider (+7 more)

### Community 20 - "rag_support.rs"
Cohesion: 0.08
Nodes (16): LlmStreamEvent, Delta, Done, Usage, CompleteStep, GatedOk, Ok, Transient (+8 more)

### Community 21 - "ai/mod.rs"
Cohesion: 0.08
Nodes (25): fake_vision_generates_deterministic_description_and_usage(), FakeVision, build_embedder(), build_llm(), build_vision(), build_vision_handles_disabled_fake_and_openai_fallbacks(), builds_fake_by_default(), builds_fake_llm_by_default_and_requires_key_for_openai() (+17 more)

### Community 22 - "ingestion_repo.rs"
Cohesion: 0.12
Nodes (20): claim(), ClaimedRow, ClaimResult, Claimed, DocumentGone, Mismatch, NotClaimable, DocumentForClaim (+12 more)

### Community 23 - "Embedding Provider & Batch Engine"
Cohesion: 0.15
Nodes (21): BatchEmbedError, BatchEmbedOutcome, Complete, Stopped, BatchEmbedOutput, batches_are_sequential_ordered_and_reported(), batches_respect_per_request_token_budget(), EMBED_BATCH_TOKEN_BUDGET (+13 more)

### Community 24 - "AppState"
Cohesion: 0.06
Nodes (44): AppState, RequestAuditMeta, AuthUser, TenantCtx, router(), router(), BODY_LIMIT_HEADROOM, delete_document() (+36 more)

### Community 25 - "quota.rs"
Cohesion: 0.08
Nodes (24): check_monthly_ai_quota(), check_storage_quota(), monthly_ai_quota_enforces_tokens_and_optional_usd_cap(), MonthlyAiUsage, PlanLimits, QuotaDecision, Allowed, Denied (+16 more)

### Community 26 - "JWT Access Token Service"
Cohesion: 0.19
Nodes (18): ACCESS_TOKEN_TYPE, alg_none_token_is_rejected(), debug_output_hides_the_secret(), expired_token_is_rejected(), garbage_is_rejected(), LEEWAY_SECS, now_secs(), refresh_typed_token_is_rejected() (+10 more)

### Community 27 - "Promote-Tenant Operator CLI"
Cohesion: 0.20
Nodes (20): Args, build_owner_pool(), cleanup_with_dry_run_and_custom_knobs_parses(), conflicting_modes_and_misplaced_flags_are_rejected(), default_promote_uses_tenant_uuid_schema_name(), describe_app_error(), do_cleanup(), do_fence() (+12 more)

### Community 28 - "search_service.rs"
Cohesion: 0.16
Nodes (12): ResultItem, search(), SearchRequest, SearchResponse, embed_query(), meta_string_vec(), meta_u32(), search() (+4 more)

### Community 29 - "openai_vision.rs"
Cohesion: 0.12
Nodes (13): build_chat_completions_url(), auth_failure_logs_vision_env_var_never_secret_or_body(), caption_sends_multimodal_payload_and_parses_usage(), client(), decorative_response_is_flagged(), Handler, KEY, LogBuf (+5 more)

### Community 30 - "Document Chunker Core & Tests"
Cohesion: 0.17
Nodes (29): atomic_markdown_table_stays_intact_with_table_element_type(), big_text(), bpe(), chunker(), ChunkerConfig, distinct_sections_never_merge_and_overlap_never_crosses_sections(), doc(), figure_sections_never_merge_with_prose_and_preserve_heading_and_provenance() (+21 more)

### Community 31 - "docling"
Cohesion: 0.13
Nodes (15): cap_drop, cpus, environment, image, mem_limit, ports, security_opt, tmpfs (+7 more)

### Community 32 - "object_key.rs"
Cohesion: 0.60
Nodes (4): for_document(), key_does_not_contain_path_traversal(), key_format_matches_expected_pattern(), key_starts_with_tenants_prefix()

### Community 33 - "HTTP Middleware, Timeouts & Metrics"
Cohesion: 0.11
Nodes (13): app(), app_error_bodies_gain_request_id(), body_json(), enforce_route_timeout(), fail(), from_llm_timeout_covers_retry_and_floor(), InFlightGuard, inject_request_id() (+5 more)

### Community 34 - "Transactional Outbox Publisher Worker"
Cohesion: 0.12
Nodes (18): backlog(), claim_batch(), dead_letter(), insert(), mark_published(), OutboxRow, purge_published(), release() (+10 more)

### Community 35 - "Ingestion Pipeline Service"
Cohesion: 0.15
Nodes (42): EMBEDDING_VERSION, ParsedDocument, ClaimedJob, backoff(), begin_failure_tx(), caption_figures(), check_pre_embed_quota(), chunk_document() (+34 more)

### Community 36 - "HTTP Router & Route Wiring"
Cohesion: 0.12
Nodes (15): build_router(), cookie_logout_does_not_require_a_bearer_token(), cookie_refresh_rejects_cross_site_requests_before_database_access(), dependencies_is_503_without_database(), document_routes_exist_and_require_auth(), get_status(), invitation_routes_exist_and_require_auth(), liveness_is_ok_without_database() (+7 more)

### Community 37 - "common-errors/src/lib.rs"
Cohesion: 0.11
Nodes (7): ApiJson<T>, QuotaExceeded, AppErrorMarker, ErrorBody, ErrorDetail, quota_exceeded_maps_to_429_rate_limited_with_safe_message(), too_many_requests_sets_retry_after_and_marker()

### Community 38 - "orphans.rs"
Cohesion: 0.16
Nodes (5): reconcile_runtime(), orphan_row_with_missing_key_is_cleared(), pass1_skips_live_keys_and_dead_letters_at_max_attempts(), RECONCILE_GLOBAL, stuck_deleting_document_is_finalized()

### Community 39 - "provision_service.rs"
Cohesion: 0.21
Nodes (15): promote_tenant(), begin_owner_tenant_tx(), build_concurrent_index(), build_gin_index(), build_hnsw_index(), DEDICATED_HNSW_INDEX_NAME, DEDICATED_TSV_INDEX_NAME, get_tenant_provision_state() (+7 more)

### Community 40 - "rate_limit.rs"
Cohesion: 0.21
Nodes (18): unique(), admin_permissions_and_escalation_rules(), member_cannot_update_tenant_settings_but_owner_can(), membership_and_tenant_hardening_regressions(), spawn(), user_can_belong_to_multiple_tenants_with_different_roles(), concurrent_requests_do_not_exceed_capacity(), endpoint_buckets_are_isolated() (+10 more)

### Community 41 - ".handle_table"
Cohesion: 0.15
Nodes (17): clean_inline_text(), decode_data_uri(), DoclingPicture, DoclingProv, DoclingRef, DoclingTable, DoclingText, image_dimensions() (+9 more)

### Community 42 - "Rate Limiter & Config Wiring"
Cohesion: 0.16
Nodes (7): dead_redis_fails_open_and_trips_circuit_breaker(), disconnected_limiter_allows_auth_but_enforces_local_tenant_fallback(), local_bucket_store_bounds_memory_to_max_entries(), plan_multipliers_and_degraded_capacities_scale_correctly(), RateLimiter, test_auth_config(), test_tenant_rl_config()

### Community 43 - "search_eval.rs"
Cohesion: 0.15
Nodes (23): eval_dir(), EvalQuery, f(), Found, ideal_grades_for_corpus(), ingest_corpus(), Label, load_queries() (+15 more)

### Community 44 - "AppError"
Cohesion: 0.07
Nodes (64): AuditRequestMeta, mark_deleted(), cancel_for_document(), accept_invitation(), delete_member(), find_member_for_update(), insert_owner(), InvitationRow (+56 more)

### Community 45 - "Document Filenames & Title Domain"
Cohesion: 0.08
Nodes (11): DocumentTitle, filename_extension_is_extracted(), filename_keeps_last_component_on_unix_path(), filename_keeps_last_component_on_windows_path(), filename_strips_control_characters(), is_bidi_or_separator(), OriginalFilename, title_from_filename_keeps_up_to_200_chars() (+3 more)

### Community 46 - "Telemetry, OTLP & Prometheus Setup"
Cohesion: 0.11
Nodes (12): TelemetryConfig, build_tracer_provider(), init_prometheus(), init_telemetry(), init_telemetry_is_idempotent_and_renders_prometheus(), init_tracing(), normalize_otlp_endpoint_appends_v1_traces_once(), normalize_otlp_traces_endpoint() (+4 more)

### Community 47 - "Cross-Tenant RAG Security Tests"
Cohesion: 0.22
Nodes (9): cross_tenant_rag_dedicated_schema_never_leaks(), cross_tenant_rag_shared_schema_never_leaks_context_or_calls_llm(), cross_tenant_usage_isolated_over_http_and_rls(), drop_schema(), ingest_for_tenant(), rag_logs_never_leak_question_chunk_content_or_answer(), SpyLlm, tenant_with_doc() (+1 more)

### Community 48 - "rate_limiter.rs"
Cohesion: 0.15
Nodes (10): AUTH_TOKEN_BUCKET_SCRIPT, hash_email(), hash_email_contains_no_raw_email_parts(), hash_email_is_case_insensitive_and_trimmed(), HEADER_RL_LIMIT, HEADER_RL_REMAINING, HEADER_RL_RESET, REDIS_TIMEOUT_MS (+2 more)

### Community 49 - "Text Normalization & Markdown Parsing"
Cohesion: 0.15
Nodes (25): collapse_newlines(), collapses_three_or_more_newlines(), converts_crlf_and_cr(), decompose_pdf_ligatures(), hyphen_join_chains(), hyphen_join_requires_lowercase_both_sides(), is_idempotent(), join_hyphenated() (+17 more)

### Community 50 - "ingestion_support.rs"
Cohesion: 0.14
Nodes (4): CORRUPT_PDF, Fixture, fixture(), unique_worker()

### Community 51 - "Circuit Breaker State Machine"
Cohesion: 0.14
Nodes (13): CircuitBreaker, EPOCH, FAILURE_THRESHOLD, HALF_OPEN_BIT, half_opens_for_single_probe_and_snapshot_is_readonly(), Inner, now_ms(), OPEN_DURATION_MS (+5 more)

### Community 52 - "Common Storage Trait & Local Tests"
Cohesion: 0.22
Nodes (15): abort_before_first_write_leaves_key_absent(), abort_leaves_key_absent(), begin_write_multipart_two_boundaries(), begin_write_one_byte_chunk(), begin_write_small_chunk_uses_single_put(), delete_existing_key_removes_object(), delete_missing_key_is_ok(), dotdot_key_begin_write_is_rejected() (+7 more)

### Community 53 - "handlers/rag.rs"
Cohesion: 0.25
Nodes (7): rag_query_validation_enforces_bounds_and_dedupes_doc_ids(), ask(), ask_stream(), extract_request_id(), RagAskRequest, SSE_KEEP_ALIVE, ApiJson

### Community 54 - "domain/search.rs"
Cohesion: 0.13
Nodes (23): both_empty_gives_empty(), both_lists_at_rank_two_beat_rank_one_in_one_list(), build_ranked_or_query(), cfg(), chunk_in_both_lists_at_rank_one_scores_double_and_wins(), duplicate_within_one_list_keeps_best_rank_once(), empty_vector_list_gives_lexical_order(), equal_scores_break_by_chunk_id() (+15 more)

### Community 55 - "ingestion_claim.rs"
Cohesion: 0.18
Nodes (13): another_tenants_transaction_cannot_claim(), claims_a_pending_job(), concurrent_claims_yield_exactly_one_winner(), deleted_document_cancels_the_job(), expired_lease_can_be_claimed_again_with_a_new_token(), extend_lease_only_works_with_the_current_token(), Fixture, fixture() (+5 more)

### Community 56 - "assemble_context"
Cohesion: 0.26
Nodes (15): assemble_context(), assemble_context_deduplicates_and_enforces_token_budget(), assemble_context_truncates_oversized_first_chunk_instead_of_dropping_all(), build_prompts(), ContextChunk, escape_attr(), escape_xml_fence(), format_source_id() (+7 more)

### Community 57 - "tenants.rs"
Cohesion: 0.09
Nodes (19): ActiveOrSuspended, Active, Suspended, MAX_NAME_CHARS, MAX_SLUG_CHARS, MIN_SLUG_CHARS, Slug, TenantName (+11 more)

### Community 58 - "Database Scoped Transaction Helpers"
Cohesion: 0.22
Nodes (14): DatabaseConfig, create_pool(), create_pool_fails_gracefully_with_invalid_host(), dropping_an_uncommitted_tx_clears_settings(), ping(), read_setting(), settings_are_cleared_after_commit(), settings_are_cleared_after_rollback() (+6 more)

### Community 59 - "Object Store Storage Backend"
Cohesion: 0.17
Nodes (3): map_os_error(), ObjectStoreWriter, parse_path()

### Community 60 - "router.tsx"
Cohesion: 0.13
Nodes (22): AppShell(), AppShellProps, submit(), AuthProvider(), useAuth(), LoginPage(), RegisterPage(), MembershipSummary (+14 more)

### Community 61 - "ingestion_enqueue.rs"
Cohesion: 0.35
Nodes (12): assert_one_job_and_event(), delete_removes_chunks_in_the_same_commit(), doc_id(), duplicate_upload_enqueues_nothing(), enqueue_failure_rolls_back_document_and_removes_object(), events_for(), JobRow, jobs_for() (+4 more)

### Community 62 - "DoclingTableCell"
Cohesion: 0.22
Nodes (14): build_header_cells(), clean_table_cell(), count_explicit_header_rows(), DoclingTableCell, DoclingTableData, extract_table_grid(), GridCellEntry, Cell (+6 more)

### Community 63 - "k6 Search & RAG Load Scripts"
Cohesion: 0.08
Nodes (16): ADR-0010, authHeaders, healthTrend, options, QUERIES, ragAskTrend, ragStreamTrend, rateLimitHits (+8 more)

### Community 64 - "OpenTelemetry Collector Configuration"
Cohesion: 0.08
Nodes (23): send_batch_size, timeout, verbosity, exporters, debug, endpoint, endpoint, check_interval (+15 more)

### Community 65 - "ingestion_recovery.rs"
Cohesion: 0.21
Nodes (6): claim_and_crash(), crash_on_the_final_attempt_fails_the_job(), duplicate_events_after_a_publisher_crash_are_harmless(), sql_built_event_parses_as_an_ingestion_event(), succeeded(), worker_crash_is_requeued_and_finished()

### Community 66 - "Method"
Cohesion: 0.15
Nodes (4): capture_logs(), Session, TestApp, TestAppOptions

### Community 67 - "Worker Task Supervisor & Heartbeats"
Cohesion: 0.15
Nodes (18): heartbeat_alerts(), heartbeat_alerts_thresholds(), HEARTBEAT_EVERY, heartbeat_loop(), HeartbeatAlerts, MAX_RESTART_DELAY, OUTBOX_AGE_WARN_SECS, PENDING_WARN_FACTOR (+10 more)

### Community 68 - "ingestion_retry.rs"
Cohesion: 0.27
Nodes (8): concurrent_retries_create_one_job(), hidden_documents_look_like_missing_ones(), member_cannot_retry_another_members_document(), only_failed_documents_can_be_retried(), owner_admin_and_own_member_can_retry(), Team, team(), viewer_cannot_retry()

### Community 69 - "Redis Query Embedding Cache"
Cohesion: 0.15
Nodes (14): cache_key(), cache_key_normalizes_whitespace_case_isolates_tenants_and_hides_query(), CacheLookup, Disabled, Error, Hit, Miss, dead_redis_fails_open_and_trips_breaker() (+6 more)

### Community 70 - "Validated Chunk Schema Routing"
Cohesion: 0.13
Nodes (13): as_str_round_trips(), Dedicated, dedicated_target_returns_schema_qualified_table(), default_for_tenant_produces_valid_39_byte_schema(), from_db_opt_some_invalid_is_internal_error(), from_db_opt_some_valid_gives_dedicated(), is_valid_schema(), MAX_SCHEMA_SUFFIX_LEN (+5 more)

### Community 71 - "Outbox Publisher Integration Tests"
Cohesion: 0.25
Nodes (12): concurrent_publishers_publish_each_event_once(), crash_between_publish_and_mark_publishes_twice(), dead_redis_releases_rows_and_recovery_drains_them(), drain_with(), Harness, insert_event(), OutboxState, payload() (+4 more)

### Community 72 - "Tenant Access Resolver Middleware"
Cohesion: 0.09
Nodes (26): bearer_token(), headers(), reads_a_bearer_token(), rejects_missing_or_malformed_headers(), TENANT_PARAM, RequestContext, ACTIVE, active_member_of_active_tenant_gets_a_context() (+18 more)

### Community 73 - "Streaming Upload Hash & Validator"
Cohesion: 0.15
Nodes (24): ContentHash, EURO, exactly_at_max_is_ok(), hash_of_known_fixture_matches_external_tool(), invalid_utf8_lone_0xff_in_txt_is_415(), MAX_BYTES, MINIMAL_PDF, nul_byte_in_md_is_415() (+16 more)

### Community 74 - "deserialize"
Cohesion: 0.12
Nodes (8): ParseRoleError, rank_orders_roles_from_owner_down(), TenantRole, Admin, .ALL, Member, Owner, Viewer

### Community 75 - "bench_promotion.rs"
Cohesion: 0.18
Nodes (14): SearchConfig, l2_normalize(), LEXICAL_QUERY, main(), parse_vector_text(), percentile(), run_one_search(), run_one_write() (+6 more)

### Community 76 - "stream_slots.rs"
Cohesion: 0.24
Nodes (4): enforces_per_tenant_cap_without_starving_other_tenants(), pro_and_enterprise_plans_get_scaled_caps(), TenantStreamPermit, TenantStreamSlots

### Community 77 - "bench_search.rs"
Cohesion: 0.23
Nodes (7): DIM, main(), parse_vector(), pct(), perturbed_vec(), print_dist(), Rng

### Community 78 - "documents.integration.test.tsx"
Cohesion: 0.16
Nodes (13): msw@^3.0.13, @testing-library/user-event@^14.6.15, server, sourceS1, server, tenantA, tenantB, server (+5 more)

### Community 79 - "integration/tenant_resolver.rs"
Cohesion: 0.23
Nodes (15): a_disabled_user_is_unauthorized_even_as_a_member(), a_suspended_tenant_is_forbidden_for_its_members(), a_user_in_two_tenants_gets_the_role_of_the_tenant_in_the_url(), call(), every_role_resolves_with_the_right_role_and_database_scope(), handlers_can_check_permissions_on_the_resolved_role(), invited_and_suspended_members_are_forbidden(), manage_members() (+7 more)

### Community 80 - "ScriptedEmbedder"
Cohesion: 0.15
Nodes (7): retry_after_hint_delays_the_retry(), transient_failure_on_last_attempt_keeps_original_code(), transient_failures_retry_until_success(), ScriptedEmbedder, Step, Ok, Transient

### Community 81 - "Per-Tenant Rate Limiting & Fallback"
Cohesion: 0.20
Nodes (9): LocalBucket, LocalBucketStore, RateLimitClass, Invite, Rag, Search, Upload, RateLimitInfo (+1 more)

### Community 82 - "common-auth/src/lib.rs"
Cohesion: 0.27
Nodes (6): debug_output_hides_the_token(), generate_refresh_token(), RefreshToken, stored_hash_matches_rehashing_the_plain_token(), token_is_43_url_safe_characters(), tokens_are_unique()

### Community 83 - "duration"
Cohesion: 0.23
Nodes (4): CountingEmbedder, query_embedding_cache_fails_open_when_redis_is_unreachable(), query_embedding_cache_hits_on_repeat_isolates_tenants_and_stores_zero_raw_query(), redis_conn()

### Community 84 - "repositories/search_repo.rs"
Cohesion: 0.45
Nodes (9): Candidate, RankedOrQuery, HitRow, hydrate(), hydrate_parsed(), lexical_candidates(), lexical_candidates_parsed(), to_candidates() (+1 more)

### Community 85 - "Argon2id Password Hashing Service"
Cohesion: 0.18
Nodes (8): correct_password_verifies_and_wrong_one_does_not(), garbage_stored_hash_does_not_verify_or_panic(), length_limits_are_enforced(), PasswordService, PasswordSettings, same_password_gets_a_different_salt_each_time(), service(), unknown_user_never_verifies()

### Community 86 - "Redis Streams Ingestion Consumer"
Cohesion: 0.17
Nodes (11): BACKOFF, dispatch_deliveries(), drain_join_result(), IN_FLIGHT, in_flight_guard_counts_up_and_down(), InFlightGuard, jobs_in_flight(), run() (+3 more)

### Community 87 - "Redis Streams Messaging Client"
Cohesion: 0.18
Nodes (6): StreamError, NoGroup, Protocol, Unavailable, StreamClient, StreamConfig

### Community 88 - "pgpooloptions"
Cohesion: 0.15
Nodes (5): async_main(), BACKGROUND_CONNECTIONS, main(), main(), run_migrations()

### Community 89 - "docling_mapper.rs"
Cohesion: 0.11
Nodes (36): attaches_table_footnotes_and_extracts_picture_children_embedded_text(), BodyItemGeom, BoundingBox, compute_page_area_bps(), detect_repeated_margin_furniture(), DoclingBbox, DoclingConvertResponse, DoclingDocument (+28 more)

### Community 90 - "auth_service.rs"
Cohesion: 0.09
Nodes (30): Email, Password, find_rotated(), insert(), revoke_family(), revoke_family_by_token_hash(), revoke_family_of_token(), rotate() (+22 more)

### Community 91 - "Search HTTP Contract Tests"
Cohesion: 0.26
Nodes (12): ingested(), invalid_requests_are_422(), malformed_json_is_400(), missing_token_is_401(), no_match_is_an_empty_200(), non_member_and_unknown_tenant_are_404(), path(), post() (+4 more)

### Community 92 - "Ingestion Stream Event Schema"
Cohesion: 0.19
Nodes (13): bad_uuid_is_malformed_and_error_hides_the_value(), EVENT_VERSION, EventError, Malformed, UnsupportedVersion, extra_field_is_accepted(), ids(), INGESTION_REQUESTED (+5 more)

### Community 93 - "common/mod.rs"
Cohesion: 0.15
Nodes (4): INGEST_GLOBAL, LogCapture, LOGS, PASSWORD

### Community 94 - "DocumentsPage.tsx"
Cohesion: 0.11
Nodes (35): ConfirmDialog(), EmptyState(), StatusBadge(), styles, documentsListPrefix(), pageKey(), pickerKey(), canManageDocument() (+27 more)

### Community 95 - "refreshCoordinator.ts"
Cohesion: 0.08
Nodes (34): AuthContext, AuthContextValue, AuthStatus, RegisterOutcome, apiRequestOnce(), ApiRequestOptions, isRefreshablePath(), NON_REFRESHABLE_PATHS (+26 more)

### Community 97 - "Redis Streams Integration Tests"
Cohesion: 0.35
Nodes (12): ack_removes_message_from_pending(), blocking_read_on_empty_stream_returns_empty_not_timeout(), dead_redis_is_unavailable_and_health_is_false(), ensure_group_is_idempotent(), event(), fast_client(), Fixture, garbage_entries_do_not_poison_the_batch() (+4 more)

### Community 98 - "figure_filter.rs"
Cohesion: 0.11
Nodes (34): bboxes_share_horizontal_row(), cap_by_score(), cfg(), CLASSIFICATION_ALLOWLIST, CLASSIFICATION_SKIP_LIST, collect_scored_candidates(), COMPACT_DIMENSION_PX, COMPACT_PAGE_AREA_BPS (+26 more)

### Community 99 - "AccessClaims"
Cohesion: 0.27
Nodes (6): AccessClaims, AuthenticatedPrincipal, every_token_gets_a_unique_id(), issued_token_verifies_and_carries_only_identity(), IssuedToken, tampered_payload_is_rejected()

### Community 100 - "map_db_error"
Cohesion: 0.33
Nodes (7): classify_sqlx_error(), is_unavailable_sqlstate(), map_db_error(), pool_closed_stays_database_error(), pool_timed_out_becomes_external_service(), row_not_found_stays_not_found(), transient_sqlstates_are_unavailable()

### Community 102 - "Document Status & Text Sanitization"
Cohesion: 0.15
Nodes (9): document_status_round_trips(), DocumentStatus, Deleted, Deleting, Failed, Pending, Processing, Ready (+1 more)

### Community 103 - "user.rs"
Cohesion: 0.22
Nodes (5): email_is_trimmed_and_lowercased(), MAX_EMAIL_CHARS, password_debug_is_redacted(), MAX_PASSWORD_CHARS, MIN_PASSWORD_CHARS

### Community 106 - "scripts"
Cohesion: 0.22
Nodes (9): scripts, build, dev, lint, preview, test, test:e2e, test:watch (+1 more)

### Community 107 - "EmbeddingError"
Cohesion: 0.06
Nodes (11): EmbeddingError, InvalidResponse, Permanent, Transient, EmbeddingProvider, EmbedOutput, FlakySecondBatchProvider, Recorder (+3 more)

### Community 109 - "Audit Log Query HTTP Handlers"
Cohesion: 0.33
Nodes (5): AuditCursor, AuditLogItem, AuditLogsQuery, AuditLogsResponse, list_audit_logs()

### Community 111 - "src/streams.rs"
Cohesion: 0.13
Nodes (6): BLOCK_MS, CMD_TIMEOUT, delivery(), EVENT_FIELD, MAX_LEN, OUTBOX_FIELD

### Community 112 - "Section"
Cohesion: 0.15
Nodes (20): Chunk, Chunker, ChunkError, Empty, TooMany, is_pipe_row(), is_pipe_separator_row(), join() (+12 more)

### Community 113 - "fake.rs"
Cohesion: 0.23
Nodes (7): cosine(), different_texts_are_near_orthogonal(), embed_one(), FakeEmbedder, model_name_changes_the_vector(), same_text_gives_identical_vectors(), vectors_are_unit_norm_with_requested_dim()

### Community 114 - "Document Format & Domain Primitives"
Cohesion: 0.29
Nodes (4): SupportedFormat, Markdown, Pdf, Text

### Community 115 - "metrics.rs"
Cohesion: 0.33
Nodes (3): prometheus(), PROMETHEUS_CONTENT_TYPE, refresh_live_gauges()

### Community 116 - "cross_tenant_documents.rs"
Cohesion: 0.24
Nodes (10): captured_logs(), logs_contain_no_object_key_or_content(), concurrent_claims_completions_deletes_and_sweeps_do_not_deadlock(), cross_tenant_access_returns_identical_404_no_existence_oracle(), cross_tenant_doc_id_in_own_tenant_path_returns_404(), direct_sql_with_tenant_b_context_cannot_touch_tenant_a_documents(), direct_sql_without_guc_fails_closed(), forged_context_cannot_reach_another_tenant_rows() (+2 more)

### Community 117 - "FailingEmbedder"
Cohesion: 0.19
Nodes (6): FailEmbedMode, RateLimited429, SlowTimeout, FailingEmbedder, redis_is_live(), redis_outage_degrades_gracefully_and_outbox_recovers_when_redis_returns()

### Community 119 - "Fixture"
Cohesion: 0.36
Nodes (6): Fixture, sample_figure(), seed_pending_pdf_without_outbox(), vision_captioning_aborts_with_partial_usage_when_lease_lost_between_waves(), vision_captioning_persists_figure_chunks_usage_and_is_searchable(), vision_captioning_retries_transient_errors_and_fails_open_on_outage()

### Community 120 - "usage_repo.rs"
Cohesion: 0.14
Nodes (15): RagOperation, Ask, IngestionEmbed, IngestionVision, Stream, get_usage(), UsageQuery, UsageResponse (+7 more)

### Community 121 - "services"
Cohesion: 0.22
Nodes (9): env_file, ports, profiles, entrypoint, image, restart, services, api (+1 more)

### Community 122 - "volumes"
Cohesion: 0.25
Nodes (7): volumes, docling_cache, grafana_data, minio_data, postgres_data, prometheus_data, redis_data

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

### Community 128 - "Mode"
Cohesion: 0.29
Nodes (7): Mode, Cleanup, Fence, Promote, Rollback, Status, Unfence

### Community 129 - "Grafana Dashboard Provisioning"
Cohesion: 0.18
Nodes (10): apiVersion, path, providers, disableDeletion, editable, folder, name, options (+2 more)

### Community 130 - "RagOutcome"
Cohesion: 0.29
Nodes (5): RagOutcome, Cancelled, Failed, NoContext, Succeeded

### Community 131 - "arc"
Cohesion: 0.21
Nodes (11): StorageConfig, build_local(), build_s3(), build_storage(), factory_memory_backend_round_trips(), FileStorage, health_returns_ok(), in_memory_storage() (+3 more)

### Community 133 - "package.json"
Cohesion: 0.05
Nodes (54): MockDoc, dependencies, eventsource-parser@^4.1.3, react@^19.3.1, react-dom@^19.3.1, react-router-dom@^7.18.8, tailwindcss@^4.3.5, @tailwindcss/vite@^4.3.5 (+46 more)

### Community 134 - "handlers/health.rs"
Cohesion: 0.61
Nodes (3): dependencies(), liveness(), readiness()

### Community 135 - "Grafana Prometheus Datasource Config"
Cohesion: 0.20
Nodes (9): apiVersion, datasources, access, editable, isDefault, name, type, uid (+1 more)

### Community 137 - "types.ts"
Cohesion: 0.12
Nodes (28): AnswerView(), AskPage(), AskWorkspace(), isStreamErrorPayload(), SourceCardList(), initialState, RagStreamState, StreamPhase (+20 more)

### Community 138 - "FailureCode"
Cohesion: 0.05
Nodes (40): ALL_STATUSES, failure_codes_match_the_column_regex_and_are_unique(), FailureCode, .ALL, AttemptsExhausted, DatabaseUnavailable, DocumentEmpty, DocumentTooLarge (+32 more)

### Community 139 - "classify_preflight"
Cohesion: 0.40
Nodes (5): classify_preflight(), preflight_classification_covers_all_states(), PreflightDecision, AlreadyPromoted, Proceed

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
Cohesion: 0.07
Nodes (21): audit_trail_records_lifecycle_actions_supports_filters_and_cursor_pagination(), accept_nonexistent_invitation_returns_404(), invitation_lifecycle_full_flow(), invite_already_active_member_returns_202_and_leaves_membership_intact(), invite_unregistered_email_returns_202_without_enumeration(), spawn(), cross_tenant_access_returns_identical_404_no_existence_oracle(), disabled_user_is_unauthorized_across_tenants_immediately() (+13 more)

### Community 146 - "ProcessOutcome"
Cohesion: 0.17
Nodes (9): ProcessOutcome, Cancelled, Failed, Poison, RetryScheduled, Skipped, Succeeded, Superseded (+1 more)

### Community 147 - "redis"
Cohesion: 0.40
Nodes (5): command, image, ports, volumes, redis

### Community 149 - "integration/search.rs"
Cohesion: 0.19
Nodes (16): SearchQuery, BadEmbedder, Behaviour, Fail, Sleep, WrongDim, closed_database_pool_is_service_unavailable(), ctx() (+8 more)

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
Nodes (27): apply_rlimit(), IsolatedParseError, Parse, Subprocess, Timeout, parse_pdf_isolated(), build_pdf_parser(), BuiltinPdfParser (+19 more)

### Community 163 - "CI Integration Test Job Config"
Cohesion: 0.17
Nodes (12): BOOTSTRAP_URL, MIGRATION_URL, RUNTIME_URL, test, image, options, ports, redis (+4 more)

### Community 164 - "CorruptReason"
Cohesion: 0.22
Nodes (9): CorruptReason, EncryptedPdf, InvalidUtf8, MissingMediaBox, NestedStreamFilters, PageTreeCycle, PdfParseError, XObjectCycle (+1 more)

### Community 165 - "otel-collector"
Cohesion: 0.33
Nodes (6): command, image, ports, profiles, volumes, otel-collector

### Community 166 - "Docker Compose Service Healthchecks"
Cohesion: 0.47
Nodes (9): healthcheck, interval, retries, start_period, test, timeout, healthcheck, healthcheck (+1 more)

### Community 167 - "Docker Compose Prometheus Service"
Cohesion: 0.29
Nodes (7): command, extra_hosts, image, ports, profiles, volumes, prometheus

### Community 172 - "compilerOptions"
Cohesion: 0.12
Nodes (16): compilerOptions, allowImportingTsExtensions, erasableSyntaxOnly, lib, module, moduleDetection, noEmit, noFallthroughCasesInSwitch (+8 more)

### Community 174 - "SearchPage.tsx"
Cohesion: 0.24
Nodes (9): DocumentFilterPicker(), searchDocuments(), SearchPage(), SearchWorkspace(), submit(), SearchResultCard(), SearchRequest, SearchResponse (+1 more)

### Community 176 - "Portfolio Engine Web"
Cohesion: 0.40
Nodes (4): Development, Portfolio Engine Web, Production container & Docker Compose, Verification

### Community 178 - "CI Workflow Trigger Events"
Cohesion: 0.40
Nodes (5): on, pull_request, push, branches, branches

### Community 181 - "failure_injection.rs"
Cohesion: 0.10
Nodes (13): StorageError, Backend, InvalidKey, NotFound, Unavailable, WriterClosed, ObjectWriter, FailingStorage (+5 more)

### Community 182 - "json"
Cohesion: 0.12
Nodes (15): serve_with_shutdown(), graceful_shutdown_flips_readiness_drains_http_cancels_sse_and_closes_db_pool(), DOC_TEXT, stream_client_disconnect_cancels_upstream_and_records_cancelled(), stream_concurrency_cap_returns_429_with_retry_after(), stream_emits_ordered_sse_frames_with_sources_preview_and_verified_citations(), stream_mid_stream_provider_error_emits_safe_error_and_records_failed(), stream_path() (+7 more)

### Community 203 - "react"
Cohesion: 0.16
Nodes (18): ErrorBanner(), DocumentUploadCard(), handleDrop(), upload(), acceptInvitation(), createTenant(), listPendingInvitations(), CreateTenantForm() (+10 more)

### Community 204 - "depends_on"
Cohesion: 0.19
Nodes (13): depends_on, docling, minio, minio-init, postgres, redis, condition, condition (+5 more)

### Community 209 - "worker"
Cohesion: 0.20
Nodes (12): environment, AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS, DATABASE_MIGRATION_URL, DATABASE_URL, DOCLING_BASE_URL, OBJECT_STORAGE_ENDPOINT, REDIS_URL, worker (+4 more)

### Community 210 - "ingest_doc"
Cohesion: 0.19
Nodes (23): embedding_429_and_timeout_degrade_to_lexical_only_and_llm_429_opens_breaker(), ask_end_to_end_dedicated_schema_routes_retrieval_and_cites_correctly(), ask_end_to_end_shared_schema_returns_verified_citations_and_persists_usage(), ask_path(), citations_drop_hallucinated_indices_and_return_empty_when_uncited(), grounding_verifier_repairs_draft_sums_usage_and_fails_open_on_error(), HANDBOOK_TEXT, micro_scoped_tx_releases_db_connection_during_llm_io() (+15 more)

### Community 211 - "api"
Cohesion: 0.28
Nodes (9): build, context, dockerfile, web, build, depends_on, ports, profiles (+1 more)

### Community 218 - ".oxlintrc.json"
Cohesion: 0.33
Nodes (5): plugins, rules, react/only-export-components, react/rules-of-hooks, $schema

### Community 220 - "web"
Cohesion: 0.33
Nodes (6): run, web, working-directory, defaults, name, runs-on

## Knowledge Gaps
- **196 isolated node(s):** `InvalidOrMultiple`, `Missing`, `AlreadyPromoted`, `Proceed`, `Deleted` (+191 more)
  These have ≤1 connection - possible missing edges or undocumented components. (Counts symbols only; 1065 node(s) total have ≤1 connection when file, concept and rationale nodes are included.)
- **21 thin communities (<3 nodes) omitted from report** — run `graphify query` to explore isolated nodes.

## Suggested Questions
_Questions this graph is uniquely positioned to answer:_

- **Why does `AppError` connect `AppError` to `domain/rag.rs`, `Auth Handlers & Client IP`, `ChunkTarget`, `document_repo.rs`, `Tenant Schema Promotion Service`, `TenantContext`, `audit_service.rs`, `rag_service.rs`, `ai/mod.rs`, `ingestion_repo.rs`, `AppState`, `quota.rs`, `JWT Access Token Service`, `Promote-Tenant Operator CLI`, `search_service.rs`, `HTTP Middleware, Timeouts & Metrics`, `Transactional Outbox Publisher Worker`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `common-errors/src/lib.rs`, `orphans.rs`, `provision_service.rs`, `Rate Limiter & Config Wiring`, `Document Filenames & Title Domain`, `rate_limiter.rs`, `handlers/rag.rs`, `domain/search.rs`, `tenants.rs`, `Database Scoped Transaction Helpers`, `Validated Chunk Schema Routing`, `Tenant Access Resolver Middleware`, `Streaming Upload Hash & Validator`, `integration/tenant_resolver.rs`, `repositories/search_repo.rs`, `Argon2id Password Hashing Service`, `auth_service.rs`, `Chunked Upload Validator State Machine`, `AccessClaims`, `map_db_error`, `user.rs`, `Audit Log Query HTTP Handlers`, `metrics.rs`, `usage_repo.rs`, `classify_preflight`, `pdf_parser.rs`?**
  _High betweenness centrality (0.160) - this node is a cross-community bridge._
- **What connects `InvalidOrMultiple`, `Missing`, `AlreadyPromoted` to the rest of the system?**
  _196 weakly-connected nodes found - possible documentation gaps or missing edges._
- **Should `domain/rag.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.14919354838709678 - nodes in this community are weakly interconnected._
- **Why does `AppState` connect `AppState` to `domain/rag.rs`, `Auth Handlers & Client IP`, `document_repo.rs`, `AppConfig`, `audit_service.rs`, `rag_service.rs`, `LlmError`, `ai/mod.rs`, `ingestion_repo.rs`, `quota.rs`, `search_service.rs`, `Ingestion Pipeline Service`, `HTTP Router & Route Wiring`, `orphans.rs`, `Rate Limiter & Config Wiring`, `AppError`, `Circuit Breaker State Machine`, `handlers/rag.rs`, `tenants.rs`, `Method`, `Worker Task Supervisor & Heartbeats`, `Redis Query Embedding Cache`, `Tenant Access Resolver Middleware`, `stream_slots.rs`, `integration/tenant_resolver.rs`, `Argon2id Password Hashing Service`, `auth_service.rs`, `common/mod.rs`, `TokenService`, `EmbeddingError`, `Audit Log Query HTTP Handlers`, `metrics.rs`, `usage_repo.rs`, `arc`, `handlers/health.rs`, `pdf_parser.rs`, `json`?**
  _High betweenness centrality (0.081) - this node is a cross-community bridge._
- **Should `Auth Handlers & Client IP` be split into smaller, more focused modules?**
  _Cohesion score 0.056790123456790124 - nodes in this community are weakly interconnected._
- **Why does `EmbeddingProvider` connect `EmbeddingError` to `Ingestion Pipeline Integration Tests`, `OpenAI Embeddings HTTP Client`, `ai/mod.rs`, `Embedding Provider & Batch Engine`, `AppState`, `ingestion_support.rs`, `ScriptedEmbedder`, `duration`, `LeaseExpiringEmbedder`, `fake.rs`, `FailingEmbedder`, `integration/search.rs`?**
  _High betweenness centrality (0.018) - this node is a cross-community bridge._
- **Should `integration/auth.rs` be split into smaller, more focused modules?**
  _Cohesion score 0.13765182186234817 - nodes in this community are weakly interconnected._