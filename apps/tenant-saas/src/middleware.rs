use std::time::{Duration, Instant};

use axum::{
    body::{to_bytes, Body},
    extract::{MatchedPath, Request, State},
    http::{header, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};
use common_errors::{AppError, AppErrorMarker};
use common_telemetry::status_class;

/// Route-aware request deadlines so standard routes fail fast at 30 s,
/// `POST /documents` retains its full 120 s streaming upload window, and RAG
/// endpoints allow `2 * llm_timeout_secs + 15 s` for retrieval, one retry, and
/// usage recording.
#[derive(Debug, Clone, Copy)]
pub struct RouteTimeouts {
    pub standard: Duration,
    pub upload: Duration,
    pub rag: Duration,
}

impl RouteTimeouts {
    /// Derives `rag` from the configured `LLM_TIMEOUT_SECS` (covering up to
    /// two LLM attempts plus retrieval/recording overhead, never below
    /// `standard`).
    pub fn from_llm_timeout_secs(llm_timeout_secs: u64) -> Self {
        let standard = Duration::from_secs(30);
        let rag = Duration::from_secs(llm_timeout_secs.saturating_mul(2).saturating_add(15))
            .max(standard);
        Self {
            standard,
            upload: Duration::from_secs(120),
            rag,
        }
    }
}

impl Default for RouteTimeouts {
    fn default() -> Self {
        Self {
            standard: Duration::from_secs(30),
            upload: Duration::from_secs(120),
            rag: Duration::from_secs(120),
        }
    }
}

/// Enforces `RouteTimeouts` and emits the standard `AppError` JSON `408`
/// envelope (instead of `tower_http::timeout::TimeoutLayer`'s bare empty 408).
pub async fn enforce_route_timeout(
    State(timeouts): State<RouteTimeouts>,
    request: Request,
    next: Next,
) -> Response {
    let deadline = if request.method() == Method::POST {
        match request
            .extensions()
            .get::<MatchedPath>()
            .map(MatchedPath::as_str)
        {
            Some("/api/v1/tenants/{tenant_id}/documents") => timeouts.upload,
            Some("/api/v1/tenants/{tenant_id}/rag/ask")
            | Some("/api/v1/tenants/{tenant_id}/rag/ask/stream") => timeouts.rag,
            _ => timeouts.standard,
        }
    } else {
        timeouts.standard
    };

    match tokio::time::timeout(deadline, next.run(request)).await {
        Ok(response) => response,
        Err(_) => AppError::RequestTimeout.into_response(),
    }
}

/// Error bodies are tiny; this bound only guards against a runaway body.
const MAX_ERROR_BODY_BYTES: usize = 64 * 1024;

/// Adds `error.request_id` to responses produced by `AppError` (design §13.1).
///
/// `AppError::into_response` has no access to request state, so it tags its
/// response with `AppErrorMarker`. This layer sits inside `SetRequestIdLayer`,
/// so the `x-request-id` header is already present on the request.
pub async fn inject_request_id(request: Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get("x-request-id")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);

    let response = next.run(request).await;

    let Some(request_id) = request_id else {
        return response;
    };
    if response.extensions().get::<AppErrorMarker>().is_none() {
        return response;
    }

    let (mut parts, body) = response.into_parts();
    let Ok(bytes) = to_bytes(body, MAX_ERROR_BODY_BYTES).await else {
        return Response::from_parts(parts, Body::empty());
    };

    let rewritten = serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|mut json| {
            json.get_mut("error")?
                .as_object_mut()?
                .insert("request_id".into(), request_id.into());
            serde_json::to_vec(&json).ok()
        });

    let bytes = match rewritten {
        Some(new_bytes) => new_bytes,
        None => bytes.to_vec(),
    };
    parts.headers.remove(header::CONTENT_LENGTH);
    Response::from_parts(parts, Body::from(bytes))
}

struct InFlightGuard {
    route: String,
}

impl Drop for InFlightGuard {
    fn drop(&mut self) {
        metrics::gauge!("http_in_flight_requests", "route" => self.route.clone()).decrement(1.0);
    }
}

