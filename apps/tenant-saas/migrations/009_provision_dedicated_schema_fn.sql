-- Migration: 009_provision_dedicated_schema_fn.sql
-- Purpose: Installs the `provision_dedicated_schema` database function.
-- Runs as db_owner. Forward-only (no down migration).
--
-- Design: dedicated-schema-redesign-analysis.md §Task 12.
--
-- This function performs all *transactional* DDL steps needed to bring a
-- dedicated schema for a promoted tenant into existence.  Step 7 (the HNSW
-- CONCURRENTLY index) intentionally runs OUTSIDE a transaction block and is
-- NOT part of this function — the Rust caller issues that statement separately
-- after the function commits.
--
-- Call sequence from Rust (provision_service.rs):
--
--   Phase A — transactional DDL (this function):
--     0. set_config('app.current_tenant_id', p_tenant_id, true) (tenants has FORCE RLS)
--     1. CREATE SCHEMA IF NOT EXISTS tenant_<suffix>
--     2. REVOKE ALL / GRANT USAGE on schema to app_runtime
--     3. CREATE TABLE tenant_<suffix>.document_chunks (identical shape to public)
--     4. ENABLE ROW LEVEL SECURITY + four RLS policies
--     5. REVOKE PUBLIC / GRANT SELECT, INSERT, DELETE on table to app_runtime (immutable)
--     6. CREATE INDEX ... GIN on tsv_content (inside the transaction is fine)
--     7. UPDATE public.tenants SET promotion_fenced = true (write-fence on)
--     8. UPDATE public.tenants SET dedicated_schema = '<name>' (register schema)
--
--   Phase B — non-transactional HNSW build (Rust side, after function commits):
--     CREATE INDEX CONCURRENTLY ... USING hnsw (embedding vector_cosine_ops)
--     WITH (m = 24, ef_construction = 128) ON tenant_<suffix>.document_chunks
--
--   Phase C — fence release (Rust side, after HNSW completes, tenant-scoped tx):
--     UPDATE public.tenants SET promotion_fenced = false WHERE id = $1
--
-- The function is owned by db_owner and runs with db_owner privileges because
-- app_runtime has no CREATE SCHEMA / CREATE TABLE grants.  It is NOT a
-- SECURITY DEFINER function; the caller must hold db_owner credentials.
--
-- Safety invariants:
--   * schema_name is validated against ^tenant_[a-z0-9_]{1,56}$ before the
--     function is called (Rust side, via ValidatedSchema::from_db).  The
--     function enforces the same regex with RAISE EXCEPTION as a second layer.
--   * CREATE SCHEMA / TABLE use IF NOT EXISTS so the function is idempotent
--     (safe to re-run if a previous attempt was interrupted).
--   * The tenants row is updated inside the same transaction, so dedicated_schema
--     is never visible to the app while DDL is still in-flight.

-- ---------------------------------------------------------------------------
-- Helper: validate that a schema name matches our naming invariant.
-- Rejects anything that could be used for SQL injection via the identifier path.
-- Called at the top of provision_dedicated_schema before any DDL.
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION validate_dedicated_schema_name(schema_name text)
    RETURNS void
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public
    AS $$
BEGIN
    IF schema_name IS NULL OR schema_name !~ '^tenant_[a-z0-9_]{1,56}$' THEN
        RAISE EXCEPTION
            'Invalid dedicated schema name: "%" — must match ^tenant_[a-z0-9_]{1,56}$',
            coalesce(schema_name, '<null>')
            USING ERRCODE = 'invalid_parameter_value';
    END IF;
END;
$$;

COMMENT ON FUNCTION validate_dedicated_schema_name(text) IS
    'Validates a dedicated schema name against the naming invariant '
    '(^tenant_[a-z0-9_]{1,56}$). Raises SQLSTATE 22023 on violation. '
    'Called by provision_dedicated_schema as a second-layer injection guard.';

-- ---------------------------------------------------------------------------
-- Main provisioning function.
--
-- Parameters:
--   p_tenant_id   — UUID of the tenant being promoted.
--   p_schema_name — Schema name to create (e.g. "tenant_018f1a2b3c4d").
--                   Validated against ^tenant_[a-z0-9_]{1,56}$.
--
-- Returns: void (raises on any error).
--
-- Idempotent: safe to retry after a partial failure.  Any schema / table that
-- already exists is left unchanged (IF NOT EXISTS).  The tenants UPDATE is
-- idempotent too (SET dedicated_schema = p_schema_name is a no-op when it's
-- already set to the same value).
-- ---------------------------------------------------------------------------
CREATE OR REPLACE FUNCTION provision_dedicated_schema(
    p_tenant_id   uuid,
    p_schema_name text
)
    RETURNS void
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public
    AS $$
DECLARE
    v_existing text;
