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
        email: 'owner@example.com',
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

describe('Audit Logs integration', () => {
  it('renders audit events, supports filtering and cursor pagination, and links documents', async () => {
    const user = userEvent.setup()
    const seenUrls: string[] = []

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1/audit-logs', ({ request }) => {
        seenUrls.push(request.url)
        const url = new URL(request.url)
        const afterId = url.searchParams.get('after_id')
        if (!afterId) {
          return HttpResponse.json({
            items: [
              {
                id: 'audit-1',
                tenant_id: 'tenant-1',
                actor_user_id: 'user-1',
                action: 'document.uploaded',
                resource_type: 'document',
                resource_id: 'doc-42',
                request_id: 'req-1',
                source_ip: '198.51.100.10',
                metadata: { mime_type: 'application/pdf', deduplicated: false },
                created_at: '2026-01-02T12:00:00Z',
              },
            ],
            next_cursor: {
              after_created_at: '2026-01-02T12:00:00Z',
              after_id: 'audit-1',
            },
          })
        }
        return HttpResponse.json({
          items: [
            {
              id: 'audit-2',
              tenant_id: 'tenant-1',
              actor_user_id: 'user-1',
              action: 'tenant.created',
              resource_type: 'tenant',
              resource_id: 'tenant-1',
              request_id: 'req-0',
              source_ip: null,
              metadata: { plan: 'free' },
              created_at: '2026-01-01T10:00:00Z',
            },
          ],
          next_cursor: null,
        })
      }),
    )

    renderApp(['/t/tenant-1/audit-logs'])

    expect(await screen.findByText('198.51.100.10')).toBeTruthy()
    expect(
      screen.getByRole('link', { name: 'doc-42' }).getAttribute('href'),
    ).toBe('/t/tenant-1/documents/doc-42')

    // Load next cursor page
    await user.click(screen.getByRole('button', { name: 'Load more events' }))
    expect(await screen.findByText('req-0')).toBeTruthy()
    expect(seenUrls[1]).toContain('after_id=audit-1')

    // Filter by action and validate invalid UUID
    await user.type(screen.getByLabelText('Actor user ID'), 'bad-uuid')
    await user.click(screen.getByRole('button', { name: 'Apply filters' }))
    expect(screen.getByText(/Enter a valid UUID/i)).toBeTruthy()

    await user.clear(screen.getByLabelText('Actor user ID'))
    await user.selectOptions(
      screen.getByLabelText('Action'),
      'document.uploaded',
    )
    await user.click(screen.getByRole('button', { name: 'Apply filters' }))
    expect(seenUrls[seenUrls.length - 1]).toContain('action=document.uploaded')
  })

  it('restricts member role from viewing audit logs', async () => {
    server.use(...authHandlers('member'))
    renderApp(['/t/tenant-1/audit-logs'])
    expect(await screen.findByText('Access restricted')).toBeTruthy()
  })
})
