use test_support::TestApp;

/// RLS is meaningless if the runtime role can bypass it.
#[tokio::test]
async fn runtime_role_is_not_superuser_and_cannot_bypass_rls() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    let (is_super, bypass_rls): (bool, bool) =
        sqlx::query_as("SELECT rolsuper, rolbypassrls FROM pg_roles WHERE rolname = current_user")
            .fetch_one(&app.runtime_pool)
            .await
            .expect("query pg_roles");

    assert!(!is_super, "runtime role must not be a superuser");
    assert!(!bypass_rls, "runtime role must not have BYPASSRLS");
}

#[tokio::test]
async fn migration_016_locks_down_columns_and_pass2_definer_functions() {
    let Some(app) = TestApp::spawn().await else {
        return;
    };

    // 1. app_runtime cannot tamper with protected columns on tenants, users, or documents.
    for stmt in [
        "UPDATE tenants SET plan = 'enterprise'",
        "UPDATE users SET email = 'attacker@example.com'",
        "UPDATE documents SET object_key = 'tampered/key'",
    ] {
        let err = sqlx::query(stmt)
            .execute(&app.runtime_pool)
            .await
            .expect_err(stmt);
        let msg = err.to_string().to_lowercase();
        assert!(
            msg.contains("permission denied"),
            "expected permission denied for `{stmt}`, got: {msg}"
        );
    }

    // 2. Pass 2 / Pass 1 SECURITY DEFINER helpers are owned by db_owner, set search_path,
    //    revoke PUBLIC EXECUTE, and grant EXECUTE to app_runtime.
    for fn_name in [
        "claim_stuck_deleting_documents",
        "finalize_deleted_document",
        "is_object_key_live",
    ] {
        let row: (bool, bool, bool, bool) = sqlx::query_as(
            "SELECT p.prosecdef, \
                    coalesce(array_to_string(p.proconfig, ','), '') LIKE '%search_path=%', \
                    p.proacl IS NOT NULL \
                      AND NOT EXISTS ( \
                          SELECT 1 FROM aclexplode(p.proacl) a \
                           WHERE a.grantee = 0 AND a.privilege_type = 'EXECUTE' \
                      ), \
                    has_function_privilege('app_runtime', p.oid, 'EXECUTE') \
               FROM pg_proc p \
               JOIN pg_namespace n ON n.oid = p.pronamespace \
              WHERE n.nspname = 'public' AND p.proname = $1",
        )
        .bind(fn_name)
        .fetch_one(app.owner())
        .await
        .expect(fn_name);
        assert_eq!(row, (true, true, true, true), "{fn_name}: {row:?}");
    }
}
