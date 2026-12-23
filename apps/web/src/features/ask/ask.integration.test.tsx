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

function baseHandlers() {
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
            role: 'owner',
          },
        ],
      }),
    ),
    http.get('/api/v1/tenants/tenant-1/documents', () =>
      HttpResponse.json([
        {
          id: 'doc-1',
          title: 'Security Policy',
          original_filename: 'security.md',
          content_hash: 'h1',
          mime_type: 'text/markdown',
          size_bytes: 1024,
          status: 'ready',
          chunk_count: 2,
          uploaded_by: 'user-1',
          failure_code: null,
          created_at: '2026-01-01T00:00:00Z',
          updated_at: '2026-01-01T00:00:00Z',
        },
      ]),
    ),
  ]
}

const sourceS1 = {
  index: 1,
  source_id: 'S1',
  document_id: 'doc-1',
  chunk_index: 0,
  chunk_id: 'chunk-1',
  title: 'Security Policy',
  page_start: 2,
  page_end: 2,
  heading: 'MFA',
  heading_path: ['Access', 'MFA'],
  embedding_version: 'v1',
}

describe('Search and RAG Ask integration', () => {
  it('renders hybrid search results and lexical_only notice', async () => {
    const user = userEvent.setup()
    server.use(
      ...baseHandlers(),
      http.post('/api/v1/tenants/tenant-1/search', () =>
        HttpResponse.json({
          mode: 'lexical_only',
          results: [
            {
              document_id: 'doc-1',
              chunk_index: 0,
              chunk_id: 'chunk-1',
              document_title: 'Security Policy',
              snippet: 'MFA is mandatory for all accounts.',
              page_start: 2,
              page_end: 2,
              heading: 'MFA',
              score: 0.016,
              vector_rank: null,
              lexical_rank: 1,
            },
          ],
        }),
      ),
    )

    renderApp(['/t/tenant-1/search'])

    await user.type(await screen.findByLabelText('Search query'), 'MFA policy')
    await user.click(screen.getByRole('button', { name: 'Search' }))

    expect(
      await screen.findByText(/Showing keyword-only results/i),
    ).toBeTruthy()
    expect(
      screen.getByText('MFA is mandatory for all accounts.'),
    ).toBeTruthy()
    expect(
      screen.getByRole('link', { name: 'Security Policy' }).getAttribute('href'),
    ).toBe('/t/tenant-1/documents?highlight=doc-1')
  })

  it('streams verified [S1] citations, leaves [S99] unlinked, and shows lexical_only banner', async () => {
    const user = userEvent.setup()
    const encoder = new TextEncoder()
    const ssePayload =
      `event: message_start\ndata: ${JSON.stringify({
        request_id: 'req-rag-1',
        model: 'gpt-4o-mini',
        prompt_version: 'rag-v2',
        retrieval_mode: 'lexical_only',
        sources: [sourceS1],
      })}\n\n` +
      `event: token\ndata: ${JSON.stringify({ text: 'MFA is required [S1] and see [S99].' })}\n\n` +
      `event: citation\ndata: ${JSON.stringify(sourceS1)}\n\n` +
      `event: usage\ndata: ${JSON.stringify({
        input_tokens: 120,
        output_tokens: 18,
        embedding_tokens: 8,
        estimated_cost_usd: 0.00012,
      })}\n\n` +
      `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`

    server.use(
      ...baseHandlers(),
      http.post(
        '/api/v1/tenants/tenant-1/rag/ask/stream',
        () =>
          new HttpResponse(encoder.encode(ssePayload), {
            status: 200,
            headers: { 'Content-Type': 'text/event-stream' },
          }),
      ),
    )

    renderApp(['/t/tenant-1/ask'])

    await user.type(await screen.findByLabelText('Question'), 'Is MFA required?')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(
      await screen.findByText(/Using keyword-only retrieval/i),
    ).toBeTruthy()
    expect(screen.getByRole('button', { name: '[S1]' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: '[S99]' })).toBeNull()
    expect(screen.getByText(/\[S99\]/)).toBeTruthy()
    expect(screen.getByText('Access › MFA')).toBeTruthy()
  })

  it('does not show unverified previewSources when a completed answer has zero verified citations', async () => {
    const user = userEvent.setup()
    const encoder = new TextEncoder()
    const ssePayload =
      `event: message_start\ndata: ${JSON.stringify({
        request_id: 'req-rag-2',
        model: 'gpt-4o-mini',
        prompt_version: 'rag-v2',
        retrieval_mode: 'hybrid',
        sources: [sourceS1],
      })}\n\n` +
      `event: token\ndata: ${JSON.stringify({ text: 'General statement [S1].' })}\n\n` +
      `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`

    server.use(
      ...baseHandlers(),
      http.post(
        '/api/v1/tenants/tenant-1/rag/ask/stream',
        () =>
          new HttpResponse(encoder.encode(ssePayload), {
            status: 200,
            headers: { 'Content-Type': 'text/event-stream' },
          }),
      ),
    )

    renderApp(['/t/tenant-1/ask'])

    await user.type(await screen.findByLabelText('Question'), 'Unverified check')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(await screen.findByText(/General statement/)).toBeTruthy()
    // Because zero citation events arrived, [S1] must NOT be an interactive citation button and no source card renders
    expect(screen.queryByRole('button', { name: '[S1]' })).toBeNull()
    expect(screen.queryByLabelText('Answer sources')).toBeNull()
  })

  it('renders pre-stream 429 quota ApiError via ErrorBanner with request ID and no Retry, and handles shutdown with Retry', async () => {
    const user = userEvent.setup()
    const encoder = new TextEncoder()

    server.use(
      ...baseHandlers(),
      http.post('/api/v1/tenants/tenant-1/rag/ask/stream', () =>
        HttpResponse.json(
          {
            error: {
              code: 'RATE_LIMITED',
              message: 'Monthly AI quota exceeded.',
              request_id: 'req-quota-9',
            },
          },
          { status: 429 },
        ),
      ),
    )

    renderApp(['/t/tenant-1/ask'])

    await user.type(await screen.findByLabelText('Question'), 'Quota check')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(await screen.findByText('Monthly AI quota exceeded.')).toBeTruthy()
    expect(screen.getByText('req-quota-9')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Copy ID' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: 'Retry' })).toBeNull()

    // Now simulate shutdown interruption
    server.use(
      http.post('/api/v1/tenants/tenant-1/rag/ask/stream', () =>
        new HttpResponse(
          encoder.encode(
            `event: message_start\ndata: ${JSON.stringify({
              request_id: 'req-sd',
              model: 'gpt-4o-mini',
              prompt_version: 'rag-v2',
              retrieval_mode: 'hybrid',
              sources: [],
            })}\n\n` +
              `event: token\ndata: ${JSON.stringify({ text: 'Partial answer...' })}\n\n` +
              `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'shutdown' })}\n\n`,
          ),
          { status: 200, headers: { 'Content-Type': 'text/event-stream' } },
        ),
      ),
    )

    await user.click(screen.getByRole('button', { name: 'New question' }))
    await user.type(await screen.findByLabelText('Question'), 'Shutdown check')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(
      await screen.findByText(
        /Generation was interrupted while the server was restarting/i,
      ),
    ).toBeTruthy()
    expect(screen.getByText('Partial answer...')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy()
  })

  it('sends search limit and supports Standard (verified JSON) RAG with top_k', async () => {
    const user = userEvent.setup()
    let capturedSearchBody: Record<string, unknown> | null = null
    let capturedRagBody: Record<string, unknown> | null = null

    server.use(
      ...baseHandlers(),
      http.post('/api/v1/tenants/tenant-1/search', async ({ request }) => {
        capturedSearchBody = (await request.json()) as Record<string, unknown>
        return HttpResponse.json({ mode: 'hybrid', results: [] })
      }),
      http.post('/api/v1/tenants/tenant-1/rag/ask', async ({ request }) => {
        capturedRagBody = (await request.json()) as Record<string, unknown>
        return HttpResponse.json({
          request_id: 'req-std-1',
          model: 'gpt-4o-mini',
          prompt_version: 'rag-v4',
          retrieval_mode: 'hybrid',
          answer: 'MFA is mandatory for all users [S1].',
          citations: [sourceS1],
          usage: {
            input_tokens: 200,
            output_tokens: 25,
            embedding_tokens: 10,
            estimated_cost_usd: 0.00015,
          },
          finish_reason: 'stop',
        })
      }),
    )

    renderApp(['/t/tenant-1/search'])
    await user.type(await screen.findByLabelText('Search query'), 'MFA')
    const limitInput = screen.getByLabelText('Max results (1–50)')
    await user.clear(limitInput)
    await user.type(limitInput, '25')
    await user.click(screen.getByRole('button', { name: 'Search' }))
    expect(await screen.findByText('No results')).toBeTruthy()
    expect(capturedSearchBody).toEqual({ query: 'MFA', limit: 25 })

    await user.click(screen.getByRole('link', { name: 'Ask' }))
    await user.type(
      await screen.findByLabelText('Question'),
      'Verify MFA rule?',
    )
    await user.selectOptions(
      screen.getByLabelText('Response mode'),
      'standard',
    )
    const topKInput = screen.getByLabelText('Max sources (1–20)')
    await user.clear(topKInput)
    await user.type(topKInput, '12')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(await screen.findByText(/MFA is mandatory for all users/)).toBeTruthy()
    expect(screen.getByRole('button', { name: '[S1]' })).toBeTruthy()
    expect(capturedRagBody).toEqual({
      question: 'Verify MFA rule?',
      top_k: 12,
    })
  })
})
