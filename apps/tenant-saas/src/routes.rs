use std::{future::Future, net::SocketAddr, sync::Arc, time::Duration};

use axum::{
    http::Request,
    middleware::{from_fn, from_fn_with_state},
    routing::get,
    Router,
};
use common_errors::AppError;
use tower::ServiceBuilder;
use tower_http::{
    request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer},
    trace::{DefaultOnResponse, TraceLayer},
};
use tracing::Level;

use crate::{
    app_state::AppState,
    handlers,
    middleware::{enforce_route_timeout, inject_request_id, record_http_metrics, RouteTimeouts},
};

/// Versioned API routes. Feature routers are merged here.
fn api_v1(state: &AppState) -> Router<AppState> {
    // Tenant sub-resources are nested under /tenants/{tenant_id} so that the
    // TenantCtx extractor can resolve the membership from the path parameter.
    let tenant_sub = handlers::members::router()
        .merge(handlers::invitations::tenant_invitations_router())
        .merge(handlers::documents::router(state))
        .merge(handlers::search::router())
        .merge(handlers::rag::router())
        .merge(handlers::conversations::router())
        .merge(handlers::usage::router())
        .merge(handlers::audit::router());

    Router::new()
        .nest("/auth", handlers::auth::router())
        .nest("/admin", handlers::admin::router())
        .nest(
            "/tenants",
            handlers::tenants::router().nest("/{tenant_id}", tenant_sub),
        )
        .nest("/invitations", handlers::invitations::invitations_router())
}

/// Unknown routes use the standard error envelope instead of axum's empty 404.
async fn not_found() -> AppError {
    AppError::NotFound
}

pub fn build_router(state: AppState) -> Router {
    let timeouts = RouteTimeouts::from_llm_timeout_secs(state.config.rag.llm_timeout_secs);
    build_router_with_timeouts(state, timeouts)
}

pub fn build_router_with_timeouts(state: AppState, timeouts: RouteTimeouts) -> Router {
    let middleware = ServiceBuilder::new()
        .layer(SetRequestIdLayer::x_request_id(MakeRequestUuid)) // Assigns or preserves a unique UUID (x-request-id)
        .layer(
            // Opens a tracing span: { method, uri, request_id }
            TraceLayer::new_for_http()
                .make_span_with(|req: &Request<_>| {
                    let request_id = req
                        .headers()
                        .get("x-request-id")
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("unknown");
                    tracing::info_span!(
                        "http_request",
                        method = %req.method(),
                        uri = %req.uri(),
                        request_id,
                    )
                })
                // Logs status and latency; the default level (DEBUG) is hidden by RUST_LOG.
                .on_response(DefaultOnResponse::new().level(Level::INFO)),
        )
        .layer(PropagateRequestIdLayer::x_request_id()) // Copies the x-request-id header onto the outgoing response
        // Innermost: sees the request id set above and rewrites AppError bodies.
        .layer(from_fn(inject_request_id));

    let api = api_v1(&state);

    Router::new()
        .route("/health/live", get(handlers::health::liveness))
        .route("/health/ready", get(handlers::health::readiness))
        .route("/health/dependencies", get(handlers::health::dependencies))
        .route("/metrics", get(handlers::metrics::prometheus))
        .nest("/api/v1", api) //
        .fallback(not_found)
        .route_layer(from_fn_with_state(timeouts, enforce_route_timeout))
        .route_layer(from_fn(record_http_metrics))
        .layer(middleware)
        .with_state(state)
}

/// Runs the Axum HTTP server with coordinated graceful shutdown (design §16.5,
/// ADR-010 H8):
///
/// 1. Waits for `shutdown_trigger` (`Ctrl+C` / `SIGTERM` in production).
/// 2. Immediately flips `state.shutting_down = true` so `/health/ready` returns
///    `503 {"status": "draining"}` while `/health/live` stays `200`.
/// 3. Waits `SHUTDOWN_READINESS_DRAIN_SECS` for load balancers to deregister.
/// 4. Stops accepting new TCP connections and drains in-flight requests + active
///    SSE streams up to `SHUTDOWN_GRACE_SECS`, then cancels remaining SSE streams
///    via `state.shutdown_token`.
/// 5. Closes PostgreSQL pools cleanly before returning.
pub async fn serve_with_shutdown<F>(
    listener: tokio::net::TcpListener,
    state: AppState,
    shutdown_trigger: F,
) -> std::io::Result<()>
where
    F: Future<Output = ()> + Send + 'static,
{
    let router = build_router(state.clone());
    let drain_duration = Duration::from_secs(state.config.shutdown.readiness_drain_secs);
    let grace_duration = Duration::from_secs(state.config.shutdown.grace_secs);

    let stop_accepting = Arc::new(tokio::sync::Notify::new());
    let stop_accepting_wait = Arc::clone(&stop_accepting);

    let coord_state = state.clone();
    let coord = tokio::spawn(async move {
        shutdown_trigger.await;
        tracing::info!(
            readiness_drain_secs = drain_duration.as_secs(),
            grace_secs = grace_duration.as_secs(),
            "API shutdown signal received; flipping readiness to draining"
        );
        coord_state.begin_shutdown();
        if !drain_duration.is_zero() {
            tokio::time::sleep(drain_duration).await;
        }
        stop_accepting.notify_waiters();

        let deadline = tokio::time::Instant::now() + grace_duration;
        while coord_state.tenant_stream_slots.total_active() > 0 {
            let now = tokio::time::Instant::now();
            if now >= deadline {
                tracing::warn!(
                    active_streams = coord_state.tenant_stream_slots.total_active(),
                    "shutdown grace deadline reached; cancelling remaining SSE streams"
                );
                coord_state.cancel_shutdown_work();
                break;
            }
            tokio::time::sleep(Duration::from_millis(25).min(deadline - now)).await;
        }
    });

    let serve_res = axum::serve(
        listener,
        router.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        stop_accepting_wait.notified().await;
    })
    .await;

    state.cancel_shutdown_work();
    let _ = coord.await;
    state.db.close().await;
    tracing::info!("API graceful shutdown complete");
    serve_res
}

