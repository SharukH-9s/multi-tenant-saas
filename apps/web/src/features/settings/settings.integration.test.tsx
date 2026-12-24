import { cleanup, screen, waitFor } from '@testing-library/react'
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
            name: 'Acme Corp',
            role,
          },
        ],
      }),
    ),
  ]
}

describe('Workspace Settings integration', () => {
  it('allows owner to update name and slug and suspend workspace', async () => {
    const user = userEvent.setup()
    let patchBodies: Array<Record<string, unknown>> = []
    let detail = {
      id: 'tenant-1',
      name: 'Acme Corp',
      slug: 'acme',
      plan: 'pro',
      status: 'active' as 'active' | 'suspended',
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
      role: 'owner' as const,
    }

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1', () => HttpResponse.json(detail)),
      http.patch('/api/v1/tenants/tenant-1', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        patchBodies.push(body)
        detail = {
          ...detail,
          name: (body.name as string | undefined) ?? detail.name,
          slug: (body.slug as string | undefined) ?? detail.slug,
          status:
            (body.status as 'active' | 'suspended' | undefined) ??
            detail.status,
          updated_at: '2026-01-02T00:00:00Z',
        }
        return HttpResponse.json(detail)
      }),
      http.get('/api/v1/tenants', () => HttpResponse.json([])),
      http.get('/api/v1/invitations', () => HttpResponse.json([])),
    )

    renderApp(['/t/tenant-1/settings'])

    const nameInput = await screen.findByLabelText('Workspace name')
    const slugInput = screen.getByLabelText('Workspace slug')
    expect((slugInput as HTMLInputElement).disabled).toBe(false)

    await user.clear(nameInput)
    await user.type(nameInput, 'Acme Global')
    await user.clear(slugInput)
    await user.type(slugInput, 'acme-global')
    await user.click(screen.getByRole('button', { name: 'Save changes' }))

    await waitFor(() => {
      expect(patchBodies[0]).toEqual({
        name: 'Acme Global',
        slug: 'acme-global',
      })
    })

    // Suspend workspace behind ConfirmDialog
    await user.click(screen.getByRole('button', { name: 'Suspend workspace' }))
    const suspendButtons = screen.getAllByRole('button', {
      name: 'Suspend workspace',
      hidden: true,
    })
    await user.click(suspendButtons[suspendButtons.length - 1]!)

    expect(
      await screen.findByRole('heading', { name: 'Choose a workspace' }),
    ).toBeTruthy()
    expect(patchBodies[1]).toEqual({ status: 'suspended' })
    patchBodies = []
  })

  it('lets admin edit name only and blocks slug/suspend, and lets member leave workspace', async () => {
    const user = userEvent.setup()
    let leftWorkspace = false

    server.use(
      ...authHandlers('admin'),
      http.get('/api/v1/tenants/tenant-1', () =>
        HttpResponse.json({
          id: 'tenant-1',
          name: 'Acme Corp',
          slug: 'acme',
          plan: 'free',
          status: 'active',
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-01T00:00:00Z',
          role: 'admin',
        }),
      ),
      http.delete('/api/v1/tenants/tenant-1/members/user-1', () => {
        leftWorkspace = true
        return new HttpResponse(null, { status: 204 })
      }),
      http.get('/api/v1/tenants', () => HttpResponse.json([])),
      http.get('/api/v1/invitations', () => HttpResponse.json([])),
    )

    renderApp(['/t/tenant-1/settings'])

    const slugInput = (await screen.findByLabelText(
      'Workspace slug',
    )) as HTMLInputElement
    expect(slugInput.disabled).toBe(true)
    expect(screen.queryByText('Danger zone')).toBeNull()

    await user.click(screen.getByRole('button', { name: 'Leave workspace' }))
    const leaveButtons = screen.getAllByRole('button', {
      name: 'Leave workspace',
      hidden: true,
    })
    await user.click(leaveButtons[leaveButtons.length - 1]!)

    expect(
      await screen.findByRole('heading', { name: 'Choose a workspace' }),
    ).toBeTruthy()
    expect(leftWorkspace).toBe(true)
  })
})
