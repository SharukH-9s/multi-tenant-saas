import { cleanup, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { setupServer } from 'msw/node'
import {
  afterAll,
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
} from 'vitest'
import { tokenStore } from '../../lib/auth/tokenStore'
import { renderApp } from '../../test/renderApp'

const server = setupServer()

beforeAll(() => server.listen())
afterEach(() => {
  cleanup()
  server.resetHandlers()
  tokenStore.clear()
  localStorage.clear()
})
afterAll(() => server.close())

const tenantA = {
  tenant_id: 'tenant-a',
  slug: 'acme',
  name: 'Acme Corp',
  role: 'owner' as const,
}
const tenantB = {
  tenant_id: 'tenant-b',
  slug: 'beta',
  name: 'Beta Labs',
  role: 'viewer' as const,
}

describe('Auth and Tenant Onboarding integration', () => {
  beforeEach(() => {
    localStorage.clear()
  })

  it('registers, auto-logs in, enters workspace, keeps /tenants open when navigated explicitly, and wipes tenant cache on switch', async () => {
    const user = userEvent.setup()
    let loggedIn = false

    server.use(
      http.post('/api/v1/auth/refresh', () =>
        loggedIn
          ? HttpResponse.json({
              access_token: 'access-1',
              token_type: 'Bearer',
              expires_in: 900,
            })
          : new HttpResponse(null, { status: 401 }),
      ),
      http.post('/api/v1/auth/register', () =>
        HttpResponse.json(
          {
            id: 'user-1',
            email: 'alice@example.com',
            created_at: '2026-01-01T00:00:00Z',
          },
          { status: 201 },
        ),
      ),
      http.post('/api/v1/auth/login', ({ request }) => {
        expect(request.headers.get('X-Auth-Mode')).toBe('cookie')
        loggedIn = true
        return HttpResponse.json({
          access_token: 'access-1',
          token_type: 'Bearer',
          expires_in: 900,
        })
      }),
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json({
          id: 'user-1',
          email: 'alice@example.com',
          created_at: '2026-01-01T00:00:00Z',
          memberships: [tenantA, tenantB],
        }),
      ),
      http.get('/api/v1/tenants', () =>
        HttpResponse.json([
          { ...tenantA, plan: 'pro', status: 'active' },
          { ...tenantB, plan: 'free', status: 'active' },
        ]),
      ),
      http.get('/api/v1/invitations', () => HttpResponse.json([])),
      http.get('/api/v1/tenants/tenant-a/documents', () =>
        HttpResponse.json([
          {
            id: 'doc-a',
            title: 'Alpha Handbook',
            original_filename: 'alpha.pdf',
            content_hash: 'h1',
            mime_type: 'application/pdf',
            size_bytes: 1024,
            status: 'ready',
            chunk_count: 3,
            uploaded_by: 'user-1',
            failure_code: null,
            created_at: '2026-01-01T00:00:00Z',
            updated_at: '2026-01-01T00:00:00Z',
          },
        ]),
      ),
      http.get('/api/v1/tenants/tenant-b/documents', () =>
        HttpResponse.json([]),
      ),
      http.post('/api/v1/auth/logout', ({ request }) => {
        expect(request.headers.get('X-Auth-Mode')).toBe('cookie')
        loggedIn = false
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const { queryClient } = renderApp(['/register'])

    await user.type(await screen.findByLabelText('Email'), 'alice@example.com')
    await user.type(screen.getByLabelText('Password'), 'supersecretpassword')
    await user.click(screen.getByRole('button', { name: 'Create account' }))

    // Lands on /tenants because there are 2 memberships and no last_tenant_id
    expect(
      await screen.findByRole('heading', { name: 'Choose a workspace' }),
    ).toBeTruthy()

    // Select Acme Corp -> enters /t/tenant-a/documents
    await user.click(
      await screen.findByRole('button', { name: /Acme Corp/i }),
    )
    expect(await screen.findByText('Alpha Handbook')).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Search' })).toBeTruthy()
    expect(screen.getByRole('link', { name: 'Ask' })).toBeTruthy()

    // Clicking Workspaces stays on /tenants (no bounce-back redirect trap!)
    await user.click(screen.getByRole('link', { name: 'Workspaces' }))
    expect(
      await screen.findByRole('heading', { name: 'Choose a workspace' }),
    ).toBeTruthy()

    // Switch to Beta Labs -> Tenant A's cached documents are purged immediately
    await user.click(
      await screen.findByRole('button', { name: /Beta Labs/i }),
    )
    await waitFor(() => {
      expect(screen.queryByText('Alpha Handbook')).toBeNull()
    })
    expect(
      queryClient.getQueryData(['tenant', 'tenant-a', 'documents', 'list', 'all']),
    ).toBeUndefined()

    // Sign out clears token, query cache, and returns to /login
    await user.click(screen.getByRole('button', { name: 'Sign out' }))
    expect(await screen.findByRole('heading', { name: 'Sign in' })).toBeTruthy()
    expect(tokenStore.get()).toBeNull()
    expect(localStorage.getItem('last_tenant_id')).toBeNull()
  })

  it('shows the account-created notice on /login when post-register auto-login hits 429', async () => {
    const user = userEvent.setup()

    server.use(
      http.post('/api/v1/auth/refresh', () =>
        new HttpResponse(null, { status: 401 }),
      ),
      http.post('/api/v1/auth/register', () =>
        HttpResponse.json(
          {
            id: 'user-2',
            email: 'bob@example.com',
            created_at: '2026-01-01T00:00:00Z',
          },
          { status: 201 },
        ),
      ),
      http.post('/api/v1/auth/login', () =>
        HttpResponse.json(
          { error: { code: 'RATE_LIMITED', message: 'Too many requests.' } },
          { status: 429, headers: { 'Retry-After': '60' } },
        ),
      ),
    )

    renderApp(['/register'])

    await user.type(await screen.findByLabelText('Email'), 'bob@example.com')
    await user.type(screen.getByLabelText('Password'), 'supersecretpassword')
    await user.click(screen.getByRole('button', { name: 'Create account' }))

    expect(
      await screen.findByText('Account created. Please sign in.'),
    ).toBeTruthy()
    expect(screen.getByRole('heading', { name: 'Sign in' })).toBeTruthy()
  })
})
