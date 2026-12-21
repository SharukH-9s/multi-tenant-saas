//! Phase 7 integration tests for append-only `audit_logs` and
//! `GET /api/v1/tenants/{tenant_id}/audit-logs` (ADR-010 H4).

use axum::http::{Method, StatusCode};
use serde_json::json;
use tenant_saas::services::promotion_service::{self, PromotionOptions};
use test_support::{unique, TestApp, TestAppOptions};
use uuid::Uuid;

use crate::rag_support::drop_schema;

#[tokio::test]
async fn audit_trail_records_lifecycle_actions_supports_filters_and_cursor_pagination() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        quota_free_max_documents: Some(1),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let owner = app.create_session().await;
    let member = app.create_session().await;

    // 1. Create tenant -> records `tenant.created`
    let slug = unique("aud");
    let (status, tenant_body) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Audit Corp", "slug": slug })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{tenant_body}");
    let tenant_id: Uuid = tenant_body["id"].as_str().unwrap().parse().unwrap();

    // 2. Update tenant -> records `tenant.updated`
    let (status, body) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "name": "Audit Corp Updated" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 3. Invite member -> records `member.invited`
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/invitations"),
            Some(json!({ "email": member.email, "role": "member" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // 4. Member accepts -> records `member.joined`
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{tenant_id}/accept"),
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 5. Role change -> records `member.role_changed`
    let (status, body) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", member.user_id),
            Some(json!({ "role": "admin" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // 6. Upload doc #1 -> records `document.uploaded` (and zero raw filename / object_key in metadata!)
    let secret_filename = "confidential-payroll-2026.txt";
    let (status, doc_body) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            secret_filename,
            b"Quarterly report body text",
            Some("Report"),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED, "{doc_body}");
    let doc_id: Uuid = doc_body["id"].as_str().unwrap().parse().unwrap();

    // 7. Upload doc #2 -> hits quota (max_documents = 1) -> records `quota.exceeded`
    let (status, q_body) = app
        .upload_file(
            tenant_id,
            &owner.access_token,
            "second.txt",
            b"Another unique document",
            Some("Second"),
        )
        .await;
    assert_eq!(status, StatusCode::TOO_MANY_REQUESTS, "{q_body}");

    // 8. Delete doc #1 -> records `document.deleted`
    let (status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/documents/{doc_id}"),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 9. Remove member -> records `member.removed`
    let (status, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", member.user_id),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 10. Promote & rollback -> records `tenant.promoted` and `tenant.promotion_rolled_back`
    let schema = format!("tenant_{}", &tenant_id.simple().to_string()[..12]);
    let opts = PromotionOptions::default();
    promotion_service::promote_tenant(app.owner(), tenant_id, &schema, &opts)
        .await
        .expect("promote");
    promotion_service::rollback_promotion(app.owner(), tenant_id, &opts)
        .await
        .expect("rollback");
    drop_schema(&app, &schema).await;

    // Fetch all audit logs as Owner
    let (status, list_body) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_id}/audit-logs?limit=50"),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{list_body}");
    let items = list_body["items"].as_array().expect("items array");
    let actions: Vec<&str> = items
        .iter()
        .map(|i| i["action"].as_str().unwrap())
        .collect();

    for expected in [
        "tenant.created",
        "tenant.updated",
        "member.invited",
        "member.joined",
        "member.role_changed",
        "document.uploaded",
        "quota.exceeded",
        "document.deleted",
        "member.removed",
        "tenant.promoted",
        "tenant.promotion_rolled_back",
    ] {
        assert!(
            actions.contains(&expected),
            "expected action '{expected}' in audit trail: {actions:?}"
        );
    }

    // Zero secrets / PII / raw filenames / emails in audit metadata!
    let serialized = list_body.to_string();
    assert!(
        !serialized.contains(secret_filename),
        "raw filename must never appear in audit logs"
    );
    assert!(
        !serialized.contains(&member.email),
        "member email must never appear in audit logs"
    );
    assert!(
        !serialized.contains("object_key"),
        "object_key must never appear in audit logs"
    );

    // Filter by action=document.uploaded
    let (status, filtered) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_id}/audit-logs?action=document.uploaded"),
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{filtered}");
    let f_items = filtered["items"].as_array().unwrap();
    assert_eq!(f_items.len(), 1);
    assert_eq!(f_items[0]["action"], "document.uploaded");
    assert_eq!(f_items[0]["resource_id"], doc_id.to_string());

    // Cursor pagination with limit=3 walks all rows without duplicates
    let mut seen_ids = Vec::new();
    let mut next_url = format!("/api/v1/tenants/{tenant_id}/audit-logs?limit=3");
    loop {
        let (st, page) = app
            .request(Method::GET, &next_url, None, Some(&owner.access_token))
            .await;
        assert_eq!(st, StatusCode::OK, "{page}");
        for item in page["items"].as_array().unwrap() {
            let id = item["id"].as_str().unwrap().to_owned();
            assert!(!seen_ids.contains(&id), "duplicate row across cursor pages");
            seen_ids.push(id);
        }
        if let Some(cur) = page["next_cursor"].as_object() {
            let ts = cur["after_created_at"].as_str().unwrap();
            let id = cur["after_id"].as_str().unwrap();
            next_url = format!(
                "/api/v1/tenants/{tenant_id}/audit-logs?limit=3&after_created_at={}&after_id={}",
                ts.replace('+', "%2B"),
                id
            );
        } else {
            break;
        }
    }
    assert_eq!(seen_ids.len(), items.len());
}

#[tokio::test]
async fn audit_logs_rbac_allows_owner_and_admin_but_rejects_member_and_viewer() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner = app.create_session().await;
    let admin = app.create_session().await;
    let member = app.create_session().await;
    let viewer = app.create_session().await;

    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;
    app.add_member(tenant_id, admin.user_id, "admin", "active")
        .await;
    app.add_member(tenant_id, member.user_id, "member", "active")
        .await;
    app.add_member(tenant_id, viewer.user_id, "viewer", "active")
        .await;

    let path = format!("/api/v1/tenants/{tenant_id}/audit-logs");

    for (role, token, expected) in [
        ("owner", &owner.access_token, StatusCode::OK),
        ("admin", &admin.access_token, StatusCode::OK),
        ("member", &member.access_token, StatusCode::FORBIDDEN),
        ("viewer", &viewer.access_token, StatusCode::FORBIDDEN),
    ] {
        let (status, body) = app.request(Method::GET, &path, None, Some(token)).await;
        assert_eq!(status, expected, "role {role} got unexpected body: {body}");
    }
}
