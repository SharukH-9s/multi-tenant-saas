-- Migration: 016_harden_phase1_to_4.sql
-- Purpose: Phases 1-4 Bite 1 + Bite 2 database hardening:
--   1. Enforce tenants.plan CHECK + revoke app_runtime UPDATE (plan) & users UPDATE.
--   2. Fix memberships_protect_last_owner() deadlock (40P01) + cascade delete + search_path.
--   3. Add documents_object_key_uniq index + column-level UPDATE grants on documents.
--   4. Add claimed_until & dead_lettered_at to storage_orphans for multi-replica Pass 1.
--   5. Add narrow SECURITY DEFINER helpers for least-privilege Pass 2 & Pass 1 live check.
--   6. Widen usage_records.operation CHECK to include 'ingestion_embed'.
--   7. Fix sweep_ingestion_jobs() Rule A/B zombie requeue loop + parameter clamping.
-- Runs as db_owner. Forward-only (no down migration).

-- ---------------------------------------------------------------------------
-- 1. Tenants plan CHECK & least-privilege column grants
-- ---------------------------------------------------------------------------

ALTER TABLE public.tenants
    ADD CONSTRAINT tenants_plan_check CHECK (plan IN ('free', 'pro', 'enterprise'));

-- app_runtime may update name, slug, status, updated_at — never plan,
-- dedicated_schema, or promotion_fenced.
REVOKE UPDATE ON public.tenants FROM app_runtime;
GRANT UPDATE (name, slug, status, updated_at) ON public.tenants TO app_runtime;

-- Close unused UPDATE grant on public.users (zero runtime callers).
REVOKE UPDATE ON public.users FROM app_runtime;

-- ---------------------------------------------------------------------------
-- 2. Harden trigger functions: search_path, cascade delete, deadlock-free lock
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION public.set_updated_at() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public
AS $$
BEGIN
    NEW.updated_at = now();
    RETURN NEW;
END
$$;

CREATE OR REPLACE FUNCTION public.memberships_protect_last_owner() RETURNS trigger
LANGUAGE plpgsql
SET search_path = pg_catalog, public
AS $$
DECLARE
    other_owners int;
BEGIN
    IF OLD.role = 'owner' AND OLD.status = 'active'
       AND (TG_OP = 'DELETE' OR NEW.role <> 'owner' OR NEW.status <> 'active') THEN

        -- Allow ON DELETE CASCADE when the parent tenant row itself is being deleted.
        IF TG_OP = 'DELETE' AND NOT EXISTS (
            SELECT 1 FROM public.tenants WHERE id = OLD.tenant_id
        ) THEN
            RETURN OLD;
        END IF;

        -- Serialize concurrent owner demotions/removals per tenant without
        -- lock-order inversion (eliminates SQLSTATE 40P01 deadlocks).
        PERFORM pg_catalog.pg_advisory_xact_lock(
            pg_catalog.hashtext('memberships_last_owner'),
            pg_catalog.hashtext(OLD.tenant_id::text)
        );

        SELECT count(*) INTO other_owners
          FROM public.memberships
         WHERE tenant_id = OLD.tenant_id
           AND role = 'owner'
           AND status = 'active'
           AND id <> OLD.id;

        IF other_owners = 0 THEN
            -- The app maps P0001 + hint LAST_OWNER to a 409 LAST_OWNER error.
            RAISE EXCEPTION 'last active owner' USING ERRCODE = 'P0001', HINT = 'LAST_OWNER';
        END IF;
    END IF;

    RETURN CASE WHEN TG_OP = 'DELETE' THEN OLD ELSE NEW END;
END
$$;

-- ---------------------------------------------------------------------------
-- 3. Documents object_key unique index & column-level UPDATE grants
-- ---------------------------------------------------------------------------

-- Enforces global object_key uniqueness and makes Pass 1 / Pass 3 live-key
-- checks O(log N) index lookups instead of full table scans.
CREATE UNIQUE INDEX documents_object_key_uniq
    ON public.documents (object_key);

-- Restrict app_runtime UPDATE to mutable display/lifecycle columns; immutable
-- identity & storage fields (id, tenant_id, uploaded_by, original_filename,
-- content_hash, object_key, mime_type, size_bytes, created_at) cannot be altered.
REVOKE UPDATE ON public.documents FROM app_runtime;
GRANT UPDATE (title, status, failure_code, failure_detail, chunk_count, deleted_at, updated_at)
    ON public.documents TO app_runtime;

