# Portfolio Engine Web

React + TypeScript + Vite SPA for the tenant RAG workflow.

## Development

```sh
npm install
npm run dev
```

Vite listens on port `5173` and proxies `/api` to `http://127.0.0.1:8080`.

## Verification

```sh
npm run lint
npm run typecheck
npm test
npm run build
npx playwright install chromium
npm run test:e2e
```

To run Playwright against a live backend (e.g., `docker compose --profile app up -d --build`):

```sh
E2E_LIVE_API=1 PLAYWRIGHT_BASE_URL=http://127.0.0.1:8081 npm run test:e2e
```

## Production container & Docker Compose

Build from the repository root:

```sh
docker build -f apps/web/Dockerfile -t portfolio-web .
docker run --rm -p 8081:80 --add-host=api:host-gateway portfolio-web
```

Or launch the full containerized stack with Docker Compose:

```sh
# Infra only (default, for local cargo run + npm run dev)
docker compose -f infra/docker-compose.yml up -d

# Full containerized stack (Postgres, Redis, MinIO, API, Worker, nginx Web on :8081)
docker compose -f infra/docker-compose.yml --profile app up -d --build
```

The nginx image serves the SPA, preserves `/api` routes for the backend, disables buffering for RAG SSE, enforces security headers on both SPA and `/api` responses, and applies a 22 MiB request body ceiling.
