-- Migration: 019_admin_set_tenant_plan.sql
-- Purpose: Narrow SECURITY DEFINER helper so the platform-admin API endpoint can
--          update public.tenants.plan and atomically record an audit_logs row
--          without granting app_runtime direct UPDATE (plan) on public.tenants.
-- Runs as db_owner. Forward-only (no down migration).

CREATE OR REPLACE FUNCTION public.admin_set_tenant_plan(
    p_tenant_id  uuid,
    p_plan       text,
    p_request_id text DEFAULT NULL,
    p_source_ip  text DEFAULT NULL
) RETURNS SETOF public.tenants
LANGUAGE plpgsql
SECURITY DEFINER
SET search_path = pg_catalog, public
AS $$
DECLARE
    v_updated public.tenants%ROWTYPE;
BEGIN
    IF p_plan NOT IN ('free', 'pro', 'enterprise') THEN
        RAISE EXCEPTION 'invalid tenant plan: %', p_plan
            USING ERRCODE = '22023';
    END IF;

    UPDATE public.tenants
       SET plan = p_plan,
           updated_at = now()
     WHERE id = p_tenant_id
     RETURNING * INTO v_updated;

    IF NOT FOUND THEN
        RETURN;
    END IF;

    INSERT INTO public.audit_logs (
        tenant_id,
        actor_user_id,
        action,
        resource_type,
        resource_id,
        request_id,
        source_ip,
        metadata
    ) VALUES (
        v_updated.id,
        NULL,
        'tenant.updated',
        'tenant',
        v_updated.id::text,
        NULLIF(left(p_request_id, 128), ''),
        NULLIF(left(p_source_ip, 64), ''),
        jsonb_build_object(
            'changed_fields', jsonb_build_array('plan'),
            'plan', p_plan,
            'actor_type', 'platform_admin'
        )
    );

    RETURN NEXT v_updated;
END;
$$;

REVOKE ALL ON FUNCTION public.admin_set_tenant_plan(uuid, text, text, text) FROM PUBLIC;
GRANT EXECUTE ON FUNCTION public.admin_set_tenant_plan(uuid, text, text, text) TO app_runtime;
