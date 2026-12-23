# Frontend Phase 0 - Completed Work

**Branch:** `frontend`  
**Phase:** Backend Prep & Contract Alignment (Rust)  
**Outcome:** Added opt-in browser cookie sessions, safe logout after access-token expiry, and document failure-code visibility while preserving the JSON auth contract.

## Implementation

### Cookie configuration

- Added `auth.cookie_secure`, read from `AUTH_COOKIE_SECURE` (trimmed, case-insensitive boolean parsing; rejects invalid non-boolean values; empty/unset defaults to `true` for `APP_ENV=production` and `false` otherwise).
- Added optional `auth.cookie_allowed_origin`, read from `AUTH_COOKIE_ALLOWED_ORIGIN` (trimmed; empty/whitespace treated as `None`; validated on startup in `AppConfig::validate()` to be a valid `http://` or `https://` origin with no path, query, fragment, or userinfo).
- Documented both settings in [`.env.example`](../.env.example). The sample leaves the secure override commented so development uses the environment-based default.
- Updated the `AuthConfig` test fixture to include the new settings.

### Cookie-mode authentication

Cookie mode is enabled only by a single exact `X-Auth-Mode: cookie` header. Requests without that header retain the existing JSON request/response behavior.

- **Login:** issues the refresh token as an `HttpOnly` cookie with `Path=/api/v1/auth`, `SameSite=Lax`, and `Max-Age` from the configured refresh-token TTL. Adds `Secure` when configured. In cookie mode, the JSON response omits `refresh_token`; JSON mode continues to return it.
- **Refresh:** cookie mode reads the refresh token from the `Cookie` header, applies the existing rotation flow, sends the rotated token in the same cookie, and omits it from JSON. JSON mode continues to read the token from its existing request body.
- **CSRF checks:** cookie-mode refresh and logout reject requests with a non-`same-origin` `Sec-Fetch-Site`, a mismatched or malformed `Origin`, duplicate security/host headers, or neither origin signal. When `AUTH_COOKIE_ALLOWED_ORIGIN` is configured, it is authoritative (scheme + authority, with no fallback to `Host`). Otherwise, `Origin` must match `Host` (or `X-Forwarded-Host` only when `AUTH_RATE_LIMIT_TRUSTED_PROXY_HOPS > 0`), and `https` is required whenever `auth.cookie_secure` is `true`.
- **Logout:** cookie mode does not require an access-token bearer header (and ignores stale/expired bearer headers) or a JSON body, and applies per-IP rate limiting (`logout` bucket). If a refresh cookie is present, the handler hashes it and revokes its token family; unknown tokens remain a no-op. It returns `204 No Content`, sets `Cache-Control: no-store`, and clears the cookie with `Max-Age=0`, preserving the configured `Secure` attribute.
- **Cache control:** `/api/v1/auth/me` now returns `Cache-Control: no-store`.

The request/response handling is in [`auth.rs`](../apps/tenant-saas/src/handlers/auth.rs). Family revocation is implemented in [`refresh_token_repo.rs`](../apps/tenant-saas/src/repositories/refresh_token_repo.rs) (returning the owning `user_id` when an active family is revoked) and exposed to the handler through [`auth_service.rs`](../apps/tenant-saas/src/services/auth_service.rs), which logs the `auth.logout` audit event with `user_id` without logging token material.

### Document list contract

Added `failure_code: Option<String>` to `DocumentResponse` (covering `POST /documents`, `GET /documents`, and `GET /documents/{document_id}`) and mapped it from the repository row. Healthy documents serialize it as `null`; failed and retry-scheduled documents expose their safe failure code. Sensitive `failure_detail` remains excluded. See [`documents.rs`](../apps/tenant-saas/src/handlers/documents.rs) and [`docs/api/documents.md`](../docs/api/documents.md).

## Tests Added

- Config unit tests cover `AUTH_COOKIE_SECURE` overrides/case-insensitivity/empty-value fallback/invalid booleans and `AUTH_COOKIE_ALLOWED_ORIGIN` whitespace handling and fail-fast origin validation.
- Handler unit tests cover exact cookie-mode opt-in, CSRF acceptance/rejection (missing/duplicate `Sec-Fetch-Site`, `Origin`, and `Host`, authoritative `AUTH_COOKIE_ALLOWED_ORIGIN` scheme checks, proxy-gated `X-Forwarded-Host`, and `https` enforcement when `cookie_secure` is enabled), duplicate refresh cookies, JSON token compatibility, omission of refresh tokens in cookie-mode responses, and set/clear cookie attributes.
- Route tests cover cookie logout without bearer authentication and cross-site refresh rejection.
- Auth integration tests cover cookie login, bodyless cookie refresh and rotation, logout with an invalid/expired bearer token, per-IP rate limiting on cookie logout, family revocation, CSRF rejection, and the `/auth/me` no-store header.
- Document tests cover `failure_code` serialization for healthy, failed, and retry-scheduled entries in both `GET /documents` and `GET /documents/{document_id}`.
- Added a test request helper that permits custom HTTP headers in integration tests.

## Verification

Passed (after stopping local background `tenant-saas-worker` / `tenant-saas-api` processes that were racing the shared test DB and overriding `.env`'s live OpenAI provider settings with `EMBEDDING_PROVIDER=fake` and `LLM_PROVIDER=fake`):

- `cargo fmt --all --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- All workspace unit test crates (`common-auth`, `common-config`, `common-database`, `common-errors`, `common-messaging`, `common-storage`, `common-telemetry`, `tenant-saas`)
- `tests/integration`: 208 passed, 0 failed, 1 ignored (`search_eval`)
- `tests/security`: 66 passed, 0 failed, 0 ignored
