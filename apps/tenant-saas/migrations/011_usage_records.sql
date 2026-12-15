-- Migration: 011_usage_records.sql
-- Purpose: Append-only AI usage tracking table with PostgreSQL RLS (Phase 6, ADR-009).
-- Runs as db_owner. Forward-only (no down migration).
--
-- Design: multi_tenant_ai_saas_system_design.md §8.10, §12.2, ADR-009 R6.
--
-- Security invariants:
--   * app_runtime gets SELECT and INSERT only (no UPDATE, no DELETE) — truly
--     append-oriented at the privilege level.
--   * RLS ENABLE (no FORCE, matching documents and document_chunks) binds
--     app_runtime strictly to app_tenant_id() while allowing future db_owner
--     maintenance jobs.
--   * Never stores raw questions, prompt text, chunk content, or LLM answers.

CREATE TABLE usage_records (
    id                 uuid           PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id          uuid           NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    actor_user_id      uuid           REFERENCES users(id) ON DELETE SET NULL,
    request_id         text           NOT NULL CHECK (char_length(request_id) BETWEEN 1 AND 128),
    operation          text           NOT NULL CHECK (operation IN ('rag_ask', 'rag_stream')),
    provider           text           NOT NULL CHECK (char_length(provider) BETWEEN 1 AND 64),
    model              text           NOT NULL CHECK (char_length(model) BETWEEN 1 AND 200),
    prompt_version     text           NOT NULL CHECK (char_length(prompt_version) BETWEEN 1 AND 64),
    outcome            text           NOT NULL CHECK (outcome IN ('succeeded', 'no_context', 'failed', 'cancelled')),
    input_tokens       integer        NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens      integer        NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    embedding_tokens   integer        NOT NULL DEFAULT 0 CHECK (embedding_tokens >= 0),
    estimated_cost_usd numeric(12, 8) NOT NULL DEFAULT 0 CHECK (estimated_cost_usd >= 0),
    duration_ms        integer        NOT NULL CHECK (duration_ms >= 0),
    created_at         timestamptz    NOT NULL DEFAULT now()
);

-- Tenant-wide usage summaries & date-range scans (UsageViewAll: Owner/Admin).
CREATE INDEX usage_records_tenant_created_idx
    ON usage_records (tenant_id, created_at DESC);

-- Caller-scoped usage summaries (UsageViewOwn: Member).
CREATE INDEX usage_records_tenant_actor_created_idx
    ON usage_records (tenant_id, actor_user_id, created_at DESC);

-- Append-only grants for app_runtime.
REVOKE ALL ON usage_records FROM PUBLIC;
GRANT SELECT, INSERT ON usage_records TO app_runtime;

-- Row-Level Security.
ALTER TABLE usage_records ENABLE ROW LEVEL SECURITY;

CREATE POLICY usage_records_select ON usage_records FOR SELECT
    USING (tenant_id = (SELECT app_tenant_id()));
CREATE POLICY usage_records_insert ON usage_records FOR INSERT
    WITH CHECK (tenant_id = (SELECT app_tenant_id()));
