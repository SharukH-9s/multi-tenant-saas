//! `/api/v1/admin` — Platform-operator endpoints (authenticated via `X-Admin-Key`).
//!
//! Disabled (`404 Not Found`) when `ADMIN_API_KEY` is unset.

use axum::{
    extract::{DefaultBodyLimit, Path, State},
    http::HeaderMap,
    routing::patch,
    Json, Router,
};
use common_errors::{ApiJson, AppError};
use serde::Deserialize;
use uuid::Uuid;

use crate::{
    app_state::AppState, auth::client_ip::RequestAuditMeta, domain::quota::TenantPlan,
    handlers::tenants::TenantResponse, services::tenant_service,
};

const MAX_BODY_BYTES: usize = 8 * 1024;
const ADMIN_KEY_HEADER: &str = "x-admin-key";

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/tenants/{tenant_id}/plan", patch(set_tenant_plan))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetTenantPlanRequest {
    plan: String,
}

fn verify_admin_key(expected: Option<&str>, headers: &HeaderMap) -> Result<(), AppError> {
    let expected = expected.ok_or(AppError::NotFound)?;
    let provided = headers
        .get(ADMIN_KEY_HEADER)
        .and_then(|v| v.to_str().ok())
        .ok_or(AppError::Unauthorized)?;

    if !constant_time_eq(provided.as_bytes(), expected.as_bytes()) {
        return Err(AppError::Unauthorized);
    }
    Ok(())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let len_eq = a.len() == b.len();
    let max_len = a.len().max(b.len());
    let mut diff = 0u8;
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= x ^ y;
    }
    len_eq && diff == 0
}

async fn set_tenant_plan(
    State(state): State<AppState>,
    Path(tenant_id): Path<Uuid>,
    headers: HeaderMap,
    RequestAuditMeta(meta): RequestAuditMeta,
    ApiJson(body): ApiJson<SetTenantPlanRequest>,
) -> Result<Json<TenantResponse>, AppError> {
    verify_admin_key(state.config.app.admin_api_key.as_deref(), &headers)?;

    let plan = TenantPlan::parse(&body.plan)?;
    let tenant = tenant_service::admin_set_plan(&state, tenant_id, plan, &meta).await?;

    Ok(Json(TenantResponse::from(tenant)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;

    #[test]
    fn constant_time_eq_checks_exact_bytes() {
        assert!(constant_time_eq(b"secret-key-123456", b"secret-key-123456"));
        assert!(!constant_time_eq(
            b"secret-key-123456",
            b"secret-key-123457"
        ));
        assert!(!constant_time_eq(b"secret-key-12345", b"secret-key-123456"));
        assert!(!constant_time_eq(b"", b"a"));
    }

    #[test]
    fn verify_admin_key_returns_not_found_when_unconfigured() {
        let headers = HeaderMap::new();
        assert!(matches!(
            verify_admin_key(None, &headers),
            Err(AppError::NotFound)
        ));
    }

    #[test]
    fn verify_admin_key_rejects_missing_or_wrong_header() {
        let mut headers = HeaderMap::new();
        assert!(matches!(
            verify_admin_key(Some("super-secret-admin-key"), &headers),
            Err(AppError::Unauthorized)
        ));

        headers.insert(ADMIN_KEY_HEADER, "wrong-key".parse().unwrap());
        assert!(matches!(
            verify_admin_key(Some("super-secret-admin-key"), &headers),
            Err(AppError::Unauthorized)
        ));

        headers.insert(ADMIN_KEY_HEADER, "super-secret-admin-key".parse().unwrap());
        assert!(verify_admin_key(Some("super-secret-admin-key"), &headers).is_ok());
    }

    #[tokio::test]
    async fn admin_plan_route_is_404_when_admin_key_unset() {
        let state = crate::routes::tests::state_without_database();
        let app = crate::routes::build_router(state);
        let id = Uuid::new_v4();

        let res = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/admin/tenants/{id}/plan"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"plan":"pro"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn admin_plan_route_requires_valid_key_when_configured() {
        let mut state = crate::routes::tests::state_without_database();
        let mut cfg = (*state.config).clone();
        cfg.app.admin_api_key = Some("test-admin-api-key-123456".to_owned());
        state.config = std::sync::Arc::new(cfg);

        let app = crate::routes::build_router(state);
        let id = Uuid::new_v4();

        let res = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/admin/tenants/{id}/plan"))
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"plan":"pro"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn admin_plan_route_rejects_invalid_plan_before_db() {
        let mut state = crate::routes::tests::state_without_database();
        let mut cfg = (*state.config).clone();
        cfg.app.admin_api_key = Some("test-admin-api-key-123456".to_owned());
        state.config = std::sync::Arc::new(cfg);

        let app = crate::routes::build_router(state);
        let id = Uuid::new_v4();

        let res = app
            .oneshot(
                Request::builder()
                    .method("PATCH")
                    .uri(format!("/api/v1/admin/tenants/{id}/plan"))
                    .header("content-type", "application/json")
                    .header(ADMIN_KEY_HEADER, "test-admin-api-key-123456")
                    .body(Body::from(r#"{"plan":"ultra"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(res.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }
}
