//! Security test (Task 14b, Phase 7, ADR-010 H10): adversarial dedicated-schema
//! promotion security checks plus multi-tenant isolation of rate limits, quotas,
//! and embedding cache keys.
//!
//! Verifies:
//! 1. Forged/malformed `dedicated_schema` names (SQL injection, system schemas,
//!    uppercase, overlong >63B) are rejected by `ValidatedSchema`, `promotion_service`,
//!    the `tenants` DB CHECK constraint, and `validate_dedicated_schema_name`.
//! 2. `app_runtime` is strictly denied `EXECUTE` on `provision_dedicated_schema`,
//!    `provision_dedicated_schema_ddl`, and `validate_dedicated_schema_name`.
//! 3. Cross-tenant isolation holds during active promotion (including write-fencing
//!    on Tenant A not affecting Tenant B), on dedicated schema tables (RLS blocks
//!    cross-tenant SELECT/INSERT even if an attacker queries `tenant_A.document_chunks`
//!    directly), and after rollback to `public.document_chunks`.
//! 4. Rate-limit keys, embedding cache keys, and quotas isolate tenants strictly.

use axum::http::{Method, StatusCode};
use serde_json::json;
use tenant_saas::{
    domain::chunk::{ChunkTarget, ValidatedSchema},
    services::{
        embedding_cache::cache_key,
        promotion_service::{self, PromotionOptions},
        provision_service,
    },
};
use test_support::{unique, TestApp, TestAppOptions};
use uuid::Uuid;

async fn drop_schema(app: &TestApp, schema_name: &str) {
    sqlx::query(sqlx::AssertSqlSafe(
        format!("DROP SCHEMA IF EXISTS {schema_name} CASCADE").as_str(),
    ))
    .execute(app.owner())
    .await
    .expect("drop test schema");
}

#[tokio::test]
async fn forged_and_invalid_dedicated_schema_names_are_rejected_at_every_layer() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner = app.create_session().await;
    let tenant_id = app.seed_membership(owner.user_id, "owner", "active").await;

    let forged_names = [
        "",
        "public",
        "pg_catalog",
        "information_schema",
        "tenant_",
        "TENANT_UPPER",
        "tenant_bad-hyphen",
        "tenant_a; DROP TABLE tenants; --",
        "tenant_a\" OR \"1\"=\"1",
        "tenant_aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", // 7 + 57 = 64 bytes > 63
    ];

    for bad in forged_names {
        // Layer 1: Rust domain validation
        assert!(
            ValidatedSchema::from_db(bad).is_err(),
            "ValidatedSchema must reject {bad:?}"
        );
        assert!(
            ChunkTarget::from_db_opt(Some(bad)).is_err(),
            "ChunkTarget must reject {bad:?}"
        );

        // Layer 2: promotion_service & provision_service reject before hitting DB DDL
        assert!(
            promotion_service::promote_tenant(
                app.owner(),
                tenant_id,
                bad,
                &PromotionOptions::default()
            )
            .await
            .is_err(),
            "promote_tenant must reject {bad:?}"
        );
        assert!(
            provision_service::provision_schema_ddl(app.owner(), tenant_id, bad)
                .await
                .is_err(),
            "provision_schema_ddl must reject {bad:?}"
        );

        // Layer 3: PostgreSQL CHECK constraint on public.tenants rejects forged values
        let mut tx = app.owner_scoped_tx(tenant_id, owner.user_id).await;
        let db_upd = sqlx::query("UPDATE public.tenants SET dedicated_schema = $2 WHERE id = $1")
            .bind(tenant_id)
            .bind(bad)
            .execute(&mut *tx)
            .await;
        assert!(
            db_upd.is_err(),
            "tenants CHECK constraint must reject forged schema {bad:?}"
        );
        let _ = tx.rollback().await;
    }
}

