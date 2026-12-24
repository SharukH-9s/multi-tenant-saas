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

interface MockConv {
  id: string
  title: string
  has_summary: boolean
  summary_up_to_seq: number
  next_seq: number
  created_at: string
  updated_at: string
}

interface MockMsg {
  id: string
  seq: number
  role: 'user' | 'assistant'
  content: string
  citations: Array<typeof sourceS1>
  retrieval_mode: 'hybrid' | 'lexical_only' | null
  model: string | null
  finish_reason: string | null
  usage: {
    input_tokens: number
    output_tokens: number
    embedding_tokens: number
    estimated_cost_usd: number
  } | null
  created_at: string
}

function createConvStore() {
  const convs: MockConv[] = []
  const msgsByConv = new Map<string, MockMsg[]>()
  let seqCounter = 0

  const handlers = [
    http.get('/api/v1/tenants/tenant-1/conversations', () =>
      HttpResponse.json({ items: [...convs], next_cursor: null }),
    ),
    http.post('/api/v1/tenants/tenant-1/conversations', async ({ request }) => {
      const body = (await request.json()) as { title?: string }
      const id = `conv-${convs.length + 1}`
      const now = new Date().toISOString()
      const created: MockConv = {
        id,
        title: body.title ?? 'New chat',
        has_summary: false,
        summary_up_to_seq: 0,
        next_seq: 0,
        created_at: now,
        updated_at: now,
      }
      convs.unshift(created)
      msgsByConv.set(id, [])
      return HttpResponse.json(created, { status: 201 })
    }),
    http.get(
      '/api/v1/tenants/tenant-1/conversations/:convId',
      ({ params }) => {
        const conv = convs.find((c) => c.id === params.convId)
        if (!conv) {
          return HttpResponse.json(
            { error: { code: 'NOT_FOUND', message: 'Not found' } },
            { status: 404 },
          )
        }
        return HttpResponse.json({
          conversation: conv,
          messages: msgsByConv.get(conv.id) ?? [],
        })
      },
    ),
    http.patch(
      '/api/v1/tenants/tenant-1/conversations/:convId',
      async ({ params, request }) => {
        const conv = convs.find((c) => c.id === params.convId)
        if (!conv) {
          return HttpResponse.json(
            { error: { code: 'NOT_FOUND', message: 'Not found' } },
            { status: 404 },
          )
        }
        const body = (await request.json()) as { title: string }
        conv.title = body.title
        return HttpResponse.json(conv)
      },
    ),
    http.delete(
      '/api/v1/tenants/tenant-1/conversations/:convId',
      ({ params }) => {
        const idx = convs.findIndex((c) => c.id === params.convId)
        if (idx === -1) {
          return HttpResponse.json(
            { error: { code: 'NOT_FOUND', message: 'Not found' } },
            { status: 404 },
          )
        }
        convs.splice(idx, 1)
        msgsByConv.delete(String(params.convId))
        return new HttpResponse(null, { status: 204 })
      },
    ),
  ]

  const appendTurn = (
    convId: string,
    userText: string,
    assistantText: string,
    citations: Array<typeof sourceS1>,
    retrievalMode: 'hybrid' | 'lexical_only' = 'hybrid',
  ) => {
    const conv = convs.find((c) => c.id === convId)
    const list = msgsByConv.get(convId)
    if (!conv || !list) return
    const now = new Date().toISOString()
    seqCounter += 1
    list.push({
      id: `m-${seqCounter}`,
      seq: conv.next_seq + 1,
      role: 'user',
      content: userText,
      citations: [],
      retrieval_mode: null,
      model: null,
      finish_reason: null,
      usage: null,
      created_at: now,
    })
    seqCounter += 1
    list.push({
      id: `m-${seqCounter}`,
      seq: conv.next_seq + 2,
      role: 'assistant',
      content: assistantText,
      citations,
      retrieval_mode: retrievalMode,
      model: 'gpt-4o-mini',
      finish_reason: 'stop',
      usage: {
        input_tokens: 120,
        output_tokens: 18,
        embedding_tokens: 8,
        estimated_cost_usd: 0.00012,
      },
      created_at: now,
    })
    conv.next_seq += 2
  }

  return { convs, msgsByConv, handlers, appendTurn }
}

