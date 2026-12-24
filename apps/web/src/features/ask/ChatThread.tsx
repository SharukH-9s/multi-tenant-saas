import type { ReactNode } from 'react'
import { ErrorBanner } from '../../components/ErrorBanner'
import type {
  ConversationMessage,
  ConversationSummary,
  RagUsageSummary,
  SourceCitation,
  StreamErrorPayload,
} from '../../lib/api/types'
import { AnswerView } from './AnswerView'
import { SourceCardList } from './SourceCardList'
import type { RagStreamState } from './useRagStream'

function isStreamErrorPayload(value: unknown): value is StreamErrorPayload {
  return (
    typeof value === 'object' &&
    value !== null &&
    !(value instanceof Error) &&
    'code' in value &&
    'message' in value &&
    'request_id' in value
  )
}

interface DiagnosticsInfo {
  model: string | null
  promptVersion?: string | null
  retrievalMode: string | null
  mode?: string
  usage: RagUsageSummary
}

function AssistantCard({
  tenantId,
  idPrefix,
  statusText,
  onCancelStream,
  notice,
  errorSlot,
  answerText,
  answerSources,
  citations,
  collapsibleSources,
  finishReason,
  diagnostics,
}: {
  tenantId: string
  idPrefix: string
  statusText?: string
  onCancelStream?: () => void
  notice?: { tone: 'info' | 'muted'; text: string }
  errorSlot?: ReactNode
  answerText: string
  answerSources: SourceCitation[]
  citations: SourceCitation[]
  collapsibleSources: boolean
  finishReason: string | null
  diagnostics: DiagnosticsInfo | null
}) {
  return (
    <article className="rounded-lg border border-slate-200 bg-white p-5">
      {statusText ? (
        <div className="flex items-center justify-between gap-3">
          <p aria-live="polite" className="text-sm text-slate-600">
            {statusText}
          </p>
          {onCancelStream ? (
            <button
              type="button"
              onClick={onCancelStream}
              className="rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
            >
              Stop generating
            </button>
          ) : null}
        </div>
      ) : null}
      {notice ? (
        <p
          role="status"
          className={
            notice.tone === 'info'
              ? 'mb-4 rounded-md border border-blue-200 bg-blue-50 p-3 text-sm text-blue-900'
              : 'mb-4 text-sm text-slate-600'
          }
        >
          {notice.text}
        </p>
      ) : null}
      {errorSlot}
      {answerText ? (
        <div className={statusText ? 'mt-4' : undefined}>
          <AnswerView
            text={answerText}
            sources={answerSources}
            idPrefix={idPrefix}
          />
        </div>
      ) : null}
      {citations.length > 0 ? (
        collapsibleSources ? (
          <details className="mt-4">
            <summary className="cursor-pointer text-xs font-medium text-slate-700">
              Sources ({citations.length})
            </summary>
            <div className="mt-3">
              <SourceCardList
                tenantId={tenantId}
                sources={citations}
                idPrefix={idPrefix}
              />
            </div>
          </details>
        ) : (
          <div className="mt-5">
            <SourceCardList
              tenantId={tenantId}
              sources={citations}
              idPrefix={idPrefix}
            />
          </div>
        )
      ) : null}
      {finishReason === 'length' ? (
        <p className="mt-4 text-xs text-slate-600">
          Answer reached the maximum output length.
        </p>
      ) : null}
      {diagnostics ? (
        <details className="mt-4 text-xs text-slate-600">
          <summary className="cursor-pointer font-medium text-slate-700">
            Diagnostics
          </summary>
          <p className="mt-2">
            Model: {diagnostics.model ?? 'Unknown'}
            {diagnostics.promptVersion
              ? ` · Prompt: ${diagnostics.promptVersion}`
              : ''}{' '}
            · Retrieval: {diagnostics.retrievalMode ?? 'Unknown'}
            {diagnostics.mode ? ` · Mode: ${diagnostics.mode}` : ''}
          </p>
          <p>
            Input tokens: {diagnostics.usage.input_tokens} · Output tokens:{' '}
            {diagnostics.usage.output_tokens} · Embedding tokens:{' '}
            {diagnostics.usage.embedding_tokens}
          </p>
          <p>
            Estimated cost (telemetry only): $
            {diagnostics.usage.estimated_cost_usd.toFixed(6)}
          </p>
        </details>
      ) : null}
    </article>
  )
}

function ActiveErrorSlot({
  streamState,
  onRetry,
}: {
  streamState: RagStreamState
  onRetry: () => void
}) {
  if (streamState.phase !== 'interrupted' && streamState.phase !== 'error') {
    return null
  }
  const rawError = streamState.error
  const apiOrJsError = rawError instanceof Error ? rawError : null
  const streamErrorPayload = isStreamErrorPayload(rawError) ? rawError : null

  return (
    <div className="mb-4 space-y-3">
      {apiOrJsError ? (
        <ErrorBanner
          error={apiOrJsError}
          onRetry={streamState.question ? onRetry : undefined}
        />
      ) : streamErrorPayload ? (
        <div
          role="alert"
          className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
        >
          <p className="font-medium">{streamErrorPayload.message}</p>
          {streamErrorPayload.request_id ? (
            <p className="mt-1 text-xs text-amber-900">
              Request ID:{' '}
              <code className="font-mono">{streamErrorPayload.request_id}</code>
            </p>
          ) : null}
          {streamState.question ? (
            <button
              type="button"
              onClick={onRetry}
              className="mt-3 rounded-md border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 hover:bg-amber-100"
            >
              Retry
            </button>
          ) : null}
        </div>
      ) : streamState.finishReason === 'shutdown' ? (
        <div
          role="alert"
          className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
        >
          <p className="font-medium">
            Generation was interrupted while the server was restarting.
          </p>
          {streamState.question ? (
            <button
              type="button"
              onClick={onRetry}
              className="mt-3 rounded-md border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 hover:bg-amber-100"
            >
              Retry
            </button>
          ) : null}
        </div>
      ) : null}
      {streamState.answerText ? (
        <p className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-xs font-medium text-amber-900">
          The answer below may be incomplete.
        </p>
      ) : null}
    </div>
  )
}

