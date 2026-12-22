import { createParser } from 'eventsource-parser'
import { refreshCoordinator } from '../auth/refreshCoordinator'
import { tokenStore } from '../auth/tokenStore'
import { parseApiError } from './errors'
import type {
  FinishReason,
  MessageEndPayload,
  MessageStartPayload,
  RagAskRequest,
  RagUsageSummary,
  SourceCitation,
  StreamErrorPayload,
} from './types'

export interface RagStreamCallbacks {
  onStart: (payload: MessageStartPayload) => void
  onToken: (text: string) => void
  onCitation: (citation: SourceCitation) => void
  onUsage: (usage: RagUsageSummary) => void
  onStreamError: (payload: StreamErrorPayload) => void
  onEnd: (payload: MessageEndPayload) => void
  onMalformed: (message: string) => void
}

const VALID_FINISH_REASONS = new Set<FinishReason>([
  'stop',
  'length',
  'no_context',
  'error',
  'shutdown',
])

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isSourceCitation(value: unknown): value is SourceCitation {
  return (
    isObject(value) &&
    typeof value.index === 'number' &&
    typeof value.source_id === 'string' &&
    typeof value.document_id === 'string' &&
    typeof value.chunk_index === 'number' &&
    typeof value.chunk_id === 'string' &&
    typeof value.title === 'string' &&
    Array.isArray(value.heading_path)
  )
}

function isMessageStartPayload(value: unknown): value is MessageStartPayload {
  return (
    isObject(value) &&
    typeof value.request_id === 'string' &&
    typeof value.model === 'string' &&
    typeof value.prompt_version === 'string' &&
    (value.retrieval_mode === 'hybrid' ||
      value.retrieval_mode === 'lexical_only') &&
    Array.isArray(value.sources) &&
    value.sources.every(isSourceCitation)
  )
}

function isUsagePayload(value: unknown): value is RagUsageSummary {
  return (
    isObject(value) &&
    typeof value.input_tokens === 'number' &&
    typeof value.output_tokens === 'number' &&
    typeof value.embedding_tokens === 'number' &&
    typeof value.estimated_cost_usd === 'number'
  )
}

function parseJson<T>(data: string): T | null {
  try {
    return JSON.parse(data) as T
  } catch {
    return null
  }
}

export async function streamRagAsk(
  tenantId: string,
  body: RagAskRequest,
  callbacks: RagStreamCallbacks,
  signal: AbortSignal,
): Promise<void> {
  await streamOnce(tenantId, body, callbacks, signal, false)
}

async function streamOnce(
  tenantId: string,
  body: RagAskRequest,
  callbacks: RagStreamCallbacks,
  signal: AbortSignal,
  retried: boolean,
): Promise<void> {
  const headers = new Headers({
    Accept: 'text/event-stream',
    'Content-Type': 'application/json',
  })
  const token = tokenStore.get()?.accessToken
  if (token) headers.set('Authorization', `Bearer ${token}`)

  const response = await fetch(
    `/api/v1/tenants/${encodeURIComponent(tenantId)}/rag/ask/stream`,
    {
      method: 'POST',
      headers,
      body: JSON.stringify(body),
      signal,
    },
  )

  if (response.status === 401 && !retried) {
    const newToken = await refreshCoordinator.refresh({
      notifyOnFailure: true,
    })
    if (newToken) {
      await streamOnce(tenantId, body, callbacks, signal, true)
      return
    }
  }

  if (!response.ok) {
    const text = await response.text()
    throw parseApiError(response.status, text, response.headers)
  }
  if (!response.body) {
    throw new Error('The response stream was unavailable.')
  }

  const reader = response.body.getReader()
  const decoder = new TextDecoder('utf-8')
  let sawMessageEnd = false
  const parser = createParser({
    onEvent: (event) => {
      if (!event.event || !event.data) return
      const payload = parseJson<unknown>(event.data)
      if (!payload) {
        callbacks.onMalformed(`Malformed JSON in ${event.event} event.`)
        return
      }
      if (!isObject(payload)) {
        callbacks.onMalformed(`Invalid payload in ${event.event} event.`)
        return
      }
      switch (event.event) {
        case 'message_start':
          if (isMessageStartPayload(payload)) {
            callbacks.onStart(payload)
          } else {
            callbacks.onMalformed('Malformed message_start event.')
          }
          break
        case 'token':
          if (typeof payload.text === 'string') {
            callbacks.onToken(payload.text)
          } else {
            callbacks.onMalformed('Malformed token event.')
          }
          break
        case 'citation':
          if (isSourceCitation(payload)) {
            callbacks.onCitation(payload)
          } else {
            callbacks.onMalformed('Malformed citation event.')
          }
          break
        case 'usage':
          if (isUsagePayload(payload)) {
            callbacks.onUsage(payload)
          } else {
            callbacks.onMalformed('Malformed usage event.')
          }
          break
        case 'error':
          if (
            typeof payload.code === 'string' &&
            typeof payload.message === 'string' &&
            typeof payload.request_id === 'string'
          ) {
            callbacks.onStreamError(payload as unknown as StreamErrorPayload)
          } else {
            callbacks.onMalformed('Malformed stream error event.')
          }
          break
        case 'message_end':
          if (
            typeof payload.finish_reason === 'string' &&
            VALID_FINISH_REASONS.has(payload.finish_reason as FinishReason)
          ) {
            sawMessageEnd = true
            callbacks.onEnd({
              finish_reason: payload.finish_reason as FinishReason,
            })
          } else {
            callbacks.onMalformed('Malformed message_end event.')
          }
          break
      }
    },
  })

  try {
    while (true) {
      const { value, done } = await reader.read()
      if (done) break
      parser.feed(decoder.decode(value, { stream: true }))
    }
    parser.feed(decoder.decode())
  } finally {
    reader.releaseLock()
  }

  if (!sawMessageEnd && !signal.aborted) {
    callbacks.onMalformed('The answer stream ended before message_end.')
  }
}
