import type { ErrorEnvelope } from './types'

export class ApiError extends Error {
  readonly status: number
  readonly code: string
  readonly requestId?: string
  readonly retryAfterSecs?: number
  readonly isQuotaExceeded: boolean
  readonly isRetryable: boolean

  constructor(params: {
    status: number
    code: string
    message: string
    requestId?: string
    retryAfterSecs?: number
  }) {
    super(params.message)
    this.name = 'ApiError'
    this.status = params.status
    this.code = params.code
    this.requestId = params.requestId
    this.retryAfterSecs = params.retryAfterSecs
    this.isQuotaExceeded =
      params.status === 429 && params.retryAfterSecs === undefined
    this.isRetryable =
      params.status === 408 ||
      params.status >= 500 ||
      (params.status === 429 && params.retryAfterSecs !== undefined)
  }
}

export function parseApiError(
  status: number,
  bodyText: string,
  headers: Headers,
): ApiError {
  let envelope: ErrorEnvelope | undefined
  if (bodyText.trim()) {
    try {
      const parsed = JSON.parse(bodyText) as unknown
      if (
        typeof parsed === 'object' &&
        parsed !== null &&
        'error' in parsed &&
        typeof parsed.error === 'object' &&
        parsed.error !== null
      ) {
        const error = parsed.error as Record<string, unknown>
        if (
          typeof error.code === 'string' &&
          typeof error.message === 'string'
        ) {
          envelope = {
            error: {
              code: error.code,
              message: error.message,
              request_id:
                typeof error.request_id === 'string'
                  ? error.request_id
                  : undefined,
            },
          }
        }
      }
    } catch {
      envelope = undefined
    }
  }

  const retryHeader = headers.get('Retry-After')?.trim()
  const retryAfterSecs =
    retryHeader && /^\d+$/.test(retryHeader)
      ? Number.parseInt(retryHeader, 10)
      : undefined

  return new ApiError({
    status,
    code: envelope?.error.code ?? 'REQUEST_FAILED',
    message: envelope?.error.message ?? fallbackMessage(status),
    requestId: envelope?.error.request_id,
    retryAfterSecs,
  })
}

export function fallbackMessage(status: number): string {
  if (status === 413) return 'The uploaded file or request is too large.'
  if (status === 502) return 'The server is temporarily unavailable.'
  if (status === 503) return 'The service is temporarily unavailable.'
  if (status >= 500) return 'The server encountered an unexpected problem.'
  return 'The request could not be completed.'
}
