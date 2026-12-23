import { useState, type FormEvent } from 'react'
import { useParams } from 'react-router-dom'
import { DocumentFilterPicker } from '../../components/DocumentFilterPicker'
import { ErrorBanner } from '../../components/ErrorBanner'
import { ApiError } from '../../lib/api/errors'
import { validateQuestion, validateRagTopK } from '../../lib/validation'
import type { StreamErrorPayload } from '../../lib/api/types'
import { AnswerView } from './AnswerView'
import { SourceCardList } from './SourceCardList'
import { useRagStream, type AskMode } from './useRagStream'

function isStreamErrorPayload(
  value: unknown,
): value is StreamErrorPayload {
  return (
    typeof value === 'object' &&
    value !== null &&
    !(value instanceof Error) &&
    'code' in value &&
    'message' in value &&
    'request_id' in value
  )
}

export function AskPage() {
  const { tenantId } = useParams()
  if (!tenantId) return null
  return <AskWorkspace key={tenantId} tenantId={tenantId} />
}

function AskWorkspace({ tenantId }: { tenantId: string }) {
  const stream = useRagStream(tenantId)
  const [question, setQuestion] = useState('')
  const [mode, setMode] = useState<AskMode>('stream')
  const [topKInput, setTopKInput] = useState('8')
  const [documentIds, setDocumentIds] = useState<string[]>([])
  const [validationError, setValidationError] = useState<string | null>(null)

  const submit = (event: FormEvent) => {
    event.preventDefault()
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
    void stream.ask(question.trim(), documentIds, {
      topK: parsedTopK,
      mode,
    })
  }

  // Strictly verified citations once complete; preview sources while streaming or interrupted before citations arrive
  const sources =
    stream.state.phase === 'complete' || stream.state.phase === 'no_context'
      ? stream.state.verifiedCitations
      : stream.state.verifiedCitations.length > 0
        ? stream.state.verifiedCitations
        : stream.state.previewSources

  const rawError = stream.state.error
  const apiOrJsError = rawError instanceof Error ? rawError : null
  const streamErrorPayload = isStreamErrorPayload(rawError) ? rawError : null

  const canRetryCurrentQuestion =
    Boolean(stream.state.question) &&
    !(
      apiOrJsError instanceof ApiError &&
      (!apiOrJsError.isRetryable || apiOrJsError.isQuotaExceeded)
    )

  const retryQuestion = () => {
    if (stream.state.question) {
      const parsedTopK = Number(topKInput)
      void stream.ask(stream.state.question, documentIds, {
        topK: Number.isInteger(parsedTopK) ? parsedTopK : 8,
        mode: stream.state.mode,
      })
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Ask</h1>
        <p className="mt-1 text-sm text-slate-600">
          Ask one grounded question about this workspace.
        </p>
      </div>

      {stream.state.phase === 'idle' || stream.state.phase === 'cancelled' ? (
        <form className="space-y-4" onSubmit={submit} noValidate>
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
              rows={4}
              maxLength={2000}
              value={question}
              onChange={(event) => setQuestion(event.target.value)}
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
            className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800"
          >
            Ask
          </button>
        </form>
      ) : (
        <button
          type="button"
          onClick={stream.reset}
          className="rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
        >
          New question
        </button>
      )}

      {stream.state.retrievalMode === 'lexical_only' &&
      stream.state.phase !== 'idle' ? (
        <p
          role="status"
          className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
        >
          Using keyword-only retrieval because semantic search was temporarily
          unavailable.
        </p>
      ) : null}

      {stream.state.phase === 'connecting' ||
      stream.state.phase === 'streaming' ? (
        <div className="rounded-lg border border-slate-200 bg-white p-5">
          <div className="flex items-center justify-between gap-3">
            <p aria-live="polite" className="text-sm text-slate-600">
              {stream.state.phase === 'connecting'
                ? 'Retrieving documents…'
                : 'Generating answer…'}
            </p>
            <button
              type="button"
              onClick={stream.cancel}
              className="rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
            >
              Stop generating
            </button>
          </div>
          {stream.state.answerText ? (
            <div className="mt-4">
              <AnswerView
                text={stream.state.answerText}
                sources={stream.state.previewSources}
              />
            </div>
          ) : null}
          {stream.state.previewSources.length ? (
            <div className="mt-5">
              <SourceCardList
                tenantId={tenantId}
                sources={stream.state.previewSources}
              />
            </div>
          ) : null}
        </div>
      ) : null}

      {stream.state.phase === 'complete' ||
      stream.state.phase === 'no_context' ||
      stream.state.phase === 'cancelled' ||
      stream.state.phase === 'interrupted' ||
      stream.state.phase === 'error' ? (
        <div className="rounded-lg border border-slate-200 bg-white p-5">
          {stream.state.phase === 'no_context' ? (
            <p
              role="status"
              className="mb-4 rounded-md border border-blue-200 bg-blue-50 p-3 text-sm text-blue-900"
            >
              No relevant authorized context was found. Broaden the document
              filter or upload relevant documents.
            </p>
          ) : null}
          {stream.state.phase === 'cancelled' ? (
            <p role="status" className="mb-4 text-sm text-slate-600">
              Generation stopped.
            </p>
          ) : null}
          {stream.state.phase === 'interrupted' ||
          stream.state.phase === 'error' ? (
            <div className="mb-4 space-y-3">
              {apiOrJsError ? (
                <ErrorBanner
                  error={apiOrJsError}
                  onRetry={canRetryCurrentQuestion ? retryQuestion : undefined}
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
                      <code className="font-mono">
                        {streamErrorPayload.request_id}
                      </code>
                    </p>
                  ) : null}
                  {canRetryCurrentQuestion ? (
                    <button
                      type="button"
                      onClick={retryQuestion}
                      className="mt-3 rounded-md border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 hover:bg-amber-100"
                    >
                      Retry
                    </button>
                  ) : null}
                </div>
              ) : stream.state.finishReason === 'shutdown' ? (
                <div
                  role="alert"
                  className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
                >
                  <p className="font-medium">
                    Generation was interrupted while the server was restarting.
                  </p>
                  {canRetryCurrentQuestion ? (
                    <button
                      type="button"
                      onClick={retryQuestion}
                      className="mt-3 rounded-md border border-amber-300 bg-white px-3 py-1.5 text-sm font-medium text-amber-900 hover:bg-amber-100"
                    >
                      Retry
                    </button>
                  ) : null}
                </div>
              ) : null}
              {stream.state.answerText ? (
                <p className="rounded-md border border-amber-200 bg-amber-50 px-3 py-2 text-xs font-medium text-amber-900">
                  The answer below may be incomplete.
                </p>
              ) : null}
            </div>
          ) : null}
          {stream.state.answerText ? (
            <AnswerView text={stream.state.answerText} sources={sources} />
          ) : null}
          {sources.length ? (
            <div className="mt-5">
              <SourceCardList tenantId={tenantId} sources={sources} />
            </div>
          ) : null}
          {stream.state.finishReason === 'length' ? (
            <p className="mt-4 text-xs text-slate-600">
              Answer reached the maximum output length.
            </p>
          ) : null}
          {stream.state.usage ? (
            <details className="mt-5 text-xs text-slate-600">
              <summary className="cursor-pointer font-medium text-slate-700">
                Diagnostics
              </summary>
              <p className="mt-2">
                Model: {stream.state.model ?? 'Unknown'} · Prompt:{' '}
                {stream.state.promptVersion ?? 'Unknown'} · Retrieval:{' '}
                {stream.state.retrievalMode ?? 'Unknown'} · Mode:{' '}
                {stream.state.mode}
              </p>
              <p>
                Input tokens: {stream.state.usage.input_tokens} · Output tokens:{' '}
                {stream.state.usage.output_tokens} · Embedding tokens:{' '}
                {stream.state.usage.embedding_tokens}
              </p>
              <p>
                Estimated cost (telemetry only): $
                {stream.state.usage.estimated_cost_usd.toFixed(6)}
              </p>
            </details>
          ) : null}
        </div>
      ) : null}
    </div>
  )
}
