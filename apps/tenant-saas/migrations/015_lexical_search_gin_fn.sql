-- Migration: 015_lexical_search_gin_fn.sql
-- Purpose: Narrow SECURITY DEFINER helper `public.lexical_search_chunks` so
--          lexical candidate lookup uses `document_chunks_tsv_idx` (GIN)
--          under PostgreSQL 16 RLS.
-- Runs as db_owner. Forward-only (no down migration).
--
-- Why this exists:
--   In PostgreSQL 16, `pg_catalog.ts_match_vq(tsvector, tsquery)` (the `@@`
--   operator) has `proleakproof = false`. Because `document_chunks` has Row
--   Level Security enabled for `app_runtime`, PostgreSQL treats every table
--   scan as a security barrier and refuses to push `tsv_content @@ tsquery`
--   into `document_chunks_tsv_idx` — forcing a full sequential scan on every
--   lexical query (even single-token lookups like `SKU-1000`).
--
-- Security invariants (same pattern as `002_identity.sql::tenant_member_directory`):
--   1. Fail-closed tenant GUC enforcement: reads `public.app_tenant_id()` and
--      returns 0 rows whenever it is NULL or differs from `p_tenant_id`.
--   2. Strict schema ownership validation: accepts only `'public'`, the
--      caller tenant's `public.tenants.dedicated_schema`, or a schema tagged
--      with `COMMENT ON SCHEMA ... IS 'dedicated_tenant_id=<app_tenant_id>'`.
--      Any foreign schema, system schema, or invalid identifier returns 0 rows.
--   3. Interpolates `p_schema` exclusively via `%I` and always binds
--      `c.tenant_id = $1` to `public.app_tenant_id()`.
--   4. Returns ONLY chunk UUIDs (`id uuid`). Hydration (`search_repo::hydrate`),
--      vector search (`search_repo::vector_candidates`), and all chunk writes
--      remain direct `app_runtime` queries under PostgreSQL RLS.
--   5. Executes 2-stage adaptive lexical retrieval in one roundtrip:
--      Stage 1: strict-AND (`p_pos_and`) via GIN + `ts_rank_cd`.
--      Stage 2: ranked-OR fallback (`p_pos_or`) via `ts_rank(..., 32)` only
--      when Stage 1 returns fewer than `p_limit` rows and `p_pos_or <> p_pos_and`.

CREATE OR REPLACE FUNCTION public.lexical_search_chunks(
    p_schema    text,
    p_tenant_id uuid,
    p_pos_or    text,
    p_pos_and   text,
    p_neg       text,
    p_doc_ids   uuid[],
    p_limit     integer
) RETURNS TABLE (id uuid)
LANGUAGE plpgsql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_guc_tenant uuid;
    v_schema_ok  boolean;
    v_stage1     uuid[] := ARRAY[]::uuid[];
    v_rem        integer;
