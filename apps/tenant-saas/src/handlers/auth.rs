//! `/api/v1/auth/*`. Handlers only translate HTTP to and from `auth_service`.

use axum::{
    extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, State},
    http::{
        header::{CACHE_CONTROL, COOKIE, HOST, ORIGIN, SET_COOKIE},
        HeaderMap, HeaderValue, StatusCode, Uri,
    },
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use common_config::AuthConfig;
use common_errors::{ApiJson, AppError};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    app_state::AppState,
    auth::{client_ip::ClientIp, extractors::AuthUser},
    services::auth_service::{self, TokenPair},
};

/// Auth bodies are tiny (an email and a password).
const MAX_BODY_BYTES: usize = 16 * 1024;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/register", post(register))
        .route("/login", post(login))
        .route("/refresh", post(refresh))
        .route("/logout", post(logout))
        .route("/me", get(me))
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
}

// Request types have no `Debug` on purpose: they hold passwords and tokens.

#[derive(Deserialize)]
struct CredentialsRequest {
    email: String,
    password: String,
}

#[derive(Deserialize)]
struct RefreshRequest {
    refresh_token: String,
}

#[derive(Serialize)]
struct RegisteredUser {
    id: Uuid,
    email: String,
    created_at: DateTime<Utc>,
}

#[derive(Serialize)]
struct TokenResponse {
    access_token: String,
    token_type: &'static str,
    expires_in: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<String>,
}

impl From<TokenPair> for TokenResponse {
    fn from(pair: TokenPair) -> Self {
        Self {
            access_token: pair.access_token,
            token_type: "Bearer",
            expires_in: pair.expires_in_secs,
            refresh_token: Some(pair.refresh_token),
        }
    }
}

#[derive(Serialize)]
struct MeResponse {
    id: Uuid,
    email: String,
    created_at: DateTime<Utc>,
    memberships: Vec<MembershipResponse>,
}

#[derive(Serialize)]
struct MembershipResponse {
    tenant_id: Uuid,
    slug: String,
    name: String,
    role: String,
}

/// Tokens must never be stored by browsers or proxies.
fn no_store<T: IntoResponse>(response: T) -> impl IntoResponse {
    ([(CACHE_CONTROL, "no-store")], response)
}

/// Rate-limit check is the first thing done: a blocked request never reaches
/// Argon2, the semaphore, or a database transaction.
async fn register(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    ApiJson(body): ApiJson<CredentialsRequest>,
) -> Result<impl IntoResponse, AppError> {
    state
        .rate_limiter
        .check("register", &ip, Some(&body.email))
        .await?;

    let user = auth_service::register(&state, &body.email, body.password).await?;

    Ok((
        StatusCode::CREATED,
        Json(RegisteredUser {
            id: user.id,
            email: user.email,
            created_at: user.created_at,
        }),
    ))
}

async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    ApiJson(body): ApiJson<CredentialsRequest>,
) -> Result<Response, AppError> {
    state
        .rate_limiter
        .check("login", &ip, Some(&body.email))
        .await?;

    let tokens = auth_service::login(&state, &body.email, &body.password).await?;
    let cookie_mode = is_cookie_mode(&headers);
    let mut token_response = TokenResponse::from(tokens);
    let cookie = if cookie_mode {
        let token = token_response
            .refresh_token
            .as_deref()
            .ok_or_else(|| AppError::Internal("login did not return a refresh token".into()))?;
        let cookie = refresh_cookie(
            token,
            state.config.auth.refresh_token_ttl_secs,
            state.config.auth.cookie_secure,
        )?;
        token_response.refresh_token = None;
        Some(cookie)
    } else {
        None
    };
    let mut response = no_store(Json(token_response)).into_response();
    if let Some(cookie) = cookie {
        response.headers_mut().append(SET_COOKIE, cookie);
    }
    Ok(response)
}

async fn refresh(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    request: Request,
) -> Result<Response, AppError> {
    let headers = request.headers().clone();
    let cookie_mode = is_cookie_mode(&headers);
    let presented_token = if cookie_mode {
        validate_cookie_request(&headers, &state.config.auth)?;
        refresh_token_cookie(&headers)
            .ok_or(AppError::Unauthorized)?
            .to_owned()
    } else {
        let ApiJson(body) = ApiJson::<RefreshRequest>::from_request(request, &state).await?;
        body.refresh_token
    };

    // No email in the refresh request, so only the IP bucket is checked.
    state.rate_limiter.check("refresh", &ip, None).await?;

    let tokens = auth_service::refresh(&state, &presented_token).await?;
    let cookie = if cookie_mode {
        Some(refresh_cookie(
            &tokens.refresh_token,
            state.config.auth.refresh_token_ttl_secs,
            state.config.auth.cookie_secure,
        )?)
    } else {
        None
    };
    let mut token_response = TokenResponse::from(tokens);
    if cookie_mode {
        token_response.refresh_token = None;
    }
    let mut response = no_store(Json(token_response)).into_response();
    if let Some(cookie) = cookie {
        response.headers_mut().append(SET_COOKIE, cookie);
    }
    Ok(response)
}

