import { useState, type FormEvent } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useParams, useSearchParams } from 'react-router-dom'
import { DocumentFilterPicker } from '../../components/DocumentFilterPicker'
import { ErrorBanner } from '../../components/ErrorBanner'
import type { ConversationDetailResponse } from '../../lib/api/types'
import { validateQuestion, validateRagTopK } from '../../lib/validation'
import { ChatThread } from './ChatThread'
import { ConversationSidebar } from './ConversationSidebar'
import {
  conversationDetailKey,
  conversationsListKey,
  createConversation,
  deriveTitleFromQuestion,
  getConversation,
} from './conversationsApi'
import { useRagStream, type AskMode } from './useRagStream'

export function AskPage() {
  const { tenantId } = useParams()
  if (!tenantId) return null
  return <AskWorkspace key={tenantId} tenantId={tenantId} />
}

function AskWorkspace({ tenantId }: { tenantId: string }) {
  const queryClient = useQueryClient()
  const [searchParams, setSearchParams] = useSearchParams()
  const activeConversationId = searchParams.get('c')

  const stream = useRagStream(tenantId)
  const [question, setQuestion] = useState('')
  const [mode, setMode] = useState<AskMode>('stream')
  const [topKInput, setTopKInput] = useState('8')
  const [documentIds, setDocumentIds] = useState<string[]>([])
  const [validationError, setValidationError] = useState<string | null>(null)
  const [createError, setCreateError] = useState<Error | null>(null)
  const [isCreating, setIsCreating] = useState(false)

  const detailQuery = useQuery({
    queryKey: conversationDetailKey(tenantId, activeConversationId ?? ''),
    queryFn: () => getConversation(tenantId, activeConversationId ?? ''),
    enabled: Boolean(activeConversationId),
  })

  const messages = detailQuery.data?.messages ?? []
  const isBusy =
    isCreating ||
    stream.state.phase === 'connecting' ||
    stream.state.phase === 'streaming'

  const selectConversation = (conversationId: string) => {
    stream.reset()
    setCreateError(null)
    setValidationError(null)
    setSearchParams({ c: conversationId })
  }

  const startNewChat = () => {
    stream.reset()
    setCreateError(null)
    setValidationError(null)
    setSearchParams({})
  }

  const runAsk = async (
    trimmedQuestion: string,
    selectedMode: AskMode,
    parsedTopK: number,
    explicitConversationId?: string,
  ) => {
    setCreateError(null)
    let targetConversationId = explicitConversationId ?? activeConversationId
    let createdNewConversation = false

    if (!targetConversationId) {
      setIsCreating(true)
      try {
        const created = await createConversation(tenantId, {
          title: deriveTitleFromQuestion(trimmedQuestion),
        })
        targetConversationId = created.id
        createdNewConversation = true
      } catch (err) {
        setCreateError(
          err instanceof Error
            ? err
            : new Error('Failed to create conversation.'),
        )
        return
      } finally {
        setIsCreating(false)
      }
    }

    const prevCount =
      queryClient.getQueryData<ConversationDetailResponse>(
        conversationDetailKey(tenantId, targetConversationId),
      )?.messages.length ?? 0

    const outcome = await stream.ask(trimmedQuestion, documentIds, {
      topK: parsedTopK,
      mode: selectedMode,
      conversationId: targetConversationId,
    })

    if (outcome.completed) {
      setQuestion('')
      const updated = await queryClient.fetchQuery({
        queryKey: conversationDetailKey(tenantId, targetConversationId),
        queryFn: () => getConversation(tenantId, targetConversationId),
      })
      await queryClient.invalidateQueries({
        queryKey: conversationsListKey(tenantId),
      })
      if (createdNewConversation) {
        setSearchParams({ c: targetConversationId }, { replace: true })
      }
      if (updated.messages.length > prevCount) {
        stream.reset()
      }
    } else if (createdNewConversation) {
      setSearchParams({ c: targetConversationId }, { replace: true })
      await queryClient.invalidateQueries({
        queryKey: conversationsListKey(tenantId),
      })
    }
  }

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (isBusy) return
    const error = validateQuestion(question)
    if (error) {
      setValidationError(error)
      return
    }
    const parsedTopK = Number(topKInput)
    const topKError = validateRagTopK(parsedTopK)
    if (topKError) {
      setValidationError(topKError)
      return
    }
    setValidationError(null)
    void runAsk(question.trim(), mode, parsedTopK)
  }

  const retryQuestion = () => {
    if (!stream.state.question || isBusy) return
    const parsedTopK = Number(topKInput)
    void runAsk(
      stream.state.question,
      stream.state.mode,
      Number.isInteger(parsedTopK) ? parsedTopK : 8,
      activeConversationId ?? undefined,
    )
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Ask</h1>
        <p className="mt-1 text-sm text-slate-600">
          Ask grounded questions with persistent multi-turn conversation memory.
        </p>
      </div>

      <div className="flex flex-col gap-6 lg:flex-row lg:items-start">
        <ConversationSidebar
          tenantId={tenantId}
          activeConversationId={activeConversationId}
          onSelectConversation={selectConversation}
          onNewChat={startNewChat}
          onDeletedActive={startNewChat}
        />

        <div className="min-w-0 flex-1 space-y-6">
          {detailQuery.isError && detailQuery.error instanceof Error ? (
            <div className="space-y-3">
              <ErrorBanner
                error={detailQuery.error}
                onRetry={() => void detailQuery.refetch()}
              />
              <button
                type="button"
                onClick={startNewChat}
                className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
              >
                Start a new chat
              </button>
            </div>
          ) : null}

          {createError ? <ErrorBanner error={createError} /> : null}

          <ChatThread
            tenantId={tenantId}
            conversation={detailQuery.data?.conversation ?? null}
            messages={messages}
            isLoadingMessages={
              Boolean(activeConversationId) && detailQuery.isLoading
            }
            streamState={stream.state}
            onCancelStream={stream.cancel}
            onRetry={retryQuestion}
          />

          <form
            className="space-y-4 rounded-lg border border-slate-200 bg-white p-4"
            onSubmit={submit}
            noValidate
          >
            {validationError ? (
              <p role="alert" className="text-sm text-red-700">
                {validationError}
              </p>
            ) : null}
            <div>
              <label
                className="block text-sm font-medium text-slate-900"
                htmlFor="rag-question"
              >
                Question
              </label>
              <textarea
                id="rag-question"
                rows={3}
                maxLength={2000}
                value={question}
                onChange={(event) => setQuestion(event.target.value)}
                placeholder={
                  activeConversationId
                    ? 'Ask a follow-up question…'
                    : 'Ask a question about your documents…'
                }
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
              />
              <p className="mt-1 text-xs text-slate-600">
                {question.trim().length}/2000
              </p>
            </div>
            <div className="flex flex-wrap items-end gap-4">
              <div>
                <label
                  className="block text-sm font-medium text-slate-900"
                  htmlFor="rag-mode"
                >
                  Response mode
                </label>
                <select
                  id="rag-mode"
                  value={mode}
                  onChange={(event) => setMode(event.target.value as AskMode)}
                  className="mt-1 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900"
                >
                  <option value="stream">Stream (live)</option>
                  <option value="standard">Standard (verified JSON)</option>
                </select>
              </div>
              <div>
                <label
                  className="block text-sm font-medium text-slate-900"
                  htmlFor="rag-top-k"
                >
                  Max sources (1–20)
                </label>
                <input
                  id="rag-top-k"
                  type="number"
                  min={1}
                  max={20}
                  value={topKInput}
                  onChange={(event) => setTopKInput(event.target.value)}
                  className="mt-1 w-28 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900"
                />
              </div>
            </div>
            <DocumentFilterPicker
              tenantId={tenantId}
              selectedIds={documentIds}
              onChange={setDocumentIds}
            />
            <button
              type="submit"
              disabled={isBusy}
              className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
            >
              {isBusy ? 'Working…' : 'Ask'}
            </button>
          </form>
        </div>
      </div>
    </div>
  )
}
