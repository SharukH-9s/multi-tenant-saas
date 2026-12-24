import { cleanup, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { setupServer } from 'msw/node'
import {
  afterAll,
  afterEach,
  beforeAll,
  describe,
  expect,
  it,
} from 'vitest'
import type { TenantRole } from '../../lib/api/types'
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

function authHandlers(role: TenantRole) {
  return [
    http.post('/api/v1/auth/refresh', () =>
      HttpResponse.json({
        access_token: 'tok-1',
        token_type: 'Bearer',
        expires_in: 900,
      }),
    ),
    http.get('/api/v1/auth/me', () =>
      HttpResponse.json({
        id: 'user-1',
        email: 'user@example.com',
        created_at: '2026-01-01T00:00:00Z',
        memberships: [
          {
            tenant_id: 'tenant-1',
            slug: 'acme',
            name: 'Acme',
            role,
          },
        ],
      }),
    ),
  ]
}

describe('Usage analytics integration', () => {
  it('renders workspace-wide totals and model breakdown and validates custom range', async () => {
    const user = userEvent.setup()
    let seenUrl = ''

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1/usage', ({ request }) => {
        seenUrl = request.url
        return HttpResponse.json({
          scope: 'tenant',
          from: '2026-01-01T00:00:00Z',
          to: '2026-01-31T00:00:00Z',
          total_requests: 14,
          total_input_tokens: 9420,
          total_output_tokens: 1820,
          total_embedding_tokens: 168,
          total_estimated_cost_usd: 0.002508,
          by_model: [
            {
              provider: 'openai',
              model: 'gpt-4o-mini',
              outcome: 'succeeded',
              requests: 12,
              input_tokens: 9420,
              output_tokens: 1820,
              embedding_tokens: 144,
              estimated_cost_usd: 0.002508,
            },
          ],
        })
      }),
    )

    renderApp(['/t/tenant-1/usage'])

    expect(await screen.findByText('Scope: Workspace-wide')).toBeTruthy()
    expect(screen.getByText('gpt-4o-mini')).toBeTruthy()
    expect(screen.getAllByText('9,420').length).toBeGreaterThanOrEqual(1)

    // Invalid custom date range is caught client-side
    await user.type(screen.getByLabelText('From (UTC date)'), '2026-02-10')
    await user.type(screen.getByLabelText('To (UTC date)'), '2026-02-01')
    await user.click(screen.getByRole('button', { name: 'Apply range' }))
    expect(
      screen.getByText('Start date must be on or before end date.'),
    ).toBeTruthy()

    // Valid custom range sends from/to query params
    await user.clear(screen.getByLabelText('From (UTC date)'))
    await user.type(screen.getByLabelText('From (UTC date)'), '2026-01-05')
    await user.click(screen.getByRole('button', { name: 'Apply range' }))
    expect(seenUrl).toContain('from=2026-01-05T00%3A00%3A00Z')
  })

  it('shows self scope for member and restricts viewer', async () => {
    server.use(
      ...authHandlers('member'),
      http.get('/api/v1/tenants/tenant-1/usage', () =>
        HttpResponse.json({
          scope: 'self',
          from: '2026-01-01T00:00:00Z',
          to: '2026-01-31T00:00:00Z',
          total_requests: 0,
          total_input_tokens: 0,
          total_output_tokens: 0,
          total_embedding_tokens: 0,
          total_estimated_cost_usd: 0,
          by_model: [],
        }),
      ),
    )

    renderApp(['/t/tenant-1/usage'])
    expect(await screen.findByText('Scope: Your usage only')).toBeTruthy()
    expect(screen.getByText('No usage recorded')).toBeTruthy()

    cleanup()
    server.resetHandlers()
    server.use(...authHandlers('viewer'))
    renderApp(['/t/tenant-1/usage'])
    expect(await screen.findByText('Access restricted')).toBeTruthy()
  })
})
