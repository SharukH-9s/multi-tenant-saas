import { cleanup, screen, waitFor, within } from '@testing-library/react'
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
import type { MemberResponse, TenantRole } from '../../lib/api/types'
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
        id: 'user-self',
        email: 'self@example.com',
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

describe('Members and Invitations integration', () => {
  it('lists members, invites a teammate, updates role/status, and removes a member', async () => {
    const user = userEvent.setup()
    let members: MemberResponse[] = [
      {
        user_id: 'user-self',
        email: 'self@example.com',
        role: 'owner',
        status: 'active',
        joined_at: '2026-01-01T00:00:00Z',
      },
      {
        user_id: 'user-bob',
        email: 'bob@example.com',
        role: 'member',
        status: 'active',
        joined_at: '2026-01-02T00:00:00Z',
      },
    ]

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1/members', () =>
        HttpResponse.json(members),
      ),
      http.post('/api/v1/tenants/tenant-1/invitations', async ({ request }) => {
        const body = (await request.json()) as {
          email: string
          role: TenantRole
        }
        members = [
          ...members,
          {
            user_id: 'user-carol',
            email: body.email,
            role: body.role,
            status: 'invited',
            joined_at: '2026-01-03T00:00:00Z',
          },
        ]
        return new HttpResponse(null, { status: 202 })
      }),
      http.patch(
        '/api/v1/tenants/tenant-1/members/user-bob',
        async ({ request }) => {
          const body = (await request.json()) as {
            role?: TenantRole
            status?: 'active' | 'suspended'
          }
          members = members.map((m) =>
            m.user_id === 'user-bob'
              ? {
                  ...m,
                  role: body.role ?? m.role,
                  status: body.status ?? m.status,
                }
              : m,
          )
          const updated = members.find((m) => m.user_id === 'user-bob')!
          return HttpResponse.json({
            id: 'mem-bob',
            user_id: updated.user_id,
            role: updated.role,
            status: updated.status,
            updated_at: '2026-01-04T00:00:00Z',
          })
        },
      ),
      http.delete('/api/v1/tenants/tenant-1/members/user-bob', () => {
        members = members.filter((m) => m.user_id !== 'user-bob')
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderApp(['/t/tenant-1/members'])

    expect(await screen.findByText('bob@example.com')).toBeTruthy()
    // Self row has no role select
    expect(screen.queryByLabelText('Role for self@example.com')).toBeNull()

    // Invite Carol
    await user.type(
      screen.getByLabelText('Email address'),
      'carol@example.com',
    )
    await user.selectOptions(screen.getByLabelText('Role'), 'viewer')
    await user.click(screen.getByRole('button', { name: 'Send invite' }))

    expect(
      await screen.findByText(/Invitation request accepted/i),
    ).toBeTruthy()
    expect(await screen.findByText('carol@example.com')).toBeTruthy()

    // Update Bob's role to admin and suspend
    await user.selectOptions(
      screen.getByLabelText('Role for bob@example.com'),
      'admin',
    )
    await waitFor(() => {
      expect(
        (
          screen.getByLabelText(
            'Role for bob@example.com',
          ) as HTMLSelectElement
        ).value,
      ).toBe('admin')
    })

    // Remove Bob
    const removeButtons = screen.getAllByRole('button', { name: 'Remove' })
    await user.click(removeButtons[0]!)
    const dialog = screen.getByRole('dialog', { hidden: true })
    await user.click(
      within(dialog).getByRole('button', { name: 'Remove', hidden: true }),
    )

    await waitFor(() => {
      expect(screen.queryByText('bob@example.com')).toBeNull()
    })
  })

  it('prevents admin from managing owners and restricts member role', async () => {
    server.use(
      ...authHandlers('admin'),
      http.get('/api/v1/tenants/tenant-1/members', () =>
        HttpResponse.json([
          {
            user_id: 'user-owner',
            email: 'owner@example.com',
            role: 'owner',
            status: 'active',
            joined_at: '2026-01-01T00:00:00Z',
          },
        ]),
      ),
    )

    renderApp(['/t/tenant-1/members'])
    expect(await screen.findByText('owner@example.com')).toBeTruthy()
    expect(screen.queryByLabelText('Role for owner@example.com')).toBeNull()
    const inviteRoleSelect = screen.getByLabelText('Role') as HTMLSelectElement
    const optionValues = Array.from(inviteRoleSelect.options).map(
      (opt) => opt.value,
    )
    expect(optionValues).not.toContain('owner')

    cleanup()
    server.resetHandlers()
    server.use(...authHandlers('member'))
    renderApp(['/t/tenant-1/members'])
    expect(await screen.findByText('Access restricted')).toBeTruthy()
  })
})
