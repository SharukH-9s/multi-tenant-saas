//! Security test: append-only `audit_logs` RLS isolation, privilege denial, and
//! cross-tenant concealment (Phase 7, ADR-010 H4, L8).

use axum::http::{Method, StatusCode};
use serde_json::json;
use test_support::{unique, TestApp};
use uuid::Uuid;

#[tokio::test]
async fn app_runtime_cannot_update_or_delete_audit_logs_and_no_guc_sees_zero_rows() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner = app.create_session().await;
    let (st, created) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Sec Audit", "slug": unique("secaud") })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    let tenant_id: Uuid = created["id"].as_str().unwrap().parse().unwrap();

    // 1. Verify RLS config on pg_class: ENABLE without FORCE.
    let (rls, force): (bool, bool) = sqlx::query_as(
        "SELECT relrowsecurity, relforcerowsecurity FROM pg_class WHERE relname = 'audit_logs'",
    )
    .fetch_one(app.owner())
    .await
    .expect("query pg_class");
    assert!(rls, "audit_logs must have ENABLE ROW LEVEL SECURITY");
    assert!(!force, "audit_logs must not have FORCE ROW LEVEL SECURITY");

    // 2. app_runtime with NO GUC sees 0 rows and cannot INSERT.
    let visible: Vec<(Uuid,)> = sqlx::query_as("SELECT id FROM public.audit_logs")
        .fetch_all(&app.runtime_pool)
        .await
        .expect("select with no guc");
    assert!(visible.is_empty(), "no GUC must fail closed with 0 rows");

    let insert_no_guc = sqlx::query(
        "INSERT INTO public.audit_logs (tenant_id, action, resource_type) \
         VALUES ($1, 'tenant.updated', 'tenant')",
    )
    .bind(tenant_id)
    .execute(&app.runtime_pool)
    .await;
    assert!(
        insert_no_guc.is_err(),
        "INSERT without tenant GUC must be blocked by RLS WITH CHECK"
    );

    // 3. app_runtime is DENIED UPDATE and DELETE at the privilege level.
    let upd = sqlx::query("UPDATE public.audit_logs SET action = 'forged'")
        .execute(&app.runtime_pool)
        .await;
    assert!(
        upd.is_err(),
        "app_runtime must be denied UPDATE on audit_logs"
    );

    let del = sqlx::query("DELETE FROM public.audit_logs")
        .execute(&app.runtime_pool)
        .await;
    assert!(
        del.is_err(),
        "app_runtime must be denied DELETE on audit_logs"
    );
}

#[tokio::test]
async fn audit_logs_strictly_isolated_between_tenants_at_api_and_rls_layers() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner_a = app.create_session().await;
    let owner_b = app.create_session().await;

    let (sa, ba) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Tenant A", "slug": unique("aud-a") })),
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(sa, StatusCode::CREATED, "{ba}");
    let tenant_a: Uuid = ba["id"].as_str().unwrap().parse().unwrap();

    let (sb, bb) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Tenant B", "slug": unique("aud-b") })),
            Some(&owner_b.access_token),
        )
        .await;
    assert_eq!(sb, StatusCode::CREATED, "{bb}");
    let tenant_b: Uuid = bb["id"].as_str().unwrap().parse().unwrap();

    // 1. Owner A requesting Tenant B's audit logs -> 404 NotFound (concealment).
    let (status, _) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_b}/audit-logs"),
            None,
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // 2. Owner A's own audit logs never contain Tenant B rows.
    let (status, body) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_a}/audit-logs"),
            None,
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let items = body["items"].as_array().unwrap();
    assert!(!items.is_empty());
    assert!(items
        .iter()
        .all(|row| row["tenant_id"] == tenant_a.to_string()));

    // 3. Raw RLS under Tenant A GUC cannot see or insert Tenant B audit rows.
    let mut tx = app.runtime_pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
        .bind(tenant_a.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();

    let rows: Vec<(Uuid,)> = sqlx::query_as("SELECT tenant_id FROM public.audit_logs")
        .fetch_all(&mut *tx)
        .await
        .unwrap();
    assert!(!rows.is_empty());
    assert!(rows.iter().all(|(tid,)| *tid == tenant_a));

    let cross_insert = sqlx::query(
        "INSERT INTO public.audit_logs (tenant_id, action, resource_type) \
         VALUES ($1, 'tenant.updated', 'tenant')",
    )
    .bind(tenant_b)
    .execute(&mut *tx)
    .await;
    assert!(
        cross_insert.is_err(),
        "INSERT into foreign tenant_id must fail RLS WITH CHECK"
    );
    tx.rollback().await.unwrap();
}
