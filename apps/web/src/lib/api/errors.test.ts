import { describe, expect, it } from 'vitest'
import { parseApiError } from './errors'

describe('parseApiError', () => {
  it('parses a JSON error envelope', () => {
    const error = parseApiError(
      422,
      JSON.stringify({
        error: {
          code: 'VALIDATION_ERROR',
          message: 'Invalid title.',
          request_id: 'req-1',
        },
      }),
      new Headers(),
    )

    expect(error.status).toBe(422)
    expect(error.code).toBe('VALIDATION_ERROR')
    expect(error.message).toBe('Invalid title.')
    expect(error.requestId).toBe('req-1')
  })

  it('uses a safe fallback for HTML proxy responses', () => {
    const error = parseApiError(502, '<html>Bad Gateway</html>', new Headers())
    expect(error.code).toBe('REQUEST_FAILED')
    expect(error.message).toBe('The server is temporarily unavailable.')
  })

  it('distinguishes retryable 429 from quota exceeded', () => {
    const retryable = parseApiError(
      429,
      JSON.stringify({
        error: { code: 'RATE_LIMITED', message: 'Slow down.' },
      }),
      new Headers({ 'Retry-After': '30' }),
    )
    const quota = parseApiError(
      429,
      JSON.stringify({
        error: { code: 'QUOTA_EXCEEDED', message: 'Plan limit reached.' },
      }),
      new Headers(),
    )

    expect(retryable.retryAfterSecs).toBe(30)
    expect(retryable.isRetryable).toBe(true)
    expect(quota.isQuotaExceeded).toBe(true)
    expect(quota.isRetryable).toBe(false)
  })
})
