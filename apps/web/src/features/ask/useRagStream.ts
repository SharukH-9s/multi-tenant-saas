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
  conversationId?: string
}

export interface AskOutcome {
  phase: StreamPhase
  completed: boolean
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
    ): Promise<AskOutcome> => {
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
        ...(options.conversationId !== undefined
          ? { conversation_id: options.conversationId }
          : {}),
      }

      if (mode === 'standard') {
        try {
          const result = await askRag(tenantId, body, controller.signal)
          const phase: StreamPhase =
            result.finish_reason === 'no_context' ? 'no_context' : 'complete'
          setState((current) => ({
            ...current,
            phase,
            answerText: result.answer,
            verifiedCitations: result.citations,
            retrievalMode: result.retrieval_mode,
            model: result.model,
            promptVersion: result.prompt_version,
            usage: result.usage,
            finishReason: result.finish_reason,
          }))
          return { phase, completed: true }
        } catch (caught) {
          if (controller.signal.aborted) {
            setState((current) => ({ ...current, phase: 'cancelled' }))
            return { phase: 'cancelled', completed: false }
          } else if (caught instanceof ApiError) {
            setState((current) => ({
              ...current,
              phase: 'error',
              error: caught,
            }))
            return { phase: 'error', completed: false }
          } else {
            setState((current) => ({
              ...current,
              phase: 'error',
              error:
                caught instanceof Error
                  ? caught
                  : new Error('Request failed'),
            }))
            return { phase: 'error', completed: false }
          }
        } finally {
          if (activeController.current === controller) {
            activeController.current = null
          }
        }
      }

      const verified: SourceCitation[] = []
      let finalPhase: StreamPhase = 'complete'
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
            onStreamError: (payload) => {
              finalPhase = 'error'
              setState((current) => ({
                ...current,
                phase: 'error',
                error: payload,
                finishReason: 'error',
              }))
            },
            onEnd: (payload) => {
              if (payload.finish_reason === 'no_context') {
                finalPhase = 'no_context'
              } else if (payload.finish_reason === 'shutdown') {
                finalPhase = 'interrupted'
              } else if (payload.finish_reason === 'error') {
                finalPhase = 'error'
              } else {
                finalPhase = 'complete'
              }
              setState((current) => ({
                ...current,
                phase: finalPhase,
                finishReason: payload.finish_reason,
              }))
            },
            onMalformed: (message) => {
              finalPhase = 'interrupted'
              setState((current) => ({
                ...current,
                phase: 'interrupted',
                error: new Error(message),
              }))
            },
          },
          controller.signal,
        )
        return {
          phase: finalPhase,
          completed: finalPhase === 'complete' || finalPhase === 'no_context',
        }
      } catch (caught) {
        if (controller.signal.aborted) {
          setState((current) => ({ ...current, phase: 'cancelled' }))
          return { phase: 'cancelled', completed: false }
        } else if (caught instanceof ApiError) {
          setState((current) => ({
            ...current,
            phase: 'error',
            error: caught,
          }))
          return { phase: 'error', completed: false }
        } else {
          setState((current) => ({
            ...current,
            phase: 'interrupted',
            error:
              caught instanceof Error
                ? caught
                : new Error('Stream interrupted'),
          }))
          return { phase: 'interrupted', completed: false }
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