BEGIN
    -- ── Guard 1: validate the schema name ────────────────────────────────────
    PERFORM validate_dedicated_schema_name(p_schema_name);

    -- ── Scope transaction to p_tenant_id for FORCE RLS on public.tenants ─────
    -- public.tenants has FORCE ROW LEVEL SECURITY (migration 002), which also
    -- applies to db_owner (non-superuser, no BYPASSRLS).  Setting the GUC
    -- transaction-locally lets us see and update ONLY p_tenant_id's row.
    PERFORM set_config('app.current_tenant_id', coalesce(p_tenant_id::text, ''), true);

    -- ── Guard 2: tenant must exist ────────────────────────────────────────────
    IF NOT EXISTS (SELECT 1 FROM public.tenants WHERE id = p_tenant_id) THEN
        RAISE EXCEPTION 'Tenant % does not exist', p_tenant_id
            USING ERRCODE = 'no_data_found';
    END IF;

    -- ── Guard 3: no double-promotion ──────────────────────────────────────────
    -- Allow re-running if the schema_name is the same (idempotent retry).
    -- Reject if a *different* dedicated_schema is already registered.
    SELECT dedicated_schema INTO v_existing
      FROM public.tenants
     WHERE id = p_tenant_id;
    IF v_existing IS NOT NULL AND v_existing <> p_schema_name THEN
        RAISE EXCEPTION
            'Tenant % is already promoted to schema "%" — cannot re-promote to "%"',
            p_tenant_id, v_existing, p_schema_name
            USING ERRCODE = 'unique_violation';
    END IF;

    -- ── Step 1: Create schema ─────────────────────────────────────────────────
    EXECUTE format('CREATE SCHEMA IF NOT EXISTS %I', p_schema_name);

    -- ── Step 2: Lock down schema access ──────────────────────────────────────
    -- Revoke the default PUBLIC privilege so only db_owner and app_runtime
    -- can see this schema's objects.
    EXECUTE format('REVOKE ALL ON SCHEMA %I FROM PUBLIC', p_schema_name);
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO app_runtime', p_schema_name);

    -- ── Step 3: Create the document_chunks table ──────────────────────────────
    -- Identical shape to public.document_chunks (migration 004), plus the
    -- tsv_content generated column added in 006.
    --
    -- FK to public.documents: the dedicated table still references the shared
    -- documents table.  search_repo.rs qualifies the join as public.documents.
    --
    -- IF NOT EXISTS makes this idempotent: a re-run after an interrupted
    -- provision simply skips the CREATE.
    -- Constraint names are schema/table-scoped in PostgreSQL, so fixed names
    -- matching public.document_chunks never collide across schemas and never
    -- exceed PostgreSQL's 63-byte identifier limit (NAMEDATALEN - 1).
    EXECUTE format($ddl$
        CREATE TABLE IF NOT EXISTS %I.document_chunks (
            id                uuid         PRIMARY KEY DEFAULT gen_random_uuid(),
            tenant_id         uuid         NOT NULL,
            document_id       uuid         NOT NULL,
            chunk_index       integer      NOT NULL CHECK (chunk_index >= 0),
            content           text         NOT NULL CHECK (char_length(content) > 0),
            token_count       integer      NOT NULL CHECK (token_count > 0),
            embedding         vector(1536) NOT NULL,
            embedding_model   text         NOT NULL CHECK (char_length(embedding_model) BETWEEN 1 AND 200),
            embedding_version text         NOT NULL CHECK (char_length(embedding_version) BETWEEN 1 AND 64),
            metadata          jsonb        NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
            tsv_content       tsvector
                              GENERATED ALWAYS AS (to_tsvector('english'::regconfig, content)) STORED,
            created_at        timestamptz  NOT NULL DEFAULT now(),
            CONSTRAINT document_chunks_position_unique UNIQUE (tenant_id, document_id, chunk_index),
            CONSTRAINT document_chunks_document_fk FOREIGN KEY (tenant_id, document_id)
                REFERENCES public.documents (tenant_id, id) ON DELETE CASCADE
        )
        $ddl$,
        p_schema_name
    );

    -- ── Step 4: Row-level security ────────────────────────────────────────────
    -- Mirror the RLS setup from public.document_chunks (migration 004):
    -- four policies keyed on app_tenant_id().  ENABLE only (no FORCE) so that
    -- db_owner retains its exempt status and can run cross-tenant maintenance.
    --
    -- Each policy name is namespaced with the schema to avoid conflicts if
    -- pg_policy names must be unique within the table.
    EXECUTE format('ALTER TABLE %I.document_chunks ENABLE ROW LEVEL SECURITY', p_schema_name);

    -- CREATE POLICY IF NOT EXISTS is PG ≥16; use a DO block guard for compat.
    -- We check pg_policies instead of catching the duplicate-policy error.
    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
         WHERE schemaname = p_schema_name
           AND tablename  = 'document_chunks'
           AND policyname = 'document_chunks_select'
    ) THEN
        EXECUTE format(
            $pol$CREATE POLICY document_chunks_select ON %I.document_chunks FOR SELECT
                USING (tenant_id = (SELECT public.app_tenant_id()))$pol$,
            p_schema_name
        );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
         WHERE schemaname = p_schema_name
           AND tablename  = 'document_chunks'
           AND policyname = 'document_chunks_insert'
    ) THEN
        EXECUTE format(
            $pol$CREATE POLICY document_chunks_insert ON %I.document_chunks FOR INSERT
                WITH CHECK (tenant_id = (SELECT public.app_tenant_id()))$pol$,
            p_schema_name
        );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
         WHERE schemaname = p_schema_name
           AND tablename  = 'document_chunks'
           AND policyname = 'document_chunks_update'
    ) THEN
        EXECUTE format(
            $pol$CREATE POLICY document_chunks_update ON %I.document_chunks FOR UPDATE
                USING (tenant_id = (SELECT public.app_tenant_id()))
                WITH CHECK (tenant_id = (SELECT public.app_tenant_id()))$pol$,
            p_schema_name
        );
    END IF;

    IF NOT EXISTS (
        SELECT 1 FROM pg_policies
         WHERE schemaname = p_schema_name
           AND tablename  = 'document_chunks'
           AND policyname = 'document_chunks_delete'
    ) THEN
        EXECUTE format(
            $pol$CREATE POLICY document_chunks_delete ON %I.document_chunks FOR DELETE
                USING (tenant_id = (SELECT public.app_tenant_id()))$pol$,
            p_schema_name
        );
    END IF;

    -- ── Step 5: Grants for app_runtime ────────────────────────────────────────
    -- Immutable rows (matching migration 004): replace = delete + insert.
    -- UPDATE is intentionally NOT granted to app_runtime.
    EXECUTE format('REVOKE ALL ON %I.document_chunks FROM PUBLIC', p_schema_name);
    EXECUTE format(
        'GRANT SELECT, INSERT, DELETE ON %I.document_chunks TO app_runtime',
        p_schema_name
    );

    -- ── Step 6: GIN index for full-text search ────────────────────────────────
    -- Runs INSIDE the transaction (no CONCURRENTLY).  At promotion time the
    -- table is empty, so this is instant.  Index name is schema-scoped and
    -- fixed (23 bytes <= 63-byte PostgreSQL identifier limit).
    IF NOT EXISTS (
        SELECT 1 FROM pg_indexes
         WHERE schemaname = p_schema_name
           AND tablename  = 'document_chunks'
           AND indexname  = 'document_chunks_tsv_idx'
    ) THEN
        EXECUTE format(
            'CREATE INDEX document_chunks_tsv_idx ON %I.document_chunks USING gin (tsv_content)',
            p_schema_name
        );
    END IF;

    -- ── Step 7: Set promotion fence (write-fence on) ─────────────────────────
    -- Prevents the ingestion worker from writing new chunks to public while the
    -- promotion is in-flight (Phases 2-3 of the 5-phase protocol).
    -- The fence is cleared by the Rust caller after the HNSW index finishes.
    UPDATE public.tenants
       SET promotion_fenced = true
     WHERE id = p_tenant_id;

    -- ── Step 8: Register the schema in the tenants table ─────────────────────
    -- This write is inside the transaction, so the schema is not visible to
    -- app_runtime (via tenant_resolver or get_dedicated_schema) until the
    -- transaction commits.  That means zero window of inconsistency.
    UPDATE public.tenants
       SET dedicated_schema = p_schema_name
     WHERE id = p_tenant_id;

    RAISE NOTICE 'provision_dedicated_schema: schema "%" created for tenant % (HNSW index pending)',
        p_schema_name, p_tenant_id;
END;
$$;

COMMENT ON FUNCTION provision_dedicated_schema(uuid, text) IS
    'Transactional DDL Phase A of dedicated-schema provisioning (Task 12). '
    'Creates the schema, table, RLS policies, grants, and GIN index for a '
    'promoted tenant, then registers the schema in public.tenants. '
    'The non-transactional HNSW CONCURRENTLY index (Phase B) and fence '
    'release (Phase C) are issued by the Rust caller after this function '
    'commits. Idempotent: safe to retry after partial failure.';

-- Lock down EXECUTE so app_runtime (via PUBLIC) cannot invoke provisioning DDL functions.
-- db_owner retains EXECUTE automatically as the function owner.
REVOKE ALL ON FUNCTION validate_dedicated_schema_name(text),
                       provision_dedicated_schema(uuid, text) FROM PUBLIC;