#[tokio::test]
async fn app_runtime_is_denied_execute_on_all_provisioning_functions() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let tenant_id = Uuid::new_v4();
    let schema = format!("tenant_{}", &tenant_id.simple().to_string()[..12]);

    for (fn_sig, call_sql) in [
        (
            "public.provision_dedicated_schema(uuid, text)",
            "SELECT public.provision_dedicated_schema($1, $2)",
        ),
        (
            "public.provision_dedicated_schema_ddl(uuid, text)",
            "SELECT public.provision_dedicated_schema_ddl($1, $2)",
        ),
    ] {
        let (has_exec,): (bool,) =
            sqlx::query_as("SELECT has_function_privilege('app_runtime', $1, 'EXECUTE')")
                .bind(fn_sig)
                .fetch_one(app.owner())
                .await
                .expect("query has_function_privilege");
        assert!(!has_exec, "app_runtime must NEVER have EXECUTE on {fn_sig}");

        let direct = sqlx::query(call_sql)
            .bind(tenant_id)
            .bind(&schema)
            .execute(&app.runtime_pool)
            .await;
        assert!(
            direct.is_err(),
            "app_runtime direct invocation of {fn_sig} must fail with permission denied"
        );
    }

    let (has_val,): (bool,) = sqlx::query_as(
        "SELECT has_function_privilege('app_runtime', 'public.validate_dedicated_schema_name(text)', 'EXECUTE')",
    )
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert!(
        !has_val,
        "app_runtime must not have EXECUTE on validate_dedicated_schema_name"
    );
}