function baseHandlers() {
  const store = createConvStore()
  return {
    store,
    handlers: [
      ...store.handlers,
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
    ],
  }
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
    const base = baseHandlers()
    server.use(
      ...base.handlers,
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
    const base = baseHandlers()
    const ssePayload =
      `event: message_start\ndata: ${JSON.stringify({
        request_id: 'req-rag-1',
        conversation_id: 'conv-1',
        model: 'gpt-4o-mini',
        prompt_version: 'rag-v5',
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
      ...base.handlers,
      http.post('/api/v1/tenants/tenant-1/rag/ask/stream', async ({ request }) => {
        const body = (await request.json()) as {
          question: string
          conversation_id?: string
        }
        if (body.conversation_id) {
          base.store.appendTurn(
            body.conversation_id,
            body.question,
            'MFA is required [S1] and see [S99].',
            [sourceS1],
            'lexical_only',
          )
        }
        return new HttpResponse(encoder.encode(ssePayload), {
          status: 200,
          headers: { 'Content-Type': 'text/event-stream' },
        })
      }),
    )

    renderApp(['/t/tenant-1/ask'])

    await user.type(await screen.findByLabelText('Question'), 'Is MFA required?')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(
      await screen.findByText(/Using keyword-only retrieval/i),
    ).toBeTruthy()
    const sourcesToggle = await screen.findByText('Sources (1)')
    expect(screen.getByRole('button', { name: '[S1]' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: '[S99]' })).toBeNull()
    expect(screen.getByText(/\[S99\]/)).toBeTruthy()
    await user.click(sourcesToggle)
    expect(screen.getByText('Access › MFA')).toBeTruthy()
  })

  it('does not show unverified previewSources when a completed answer has zero verified citations', async () => {
    const user = userEvent.setup()
    const encoder = new TextEncoder()
    const base = baseHandlers()
    const ssePayload =
      `event: message_start\ndata: ${JSON.stringify({
        request_id: 'req-rag-2',
        model: 'gpt-4o-mini',
        prompt_version: 'rag-v5',
        retrieval_mode: 'hybrid',
        sources: [sourceS1],
      })}\n\n` +
      `event: token\ndata: ${JSON.stringify({ text: 'General statement [S1].' })}\n\n` +
      `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`

    server.use(
      ...base.handlers,
      http.post(
        '/api/v1/tenants/tenant-1/rag/ask/stream',
        async ({ request }) => {
          const body = (await request.json()) as {
            question: string
            conversation_id?: string
          }
          if (body.conversation_id) {
            base.store.appendTurn(
              body.conversation_id,
              body.question,
              'General statement [S1].',
              [],
              'hybrid',
            )
          }
          return new HttpResponse(encoder.encode(ssePayload), {
            status: 200,
            headers: { 'Content-Type': 'text/event-stream' },
          })
        },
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
    const base = baseHandlers()

    server.use(
      ...base.handlers,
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
              prompt_version: 'rag-v5',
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

    await user.click(screen.getByRole('button', { name: '+ New chat' }))
    const input = await screen.findByLabelText('Question')
    await user.clear(input)
    await user.type(input, 'Shutdown check')
    await user.click(screen.getByRole('button', { name: 'Ask' }))

    expect(
      await screen.findByText(
        /Generation was interrupted while the server was restarting/i,
      ),
    ).toBeTruthy()
    expect(screen.getByText('Partial answer...')).toBeTruthy()
    expect(screen.getByRole('button', { name: 'Retry' })).toBeTruthy()
  })

  it('sends search limit and supports Standard (verified JSON) RAG with top_k, multi-turn follow-up, rename, and delete', async () => {
    const user = userEvent.setup()
    let capturedSearchBody: Record<string, unknown> | null = null
    const capturedRagBodies: Array<Record<string, unknown>> = []
    const base = baseHandlers()

    server.use(
      ...base.handlers,
      http.post('/api/v1/tenants/tenant-1/search', async ({ request }) => {
        capturedSearchBody = (await request.json()) as Record<string, unknown>
        return HttpResponse.json({ mode: 'hybrid', results: [] })
      }),
      http.post('/api/v1/tenants/tenant-1/rag/ask', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        capturedRagBodies.push(body)
        const convId = String(body.conversation_id)
        const answerText =
          capturedRagBodies.length === 1
            ? 'MFA is mandatory for all users [S1].'
            : 'Contractors must also use MFA [S1].'
        base.store.appendTurn(convId, String(body.question), answerText, [
          sourceS1,
        ])
        return HttpResponse.json({
          request_id: `req-std-${capturedRagBodies.length}`,
          conversation_id: convId,
          model: 'gpt-4o-mini',
          prompt_version: 'rag-v5',
          retrieval_mode: 'hybrid',
          answer: answerText,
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
    expect(capturedRagBodies[0]).toEqual({
      question: 'Verify MFA rule?',
      top_k: 12,
      conversation_id: 'conv-1',
    })

    // Turn 2 follow-up reuses the same conversation_id automatically
    await user.type(screen.getByLabelText('Question'), 'What about contractors?')
    await user.click(screen.getByRole('button', { name: 'Ask' }))
    expect(await screen.findByText(/Contractors must also use MFA/)).toBeTruthy()
    expect(capturedRagBodies[1]).toEqual({
      question: 'What about contractors?',
      top_k: 12,
      conversation_id: 'conv-1',
    })

    // Rename conversation via sidebar
    await user.click(screen.getByRole('button', { name: 'Rename Verify MFA rule?' }))
    const renameInput = screen.getByLabelText('Conversation title')
    await user.clear(renameInput)
    await user.type(renameInput, 'MFA Policy Thread')
    await user.click(screen.getByRole('button', { name: 'Save' }))
    expect(await screen.findByText('MFA Policy Thread')).toBeTruthy()

    // Delete conversation behind ConfirmDialog
    await user.click(screen.getByRole('button', { name: 'Delete MFA Policy Thread' }))
    const deleteButtons = screen.getAllByRole('button', {
      name: 'Delete',
      hidden: true,
    })
    await user.click(deleteButtons[deleteButtons.length - 1]!)
    expect(
      await screen.findByText(/No saved conversations yet/i),
    ).toBeTruthy()
  })
})