BEGIN
    v_guc_tenant := public.app_tenant_id();
    IF v_guc_tenant IS NULL OR p_tenant_id IS NULL OR v_guc_tenant <> p_tenant_id THEN
        RETURN;
    END IF;

    IF p_limit IS NULL OR p_limit <= 0 OR p_pos_or IS NULL OR p_pos_or = '' THEN
        RETURN;
    END IF;

    IF p_schema IS NULL OR p_schema = '' THEN
        RETURN;
    END IF;

    IF p_schema <> 'public' THEN
        SELECT EXISTS (
            SELECT 1
              FROM public.tenants t
             WHERE t.id = v_guc_tenant
               AND t.dedicated_schema = p_schema
        ) OR EXISTS (
            SELECT 1
              FROM pg_catalog.pg_namespace n
             WHERE n.nspname = p_schema
               AND pg_catalog.obj_description(n.oid, 'pg_namespace')
                   = 'dedicated_tenant_id=' || v_guc_tenant::text
        ) INTO v_schema_ok;

        IF NOT v_schema_ok THEN
            RETURN;
        END IF;
    END IF;

    -- ── Stage 1: Strict-AND via GIN + ts_rank_cd cover-density ranking ──────
    IF p_doc_ids IS NULL AND p_neg IS NULL THEN
        EXECUTE format(
            'SELECT coalesce(array_agg(s.id ORDER BY s.rn), ARRAY[]::uuid[]) FROM (
                SELECT sub.id, row_number() OVER () AS rn FROM (
                    SELECT c.id
                      FROM %I.document_chunks c,
                           pg_catalog.websearch_to_tsquery(''english'', $2) AS q_and
                     WHERE c.tenant_id = $1
                       AND c.tsv_content @@ q_and
                     ORDER BY pg_catalog.ts_rank_cd(c.tsv_content, q_and) DESC, c.id
                     LIMIT $3
                ) sub
            ) s',
            p_schema
        ) INTO v_stage1 USING v_guc_tenant, p_pos_and, p_limit;
    ELSIF p_doc_ids IS NOT NULL AND p_neg IS NULL THEN
        EXECUTE format(
            'SELECT coalesce(array_agg(s.id ORDER BY s.rn), ARRAY[]::uuid[]) FROM (
                SELECT sub.id, row_number() OVER () AS rn FROM (
                    SELECT c.id
                      FROM %I.document_chunks c,
                           pg_catalog.websearch_to_tsquery(''english'', $2) AS q_and
                     WHERE c.tenant_id = $1
                       AND c.document_id = ANY($3)
                       AND c.tsv_content @@ q_and
                     ORDER BY pg_catalog.ts_rank_cd(c.tsv_content, q_and) DESC, c.id
                     LIMIT $4
                ) sub
            ) s',
            p_schema
        ) INTO v_stage1 USING v_guc_tenant, p_pos_and, p_doc_ids, p_limit;
    ELSIF p_doc_ids IS NULL AND p_neg IS NOT NULL THEN
        EXECUTE format(
            'SELECT coalesce(array_agg(s.id ORDER BY s.rn), ARRAY[]::uuid[]) FROM (
                SELECT sub.id, row_number() OVER () AS rn FROM (
                    SELECT c.id
                      FROM %I.document_chunks c,
                           pg_catalog.websearch_to_tsquery(''english'', $2) AS q_and,
                           pg_catalog.websearch_to_tsquery(''english'', $3) AS q_neg
                     WHERE c.tenant_id = $1
                       AND pg_catalog.numnode(q_and) > 0
                       AND c.tsv_content @@ (q_and && q_neg)
                     ORDER BY pg_catalog.ts_rank_cd(c.tsv_content, q_and) DESC, c.id
                     LIMIT $4
                ) sub
            ) s',
            p_schema
        ) INTO v_stage1 USING v_guc_tenant, p_pos_and, p_neg, p_limit;
    ELSE
        EXECUTE format(
            'SELECT coalesce(array_agg(s.id ORDER BY s.rn), ARRAY[]::uuid[]) FROM (
                SELECT sub.id, row_number() OVER () AS rn FROM (
                    SELECT c.id
                      FROM %I.document_chunks c,
                           pg_catalog.websearch_to_tsquery(''english'', $2) AS q_and,
                           pg_catalog.websearch_to_tsquery(''english'', $3) AS q_neg
                     WHERE c.tenant_id = $1
                       AND c.document_id = ANY($4)
                       AND pg_catalog.numnode(q_and) > 0
                       AND c.tsv_content @@ (q_and && q_neg)
                     ORDER BY pg_catalog.ts_rank_cd(c.tsv_content, q_and) DESC, c.id
                     LIMIT $5
                ) sub
            ) s',
            p_schema
        ) INTO v_stage1 USING v_guc_tenant, p_pos_and, p_neg, p_doc_ids, p_limit;
    END IF;

    RETURN QUERY
        SELECT u
          FROM pg_catalog.unnest(v_stage1) WITH ORDINALITY AS x(u, ord)
         ORDER BY ord;

    v_rem := p_limit - coalesce(pg_catalog.array_length(v_stage1, 1), 0);
    IF v_rem <= 0 OR p_pos_or = p_pos_and THEN
        RETURN;
    END IF;

    -- ── Stage 2: Ranked-OR fallback for remaining slots (ts_rank only) ──────
    IF p_doc_ids IS NULL AND p_neg IS NULL THEN
        RETURN QUERY EXECUTE format(
            'SELECT c.id
               FROM %I.document_chunks c,
                    pg_catalog.websearch_to_tsquery(''english'', $2) AS q_or
              WHERE c.tenant_id = $1
                AND c.tsv_content @@ q_or
                AND NOT (c.id = ANY($3))
              ORDER BY pg_catalog.ts_rank(c.tsv_content, q_or, 32) DESC, c.id
              LIMIT $4',
            p_schema
        ) USING v_guc_tenant, p_pos_or, v_stage1, v_rem;
    ELSIF p_doc_ids IS NOT NULL AND p_neg IS NULL THEN
        RETURN QUERY EXECUTE format(
            'SELECT c.id
               FROM %I.document_chunks c,
                    pg_catalog.websearch_to_tsquery(''english'', $2) AS q_or
              WHERE c.tenant_id = $1
                AND c.document_id = ANY($3)
                AND c.tsv_content @@ q_or
                AND NOT (c.id = ANY($4))
              ORDER BY pg_catalog.ts_rank(c.tsv_content, q_or, 32) DESC, c.id
              LIMIT $5',
            p_schema
        ) USING v_guc_tenant, p_pos_or, p_doc_ids, v_stage1, v_rem;
    ELSIF p_doc_ids IS NULL AND p_neg IS NOT NULL THEN
        RETURN QUERY EXECUTE format(
            'SELECT c.id
               FROM %I.document_chunks c,
                    pg_catalog.websearch_to_tsquery(''english'', $2) AS q_or,
                    pg_catalog.websearch_to_tsquery(''english'', $3) AS q_neg
              WHERE c.tenant_id = $1
                AND pg_catalog.numnode(q_or) > 0
                AND c.tsv_content @@ (q_or && q_neg)
                AND NOT (c.id = ANY($4))
              ORDER BY pg_catalog.ts_rank(c.tsv_content, q_or, 32) DESC, c.id
              LIMIT $5',
            p_schema
        ) USING v_guc_tenant, p_pos_or, p_neg, v_stage1, v_rem;
    ELSE
        RETURN QUERY EXECUTE format(
            'SELECT c.id
               FROM %I.document_chunks c,
                    pg_catalog.websearch_to_tsquery(''english'', $2) AS q_or,
                    pg_catalog.websearch_to_tsquery(''english'', $3) AS q_neg
              WHERE c.tenant_id = $1
                AND c.document_id = ANY($4)
                AND pg_catalog.numnode(q_or) > 0
                AND c.tsv_content @@ (q_or && q_neg)
                AND NOT (c.id = ANY($5))
              ORDER BY pg_catalog.ts_rank(c.tsv_content, q_or, 32) DESC, c.id
              LIMIT $6',
            p_schema
        ) USING v_guc_tenant, p_pos_or, p_neg, p_doc_ids, v_stage1, v_rem;
    END IF;
END;
$$;

REVOKE ALL ON FUNCTION public.lexical_search_chunks(text, uuid, text, text, text, uuid[], integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.lexical_search_chunks(text, uuid, text, text, text, uuid[], integer) TO app_runtime;
