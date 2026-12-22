import { useCallback, useEffect, useRef, useState } from 'react'
import { streamRagAsk } from '../../lib/api/sse'
import { ApiError } from '../../lib/api/errors'
import type {
  FinishReason,
  RagUsageSummary,
  SourceCitation,
  StreamErrorPayload,
} from '../../lib/api/types'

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
  question: string
  answerText: string
  previewSources: SourceCitation[]
  verifiedCitations: SourceCitation[]
  retrievalMode: 'hybrid' | 'lexical_only' | null
  model: string | null
  usage: RagUsageSummary | null
  finishReason: FinishReason | null
  error: ApiError | StreamErrorPayload | Error | null
}

const initialState: RagStreamState = {
  phase: 'idle',
  question: '',
  answerText: '',
  previewSources: [],
  verifiedCitations: [],
  retrievalMode: null,
  model: null,
  usage: null,
  finishReason: null,
  error: null,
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

  // Abort active stream and clear state on tenant change or unmount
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
    async (question: string, documentIds: string[]) => {
      activeController.current?.abort()
      const controller = new AbortController()
      activeController.current = controller
      setState({
        ...initialState,
        phase: 'connecting',
        question,
      })

      const verified: SourceCitation[] = []
      try {
        await streamRagAsk(
          tenantId,
          {
            question,
            document_ids: documentIds.length ? documentIds : undefined,
          },
          {
            onStart: (payload) =>
              setState((current) => ({
                ...current,
                phase: 'streaming',
                previewSources: payload.sources,
                retrievalMode: payload.retrieval_mode,
                model: payload.model,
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
