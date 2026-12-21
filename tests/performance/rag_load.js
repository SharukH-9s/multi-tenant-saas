/**
 * Phase 7 Production Hardening k6 Load Suite (design §19.5, ADR-010 H10).
 *
 * Exercises the full multi-tenant platform surface under concurrency using the
 * offline fake embedder & fake LLM so numbers isolate pure platform overhead
 * (middleware, JWT + tenant_resolver RLS, Redis rate-limiting, quota checks,
 * hybrid pgvector+FTS retrieval, SSE streaming, usage/audit writes).
 *
 * Scenarios:
 *   1. health_and_reads  — GET /health/ready, GET /tenants/{id}, GET /documents, GET /audit-logs
 *   2. hybrid_search     — POST /tenants/{id}/search
 *   3. rag_ask_and_sse   — POST /tenants/{id}/rag/ask + POST /tenants/{id}/rag/ask/stream (TTFT)
 *   4. upload_burst      — POST /tenants/{id}/documents (multipart upload)
 *   5. rate_limit_probe  — Optional burst tenant verifying 429 RATE_LIMITED under concurrency
 *                          (enabled when RL_TENANT_ID & RL_TOKEN are provided)
 *
 * Usage:
 *   k6 run --env BASE_URL=http://127.0.0.1:8080 \
 *          --env TENANT_ID=<uuid> --env TOKEN=<bearer> \
 *          --env RL_TENANT_ID=<uuid> --env RL_TOKEN=<bearer> \
 *          --summary-export tests/performance/phase7-summary.json \
 *          tests/performance/rag_load.js
 */

import http from 'k6/http';
import { check, sleep } from 'k6';
import { Counter, Rate, Trend } from 'k6/metrics';

const BASE_URL = __ENV.BASE_URL || 'http://127.0.0.1:8080';
const TENANT_ID = __ENV.TENANT_ID;
const TOKEN = __ENV.TOKEN;
const RL_TENANT_ID = __ENV.RL_TENANT_ID || '';
const RL_TOKEN = __ENV.RL_TOKEN || '';
const DURATION = __ENV.DURATION || '20s';

if (!TENANT_ID || !TOKEN) {
  throw new Error('TENANT_ID and TOKEN env vars are required');
}

const healthTrend = new Trend('p7_health_duration_ms', true);
const readTrend = new Trend('p7_read_duration_ms', true);
const searchTrend = new Trend('p7_search_duration_ms', true);
const ragAskTrend = new Trend('p7_rag_ask_duration_ms', true);
const ragStreamTrend = new Trend('p7_rag_stream_duration_ms', true);
const uploadTrend = new Trend('p7_upload_duration_ms', true);
const unexpectedErrors = new Rate('p7_unexpected_error_rate');
const rateLimitHits = new Counter('p7_rate_limit_429_hits');

const scenarios = {
  health_and_reads: {
    executor: 'constant-vus',
    exec: 'runReads',
    vus: Number(__ENV.READ_VUS || 10),
    duration: DURATION,
  },
  hybrid_search: {
    executor: 'constant-vus',
    exec: 'runSearch',
    vus: Number(__ENV.SEARCH_VUS || 10),
    duration: DURATION,
  },
  rag_ask_and_sse: {
    executor: 'constant-vus',
    exec: 'runRag',
    vus: Number(__ENV.RAG_VUS || 6),
    duration: DURATION,
  },
  upload_path: {
    executor: 'constant-vus',
    exec: 'runUpload',
    vus: Number(__ENV.UPLOAD_VUS || 2),
    duration: DURATION,
  },
};

if (RL_TENANT_ID && RL_TOKEN) {
  scenarios.rate_limit_probe = {
    executor: 'constant-vus',
    exec: 'runRateLimitBurst',
    vus: Number(__ENV.RL_VUS || 4),
    duration: '8s',
    startTime: '2s',
  };
}

export const options = {
  scenarios,
  thresholds: {
    p7_unexpected_error_rate: ['rate<0.01'],
    p7_health_duration_ms: ['p(95)<50'],
    p7_read_duration_ms: ['p(95)<200'],
    p7_search_duration_ms: ['p(95)<300'],
    p7_rag_ask_duration_ms: ['p(95)<400'],
    p7_rag_stream_duration_ms: ['p(95)<400'],
    p7_upload_duration_ms: ['p(95)<500'],
  },
};

const authHeaders = {
  'Content-Type': 'application/json',
  Authorization: `Bearer ${TOKEN}`,
};

const QUERIES = [
  'disaster recovery backup restore procedure',
  'authentication token refresh rotation policy',
  'rate limiting quota enforcement multi tenant',
  'hybrid search pgvector HNSW lexical ranking',
  'graceful shutdown readiness drain SSE stream',
];