-- ---------------------------------------------------------------------------
-- 4. storage_orphans multi-replica claim lease & dead-letter tracking
-- ---------------------------------------------------------------------------

ALTER TABLE public.storage_orphans
    ADD COLUMN claimed_until    timestamptz,
    ADD COLUMN dead_lettered_at timestamptz;

DROP INDEX IF EXISTS public.storage_orphans_due_idx;
CREATE INDEX storage_orphans_due_idx
    ON public.storage_orphans (next_attempt_at)
    WHERE dead_lettered_at IS NULL;

-- ---------------------------------------------------------------------------
-- 5. Narrow SECURITY DEFINER helpers for least-privilege Pass 2 & Pass 1 guard
--    (Same pattern as 005_ingestion_sweeper.sql: owned by db_owner, never
--     returns document content, eliminates db_owner pool from API & worker.)
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION public.claim_stuck_deleting_documents(
    p_limit        integer,
    p_min_age_secs integer
)
RETURNS TABLE (id uuid, tenant_id uuid, object_key text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_limit   integer := LEAST(GREATEST(COALESCE(p_limit, 100), 1), 500);
    v_min_age integer := GREATEST(COALESCE(p_min_age_secs, 60), 30);
BEGIN
    RETURN QUERY
    SELECT d.id, d.tenant_id, d.object_key
      FROM public.documents d
     WHERE d.status = 'deleting'
       AND d.deleted_at < now() - make_interval(secs => v_min_age)
       AND NOT EXISTS (
           SELECT 1
             FROM public.storage_orphans o
            WHERE o.object_key = d.object_key
              AND (o.dead_lettered_at IS NOT NULL OR o.next_attempt_at > now())
       )
     ORDER BY d.deleted_at
     LIMIT v_limit;
END
$$;

CREATE OR REPLACE FUNCTION public.finalize_deleted_document(p_document_id uuid)
RETURNS boolean
LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_rows integer;
BEGIN
    UPDATE public.documents
       SET status = 'deleted'
     WHERE id = p_document_id
       AND status = 'deleting';
    GET DIAGNOSTICS v_rows = ROW_COUNT;
    RETURN v_rows > 0;
END
$$;

CREATE OR REPLACE FUNCTION public.is_object_key_live(p_object_key text)
RETURNS boolean
LANGUAGE sql STABLE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
    SELECT EXISTS (
        SELECT 1
          FROM public.documents
         WHERE object_key = p_object_key
           AND deleted_at IS NULL
    );
$$;

REVOKE ALL ON FUNCTION public.claim_stuck_deleting_documents(integer, integer),
                       public.finalize_deleted_document(uuid),
                       public.is_object_key_live(text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.claim_stuck_deleting_documents(integer, integer),
                          public.finalize_deleted_document(uuid),
                          public.is_object_key_live(text) TO app_runtime;

-- ---------------------------------------------------------------------------
-- 6. Widen usage_records.operation CHECK to include ingestion embeddings
-- ---------------------------------------------------------------------------

ALTER TABLE public.usage_records
    DROP CONSTRAINT usage_records_operation_check,
    ADD CONSTRAINT usage_records_operation_check
        CHECK (operation IN ('rag_ask', 'rag_stream', 'ingestion_embed'));

-- ---------------------------------------------------------------------------
-- 7. Harden sweep_ingestion_jobs(): fix Rule B zombie loop & clamp inputs
-- ---------------------------------------------------------------------------

CREATE OR REPLACE FUNCTION public.sweep_ingestion_jobs(
    p_batch              integer,
    p_pending_stale_secs integer
)
RETURNS TABLE (job_id uuid, tenant_id uuid, action text)
LANGUAGE plpgsql VOLATILE SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
#variable_conflict use_column
DECLARE
    v_batch              integer := LEAST(GREATEST(COALESCE(p_batch, 500), 1), 1000);
    v_pending_stale_secs integer := GREATEST(COALESCE(p_pending_stale_secs, 300), 30);
BEGIN
    -- Rule 0: active jobs whose document was deleted -> cancelled
    RETURN QUERY
    WITH c AS (
        SELECT j.id FROM public.ingestion_jobs j
          JOIN public.documents d ON d.tenant_id = j.tenant_id AND d.id = j.document_id
         WHERE j.status IN ('pending', 'processing', 'retry_scheduled')
           AND d.deleted_at IS NOT NULL
         LIMIT v_batch FOR UPDATE OF j SKIP LOCKED),
    jc AS (
        UPDATE public.ingestion_jobs j
           SET status = 'cancelled', lease_token = NULL, locked_until = NULL,
               locked_by = NULL, completed_at = now()
          FROM c WHERE j.id = c.id
        RETURNING j.id, j.tenant_id)
    SELECT jc.id, jc.tenant_id, 'cancelled'::text FROM jc;

    -- Rule A: attempts exhausted on expired lease OR stranded pending/retry_scheduled
    --         -> failed (job and document). Self-heals exhausted jobs.
    RETURN QUERY
    WITH c AS (
        SELECT j.id, j.tenant_id, j.document_id FROM public.ingestion_jobs j
          JOIN public.documents d ON d.tenant_id = j.tenant_id AND d.id = j.document_id
         WHERE d.deleted_at IS NULL
           AND j.attempts >= j.max_attempts
           AND (   (j.status = 'processing' AND j.locked_until < now())
                OR  j.status IN ('pending', 'retry_scheduled'))
         ORDER BY COALESCE(j.locked_until, j.updated_at)
         LIMIT v_batch
           FOR UPDATE OF j, d SKIP LOCKED),
    jf AS (
        UPDATE public.ingestion_jobs j
           SET status = 'failed', lease_token = NULL, locked_until = NULL,
               locked_by = NULL, last_error_code = 'ATTEMPTS_EXHAUSTED',
               last_error_at = now(), completed_at = now()
          FROM c WHERE j.id = c.id
        RETURNING j.id, j.tenant_id),
    df AS (
        UPDATE public.documents d
           SET status = 'failed', failure_code = 'ATTEMPTS_EXHAUSTED',
               failure_detail = 'worker did not finish within the lease on the final attempt'
          FROM c WHERE d.tenant_id = c.tenant_id AND d.id = c.document_id)
    SELECT jf.id, jf.tenant_id, 'failed'::text FROM jf;

    -- Rule B: expired lease with attempts left, due retry, or stale pending
    --         -> pending + a new outbox event.
    -- Explicit `j.attempts < j.max_attempts` prevents Rule B from ever
    -- requeuing exhausted jobs when Rule A skips a locked row or hits v_batch.
    RETURN QUERY
    WITH c AS (
        SELECT j.id, j.tenant_id, j.document_id, (j.status = 'processing') AS was_leased
          FROM public.ingestion_jobs j
          JOIN public.documents d ON d.tenant_id = j.tenant_id AND d.id = j.document_id
         WHERE d.deleted_at IS NULL
           AND j.attempts < j.max_attempts
           AND (   (j.status = 'processing'      AND j.locked_until < now())
                OR (j.status = 'retry_scheduled' AND j.available_at <= now())
                OR (j.status = 'pending'         AND j.last_enqueued_at
                                                     < now() - make_interval(secs => v_pending_stale_secs)))
           AND NOT EXISTS (SELECT 1 FROM public.outbox_events o
                            WHERE o.aggregate_id = j.id
                              AND o.published_at IS NULL AND o.dead_lettered_at IS NULL)
         LIMIT v_batch FOR UPDATE OF j, d SKIP LOCKED),
    jr AS (
        UPDATE public.ingestion_jobs j
           SET status = 'pending', lease_token = NULL, locked_until = NULL,
               locked_by = NULL, last_enqueued_at = now()
          FROM c WHERE j.id = c.id
        RETURNING j.id, j.tenant_id, j.document_id),
    dr AS (
        UPDATE public.documents d SET status = 'retry_scheduled'
          FROM c WHERE c.was_leased AND d.tenant_id = c.tenant_id AND d.id = c.document_id),
    ob AS (
        INSERT INTO public.outbox_events (tenant_id, aggregate_type, aggregate_id, event_type, payload)
        SELECT jr.tenant_id, 'ingestion_job', jr.id, 'ingestion.requested',
               jsonb_build_object('v', 1, 'job_id', jr.id, 'tenant_id', jr.tenant_id,
                                  'document_id', jr.document_id)
          FROM jr)
    SELECT jr.id, jr.tenant_id, 'requeued'::text FROM jr;
END $$;

REVOKE ALL ON FUNCTION public.sweep_ingestion_jobs(integer, integer) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.sweep_ingestion_jobs(integer, integer) TO app_runtime;
