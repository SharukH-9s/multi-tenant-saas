import { cleanup, fireEvent, screen, waitFor } from '@testing-library/react'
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
import { tokenStore } from '../../lib/auth/tokenStore'
import type { DocumentResponse } from '../../lib/api/types'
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

function authHandlers(role: 'owner' | 'viewer' = 'owner') {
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

describe('Documents lifecycle integration', () => {
  it('shows failure_code, supports retry and delete confirmation, and handles Escape cancel', async () => {
    const user = userEvent.setup()
    let docs: DocumentResponse[] = [
      {
        id: 'doc-fail',
        title: 'Broken PDF',
        original_filename: 'broken.pdf',
        content_hash: 'h-fail',
        mime_type: 'application/pdf',
        size_bytes: 2048,
        status: 'failed',
        chunk_count: 0,
        uploaded_by: 'user-1',
        failure_code: 'PARSE_FAILED',
        created_at: '2026-01-01T00:00:00Z',
        updated_at: '2026-01-01T00:00:00Z',
      },
    ]

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1/documents', () =>
        HttpResponse.json(docs),
      ),
      http.post('/api/v1/tenants/tenant-1/documents/doc-fail/retry', () => {
        docs = [{ ...docs[0]!, status: 'pending', failure_code: null }]
        return HttpResponse.json(
          {
            id: 'doc-fail',
            status: 'pending',
            chunk_count: 0,
            failure_code: null,
            updated_at: '2026-01-01T00:00:05Z',
          },
          { status: 202 },
        )
      }),
      http.get('/api/v1/tenants/tenant-1/documents/doc-fail/status', () =>
        HttpResponse.json({
          id: 'doc-fail',
          status: 'ready',
          chunk_count: 5,
          failure_code: null,
          updated_at: '2026-01-01T00:00:10Z',
        }),
      ),
      http.delete('/api/v1/tenants/tenant-1/documents/doc-fail', () => {
        docs = []
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderApp(['/t/tenant-1/documents'])

    expect(await screen.findByText('Broken PDF')).toBeTruthy()
    expect(screen.getByText('Document could not be parsed')).toBeTruthy()
    expect(screen.getByText('PARSE_FAILED')).toBeTruthy()

    // Retry failed document
    await user.click(screen.getByRole('button', { name: 'Retry' }))
    await waitFor(() => {
      expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull()
    })

    // Open Delete dialog, cancel via native cancel event, then confirm delete
    await user.click(screen.getByRole('button', { name: 'Delete' }))
    const dialog = screen.getByRole('dialog', { hidden: true })
    fireEvent(dialog, new Event('cancel', { cancelable: true }))
    expect(screen.queryByText('Delete document?')).toBeNull()

    await user.click(screen.getByRole('button', { name: 'Delete' }))
    const confirmButtons = screen.getAllByRole('button', {
      name: 'Delete',
      hidden: true,
    })
    await user.click(confirmButtons[confirmButtons.length - 1]!)
    expect(await screen.findByText('No documents')).toBeTruthy()
  })

  it('hides upload, retry, and delete controls for viewer role', async () => {
    server.use(
      ...authHandlers('viewer'),
      http.get('/api/v1/tenants/tenant-1/documents', () =>
        HttpResponse.json([
          {
            id: 'doc-1',
            title: 'Read Only Doc',
            original_filename: 'ro.pdf',
            content_hash: 'h1',
            mime_type: 'application/pdf',
            size_bytes: 512,
            status: 'failed',
            chunk_count: 0,
            uploaded_by: 'user-1',
            failure_code: 'DOCUMENT_EMPTY',
            created_at: '2026-01-01T00:00:00Z',
            updated_at: '2026-01-01T00:00:00Z',
          },
        ]),
      ),
    )

    renderApp(['/t/tenant-1/documents'])

    expect(await screen.findByText('Read Only Doc')).toBeTruthy()
    expect(screen.queryByText('Upload document')).toBeNull()
    expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull()
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull()
  })

  it('navigates to DocumentDetailPage and loads GET /documents/{id} metadata', async () => {
    const user = userEvent.setup()
    const doc: DocumentResponse = {
      id: 'doc-detail-1',
      title: 'Quarterly Report',
      original_filename: 'q4.pdf',
      content_hash: 'abc123sha256hash',
      mime_type: 'application/pdf',
      size_bytes: 4096,
      status: 'ready',
      chunk_count: 12,
      uploaded_by: 'user-1',
      failure_code: null,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-02T00:00:00Z',
    }

    server.use(
      ...authHandlers('owner'),
      http.get('/api/v1/tenants/tenant-1/documents', () =>
        HttpResponse.json([doc]),
      ),
      http.get('/api/v1/tenants/tenant-1/documents/doc-detail-1', () =>
        HttpResponse.json(doc),
      ),
    )

    renderApp(['/t/tenant-1/documents'])

    await user.click(
      await screen.findByRole('link', { name: 'Quarterly Report' }),
    )
    expect(
      await screen.findByRole('heading', { name: 'Quarterly Report' }),
    ).toBeTruthy()
    expect(screen.getByText('abc123sha256hash')).toBeTruthy()
    expect(screen.getByText('application/pdf')).toBeTruthy()
    expect(screen.getByText('12')).toBeTruthy()
  })
})
