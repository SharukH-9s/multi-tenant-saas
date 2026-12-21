//! Integration test: multi-tenant membership and role enforcement.
//!
//! Verifies:
//! 1. A user can join multiple tenants and hold different roles in each.
//! 2. GET /api/v1/tenants returns the caller's active tenants with accurate roles.
//! 3. Role-based permission checks work on tenant endpoints (e.g., Member cannot
//!    rename a tenant, Owner can).
//! 4. Admin cannot promote to Owner, demote Owner, or manage critical tenant settings.

use axum::http::{Method, StatusCode};
use serde_json::json;
use test_support::{unique, TestApp};
use uuid::Uuid;

async fn spawn() -> Option<TestApp> {
    TestApp::spawn().await
}

#[tokio::test]
async fn user_can_belong_to_multiple_tenants_with_different_roles() {
    let Some(app) = spawn().await else { return };

    let owner = app.create_session().await;
    let member = app.create_session().await;

    // Owner creates two separate tenants
    let t1_name = "Tenant Alpha";
    let t1_slug = unique("alpha");
    let (status, t1) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": t1_name, "slug": t1_slug })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{t1}");
    let t1_id: Uuid = t1["id"].as_str().unwrap().parse().unwrap();

    let t2_name = "Tenant Beta";
    let t2_slug = unique("beta");
    let (status, t2) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": t2_name, "slug": t2_slug })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{t2}");
    let t2_id: Uuid = t2["id"].as_str().unwrap().parse().unwrap();

    // Owner invites member into Tenant 1 as 'member' and Tenant 2 as 'viewer'
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{t1_id}/invitations"),
            Some(json!({ "email": member.email, "role": "member" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{t2_id}/invitations"),
            Some(json!({ "email": member.email, "role": "viewer" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Member accepts both invitations
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{t1_id}/accept"),
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{t2_id}/accept"),
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Member lists their tenants
    let (status, member_tenants) = app
        .request(
            Method::GET,
            "/api/v1/tenants",
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{member_tenants}");
    let arr = member_tenants.as_array().expect("array of tenants");
    assert_eq!(arr.len(), 2);

    let t1_entry = arr
        .iter()
        .find(|t| t["tenant_id"].as_str() == Some(&t1_id.to_string()))
        .expect("tenant 1 in list");
    assert_eq!(t1_entry["role"], "member");
    assert_eq!(t1_entry["status"], "active");

    let t2_entry = arr
        .iter()
        .find(|t| t["tenant_id"].as_str() == Some(&t2_id.to_string()))
        .expect("tenant 2 in list");
    assert_eq!(t2_entry["role"], "viewer");
    assert_eq!(t2_entry["status"], "active");

    // Owner also sees both as owner
    let (status, owner_tenants) = app
        .request(
            Method::GET,
            "/api/v1/tenants",
            None,
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{owner_tenants}");
    let owner_arr = owner_tenants.as_array().expect("array of tenants");
    assert_eq!(owner_arr.len(), 2);
    for t in owner_arr {
        assert_eq!(t["role"], "owner");
    }
}

#[tokio::test]
async fn member_cannot_update_tenant_settings_but_owner_can() {
    let Some(app) = spawn().await else { return };

    let owner = app.create_session().await;
    let member = app.create_session().await;

    // Create tenant
    let (status, t) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Initial Name", "slug": unique("set-test") })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let tenant_id: Uuid = t["id"].as_str().unwrap().parse().unwrap();

    // Invite & accept as member
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/invitations"),
            Some(json!({ "email": member.email, "role": "member" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{tenant_id}/accept"),
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // Member tries to update tenant name -> 403 Forbidden
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "name": "Member Renamed" })),
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
    assert_eq!(resp["error"]["code"], "FORBIDDEN");

    // Owner updates tenant name -> 200 OK
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "name": "Owner Renamed" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{resp}");
    assert_eq!(resp["name"], "Owner Renamed");

    // Member gets tenant detail -> 200 OK, sees updated name and role "member"
    let (status, detail) = app
        .request(
            Method::GET,
            &format!("/api/v1/tenants/{tenant_id}"),
            None,
            Some(&member.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["name"], "Owner Renamed");
    assert_eq!(detail["role"], "member");
}

#[tokio::test]
async fn admin_permissions_and_escalation_rules() {
    let Some(app) = spawn().await else { return };

    let owner = app.create_session().await;
    let admin = app.create_session().await;
    let other = app.create_session().await;

    // Create tenant
    let (status, t) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Admin Test", "slug": unique("admin-test") })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let tenant_id: Uuid = t["id"].as_str().unwrap().parse().unwrap();

    // Invite admin as admin & accept
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/invitations"),
            Some(json!({ "email": admin.email, "role": "admin" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{tenant_id}/accept"),
            None,
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 1. Admin CAN update tenant name (TenantUpdateSettings)
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "name": "Admin Renamed Tenant" })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{resp}");
    assert_eq!(resp["name"], "Admin Renamed Tenant");

    // 2. Admin CANNOT update slug/plan/status (TenantManageCritical -> 403)
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "slug": unique("new-slug") })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
    assert_eq!(resp["error"]["code"], "FORBIDDEN");

    // 3. Admin CANNOT invite someone as 'owner' -> 403
    let (status, resp) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/invitations"),
            Some(json!({ "email": other.email, "role": "owner" })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
    assert_eq!(resp["error"]["code"], "FORBIDDEN");

    // 4. Admin CAN invite someone as 'member'
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_id}/invitations"),
            Some(json!({ "email": other.email, "role": "member" })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::ACCEPTED);

    // Other accepts
    let (status, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/invitations/{tenant_id}/accept"),
            None,
            Some(&other.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT);

    // 5. Admin CANNOT promote member to 'owner' -> 403
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", other.user_id),
            Some(json!({ "role": "owner" })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");

    // 6. Admin CANNOT modify or demote Owner -> 403
    let (status, resp) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", owner.user_id),
            Some(json!({ "role": "member" })),
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");

    // 7. Admin CANNOT remove Owner -> 403
    let (status, resp) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", owner.user_id),
            None,
            Some(&admin.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{resp}");
}

#[tokio::test]
async fn membership_and_tenant_hardening_regressions() {
    let Some(app) = spawn().await else { return };

    let owner = app.create_session().await;
    let owner2 = app.create_session().await;
    let admin = app.create_session().await;
    let member = app.create_session().await;
    let viewer = app.create_session().await;
    let invited = app.create_session().await;

    let slug_a = unique("hardening-a");
    let (status, t_a) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Hardening A", "slug": slug_a })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{t_a}");
    let tenant_id: Uuid = t_a["id"].as_str().unwrap().parse().unwrap();

    let slug_b = unique("hardening-b");
    let (status, t_b) = app
        .request(
            Method::POST,
            "/api/v1/tenants",
            Some(json!({ "name": "Hardening B", "slug": slug_b })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{t_b}");

    app.add_member(tenant_id, owner2.user_id, "owner", "active")
        .await;
    app.add_member(tenant_id, admin.user_id, "admin", "active")
        .await;
    app.add_member(tenant_id, member.user_id, "member", "active")
        .await;
    app.add_member(tenant_id, viewer.user_id, "viewer", "active")
        .await;
    app.add_member(tenant_id, invited.user_id, "member", "invited")
        .await;

    // 1. Owner and Admin GET /members -> 200 OK (regression for email::text / created_at SQL fix).
    for token in [&owner.access_token, &admin.access_token] {
        let (s, members) = app
            .request(
                Method::GET,
                &format!("/api/v1/tenants/{tenant_id}/members"),
                None,
                Some(token),
            )
            .await;
        assert_eq!(s, StatusCode::OK, "{members}");
        assert_eq!(members.as_array().unwrap().len(), 6);
    }

    // 2. PATCH /tenants/{id} rejects plan (`deny_unknown_fields`), invalid status (422), and slug conflict (409).
    let (s, b) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "plan": "enterprise" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    let (s, b) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "status": "deleted" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    let (s, b) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}"),
            Some(json!({ "slug": slug_b })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");

    // 3. PATCH /members rejects invited -> active (409 INVITATION_PENDING) and invalid status (422).
    let (s, b) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", invited.user_id),
            Some(json!({ "status": "active" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT, "{b}");
    assert_eq!(b["error"]["code"], "INVITATION_PENDING");

    let (s, b) = app
        .request(
            Method::PATCH,
            &format!("/api/v1/tenants/{tenant_id}/members/{}", member.user_id),
            Some(json!({ "status": "bogus" })),
            Some(&owner.access_token),
        )
        .await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY, "{b}");

    // 4. Member and Viewer can self-leave via DELETE /members/{self}.
    for user in [&member, &viewer] {
        let (s, b) = app
            .request(
                Method::DELETE,
                &format!("/api/v1/tenants/{tenant_id}/members/{}", user.user_id),
                None,
                Some(&user.access_token),
            )
            .await;
        assert_eq!(s, StatusCode::NO_CONTENT, "{b}");
    }

    // 5. Concurrent Owner self-leaves / demotions serialize cleanly via advisory lock:
    //    1x 204 No Content, 1x 409 LAST_OWNER, zero 40P01 deadlocks and zero HTTP timing races.
    let path1 = format!("/api/v1/tenants/{tenant_id}/members/{}", owner.user_id);
    let path2 = format!("/api/v1/tenants/{tenant_id}/members/{}", owner2.user_id);
    let f1 = app.request(Method::DELETE, &path1, None, Some(&owner.access_token));
    let f2 = app.request(Method::DELETE, &path2, None, Some(&owner2.access_token));
    let ((s1, b1), (s2, b2)) = tokio::join!(f1, f2);
    let mut statuses = [s1, s2];
    statuses.sort_by_key(|s| s.as_u16());
    assert_eq!(
        statuses,
        [StatusCode::NO_CONTENT, StatusCode::CONFLICT],
        "r1=({s1}, {b1}), r2=({s2}, {b2})"
    );
    let conflict_body = if s1 == StatusCode::CONFLICT { b1 } else { b2 };
    assert_eq!(conflict_body["error"]["code"], "LAST_OWNER");
}
