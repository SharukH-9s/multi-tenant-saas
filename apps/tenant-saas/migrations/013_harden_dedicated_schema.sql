-- Migration: 013_harden_dedicated_schema.sql
-- Purpose: Hardens Option B.1 dedicated-schema invariants, privileges, and
--          provisioning DDL (Phase 5 hardening).
-- Runs as db_owner. Forward-only (no down migration).
--
-- Changes:
--   1. Replaces the redundant non-unique partial index on public.tenants(id)
--      with a UNIQUE partial index on public.tenants(dedicated_schema)
--      (enforced globally across all tenants, bypassing FORCE RLS).
--   2. Restricts app_runtime INSERT and UPDATE grants on public.tenants to
--      column-level grants excluding `dedicated_schema` and `promotion_fenced`,
--      matching the least-privilege pattern used on public.users (002).
--   3. Hardens `provision_dedicated_schema_ddl(uuid, text)`:
--        - Enforces per-tenant schema ownership via schema comment and foreign-row
--          check so two tenants can never collide on the same schema name.
--        - Adds `CONSTRAINT document_chunks_single_tenant CHECK (tenant_id = '<uuid>')`
--          on dedicated tables as a physical DB-level defense-in-depth guard.
--        - Defers GIN index creation out of Phase 0 DDL so live promotion builds
--          GIN in bulk (Phase 1b CONCURRENTLY) after Phase 1 pre-copy.
--   4. Hardens `provision_dedicated_schema(uuid, text)` (empty-tenant SQL helper)
--      to reject tenants that already have rows in public.document_chunks.

-- ---------------------------------------------------------------------------
-- 1. Replace redundant index with global UNIQUE partial index on dedicated_schema
-- ---------------------------------------------------------------------------

DROP INDEX IF EXISTS public.tenants_dedicated_schema_idx;

CREATE UNIQUE INDEX tenants_dedicated_schema_unique
    ON public.tenants (dedicated_schema)
    WHERE dedicated_schema IS NOT NULL;

COMMENT ON INDEX public.tenants_dedicated_schema_unique IS
    'Enforces global 1:1 ownership of dedicated_schema names across all tenants '
    '(bypasses FORCE RLS on public.tenants).';

-- ---------------------------------------------------------------------------
-- 2. Column-level least-privilege grants on public.tenants for app_runtime
-- ---------------------------------------------------------------------------
-- app_runtime keeps table-level SELECT (needed by tenant_resolver / tenant_repo),
-- but may never write dedicated_schema or promotion_fenced via INSERT or UPDATE.

REVOKE INSERT, UPDATE ON public.tenants FROM app_runtime;
GRANT INSERT (id, name, slug, plan, status) ON public.tenants TO app_runtime;
GRANT UPDATE (name, slug, plan, status, updated_at) ON public.tenants TO app_runtime;

-- ---------------------------------------------------------------------------
-- 3. Hardened DDL-only provisioning helper (Steps 0-5; defers GIN to Phase 1b)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION provision_dedicated_schema_ddl(
    p_tenant_id   uuid,
    p_schema_name text
)
    RETURNS void
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public
    AS $$
DECLARE
    v_existing         text;
    v_owner_tag        text := format('dedicated_tenant_id=%s', p_tenant_id);
    v_schema_comment   text;
    v_has_foreign_rows boolean;
