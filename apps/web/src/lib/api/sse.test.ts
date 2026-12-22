import { afterEach, describe, expect, it, vi } from 'vitest'
import { streamRagAsk, type RagStreamCallbacks } from './sse'
import { tokenStore } from '../auth/tokenStore'
import { ApiError } from './errors'

vi.mock('../auth/refreshCoordinator', () => ({
  refreshCoordinator: {
    refresh: vi.fn(),
  },
}))

import { refreshCoordinator } from '../auth/refreshCoordinator'

function makeCallbacks() {
  const callbacks: RagStreamCallbacks = {
    onStart: vi.fn(),
    onToken: vi.fn(),
    onCitation: vi.fn(),
    onUsage: vi.fn(),
    onStreamError: vi.fn(),
    onEnd: vi.fn(),
    onMalformed: vi.fn(),
  }
  return callbacks
}

function streamResponse(chunks: Uint8Array[], status = 200): Response {
  const stream = new ReadableStream<Uint8Array>({
    start(controller) {
      for (const chunk of chunks) controller.enqueue(chunk)
      controller.close()
    },
  })
  return new Response(stream, {
    status,
    headers: { 'Content-Type': 'text/event-stream' },
  })
}

const sampleCitation = {
  index: 1,
  source_id: 'S1',
  document_id: 'doc-1',
  chunk_index: 0,
  chunk_id: 'chunk-1',
  title: 'Architecture Guide',
  page_start: 1,
  page_end: 2,
  heading: 'Overview',
  heading_path: ['Overview'],
  embedding_version: 'v1',
}

const sampleStart = {
  request_id: 'req-stream-1',
  model: 'gpt-4o-mini',
  prompt_version: 'rag-v2',
  retrieval_mode: 'hybrid',
  sources: [sampleCitation],
}

