import { useState } from 'react'
import { ApiError } from '../lib/api/errors'

export function ErrorBanner({
  error,
  onRetry,
}: {
  error: ApiError | Error
  onRetry?: () => void
}) {
  const [copied, setCopied] = useState(false)
  const requestId =
    error instanceof ApiError
      ? error.requestId
      : 'requestId' in error && typeof error.requestId === 'string'
        ? error.requestId
        : undefined
  const isQuotaExceeded = error instanceof ApiError && error.isQuotaExceeded
  const retryAfterSecs =
    error instanceof ApiError ? error.retryAfterSecs : undefined
  const showRetry =
    Boolean(onRetry) &&
    !(error instanceof ApiError && (!error.isRetryable || error.isQuotaExceeded))

  const copyRequestId = async () => {
    if (!requestId || !navigator.clipboard?.writeText) return
    try {
      await navigator.clipboard.writeText(requestId)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 2000)
    } catch {
      setCopied(false)
    }
  }

  return (
    <div
      role="alert"
      className="rounded-lg border border-red-200 bg-red-50 p-4 text-red-900"
    >
      <p className="text-sm font-medium">{error.message}</p>
      {isQuotaExceeded ? (
        <p className="mt-1 text-xs text-red-800">
          Your workspace has reached its plan quota limit.
        </p>
      ) : retryAfterSecs !== undefined ? (
        <p className="mt-1 text-xs text-red-800">
          Please wait about {retryAfterSecs} seconds before retrying.
        </p>
      ) : null}
      {requestId ? (
        <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-red-800">
          <span>
            Request ID: <code className="font-mono">{requestId}</code>
          </span>
          <button
            type="button"
            onClick={() => void copyRequestId()}
            className="rounded border border-red-300 bg-white px-2 py-0.5 text-xs font-medium text-red-800 hover:bg-red-100"
          >
            {copied ? 'Copied' : 'Copy ID'}
          </button>
        </div>
      ) : null}
      {showRetry && onRetry ? (
        <button
          type="button"
          onClick={onRetry}
          className="mt-3 rounded-md border border-red-300 bg-white px-3 py-1.5 text-sm font-medium text-red-900 hover:bg-red-100"
        >
          Retry
        </button>
      ) : null}
    </div>
  )
}