export function ChatThread({
  tenantId,
  conversation,
  messages,
  isLoadingMessages,
  streamState,
  onCancelStream,
  onRetry,
}: {
  tenantId: string
  conversation: ConversationSummary | null
  messages: ConversationMessage[]
  isLoadingMessages: boolean
  streamState: RagStreamState
  onCancelStream: () => void
  onRetry: () => void
}) {
  const activeSources: SourceCitation[] =
    streamState.phase === 'complete' || streamState.phase === 'no_context'
      ? streamState.verifiedCitations
      : streamState.verifiedCitations.length > 0
        ? streamState.verifiedCitations
        : streamState.previewSources

  const lastUserMsg =
    messages.length >= 2 ? messages[messages.length - 2] : undefined
  const lastAssistantMsg =
    messages.length >= 2 ? messages[messages.length - 1] : undefined
  const persistedMatchesActive =
    (streamState.phase === 'complete' || streamState.phase === 'no_context') &&
    lastUserMsg?.role === 'user' &&
    lastUserMsg.content === streamState.question &&
    lastAssistantMsg?.role === 'assistant'

  const showActiveTurn = streamState.phase !== 'idle' && !persistedMatchesActive
  const lastAssistantMessage = [...messages]
    .reverse()
    .find((m) => m.role === 'assistant')
  const showLexicalOnlyNotice =
    streamState.phase !== 'idle'
      ? streamState.retrievalMode === 'lexical_only'
      : lastAssistantMessage?.retrieval_mode === 'lexical_only'

  const isStreaming =
    streamState.phase === 'connecting' || streamState.phase === 'streaming'
  const activeNotice =
    streamState.phase === 'no_context'
      ? {
          tone: 'info' as const,
          text: 'No relevant authorized context was found. Broaden the document filter or upload relevant documents.',
        }
      : streamState.phase === 'cancelled'
        ? { tone: 'muted' as const, text: 'Generation stopped.' }
        : undefined

  return (
    <div className="space-y-4">
      {conversation?.has_summary ? (
        <div className="flex items-center justify-between rounded-md border border-indigo-200 bg-indigo-50 px-3 py-2 text-xs text-indigo-900">
          <span className="font-medium">Long-chat memory active</span>
          <span>Earlier turns summarized for continuity</span>
        </div>
      ) : null}

      {showLexicalOnlyNotice ? (
        <p
          role="status"
          className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
        >
          Using keyword-only retrieval because semantic search was temporarily
          unavailable.
        </p>
      ) : null}

      {isLoadingMessages ? (
        <p className="text-sm text-slate-600">Loading conversation…</p>
      ) : null}

      {messages.map((msg) =>
        msg.role === 'user' ? (
          <div key={msg.id} className="flex justify-end">
            <div className="max-w-3xl rounded-lg bg-blue-700 px-4 py-3 text-sm text-white">
              <p className="whitespace-pre-wrap">{msg.content}</p>
            </div>
          </div>
        ) : (
          <AssistantCard
            key={msg.id}
            tenantId={tenantId}
            idPrefix={`${msg.id}-`}
            notice={
              msg.finish_reason === 'no_context'
                ? {
                    tone: 'info',
                    text: 'No relevant authorized context was found. Broaden the document filter or upload relevant documents.',
                  }
                : undefined
            }
            answerText={msg.content}
            answerSources={msg.citations}
            citations={msg.citations}
            collapsibleSources
            finishReason={msg.finish_reason}
            diagnostics={
              msg.usage
                ? {
                    model: msg.model,
                    retrievalMode: msg.retrieval_mode,
                    usage: msg.usage,
                  }
                : null
            }
          />
        ),
      )}

      {showActiveTurn ? (
        <div className="space-y-3">
          {streamState.question ? (
            <div className="flex justify-end">
              <div className="max-w-3xl rounded-lg bg-blue-700 px-4 py-3 text-sm text-white">
                <p className="whitespace-pre-wrap">{streamState.question}</p>
              </div>
            </div>
          ) : null}
          <AssistantCard
            tenantId={tenantId}
            idPrefix="active-"
            statusText={
              isStreaming
                ? streamState.phase === 'connecting'
                  ? 'Retrieving documents…'
                  : 'Generating answer…'
                : undefined
            }
            onCancelStream={isStreaming ? onCancelStream : undefined}
            notice={activeNotice}
            errorSlot={
              <ActiveErrorSlot streamState={streamState} onRetry={onRetry} />
            }
            answerText={streamState.answerText}
            answerSources={
              isStreaming ? streamState.previewSources : activeSources
            }
            citations={
              isStreaming ? streamState.previewSources : activeSources
            }
            collapsibleSources={false}
            finishReason={isStreaming ? null : streamState.finishReason}
            diagnostics={
              !isStreaming && streamState.usage
                ? {
                    model: streamState.model,
                    promptVersion: streamState.promptVersion,
                    retrievalMode: streamState.retrievalMode,
                    mode: streamState.mode,
                    usage: streamState.usage,
                  }
                : null
            }
          />
        </div>
      ) : null}
    </div>
  )
}