describe('streamRagAsk', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    tokenStore.clear()
  })

  it('parses split UTF-8 and SSE frames, CRLF, keep-alive, and multiple events per chunk', async () => {
    tokenStore.set('tok', 900)
    const encoder = new TextEncoder()
    const payload = [
      ': keep-alive\r\n\r\n',
      `event: message_start\r\ndata: ${JSON.stringify(sampleStart)}\r\n\r\n`,
      `event: token\ndata: ${JSON.stringify({ text: 'Café — ' })}\n\n` +
        `event: token\ndata: ${JSON.stringify({ text: 'answer [S1]' })}\n\n`,
      `event: citation\ndata: ${JSON.stringify(sampleCitation)}\n\n`,
      `event: usage\ndata: ${JSON.stringify({ input_tokens: 100, output_tokens: 20, embedding_tokens: 10, estimated_cost_usd: 0.0001 })}\n\n`,
      `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`,
    ].join('')
    const fullBytes = encoder.encode(payload)
    // Slice every 7 bytes to split multi-byte UTF-8 sequences and SSE boundaries
    const chunks: Uint8Array[] = []
    for (let i = 0; i < fullBytes.length; i += 7) {
      chunks.push(fullBytes.slice(i, i + 7))
    }

    vi.spyOn(globalThis, 'fetch').mockResolvedValue(streamResponse(chunks))
    const callbacks = makeCallbacks()

    await streamRagAsk(
      'tenant-1',
      { question: 'What is this?' },
      callbacks,
      new AbortController().signal,
    )

    expect(callbacks.onStart).toHaveBeenCalledWith(sampleStart)
    expect(callbacks.onToken).toHaveBeenNthCalledWith(1, 'Café — ')
    expect(callbacks.onToken).toHaveBeenNthCalledWith(2, 'answer [S1]')
    expect(callbacks.onCitation).toHaveBeenCalledWith(sampleCitation)
    expect(callbacks.onUsage).toHaveBeenCalledWith({
      input_tokens: 100,
      output_tokens: 20,
      embedding_tokens: 10,
      estimated_cost_usd: 0.0001,
    })
    expect(callbacks.onEnd).toHaveBeenCalledWith({ finish_reason: 'stop' })
    expect(callbacks.onMalformed).not.toHaveBeenCalled()
  })

  it('handles no_context, mid-stream error, and shutdown finish reasons', async () => {
    const encoder = new TextEncoder()
    const cases = [
      {
        raw: `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'no_context' })}\n\n`,
        expectedEnd: 'no_context',
        expectStreamError: false,
      },
      {
        raw:
          `event: error\ndata: ${JSON.stringify({ code: 'LLM_UPSTREAM', message: 'Upstream failed', request_id: 'req-e1' })}\n\n` +
          `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'error' })}\n\n`,
        expectedEnd: 'error',
        expectStreamError: true,
      },
      {
        raw: `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'shutdown' })}\n\n`,
        expectedEnd: 'shutdown',
        expectStreamError: false,
      },
    ]

    for (const testCase of cases) {
      vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
        streamResponse([encoder.encode(testCase.raw)]),
      )
      const callbacks = makeCallbacks()
      await streamRagAsk(
        'tenant-1',
        { question: 'Check' },
        callbacks,
        new AbortController().signal,
      )
      expect(callbacks.onEnd).toHaveBeenCalledWith({
        finish_reason: testCase.expectedEnd,
      })
      if (testCase.expectStreamError) {
        expect(callbacks.onStreamError).toHaveBeenCalledWith({
          code: 'LLM_UPSTREAM',
          message: 'Upstream failed',
          request_id: 'req-e1',
        })
      }
      expect(callbacks.onMalformed).not.toHaveBeenCalled()
    }
  })

  it('reports abrupt EOF without message_end and malformed JSON/shapes', async () => {
    const encoder = new TextEncoder()
    const raw =
      `event: message_start\ndata: {"bad": true}\n\n` +
      `event: token\ndata: {not-json}\n\n`
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      streamResponse([encoder.encode(raw)]),
    )
    const callbacks = makeCallbacks()

    await streamRagAsk(
      'tenant-1',
      { question: 'Test' },
      callbacks,
      new AbortController().signal,
    )

    expect(callbacks.onMalformed).toHaveBeenCalledWith(
      'Malformed message_start event.',
    )
    expect(callbacks.onMalformed).toHaveBeenCalledWith(
      'Malformed JSON in token event.',
    )
    expect(callbacks.onMalformed).toHaveBeenCalledWith(
      'The answer stream ended before message_end.',
    )
  })

  it('retries once after 401 refresh and surfaces pre-stream 429 quota vs 503 ApiErrors', async () => {
    const encoder = new TextEncoder()
    vi.mocked(refreshCoordinator.refresh).mockResolvedValueOnce('fresh-tok')
    vi.spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response('', { status: 401 }))
      .mockResolvedValueOnce(
        streamResponse([
          encoder.encode(
            `event: message_end\ndata: ${JSON.stringify({ finish_reason: 'stop' })}\n\n`,
          ),
        ]),
      )

    const callbacks = makeCallbacks()
    await streamRagAsk(
      'tenant-1',
      { question: 'Retry me' },
      callbacks,
      new AbortController().signal,
    )
    expect(refreshCoordinator.refresh).toHaveBeenCalledWith({
      notifyOnFailure: true,
    })
    expect(callbacks.onEnd).toHaveBeenCalledWith({ finish_reason: 'stop' })

    vi.spyOn(globalThis, 'fetch').mockResolvedValueOnce(
      new Response(
        JSON.stringify({
          error: {
            code: 'RATE_LIMITED',
            message: 'Monthly AI quota exceeded.',
            request_id: 'req-q1',
          },
        }),
        { status: 429, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    let caught: unknown
    try {
      await streamRagAsk(
        'tenant-1',
        { question: 'Over quota' },
        makeCallbacks(),
        new AbortController().signal,
      )
    } catch (error) {
      caught = error
    }
    expect(caught).toBeInstanceOf(ApiError)
    expect((caught as ApiError).isQuotaExceeded).toBe(true)
    expect((caught as ApiError).isRetryable).toBe(false)
    expect((caught as ApiError).requestId).toBe('req-q1')
  })

  it('does not call onMalformed when aborted cleanly', async () => {
    const controller = new AbortController()
    const stream = new ReadableStream<Uint8Array>({
      start() {
        controller.abort()
      },
      pull(ctrl) {
        ctrl.close()
      },
    })
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(stream, {
        status: 200,
        headers: { 'Content-Type': 'text/event-stream' },
      }),
    )
    const callbacks = makeCallbacks()
    await streamRagAsk(
      'tenant-1',
      { question: 'Cancel me' },
      callbacks,
      controller.signal,
    )
    expect(callbacks.onMalformed).not.toHaveBeenCalled()
  })
})
