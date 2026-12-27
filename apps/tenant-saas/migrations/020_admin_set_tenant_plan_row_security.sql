-- Scope transaction-local `app.tenant_id` inside `admin_set_tenant_plan` so
-- RLS on `tenants` and `audit_logs` permits updating/auditing only `p_tenant_id`
-- without requiring `BYPASSRLS` on `db_owner`.
ALTER FUNCTION public.admin_set_tenant_plan(uuid, text, text, text)
    RESET row_security;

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

    PERFORM set_config('app.current_tenant_id', p_tenant_id::text, true);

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
