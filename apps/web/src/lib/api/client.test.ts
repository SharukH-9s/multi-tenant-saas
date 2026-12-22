import { afterEach, describe, expect, it, vi } from 'vitest'
import { apiRequest } from './client'
import { tokenStore } from '../auth/tokenStore'

vi.mock('../auth/refreshCoordinator', () => ({
  refreshCoordinator: {
    refresh: vi.fn(),
  },
}))

import { refreshCoordinator } from '../auth/refreshCoordinator'

describe('apiRequest', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    tokenStore.clear()
  })

  it('injects a bearer token', async () => {
    tokenStore.set('access-token', 900)
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(JSON.stringify({ ok: true }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    )

    await apiRequest('/documents')

    expect(fetchMock.mock.calls[0]?.[1]?.headers).toBeInstanceOf(Headers)
    expect(
      new Headers(fetchMock.mock.calls[0]?.[1]?.headers).get('Authorization'),
    ).toBe('Bearer access-token')
  })

  it('refreshes once and retries a 401 including /auth/me', async () => {
    tokenStore.set('expired', 900)
    vi.mocked(refreshCoordinator.refresh).mockResolvedValue('fresh')
    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValueOnce(new Response('', { status: 401 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ id: 'user-1' }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )

    await apiRequest('/auth/me')

    expect(refreshCoordinator.refresh).toHaveBeenCalledWith({
      notifyOnFailure: true,
    })
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('does not trigger refresh on /auth/login 401', async () => {
    vi.mocked(refreshCoordinator.refresh).mockReset()
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          error: { code: 'UNAUTHORIZED', message: 'Invalid credentials.' },
        }),
        { status: 401, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    await expect(
      apiRequest('/auth/login', {
        method: 'POST',
        body: { email: 'a@b.com', password: 'password1234' },
      }),
    ).rejects.toMatchObject({ status: 401 })
    expect(refreshCoordinator.refresh).not.toHaveBeenCalled()
  })

  it('throws 401 ApiError when refresh fails', async () => {
    tokenStore.set('expired', 900)
    vi.mocked(refreshCoordinator.refresh).mockResolvedValue(null)
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          error: { code: 'UNAUTHORIZED', message: 'Session expired.' },
        }),
        { status: 401, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    await expect(apiRequest('/documents')).rejects.toMatchObject({
      status: 401,
      code: 'UNAUTHORIZED',
    })
  })

  it('passes AbortSignal through fetch', async () => {
    const controller = new AbortController()
    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      .mockResolvedValue(new Response('{}', { status: 200 }))

    await apiRequest('/documents', { signal: controller.signal })

    expect(fetchMock.mock.calls[0]?.[1]?.signal).toBe(controller.signal)
  })
})