export function runReads() {
  const h = http.get(`${BASE_URL}/health/ready`, { tags: { endpoint: 'health_ready' } });
  healthTrend.add(h.timings.duration);
  const hOk = check(h, { 'health 200': (r) => r.status === 200 });
  unexpectedErrors.add(!hOk);

  const t = http.get(`${BASE_URL}/api/v1/tenants/${TENANT_ID}`, {
    headers: authHeaders,
    tags: { endpoint: 'tenant_get' },
  });
  readTrend.add(t.timings.duration);
  const tOk = check(t, { 'tenant 200': (r) => r.status === 200 });
  unexpectedErrors.add(!tOk);

  const d = http.get(`${BASE_URL}/api/v1/tenants/${TENANT_ID}/documents?limit=20`, {
    headers: authHeaders,
    tags: { endpoint: 'docs_list' },
  });
  readTrend.add(d.timings.duration);
  const dOk = check(d, { 'docs list 200': (r) => r.status === 200 });
  unexpectedErrors.add(!dOk);

  const a = http.get(`${BASE_URL}/api/v1/tenants/${TENANT_ID}/audit-logs?limit=20`, {
    headers: authHeaders,
    tags: { endpoint: 'audit_list' },
  });
  readTrend.add(a.timings.duration);
  const aOk = check(a, { 'audit list 200': (r) => r.status === 200 });
  unexpectedErrors.add(!aOk);
}

export function runSearch() {
  const q = QUERIES[(__VU + __ITER) % QUERIES.length];
  const res = http.post(
    `${BASE_URL}/api/v1/tenants/${TENANT_ID}/search`,
    JSON.stringify({ query: q, limit: 10 }),
    { headers: authHeaders, tags: { endpoint: 'search' } },
  );
  searchTrend.add(res.timings.duration);
  const ok = check(res, {
    'search 200': (r) => r.status === 200,
    'search has rl headers': (r) =>
      r.headers['X-Ratelimit-Limit'] !== undefined ||
      r.headers['x-ratelimit-limit'] !== undefined,
  });
  unexpectedErrors.add(!ok);
}

export function runRag() {
  const q = QUERIES[(__VU + __ITER) % QUERIES.length];

  // Alternate between non-streaming /rag/ask and SSE /rag/ask/stream
  if (__ITER % 2 === 0) {
    const res = http.post(
      `${BASE_URL}/api/v1/tenants/${TENANT_ID}/rag/ask`,
      JSON.stringify({ question: q, top_k: 5 }),
      { headers: authHeaders, tags: { endpoint: 'rag_ask' } },
    );
    ragAskTrend.add(res.timings.duration);
    const ok = check(res, { 'rag ask 200': (r) => r.status === 200 });
    unexpectedErrors.add(!ok);
  } else {
    const res = http.post(
      `${BASE_URL}/api/v1/tenants/${TENANT_ID}/rag/ask/stream`,
      JSON.stringify({ question: q, top_k: 5 }),
      { headers: authHeaders, tags: { endpoint: 'rag_stream' } },
    );
    ragStreamTrend.add(res.timings.duration);
    const ok = check(res, {
      'rag stream 200': (r) => r.status === 200,
      'rag stream has message_end': (r) => r.body && r.body.includes('event: message_end'),
    });
    unexpectedErrors.add(!ok);
  }
}

export function runUpload() {
  // Re-upload a stable deduplicated file + periodic unique file to measure full
  // multipart + hash + S3 write + quota check + audit insert path safely.
  const payload = `Phase 7 benchmark document payload iteration=${__ITER % 5} vu=${__VU}`;
  const formData = {
    title: `Bench Doc ${__VU}-${__ITER % 5}`,
    file: http.file(payload, `bench-${__VU}-${__ITER % 5}.txt`, 'text/plain'),
  };
  const res = http.post(`${BASE_URL}/api/v1/tenants/${TENANT_ID}/documents`, formData, {
    headers: { Authorization: `Bearer ${TOKEN}` },
    tags: { endpoint: 'upload' },
  });
  uploadTrend.add(res.timings.duration);
  const ok = check(res, {
    'upload 200 or 202': (r) => r.status === 200 || r.status === 202,
  });
  unexpectedErrors.add(!ok);
  sleep(0.1);
}

export function runRateLimitBurst() {
  // Uses a separate Free-plan tenant to prove 429 RATE_LIMITED enforcement under load
  // without impacting the primary Enterprise benchmark tenant.
  const res = http.post(
    `${BASE_URL}/api/v1/tenants/${RL_TENANT_ID}/search`,
    JSON.stringify({ query: 'rate limit burst probe' }),
    {
      headers: {
        'Content-Type': 'application/json',
        Authorization: `Bearer ${RL_TOKEN}`,
      },
      tags: { endpoint: 'rate_limit_probe' },
    },
  );
  if (res.status === 429) {
    rateLimitHits.add(1);
    check(res, {
      '429 has RATE_LIMITED code': (r) => {
        try {
          return JSON.parse(r.body).error.code === 'RATE_LIMITED';
        } catch {
          return false;
        }
      },
      '429 has Retry-After': (r) =>
        r.headers['Retry-After'] !== undefined || r.headers['retry-after'] !== undefined,
    });
  } else {
    const ok = check(res, { 'burst allowed 200': (r) => r.status === 200 });
    unexpectedErrors.add(!ok);
  }
}
