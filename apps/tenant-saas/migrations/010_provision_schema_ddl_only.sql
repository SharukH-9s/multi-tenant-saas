-- Migration: 010_provision_schema_ddl_only.sql
-- Purpose: Extracts `provision_dedicated_schema_ddl(uuid, text)` (DDL only, no
--          `public.tenants` mutation) for the 5-phase live promotion protocol
--          (Task 13), and updates `provision_dedicated_schema(uuid, text)` to
--          delegate to it so DDL lives in a single place.
-- Runs as db_owner. Forward-only (no down migration).
--
-- Why this split exists:
--   During a live promotion of a tenant that already has chunks in
--   `public.document_chunks`, `tenants.dedicated_schema` MUST stay NULL while
--   the empty schema is created (Phase 0), pre-copied (Phase 1), and indexed
--   (Phase 1b). Otherwise searches would immediately route to an empty table.
--   Only Phase 3 (atomic cutover) flips `tenants.dedicated_schema`.
--
--   Meanwhile, Task 12's `provision_dedicated_schema(uuid, text)` continues to
--   work identically for brand-new empty tenants and the `provision-schema` CLI.

-- ---------------------------------------------------------------------------
-- DDL-only provisioning helper (Steps 0–6; does NOT modify public.tenants)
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
    v_existing text;
BEGIN
    -- Guard 1: validate the schema name against ^tenant_[a-z0-9_]{1,56}$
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

    -- Step 1: Create schema
    EXECUTE format('CREATE SCHEMA IF NOT EXISTS %I', p_schema_name);

    -- Step 2: Lock down schema access
    EXECUTE format('REVOKE ALL ON SCHEMA %I FROM PUBLIC', p_schema_name);
    EXECUTE format('GRANT USAGE ON SCHEMA %I TO app_runtime', p_schema_name);

    -- Step 3: Create the document_chunks table (identical shape to public)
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

    -- Step 6: GIN index for full-text search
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
END;
$$;

COMMENT ON FUNCTION provision_dedicated_schema_ddl(uuid, text) IS
    'Creates a dedicated tenant schema, document_chunks table, RLS policies, '
    'grants, and GIN index without modifying public.tenants. Used by Phase 0 '
    'of the 5-phase live promotion protocol (Task 13) so traffic remains on '
    'public.document_chunks until Phase 3 atomic cutover. Idempotent.';

-- ---------------------------------------------------------------------------
-- Keep Task 12's provision_dedicated_schema() delegating to the DDL helper
-- so schema DDL has a single source of truth.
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
    PERFORM provision_dedicated_schema_ddl(p_tenant_id, p_schema_name);

    -- Steps 7 & 8: fence and register schema atomically for standalone provisioning
    UPDATE public.tenants
       SET promotion_fenced = true,
           dedicated_schema = p_schema_name
     WHERE id = p_tenant_id;

    RAISE NOTICE 'provision_dedicated_schema: schema "%" created for tenant % (HNSW index pending)',
        p_schema_name, p_tenant_id;
END;
$$;

REVOKE ALL ON FUNCTION provision_dedicated_schema_ddl(uuid, text),
                       provision_dedicated_schema(uuid, text) FROM PUBLIC;