/// Records strictly low-cardinality HTTP API metrics (`http_requests_total`,
/// `http_request_duration_seconds`, `http_in_flight_requests`) using Axum's
/// `MatchedPath` template (never raw URIs containing tenant or document UUIDs).
pub async fn record_http_metrics(request: Request, next: Next) -> Response {
    let route = request
        .extensions()
        .get::<MatchedPath>()
        .map(|p| p.as_str().to_owned())
        .unwrap_or_else(|| "unmatched".to_owned());
    let method = request.method().as_str().to_owned();
    let started = Instant::now();

    metrics::gauge!("http_in_flight_requests", "route" => route.clone()).increment(1.0);
    let _guard = InFlightGuard {
        route: route.clone(),
    };

    let response = next.run(request).await;
    let status = status_class(response.status().as_u16());
    let elapsed_secs = started.elapsed().as_secs_f64();

    metrics::counter!(
        "http_requests_total",
        "route" => route.clone(),
        "method" => method.clone(),
        "status_class" => status,
    )
    .increment(1);
    metrics::histogram!(
        "http_request_duration_seconds",
        "route" => route,
        "method" => method,
        "status_class" => status,
    )
    .record(elapsed_secs);

    response
}

#[cfg(test)]
mod tests {
    use axum::{
        http::{Request, StatusCode},
        middleware::from_fn,
        routing::get,
        Router,
    };
    use common_errors::AppError;
    use tower::ServiceExt;

    use super::*;

    async fn fail() -> Result<&'static str, AppError> {
        Err(AppError::NotFound)
    }

    async fn plain_json() -> axum::Json<serde_json::Value> {
        axum::Json(serde_json::json!({ "error": { "code": "NOT_AN_APP_ERROR" } }))
    }

    fn app() -> Router {
        Router::new()
            .route("/fail", get(fail))
            .route("/plain", get(plain_json))
            .layer(from_fn(inject_request_id))
    }

    async fn body_json(response: Response) -> serde_json::Value {
        let bytes = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn app_error_bodies_gain_request_id() {
        let request = Request::builder()
            .uri("/fail")
            .header("x-request-id", "req-123")
            .body(Body::empty())
            .unwrap();
        let response = app().oneshot(request).await.unwrap();

        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        let json = body_json(response).await;
        assert_eq!(json["error"]["request_id"], "req-123");
        assert_eq!(json["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn non_error_responses_are_untouched() {
        let request = Request::builder()
            .uri("/plain")
            .header("x-request-id", "req-123")
            .body(Body::empty())
            .unwrap();
        let json = body_json(app().oneshot(request).await.unwrap()).await;

        assert!(json["error"].get("request_id").is_none());
    }

    #[test]
    fn from_llm_timeout_covers_retry_and_floor() {
        let normal = RouteTimeouts::from_llm_timeout_secs(45);
        assert_eq!(normal.standard, Duration::from_secs(30));
        assert_eq!(normal.upload, Duration::from_secs(120));
        assert_eq!(normal.rag, Duration::from_secs(105));

        let tiny = RouteTimeouts::from_llm_timeout_secs(1);
        assert_eq!(tiny.rag, Duration::from_secs(30));
    }

    #[tokio::test]
    async fn route_timeout_uses_rag_deadline_for_rag_endpoints() {
        use axum::{middleware::from_fn_with_state, routing::post};

        async fn slow_ok() -> &'static str {
            tokio::time::sleep(Duration::from_millis(60)).await;
            "ok"
        }

        let timeouts = RouteTimeouts {
            standard: Duration::from_millis(20),
            upload: Duration::from_millis(120),
            rag: Duration::from_millis(200),
        };
        let router = Router::new()
            .route("/api/v1/tenants/{tenant_id}/rag/ask", post(slow_ok))
            .route("/api/v1/tenants/{tenant_id}/rag/ask/stream", post(slow_ok))
            .route("/api/v1/tenants/{tenant_id}/search", post(slow_ok))
            .route_layer(from_fn_with_state(timeouts, enforce_route_timeout));

        for uri in [
            "/api/v1/tenants/t1/rag/ask",
            "/api/v1/tenants/t1/rag/ask/stream",
        ] {
            let req = Request::builder()
                .method(Method::POST)
                .uri(uri)
                .body(Body::empty())
                .unwrap();
            let resp = router.clone().oneshot(req).await.unwrap();
            assert_eq!(resp.status(), StatusCode::OK, "expected OK for {uri}");
        }

        let req = Request::builder()
            .method(Method::POST)
            .uri("/api/v1/tenants/t1/search")
            .body(Body::empty())
            .unwrap();
        let resp = router.oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::REQUEST_TIMEOUT);
    }
}