/// Resolves on Ctrl+C, or on SIGTERM on Unix platforms.
pub async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        match signal(SignalKind::terminate()) {
            Ok(mut term) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = term.recv() => {}
                }
            }
            Err(_) => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use axum::{
        body::Body,
        http::{header::SET_COOKIE, HeaderValue, StatusCode},
    };
    use common_config::AppConfig;
    use sqlx::postgres::PgPoolOptions;
    use tower::ServiceExt;

    use super::*;

    /// State whose database is unreachable, so tests need no running PostgreSQL.
    pub(crate) fn state_without_database() -> AppState {
        let env = |key: &str| match key {
            "DATABASE_URL" => Some("postgres://u:p@127.0.0.1:1/db".to_string()),
            "REDIS_URL" => Some("redis://127.0.0.1:1".to_string()),
            "OBJECT_STORAGE_BACKEND" => Some("memory".to_string()),
            "JWT_SECRET" => Some("x".repeat(32)),
            _ => None,
        };
        let config = AppConfig::load_from_env_getter(env).unwrap();
        let db = PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(200))
            .connect_lazy(&config.database.url)
            .unwrap();
        AppState::new(db, Arc::new(config)).unwrap()
    }

    async fn get_status(path: &str) -> StatusCode {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        build_router(state_without_database())
            .oneshot(request)
            .await
            .unwrap()
            .status()
    }

    #[tokio::test]
    async fn unknown_api_route_is_404() {
        assert_eq!(get_status("/api/v1/nope").await, StatusCode::NOT_FOUND);
    }

    // ── New Task 8 routes: unauthenticated requests return 401, not 404 ───────

    #[tokio::test]
    async fn tenant_routes_exist_and_require_auth() {
        // POST /tenants — missing token → 401
        let req = Request::builder()
            .method("POST")
            .uri("/api/v1/tenants")
            .header("content-type", "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let status = build_router(state_without_database())
            .oneshot(req)
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn member_routes_exist_and_require_auth() {
        // GET /tenants/:id/members — missing token → 401
        let id = uuid::Uuid::new_v4();
        assert_eq!(
            get_status(&format!("/api/v1/tenants/{id}/members")).await,
            StatusCode::UNAUTHORIZED,
        );
        assert_eq!(
            get_status(&format!("/api/v1/tenants/{id}/audit-logs")).await,
            StatusCode::UNAUTHORIZED,
        );
    }

    #[tokio::test]
    async fn invitation_routes_exist_and_require_auth() {
        // GET /invitations — missing token → 401
        assert_eq!(
            get_status("/api/v1/invitations").await,
            StatusCode::UNAUTHORIZED,
        );
    }

    #[tokio::test]
    async fn cookie_logout_does_not_require_a_bearer_token() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/logout")
            .header("x-auth-mode", "cookie")
            .header("sec-fetch-site", "same-origin")
            .body(Body::empty())
            .unwrap();
        let response = build_router(state_without_database())
            .oneshot(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::NO_CONTENT);
        let cookie = response.headers().get(SET_COOKIE).unwrap();
        assert_eq!(
            cookie,
            &HeaderValue::from_static(
                "refresh_token=; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=0"
            )
        );
    }

    #[tokio::test]
    async fn cookie_refresh_rejects_cross_site_requests_before_database_access() {
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/auth/refresh")
            .header("x-auth-mode", "cookie")
            .header("sec-fetch-site", "cross-site")
            .body(Body::empty())
            .unwrap();
        let response = build_router(state_without_database())
            .oneshot(request)
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::FORBIDDEN);
    }

    #[tokio::test]
    async fn document_routes_exist_and_require_auth() {
        let id = uuid::Uuid::new_v4();
        // GET /tenants/:id/documents — missing token → 401
        assert_eq!(
            get_status(&format!("/api/v1/tenants/{id}/documents")).await,
            StatusCode::UNAUTHORIZED,
        );

        // POST /tenants/:id/documents — missing token → 401
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/tenants/{id}/documents"))
            .body(Body::empty())
            .unwrap();
        let status = build_router(state_without_database())
            .oneshot(req)
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn search_route_exists_and_requires_auth() {
        let id = uuid::Uuid::new_v4();
        let req = Request::builder()
            .method("POST")
            .uri(format!("/api/v1/tenants/{id}/search"))
            .header("content-type", "application/json")
            .body(Body::from(r#"{"query":"x"}"#))
            .unwrap();
        let status = build_router(state_without_database())
            .oneshot(req)
            .await
            .unwrap()
            .status();
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn liveness_is_ok_without_database() {
        assert_eq!(get_status("/health/live").await, StatusCode::OK);
    }

    #[tokio::test]
    async fn readiness_is_503_without_database() {
        assert_eq!(
            get_status("/health/ready").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn dependencies_is_503_without_database() {
        assert_eq!(
            get_status("/health/dependencies").await,
            StatusCode::SERVICE_UNAVAILABLE
        );
    }
}
