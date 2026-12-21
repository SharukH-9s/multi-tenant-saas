-- Migration: 012_audit_logs.sql
-- Purpose: Append-only tenant audit trail with PostgreSQL RLS (Phase 7, ADR-010 H4).
-- Runs as db_owner. Forward-only (no down migration).
--
-- Design: multi_tenant_ai_saas_system_design.md §8.11, §13.6, ADR-010 H4.
--
-- Security invariants:
--   * app_runtime gets SELECT and INSERT only (no UPDATE, no DELETE) — truly
--     append-only at the database privilege level.
--   * RLS ENABLE (no FORCE, matching usage_records, documents, document_chunks)
--     binds app_runtime strictly to app_tenant_id() while allowing db_owner
--     operator commands (e.g., tenant promotion / rollback) to append audit rows.
--   * Never stores passwords, tokens, API keys, raw filenames, prompts, or chunk text.

CREATE TABLE audit_logs (
    id            uuid        PRIMARY KEY DEFAULT gen_random_uuid(),
    tenant_id     uuid        NOT NULL REFERENCES tenants(id) ON DELETE CASCADE,
    actor_user_id uuid        REFERENCES users(id) ON DELETE SET NULL,
    action        text        NOT NULL CHECK (char_length(action) BETWEEN 1 AND 64),
    resource_type text        NOT NULL CHECK (char_length(resource_type) BETWEEN 1 AND 64),
    resource_id   text        CHECK (resource_id IS NULL OR char_length(resource_id) BETWEEN 1 AND 128),
    request_id    text        CHECK (request_id IS NULL OR char_length(request_id) BETWEEN 1 AND 128),
    source_ip     text        CHECK (source_ip IS NULL OR char_length(source_ip) BETWEEN 1 AND 64),
    metadata      jsonb       NOT NULL DEFAULT '{}'::jsonb
                              CHECK (jsonb_typeof(metadata) = 'object'),
    created_at    timestamptz NOT NULL DEFAULT now()
);

-- Cursor-paginated tenant audit log queries (newest first).
CREATE INDEX audit_logs_tenant_created_idx
    ON audit_logs (tenant_id, created_at DESC, id DESC);

-- Action-filtered tenant audit queries.
CREATE INDEX audit_logs_tenant_action_created_idx
    ON audit_logs (tenant_id, action, created_at DESC);

-- Append-only grants for app_runtime.
REVOKE ALL ON audit_logs FROM PUBLIC;
GRANT SELECT, INSERT ON audit_logs TO app_runtime;

-- Row-Level Security (ENABLE without FORCE, matching 011_usage_records.sql).
ALTER TABLE audit_logs ENABLE ROW LEVEL SECURITY;

CREATE POLICY audit_logs_select ON audit_logs FOR SELECT
    USING (tenant_id = (SELECT app_tenant_id()));
CREATE POLICY audit_logs_insert ON audit_logs FOR INSERT
    WITH CHECK (tenant_id = (SELECT app_tenant_id()));
