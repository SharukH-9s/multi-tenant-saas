# Frontend Phase 5 - Completed Work

**Branch:** `frontend`
**Phase:** Production Proxy, CI, Accessibility & Hardening
**Outcome:** Added a production nginx container, same-origin API proxy configuration, an opt-in Docker Compose app stack, CI web checks, and mocked Playwright plus axe coverage for the core frontend journey.

## Implementation

### Production container

Added [`Dockerfile`](../apps/web/Dockerfile):

- Uses `node:22-alpine` for the build stage.
- Runs `npm ci` and `npm run build`.
- Uses `nginx:1.27-alpine` as the runtime image.
- Copies the compiled SPA into `/usr/share/nginx/html`.
- Exposes nginx port `80`.

Added [`nginx.conf`](../apps/web/nginx.conf):

- Sets `client_max_body_size 22m` for the backend upload headroom.
- Adds `nosniff`, frame denial, referrer, and CSP security headers.
- Routes standard `/api/` traffic to `http://api:8080`.
- Preserves forwarded host, client IP, and protocol headers.
- Uses unbuffered proxying and extended timeouts for RAG SSE.
- Uses `no-store` and `X-Accel-Buffering: no` for streaming responses.
- Falls back to `/index.html` for SPA history routes while never swallowing `/api`.
- Includes the reusable [`nginx-security-headers.conf`](../apps/web/nginx-security-headers.conf) snippet at the server and proxy-location levels so location-specific `add_header` directives do not drop security headers.

### Docker Compose

Updated [`docker-compose.yml`](../infra/docker-compose.yml) with:

- `api`: builds the Rust API image and exposes host port `8080`.
- `worker`: uses the same Rust image with the worker entrypoint.
- `web`: builds the frontend nginx image and exposes host port `8081`.
- Service dependencies for PostgreSQL, Redis, MinIO, and MinIO initialization.
- `.env` loading for API and worker runtime configuration.
- Makes the full app stack opt-in through the `app` profile, keeping bare Compose startup limited to Postgres, Redis, and MinIO.
- Overrides database, Redis, and MinIO endpoints with container-network addresses and configures the API's trusted proxy hop count.

Docker Compose services were validated with `docker compose config --services`.

### CI

Expanded [`.github/workflows/ci.yml`](../.github/workflows/ci.yml) with a `web` job that:

- Uses Node 22.
- Runs `npm ci`.
- Runs ESLint.
- Runs strict TypeScript typecheck.
- Runs Vitest.
- Builds the production SPA.
- Installs Chromium for Playwright.
- Runs the browser smoke suite.
- Builds the production web Docker image.
- Uses workspace-root-relative `working-directory: .` for the Docker build step.

### Browser and accessibility testing

Added [`playwright.config.ts`](../apps/web/playwright.config.ts):

- Runs against the built Vite preview server on port `4173`.
- Uses desktop Chromium.
- Retains traces on failure.
- Starts the preview server in CI and reuses it locally.

Expanded [`core-journey.spec.ts`](../apps/web/e2e/core-journey.spec.ts) into a mocked-backend core journey:

- Covers registration/login, workspace creation, reload session restoration, and checks that browser storage contains no tokens.
- Covers upload, ready-state polling, duplicate upload messaging, Search results/highlight navigation, and streamed Ask citations/cancellation.
- Covers Viewer restrictions, workspace isolation, sign-out, and token-storage hygiene.
- Runs axe with color-contrast enabled on Login, workspace picker, Documents, Search, and Ask, and includes keyboard navigation.

The Vitest configuration excludes `e2e/**` so Playwright specs are not collected by Vitest.

### Developer documentation

Updated [`apps/web/README.md`](../apps/web/README.md) with development, verification, browser-test, Docker-build, and nginx proxy instructions.

## Verification

Passed:

- `npm run lint`
- `npm run typecheck`
- `npm test` — unit and auth/document/Search/Ask integration tests passed
- `npm run build`
- `npm run test:e2e` — Playwright/axe mocked core journey passed
- Production Docker image build:
  - `docker build -f apps/web/Dockerfile -t portfolio-web-check .`
- Docker Compose service configuration:
  - `docker compose -f infra/docker-compose.yml config --services`

Playwright uses a mocked API by default, so browser verification does not require a live backend. An optional live-backend mode is controlled by `E2E_LIVE_API`.