BEGIN
    -- Guard 1: validate schema name against ^tenant_[a-z0-9_]{1,56}$
    PERFORM validate_dedicated_schema_name(p_schema_name);

    -- Scope transaction to p_tenant_id for FORCE RLS on public.tenants
    PERFORM set_config('app.current_tenant_id', coalesce(p_tenant_id::text, ''), true);

    -- Guard 2: tenant must exist
    IF NOT EXISTS (SELECT 1 FROM public.tenants WHERE id = p_tenant_id) THEN
        RAISE EXCEPTION 'Tenant % does not exist', p_tenant_id
            USING ERRCODE = 'no_data_found';
    END IF;

    -- Guard 3: reject double-promotion to a different schema; allow same-schema retry
    SELECT dedicated_schema INTO v_existing
      FROM public.tenants
     WHERE id = p_tenant_id;
    IF v_existing IS NOT NULL AND v_existing <> p_schema_name THEN
        RAISE EXCEPTION
            'Tenant % is already promoted to schema "%" — cannot re-promote to "%"',
            p_tenant_id, v_existing, p_schema_name
            USING ERRCODE = 'unique_violation';
    END IF;

    -- Guard 4: prevent two different tenants from claiming the same schema name
    -- (catches collisions even before Phase 3's UPDATE hits tenants_dedicated_schema_unique)
    SELECT obj_description(n.oid, 'pg_namespace')
      INTO v_schema_comment
      FROM pg_namespace n
     WHERE n.nspname = p_schema_name;

    IF v_schema_comment IS NOT NULL
       AND v_schema_comment LIKE 'dedicated_tenant_id=%'
       AND v_schema_comment <> v_owner_tag THEN
        RAISE EXCEPTION
            'Dedicated schema "%" is already owned by another tenant',
            p_schema_name
            USING ERRCODE = 'unique_violation',
                  CONSTRAINT = 'tenants_dedicated_schema_unique';
    END IF;

    IF to_regclass(format('%I.document_chunks', p_schema_name)) IS NOT NULL THEN
        EXECUTE format(
            'SELECT EXISTS (SELECT 1 FROM %I.document_chunks WHERE tenant_id <> $1)',
            p_schema_name
        )
        INTO v_has_foreign_rows
        USING p_tenant_id;

        IF v_has_foreign_rows THEN
            RAISE EXCEPTION
                'Dedicated schema "%" already contains rows belonging to another tenant',
                p_schema_name
                USING ERRCODE = 'unique_violation',
                      CONSTRAINT = 'tenants_dedicated_schema_unique';
        END IF;
    END IF;

    -- Step 1: Create schema and stamp ownership metadata
    EXECUTE format('CREATE SCHEMA IF NOT EXISTS %I', p_schema_name);
    EXECUTE format('COMMENT ON SCHEMA %I IS %L', p_schema_name, v_owner_tag);

    -- Step 2: Lock down schema access
    EXECUTE format('REVOKE ALL ON SCHEMA %I FROM PUBLIC', p_schema_name);
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO app_runtime', p_schema_name);

    -- Step 3: Create the document_chunks table (identical shape to public +
    -- physical single-tenant CHECK constraint for defense-in-depth).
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
            CONSTRAINT document_chunks_single_tenant CHECK (tenant_id = %L::uuid),
            CONSTRAINT document_chunks_position_unique UNIQUE (tenant_id, document_id, chunk_index),
            CONSTRAINT document_chunks_document_fk FOREIGN KEY (tenant_id, document_id)
                REFERENCES public.documents (tenant_id, id) ON DELETE CASCADE
        )
        $ddl$,
        p_schema_name,
        p_tenant_id::text
    );

    -- Step 4: Row-level security (ENABLE without FORCE, matching public.document_chunks)
    EXECUTE format('ALTER TABLE %I.document_chunks ENABLE ROW LEVEL SECURITY', p_schema_name);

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

    -- Step 5: Grants for app_runtime (immutable chunks: no UPDATE)
    EXECUTE format('REVOKE ALL ON %I.document_chunks FROM PUBLIC', p_schema_name);
    EXECUTE format(
        'GRANT SELECT, INSERT, DELETE ON %I.document_chunks TO app_runtime',
        p_schema_name
    );

    -- Note: GIN and HNSW indexes are intentionally built CONCURRENTLY in Phase 1b
    -- after bulk pre-copy (so Phase 1 does not pay incremental GIN maintenance).
END;
$$;

COMMENT ON FUNCTION provision_dedicated_schema_ddl(uuid, text) IS
    'Creates a dedicated tenant schema, single-tenant document_chunks table, '
    'RLS policies, and app_runtime grants without modifying public.tenants or '
    'building indexes prematurely. Enforces cross-tenant schema ownership. '
    'Used by Phase 0 of promote-tenant. Idempotent.';

-- ---------------------------------------------------------------------------
-- 4. Guarded empty-tenant SQL helper (refuses tenants with existing public rows)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION provision_dedicated_schema(
    p_tenant_id   uuid,
    p_schema_name text
)
    RETURNS void
    LANGUAGE plpgsql
    SET search_path = pg_catalog, public
    AS $$
BEGIN
    -- Refuse to route a tenant with existing chunks to an empty schema.
    IF EXISTS (
        SELECT 1 FROM public.document_chunks WHERE tenant_id = p_tenant_id
    ) THEN
        RAISE EXCEPTION
            'Tenant % already has chunks in public.document_chunks — use promote-tenant for live migration',
            p_tenant_id
            USING ERRCODE = 'object_not_in_prerequisite_state';
    END IF;

    PERFORM provision_dedicated_schema_ddl(p_tenant_id, p_schema_name);

    -- Table is guaranteed empty here, so creating GIN inside the tx is instant.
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

    UPDATE public.tenants
       SET promotion_fenced = true,
           dedicated_schema = p_schema_name
     WHERE id = p_tenant_id;

    RAISE NOTICE 'provision_dedicated_schema: empty schema "%" provisioned for tenant %',
        p_schema_name, p_tenant_id;
END;
$$;

COMMENT ON FUNCTION provision_dedicated_schema(uuid, text) IS
    'Empty-tenant SQL provisioning helper (rejects tenants with rows in '
    'public.document_chunks). Live tenant migration must use promote-tenant.';

REVOKE ALL ON FUNCTION validate_dedicated_schema_name(text),
                       provision_dedicated_schema_ddl(uuid, text),
                       provision_dedicated_schema(uuid, text) FROM PUBLIC;