async fn logout(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    request: Request,
) -> Result<Response, AppError> {
    let (mut parts, body) = request.into_parts();
    let headers = parts.headers.clone();
    if is_cookie_mode(&headers) {
        validate_cookie_request(&headers, &state.config.auth)?;
        state.rate_limiter.check("logout", &ip, None).await?;
        if let Some(token) = refresh_token_cookie(&headers) {
            auth_service::logout_by_refresh_token(&state, token).await?;
        }
        let cookie = clear_refresh_cookie(state.config.auth.cookie_secure)?;
        let mut response = no_store(StatusCode::NO_CONTENT).into_response();
        response.headers_mut().append(SET_COOKIE, cookie);
        return Ok(response);
    }

    let AuthUser(principal) = AuthUser::from_request_parts(&mut parts, &state).await?;
    let ApiJson(body) =
        ApiJson::<RefreshRequest>::from_request(Request::from_parts(parts, body), &state).await?;
    auth_service::logout(&state, principal, &body.refresh_token).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

async fn me(
    State(state): State<AppState>,
    AuthUser(principal): AuthUser,
) -> Result<impl IntoResponse, AppError> {
    let me = auth_service::me(&state, principal).await?;

    Ok(no_store(Json(MeResponse {
        id: me.user.id,
        email: me.user.email,
        created_at: me.user.created_at,
        memberships: me
            .memberships
            .into_iter()
            .map(|m| MembershipResponse {
                tenant_id: m.tenant_id,
                slug: m.slug,
                name: m.name,
                role: m.role,
            })
            .collect(),
    })))
}

fn is_cookie_mode(headers: &HeaderMap) -> bool {
    let values = headers.get_all("x-auth-mode");
    values.iter().count() == 1
        && values.iter().next().and_then(|value| value.to_str().ok()) == Some("cookie")
}

fn refresh_token_cookie(headers: &HeaderMap) -> Option<&str> {
    let mut values = headers
        .get_all(COOKIE)
        .iter()
        .flat_map(|header| header.to_str().ok().into_iter())
        .flat_map(|header| header.split(';'))
        .filter_map(|cookie| {
            let (name, value) = cookie.trim().split_once('=')?;
            (name == "refresh_token").then_some(value.trim())
        });
    let token = values.next()?;
    if values.next().is_some() || token.is_empty() {
        return None;
    }
    Some(token)
}

fn refresh_cookie(token: &str, max_age: u64, secure: bool) -> Result<HeaderValue, AppError> {
    let mut value = format!(
        "refresh_token={token}; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age={max_age}"
    );
    if secure {
        value.push_str("; Secure");
    }
    HeaderValue::from_str(&value)
        .map_err(|error| AppError::Internal(format!("invalid refresh cookie header: {error}")))
}

fn clear_refresh_cookie(secure: bool) -> Result<HeaderValue, AppError> {
    let mut value =
        String::from("refresh_token=; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=0");
    if secure {
        value.push_str("; Secure");
    }
    HeaderValue::from_str(&value)
        .map_err(|error| AppError::Internal(format!("invalid refresh cookie header: {error}")))
}

fn validate_cookie_request(headers: &HeaderMap, auth: &AuthConfig) -> Result<(), AppError> {
    let fetch_sites = headers.get_all("sec-fetch-site");
    if fetch_sites.iter().count() > 1 {
        return Err(AppError::Forbidden);
    }
    let fetch_site = fetch_sites
        .iter()
        .next()
        .map(|value| value.to_str().map_err(|_| AppError::Forbidden))
        .transpose()?;
    if fetch_site.is_some_and(|site| !site.eq_ignore_ascii_case("same-origin")) {
        return Err(AppError::Forbidden);
    }

    let origins = headers.get_all(ORIGIN);
    if origins.iter().count() > 1 {
        return Err(AppError::Forbidden);
    }
    if let Some(origin) = origins.iter().next() {
        let origin = origin.to_str().map_err(|_| AppError::Forbidden)?;
        if !origin_matches_request(origin, headers, auth) {
            return Err(AppError::Forbidden);
        }
    } else if fetch_site.is_none() {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

fn origin_matches_request(origin: &str, headers: &HeaderMap, auth: &AuthConfig) -> bool {
    let Some(origin_parts) = parsed_origin(origin) else {
        return false;
    };
    // When an explicit allowed origin is configured, it is authoritative
    // (never fall back to Host / X-Forwarded-Host, which do not verify scheme).
    if let Some(configured) = auth.cookie_allowed_origin.as_deref() {
        return parsed_origin(configured).is_some_and(|allowed| allowed == origin_parts);
    }

    // When Secure cookies are required, do not accept plain HTTP origins.
    if auth.cookie_secure && origin_parts.0 != "https" {
        return false;
    }

    let authority = origin_parts.1;
    let host_matches = match single_header_str(headers, HOST) {
        SingleHeader::Present(host) => host.eq_ignore_ascii_case(&authority),
        SingleHeader::Missing => false,
        SingleHeader::InvalidOrMultiple => return false,
    };
    if host_matches {
        return true;
    }

    // Only trust X-Forwarded-Host when behind configured reverse proxy hops.
    if auth.trusted_proxy_hops > 0 {
        if let SingleHeader::Present(forwarded_host) =
            single_header_str(headers, "x-forwarded-host")
        {
            return forwarded_host.eq_ignore_ascii_case(&authority);
        }
    }

    false
}

enum SingleHeader<'a> {
    Present(&'a str),
    Missing,
    InvalidOrMultiple,
}

fn single_header_str(
    headers: &HeaderMap,
    name: impl axum::http::header::AsHeaderName,
) -> SingleHeader<'_> {
    let mut values = headers.get_all(name).iter();
    let Some(first) = values.next() else {
        return SingleHeader::Missing;
    };
    if values.next().is_some() {
        return SingleHeader::InvalidOrMultiple;
    }
    match first.to_str() {
        Ok(value) => SingleHeader::Present(value.trim()),
        Err(_) => SingleHeader::InvalidOrMultiple,
    }
}

fn parsed_origin(origin: &str) -> Option<(String, String)> {
    let uri = origin.parse::<Uri>().ok()?;
    let scheme = uri.scheme_str()?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = uri.authority()?.as_str();
    if authority.contains('@')
        || (uri.path() != "/" && !uri.path().is_empty())
        || uri.query().is_some()
    {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), authority.to_ascii_lowercase()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_auth_config(
        cookie_secure: bool,
        allowed_origin: Option<&str>,
        trusted_proxy_hops: u8,
    ) -> AuthConfig {
        AuthConfig {
            jwt_secret: "x".repeat(32),
            jwt_issuer: "test".into(),
            jwt_audience: "test".into(),
            jwt_expiry_secs: 900,
            refresh_token_ttl_secs: 120,
            cookie_secure,
            cookie_allowed_origin: allowed_origin.map(str::to_owned),
            argon2_memory_kib: 19_456,
            argon2_iterations: 2,
            argon2_parallelism: 1,
            max_concurrent_hashes: 4,
            rate_limit_window_secs: 60,
            rate_limit_per_ip: 10,
            rate_limit_per_email: 5,
            trusted_proxy_hops,
        }
    }

    #[test]
    fn cookie_mode_requires_the_exact_opt_in_header() {
        let mut headers = HeaderMap::new();
        assert!(!is_cookie_mode(&headers));

        headers.insert("x-auth-mode", HeaderValue::from_static("Cookie"));
        assert!(!is_cookie_mode(&headers));

        headers.insert("x-auth-mode", HeaderValue::from_static("cookie"));
        assert!(is_cookie_mode(&headers));
    }

    #[test]
    fn csrf_validation_rejects_cross_site_mismatched_duplicate_and_missing_signals() {
        let dev_cfg = test_auth_config(false, None, 0);

        let mut headers = HeaderMap::new();
        // Neither Sec-Fetch-Site nor Origin present.
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));

        headers.insert("sec-fetch-site", HeaderValue::from_static("cross-site"));
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));

        // Duplicate Sec-Fetch-Site.
        headers.clear();
        headers.append("sec-fetch-site", HeaderValue::from_static("same-origin"));
        headers.append("sec-fetch-site", HeaderValue::from_static("same-origin"));
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));

        // Mismatched Origin vs Host.
        headers.clear();
        headers.insert("origin", HeaderValue::from_static("https://evil.example"));
        headers.insert("host", HeaderValue::from_static("app.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));

        // Duplicate Origin.
        headers.clear();
        headers.append("origin", HeaderValue::from_static("https://app.example"));
        headers.append("origin", HeaderValue::from_static("https://app.example"));
        headers.insert("host", HeaderValue::from_static("app.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));

        // Duplicate Host.
        headers.clear();
        headers.insert("origin", HeaderValue::from_static("https://app.example"));
        headers.append("host", HeaderValue::from_static("app.example"));
        headers.append("host", HeaderValue::from_static("other.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &dev_cfg),
            Err(AppError::Forbidden)
        ));
    }

    #[test]
    fn csrf_validation_configured_origin_is_authoritative_and_checks_scheme() {
        let cfg = test_auth_config(true, Some("https://spa.example/"), 1);

        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static("https://spa.example"));
        headers.insert("host", HeaderValue::from_static("api.internal"));
        assert!(validate_cookie_request(&headers, &cfg).is_ok());

        // Wrong scheme must be rejected even when Host matches authority.
        headers.clear();
        headers.insert("origin", HeaderValue::from_static("http://spa.example"));
        headers.insert("host", HeaderValue::from_static("spa.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &cfg),
            Err(AppError::Forbidden)
        ));

        // Different host must not fall back to Host header when allowed_origin is set.
        headers.clear();
        headers.insert("origin", HeaderValue::from_static("https://other.example"));
        headers.insert("host", HeaderValue::from_static("other.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &cfg),
            Err(AppError::Forbidden)
        ));
    }

    #[test]
    fn csrf_validation_gates_forwarded_host_and_enforces_https_when_cookie_secure() {
        let mut headers = HeaderMap::new();
        headers.insert("origin", HeaderValue::from_static("https://spa.example"));
        headers.insert("host", HeaderValue::from_static("api.internal"));
        headers.insert("x-forwarded-host", HeaderValue::from_static("spa.example"));

        // Rejected when trusted_proxy_hops == 0.
        let untrusted_proxy = test_auth_config(true, None, 0);
        assert!(matches!(
            validate_cookie_request(&headers, &untrusted_proxy),
            Err(AppError::Forbidden)
        ));

        // Accepted when trusted_proxy_hops > 0.
        let trusted_proxy = test_auth_config(true, None, 1);
        assert!(validate_cookie_request(&headers, &trusted_proxy).is_ok());

        // Plain HTTP origin is rejected when cookie_secure is true.
        headers.insert("origin", HeaderValue::from_static("http://spa.example"));
        assert!(matches!(
            validate_cookie_request(&headers, &trusted_proxy),
            Err(AppError::Forbidden)
        ));

        // Same-origin Sec-Fetch-Site without Origin is still accepted.
        headers.clear();
        headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
        assert!(validate_cookie_request(&headers, &untrusted_proxy).is_ok());
    }

    #[test]
    fn refresh_cookie_parser_rejects_ambiguous_values() {
        let mut headers = HeaderMap::new();
        headers.insert(
            COOKIE,
            HeaderValue::from_static("theme=dark; refresh_token=abc"),
        );
        assert_eq!(refresh_token_cookie(&headers), Some("abc"));

        headers.append(COOKIE, HeaderValue::from_static("refresh_token=another"));
        assert_eq!(refresh_token_cookie(&headers), None);
    }

    #[test]
    fn token_response_preserves_json_contract_and_omits_cookie_token() {
        let json_response = TokenResponse::from(TokenPair {
            access_token: "access".into(),
            expires_in_secs: 900,
            refresh_token: "refresh".into(),
        });
        let json = serde_json::to_value(json_response).unwrap();
        assert_eq!(json["refresh_token"], "refresh");

        let mut cookie_response = TokenResponse::from(TokenPair {
            access_token: "access".into(),
            expires_in_secs: 900,
            refresh_token: "refresh".into(),
        });
        cookie_response.refresh_token = None;
        let json = serde_json::to_value(cookie_response).unwrap();
        assert!(json.get("refresh_token").is_none());
    }

    #[test]
    fn refresh_cookie_and_clear_cookie_use_required_attributes() {
        let cookie = refresh_cookie("safe_token", 120, true).unwrap();
        assert_eq!(
            cookie,
            HeaderValue::from_static(
                "refresh_token=safe_token; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=120; Secure"
            )
        );

        let cleared = clear_refresh_cookie(true).unwrap();
        assert_eq!(
            cleared,
            HeaderValue::from_static(
                "refresh_token=; HttpOnly; Path=/api/v1/auth; SameSite=Lax; Max-Age=0; Secure"
            )
        );
    }
}
