# Frontend Phase 2 - Completed Work

**Branch:** `frontend`
**Phase:** Authentication & Tenant Onboarding
**Outcome:** Added cookie-based session bootstrap, login and registration flows, multi-tab refresh coordination, tenant selection/creation, invitation acceptance, route guards, and tenant-aware cache isolation.

## Implementation

### Multi-tab auth coordination

Expanded [`refreshCoordinator.ts`](../apps/web/src/lib/auth/refreshCoordinator.ts) with:

- In-tab refresh promise coalescing through `inFlight`.
- `navigator.locks` coordination when the browser Lock API is available.
- Capturing the token before waiting for the lock and skipping network refresh only when another tab has replaced it with a non-expiring token.
- Initializing `BroadcastChannel` before acquiring the lock so updates during the wait are not missed.
- `BroadcastChannel("portfolio-engine-auth")` support.
- `TOKEN_UPDATED` broadcast messages containing `accessToken` and `expiresAt`.
- `SIGNED_OUT` broadcast messages.
- `subscribe()` handlers for cross-tab auth state updates.
- `broadcastLogin()` and `broadcastLogout()` helpers.

The refresh request uses `POST /api/v1/auth/refresh`, `X-Auth-Mode: cookie`, and `credentials: "same-origin"`.

Updated [`tokenStore.ts`](../apps/web/src/lib/auth/tokenStore.ts) to support both expiry-based writes and broadcasted absolute expiry timestamps. Access tokens remain memory-only.

### Auth context

Added [`AuthContext.tsx`](../apps/web/src/features/auth/AuthContext.tsx) with:

- State: `bootstrapping`, `authenticated`, or `unauthenticated`.
- Reload bootstrap:
  - Calls the refresh coordinator.
  - Fetches `GET /api/v1/auth/me` when refresh succeeds.
  - Leaves the app unauthenticated when refresh fails.
- Login:
  - Posts credentials to `POST /api/v1/auth/login`.
  - Sends `X-Auth-Mode: cookie` and same-origin credentials.
  - Stores the access token in memory.
  - Broadcasts the token to other tabs.
  - Reloads `/auth/me`.
- Registration:
  - Posts to `POST /api/v1/auth/register`.
  - Immediately attempts login.
  - Returns a typed `authenticated` or `rate_limited` result so a rate-limited auto-login leaves the account-created notice on the login page.
- Logout:
  - Posts cookie-mode logout without depending on a valid access bearer token.
  - Broadcasts sign-out.
  - Clears the in-memory token.
  - Clears the React Query cache.
  - Removes `last_tenant_id`.
  - Returns to `/login`.
- Tenant switching:
  - Stores `last_tenant_id` in `localStorage`.
  - Removes cached React Query entries with the `tenant` key prefix.
  - Navigates to the tenant document route.

Cross-tab sign-out clears auth state and the React Query cache, too.

An unsuccessful refresh triggered by an API `401` notifies the auth context, which clears session state and cached queries and redirects to login. The API client retries `GET /auth/me` once after refresh, while excluding only login, register, refresh, and logout from automatic refresh. `Retry-After` parsing trims whitespace before numeric validation.

### Login and registration forms

Added [`LoginPage.tsx`](../apps/web/src/features/auth/LoginPage.tsx) and [`RegisterPage.tsx`](../apps/web/src/features/auth/RegisterPage.tsx):

- Accessible `<label>` and `aria-describedby` fields.
- Email and password validation.
- Password hint: `12–128 characters`.
- Submit disabled while pending.
- Inline typed API error display.
- Registration success notice after login rate limiting.
- Links between sign-in and registration routes.

### Tenant onboarding

Added [`TenantPickerPage.tsx`](../apps/web/src/features/tenants/TenantPickerPage.tsx) and [`CreateTenantForm.tsx`](../apps/web/src/features/tenants/CreateTenantForm.tsx).

Tenant picker behavior:

- Displays memberships returned by `/auth/me`.
- Shows name, slug, and role.
- Auto-selects the last valid tenant or sole membership only after explicit post-login navigation.
- Keeps `/tenants` open on direct visits and workspace-switch navigation so users can switch, create, or accept an invitation.
- Shows pending invitations from `GET /api/v1/invitations`.
- Accepts invitations through `POST /api/v1/invitations/{tenant_id}/accept`.
- Refreshes `/auth/me` and enters the accepted tenant.

Tenant creation behavior:

- Posts `name` and `slug` to `POST /api/v1/tenants`.
- Auto-suggests an editable lowercase slug.
- Validates tenant name and slug on the client for UX.
- Refreshes `/auth/me`.
- Immediately enters the newly created tenant.

Added [`tenants/api.ts`](../apps/web/src/features/tenants/api.ts) for tenant creation and invitation operations.

### Routing and cache guards

Updated [`router.tsx`](../apps/web/src/routes/router.tsx) and [`AppShell.tsx`](../apps/web/src/components/AppShell.tsx):

- Wraps the application in `AuthProvider`.
- Adds `RequireAuth`:
  - Displays a bootstrap spinner.
  - Redirects unauthenticated users to `/login`.
- Adds `RequireTenant`:
  - Verifies the route tenant ID exists in `user.memberships`.
  - Redirects unknown or inaccessible tenants to `/tenants`.
- Replaces the login, registration, and tenant placeholders with real Phase 2 screens.
- Adds sign-out support to the shared application header.
- Registers tenant-scoped document, search, and ask routes behind `RequireTenant`.

Added a `QueryClientProvider` to [`main.tsx`](../apps/web/src/main.tsx), enabling shared server-state caching and tenant cache invalidation.

## Tests Added

- [`refreshCoordinator.test.ts`](../apps/web/src/lib/auth/refreshCoordinator.test.ts):
  - Concurrent refresh calls coalesce into one HTTP request.
  - An unchanged token after waiting for the lock still triggers refresh after an early `401`.
  - A token updated by another tab while waiting avoids a redundant refresh request.
  - Failed refresh notifies subscribers when requested.
  - Logout broadcast clears the in-memory access token.
- [`auth.integration.test.tsx`](../apps/web/src/features/auth/auth.integration.test.tsx):
  - Registration and auto-login, explicit `/tenants` navigation, tenant cache clearing, and registration auto-login `429` notice.

Existing Phase 1 API, error, upload, and validation tests remain part of the suite.

## Verification

Passed:

- `npm run lint`
- `npm run typecheck`
- `npm test` — 5 test files passed, 16 tests passed
- `npm run build`
- Preview smoke checks:
  - `/login`
  - `/tenants`
  - `/t/tenant-id/documents`

All smoke-check routes returned `200 OK` from the Vite preview server.