#[tokio::test]
async fn cross_tenant_isolation_holds_during_promotion_fence_on_dedicated_schema_and_after_rollback(
) {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner_a = app.create_session().await;
    let owner_b = app.create_session().await;
    let tenant_a = app
        .seed_membership(owner_a.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(owner_b.user_id, "owner", "active")
        .await;

    let secret_a = format!("ALPHA-SECRET-{}", unique("a"));
    let secret_b = format!("BETA-SECRET-{}", unique("b"));

    // Upload & seed one chunk per tenant in public.document_chunks.
    let (sa, ba) = app
        .upload_file(
            tenant_a,
            &owner_a.access_token,
            "a.txt",
            secret_a.as_bytes(),
            Some("Secret A"),
        )
        .await;
    assert_eq!(sa, StatusCode::ACCEPTED, "{ba}");
    let doc_a: Uuid = ba["id"].as_str().unwrap().parse().unwrap();

    let (sb, bb) = app
        .upload_file(
            tenant_b,
            &owner_b.access_token,
            "b.txt",
            secret_b.as_bytes(),
            Some("Secret B"),
        )
        .await;
    assert_eq!(sb, StatusCode::ACCEPTED, "{bb}");
    let doc_b: Uuid = bb["id"].as_str().unwrap().parse().unwrap();

    let zero_vec = format!("[{}]", vec!["0.01"; 1536].join(","));
    for (tid, did, text) in [(tenant_a, doc_a, &secret_a), (tenant_b, doc_b, &secret_b)] {
        sqlx::query("UPDATE public.documents SET status = 'ready', chunk_count = 1 WHERE id = $1")
            .bind(did)
            .execute(app.owner())
            .await
            .unwrap();
        sqlx::query(
            "INSERT INTO public.document_chunks \
                 (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) \
             VALUES ($1, $2, 0, $3, 10, $4::vector, 'text-embedding-3-small', 'v1')",
        )
        .bind(tid)
        .bind(did)
        .bind(text)
        .bind(&zero_vec)
        .execute(app.owner())
        .await
        .unwrap();
    }

    // 1. Promote Tenant A to its own dedicated schema.
    let schema_a = format!("tenant_{}", &tenant_a.simple().to_string()[..12]);
    let opts = PromotionOptions::default();
    promotion_service::promote_tenant(app.owner(), tenant_a, &schema_a, &opts)
        .await
        .expect("promote Tenant A");

    // 2. Direct SQL adversarial probe: app_runtime with Tenant B's GUC querying tenant_A.document_chunks
    //    MUST return 0 rows and block INSERT into tenant_A's table!
    let mut tx_b = app.runtime_pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_tenant_id', $1, true)")
        .bind(tenant_b.to_string())
        .execute(&mut *tx_b)
        .await
        .unwrap();

    let leaked: Vec<(Uuid,)> = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT id FROM {schema_a}.document_chunks").as_str(),
    ))
    .fetch_all(&mut *tx_b)
    .await
    .expect("RLS select executes cleanly");
    assert!(
        leaked.is_empty(),
        "Tenant B GUC must see 0 rows in Tenant A's dedicated schema!"
    );

    let cross_insert = sqlx::query(sqlx::AssertSqlSafe(
        format!(
            "INSERT INTO {schema_a}.document_chunks \
                 (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) \
             VALUES ($1, $2, 99, 'forged', 5, $3::vector, 'text-embedding-3-small', 'v1')"
        )
        .as_str(),
    ))
    .bind(tenant_a)
    .bind(doc_a)
    .bind(&zero_vec)
    .execute(&mut *tx_b)
    .await;
    assert!(
        cross_insert.is_err(),
        "Tenant B GUC must be blocked by RLS WITH CHECK from inserting into Tenant A's dedicated schema"
    );
    tx_b.rollback().await.unwrap();

    // 3. API search isolation while Tenant A is promoted: Tenant A sees A only, Tenant B sees B only.
    let (st_a, res_a) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": secret_b })),
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(st_a, StatusCode::OK, "{res_a}");
    assert!(
        !res_a.to_string().contains(&secret_b),
        "Promoted Tenant A must never see Tenant B content"
    );

    let (st_b, res_b) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/search"),
            Some(json!({ "query": secret_a })),
            Some(&owner_b.access_token),
        )
        .await;
    assert_eq!(st_b, StatusCode::OK, "{res_b}");
    assert!(
        !res_b.to_string().contains(&secret_a),
        "Tenant B must never see promoted Tenant A content"
    );

    // 4. Simulate active write-fence on Tenant A: Tenant A delete is fenced (503) while Tenant B stays live!
    {
        let mut ftx = app.owner_scoped_tx(tenant_a, owner_a.user_id).await;
        sqlx::query("UPDATE public.tenants SET promotion_fenced = true WHERE id = $1")
            .bind(tenant_a)
            .execute(&mut *ftx)
            .await
            .unwrap();
        ftx.commit().await.unwrap();
    }

    let (fenced_del, _) = app
        .request(
            Method::DELETE,
            &format!("/api/v1/tenants/{tenant_a}/documents/{doc_a}"),
            None,
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(
        fenced_del,
        StatusCode::SERVICE_UNAVAILABLE,
        "Fenced Tenant A chunk write must return 503"
    );

    let (b_search_live, b_body_live) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/search"),
            Some(json!({ "query": secret_b })),
            Some(&owner_b.access_token),
        )
        .await;
    assert_eq!(b_search_live, StatusCode::OK, "{b_body_live}");
    assert!(b_body_live.to_string().contains(&secret_b));

    // 5. Roll back Tenant A -> clears fence, returns to public.document_chunks, preserves isolation!
    promotion_service::rollback_promotion(app.owner(), tenant_a, &opts)
        .await
        .expect("rollback Tenant A");

    let (st_after, body_after) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": secret_a })),
            Some(&owner_a.access_token),
        )
        .await;
    assert_eq!(st_after, StatusCode::OK, "{body_after}");
    assert!(body_after.to_string().contains(&secret_a));
    assert!(!body_after.to_string().contains(&secret_b));

    drop_schema(&app, &schema_a).await;
}

