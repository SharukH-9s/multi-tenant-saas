import { useCallback, useEffect, useRef, useState } from 'react'
import { streamRagAsk } from '../../lib/api/sse'
import { ApiError } from '../../lib/api/errors'
import type {
  FinishReason,
  RagAskRequest,
  RagUsageSummary,
  SourceCitation,
  StreamErrorPayload,
} from '../../lib/api/types'
import { askRag } from './api'

export type AskMode = 'stream' | 'standard'

export type StreamPhase =
  | 'idle'
  | 'connecting'
  | 'streaming'
  | 'complete'
  | 'no_context'
  | 'cancelled'
  | 'interrupted'
  | 'error'

export interface RagStreamState {
  phase: StreamPhase
  mode: AskMode
  question: string
  answerText: string
  previewSources: SourceCitation[]
  verifiedCitations: SourceCitation[]
  retrievalMode: 'hybrid' | 'lexical_only' | null
  model: string | null
  promptVersion: string | null
  usage: RagUsageSummary | null
  finishReason: FinishReason | null
  error: ApiError | StreamErrorPayload | Error | null
}

const initialState: RagStreamState = {
  phase: 'idle',
  mode: 'stream',
  question: '',
  answerText: '',
  previewSources: [],
  verifiedCitations: [],
  retrievalMode: null,
  model: null,
  promptVersion: null,
  usage: null,
  finishReason: null,
  error: null,
}

export interface AskOptions {
  topK?: number
  mode?: AskMode
}

export function useRagStream(tenantId: string) {
  const [state, setState] = useState<RagStreamState>(initialState)
  const activeController = useRef<AbortController | null>(null)

  const reset = useCallback(() => {
    activeController.current?.abort()
    activeController.current = null
    setState(initialState)
  }, [])

  const cancel = useCallback(() => {
    activeController.current?.abort()
  }, [])

  // Abort active request and clear state on tenant change or unmount
  useEffect(() => {
    activeController.current?.abort()
    activeController.current = null
    setState(initialState)
    return () => {
      activeController.current?.abort()
      activeController.current = null
    }
  }, [tenantId])

  const ask = useCallback(
    async (
      question: string,
      documentIds: string[],
      options: AskOptions = {},
    ) => {
      const mode: AskMode = options.mode ?? 'stream'
      activeController.current?.abort()
      const controller = new AbortController()
      activeController.current = controller
      setState({
        ...initialState,
        phase: 'connecting',
        mode,
        question,
      })

      const body: RagAskRequest = {
        question,
        ...(options.topK !== undefined ? { top_k: options.topK } : {}),
        ...(documentIds.length ? { document_ids: documentIds } : {}),
      }

      if (mode === 'standard') {
        try {
          const result = await askRag(tenantId, body, controller.signal)
          setState((current) => ({
            ...current,
            phase:
              result.finish_reason === 'no_context' ? 'no_context' : 'complete',
            answerText: result.answer,
            verifiedCitations: result.citations,
            retrievalMode: result.retrieval_mode,
            model: result.model,
            promptVersion: result.prompt_version,
            usage: result.usage,
            finishReason: result.finish_reason,
          }))
        } catch (caught) {
          if (controller.signal.aborted) {
            setState((current) => ({ ...current, phase: 'cancelled' }))
          } else if (caught instanceof ApiError) {
            setState((current) => ({
              ...current,
              phase: 'error',
              error: caught,
            }))
          } else {
            setState((current) => ({
              ...current,
              phase: 'error',
              error:
                caught instanceof Error
                  ? caught
                  : new Error('Request failed'),
            }))
          }
        } finally {
          if (activeController.current === controller) {
            activeController.current = null
          }
        }
        return
      }

      const verified: SourceCitation[] = []
      try {
        await streamRagAsk(
          tenantId,
          body,
          {
            onStart: (payload) =>
              setState((current) => ({
                ...current,
                phase: 'streaming',
                previewSources: payload.sources,
                retrievalMode: payload.retrieval_mode,
                model: payload.model,
                promptVersion: payload.prompt_version,
              })),
            onToken: (text) =>
              setState((current) => ({
                ...current,
                phase: 'streaming',
                answerText: current.answerText + text,
              })),
            onCitation: (citation) => {
              verified.push(citation)
              setState((current) => ({
                ...current,
                verifiedCitations: [...verified],
              }))
            },
            onUsage: (usage) => setState((current) => ({ ...current, usage })),
            onStreamError: (payload) =>
              setState((current) => ({
                ...current,
                phase: 'error',
                error: payload,
                finishReason: 'error',
              })),
            onEnd: (payload) =>
              setState((current) => {
                if (payload.finish_reason === 'no_context') {
                  return {
                    ...current,
                    phase: 'no_context',
                    finishReason: payload.finish_reason,
                  }
                }
                if (payload.finish_reason === 'shutdown') {
                  return {
                    ...current,
                    phase: 'interrupted',
                    finishReason: payload.finish_reason,
                  }
                }
                if (payload.finish_reason === 'error') {
                  return {
                    ...current,
                    phase: 'error',
                    finishReason: payload.finish_reason,
                  }
                }
                return {
                  ...current,
                  phase: 'complete',
                  finishReason: payload.finish_reason,
                }
              }),
            onMalformed: (message) =>
              setState((current) => ({
                ...current,
                phase: 'interrupted',
                error: new Error(message),
              })),
          },
          controller.signal,
        )
      } catch (caught) {
        if (controller.signal.aborted) {
          setState((current) => ({ ...current, phase: 'cancelled' }))
        } else if (caught instanceof ApiError) {
          setState((current) => ({
            ...current,
            phase: 'error',
            error: caught,
          }))
        } else {
          setState((current) => ({
            ...current,
            phase: 'interrupted',
            error:
              caught instanceof Error
                ? caught
                : new Error('Stream interrupted'),
          }))
        }
      } finally {
        if (activeController.current === controller) {
          activeController.current = null
        }
      }
    },
    [tenantId],
  )

  return { state, ask, cancel, reset }
}
