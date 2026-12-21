-- Migration: 014_parallel_safe_rls_helpers.sql
-- Purpose: Marks app_tenant_id() and app_user_id() as PARALLEL SAFE so
--          PostgreSQL can use parallel query execution on RLS-protected tables
--          (e.g., ranked-OR full-text fallback on 100k+ chunk tenants).
-- Runs as db_owner. Forward-only (no down migration).
--
-- Safety:
--   * Both functions call only pg_catalog.current_setting(..., true), which is
--     itself PARALLEL SAFE (`proparallel = 's'`), and have no side effects.
--   * PostgreSQL serializes transaction-local GUCs (including
--     `app.current_tenant_id` and `app.current_user_id`) to parallel workers
--     before any plan node runs, preserving strict tenant RLS isolation.

ALTER FUNCTION public.app_tenant_id() PARALLEL SAFE;
ALTER FUNCTION public.app_user_id() PARALLEL SAFE;