#[tokio::test]
async fn rate_limits_quotas_and_embedding_cache_keys_enforce_strict_tenant_isolation() {
    let Some(app) = TestApp::spawn_with_options(TestAppOptions {
        tenant_search_rpm: Some(1),
        quota_free_max_documents: Some(1),
        ..Default::default()
    })
    .await
    else {
        return;
    };

    let user_a = app.create_session().await;
    let user_b = app.create_session().await;
    let tenant_a = app.seed_membership(user_a.user_id, "owner", "active").await;
    let tenant_b = app.seed_membership(user_b.user_id, "owner", "active").await;

    // 1. Embedding cache keys for identical query & model are strictly tenant-scoped.
    let key_a = cache_key(tenant_a, "text-embedding-3-small", "shared query");
    let key_b = cache_key(tenant_b, "text-embedding-3-small", "shared query");
    assert_ne!(key_a, key_b);
    assert!(key_a.starts_with(&format!("emb:v1:{tenant_a}:")));
    assert!(key_b.starts_with(&format!("emb:v1:{tenant_b}:")));

    // 2. Exhausting Tenant A's search rate limit never impacts Tenant B.
    let (s_a1, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": "burst" })),
            Some(&user_a.access_token),
        )
        .await;
    assert_eq!(s_a1, StatusCode::OK);
    let (s_a2, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_a}/search"),
            Some(json!({ "query": "burst" })),
            Some(&user_a.access_token),
        )
        .await;
    assert_eq!(s_a2, StatusCode::TOO_MANY_REQUESTS);

    let (s_b1, _) = app
        .request(
            Method::POST,
            &format!("/api/v1/tenants/{tenant_b}/search"),
            Some(json!({ "query": "burst" })),
            Some(&user_b.access_token),
        )
        .await;
    assert_eq!(s_b1, StatusCode::OK);

    // 3. Exhausting Tenant A's document quota never impacts Tenant B.
    let (u_a1, _) = app
        .upload_file(
            tenant_a,
            &user_a.access_token,
            "a1.txt",
            b"doc a1",
            Some("A1"),
        )
        .await;
    assert_eq!(u_a1, StatusCode::ACCEPTED);
    let (u_a2, _) = app
        .upload_file(
            tenant_a,
            &user_a.access_token,
            "a2.txt",
            b"doc a2",
            Some("A2"),
        )
        .await;
    assert_eq!(u_a2, StatusCode::TOO_MANY_REQUESTS);

    let (u_b1, _) = app
        .upload_file(
            tenant_b,
            &user_b.access_token,
            "b1.txt",
            b"doc b1",
            Some("B1"),
        )
        .await;
    assert_eq!(u_b1, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn app_runtime_is_denied_writing_tenant_routing_columns_and_collision_cannot_wipe_victim() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let owner_a = app.create_session().await;
    let owner_b = app.create_session().await;
    let tenant_a = app
        .seed_membership(owner_a.user_id, "owner", "active")
        .await;
    let tenant_b = app
        .seed_membership(owner_b.user_id, "owner", "active")
        .await;

    // 1. Migration 013 column-level grants: app_runtime MUST be denied UPDATE and INSERT
    //    on dedicated_schema and promotion_fenced, while still allowed to update tenant name.
    {
        let mut tx = app.runtime_pool.begin().await.unwrap();
        sqlx::query(
            "SELECT set_config('app.current_tenant_id', $1, true), \
                    set_config('app.current_user_id', $2, true)",
        )
        .bind(tenant_a.to_string())
        .bind(owner_a.user_id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();

        let upd_schema =
            sqlx::query("UPDATE public.tenants SET dedicated_schema = 'tenant_evil' WHERE id = $1")
                .bind(tenant_a)
                .execute(&mut *tx)
                .await
                .unwrap_err();
        assert!(
            upd_schema.to_string().contains("permission denied")
                || upd_schema.to_string().contains("42501"),
            "app_runtime must be denied UPDATE on dedicated_schema: {upd_schema}"
        );
        tx.rollback().await.unwrap();
    }
    {
        let mut tx = app.runtime_pool.begin().await.unwrap();
        sqlx::query(
            "SELECT set_config('app.current_tenant_id', $1, true), \
                    set_config('app.current_user_id', $2, true)",
        )
        .bind(tenant_a.to_string())
        .bind(owner_a.user_id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();

        let upd_fence =
            sqlx::query("UPDATE public.tenants SET promotion_fenced = true WHERE id = $1")
                .bind(tenant_a)
                .execute(&mut *tx)
                .await
                .unwrap_err();
        assert!(
            upd_fence.to_string().contains("permission denied")
                || upd_fence.to_string().contains("42501"),
            "app_runtime must be denied UPDATE on promotion_fenced: {upd_fence}"
        );
        tx.rollback().await.unwrap();
    }
    {
        let forged_tid = Uuid::new_v4();
        let mut tx = app.runtime_pool.begin().await.unwrap();
        sqlx::query(
            "SELECT set_config('app.current_tenant_id', $1, true), \
                    set_config('app.current_user_id', $2, true)",
        )
        .bind(forged_tid.to_string())
        .bind(owner_a.user_id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();

        let ins_schema = sqlx::query(
            "INSERT INTO public.tenants (id, name, slug, dedicated_schema) \
             VALUES ($1, 'Evil', $2, 'tenant_evil')",
        )
        .bind(forged_tid)
        .bind(format!("evil-{}", &forged_tid.simple().to_string()[..12]))
        .execute(&mut *tx)
        .await
        .unwrap_err();
        assert!(
            ins_schema.to_string().contains("permission denied")
                || ins_schema.to_string().contains("42501"),
            "app_runtime must be denied INSERT on dedicated_schema: {ins_schema}"
        );
        tx.rollback().await.unwrap();
    }

    // 2. Cross-tenant schema collision attack:
    //    Promote Tenant A with a chunk, then attempt to promote Tenant B into Tenant A's schema.
    //    Must fail with SCHEMA_ALREADY_CLAIMED and leave Tenant A's chunks 100% intact!
    let (sa, ba) = app
        .upload_file(
            tenant_a,
            &owner_a.access_token,
            "victim.txt",
            b"Victim tenant A irreplaceable chunk content.",
            Some("Victim A"),
        )
        .await;
    assert_eq!(sa, StatusCode::ACCEPTED, "{ba}");
    let doc_a: Uuid = ba["id"].as_str().unwrap().parse().unwrap();
    let zero_vec = format!("[{}]", vec!["0.01"; 1536].join(","));
    sqlx::query("UPDATE public.documents SET status = 'ready', chunk_count = 1 WHERE id = $1")
        .bind(doc_a)
        .execute(app.owner())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO public.document_chunks \
             (tenant_id, document_id, chunk_index, content, token_count, embedding, embedding_model, embedding_version) \
         VALUES ($1, $2, 0, 'Victim tenant A irreplaceable chunk content.', 6, $3::vector, 'text-embedding-3-small', 'v1')",
    )
    .bind(tenant_a)
    .bind(doc_a)
    .bind(&zero_vec)
    .execute(app.owner())
    .await
    .unwrap();

    let schema_a = format!("tenant_{}", &tenant_a.simple().to_string()[..12]);
    let opts = PromotionOptions::default();
    promotion_service::promote_tenant(app.owner(), tenant_a, &schema_a, &opts)
        .await
        .expect("promote Tenant A");

    let collision_err = promotion_service::promote_tenant(app.owner(), tenant_b, &schema_a, &opts)
        .await
        .unwrap_err();
    assert!(
        matches!(
            collision_err,
            common_errors::AppError::Conflict {
                code: "SCHEMA_ALREADY_CLAIMED",
                ..
            }
        ),
        "Tenant B claiming Tenant A's schema must fail with SCHEMA_ALREADY_CLAIMED, got: {collision_err:?}"
    );

    // Tenant A's chunks MUST be completely untouched
    let (victim_chunks,): (i64,) = sqlx::query_as(sqlx::AssertSqlSafe(
        format!("SELECT count(*) FROM {schema_a}.document_chunks WHERE tenant_id = $1").as_str(),
    ))
    .bind(tenant_a)
    .fetch_one(app.owner())
    .await
    .unwrap();
    assert_eq!(
        victim_chunks, 1,
        "Tenant A's dedicated chunks must be intact!"
    );

    promotion_service::rollback_promotion(app.owner(), tenant_a, &opts)
        .await
        .unwrap();
    drop_schema(&app, &schema_a).await;
}
