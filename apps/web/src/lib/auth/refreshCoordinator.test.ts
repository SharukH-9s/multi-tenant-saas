import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { refreshCoordinator } from './refreshCoordinator'
import { tokenStore } from './tokenStore'

describe('refreshCoordinator', () => {
  beforeEach(() => {
    tokenStore.clear()
  })

  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
    if ('locks' in navigator) {
      delete (navigator as unknown as { locks?: unknown }).locks
    }
    tokenStore.clear()
  })

  it('coalesces concurrent refresh calls into one HTTP request', async () => {
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          access_token: 'fresh-token',
          token_type: 'Bearer',
          expires_in: 900,
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    const first = refreshCoordinator.refresh()
    const second = refreshCoordinator.refresh()

    await expect(Promise.all([first, second])).resolves.toEqual([
      'fresh-token',
      'fresh-token',
    ])
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('still calls /auth/refresh on early 401 when token did not change while waiting for lock', async () => {
    tokenStore.set('revoked-but-unexpired', 900)
    Object.defineProperty(navigator, 'locks', {
      configurable: true,
      value: {
        request: async (_name: string, fn: () => Promise<string | null>) =>
          fn(),
      },
    })
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          access_token: 'replacement-token',
          token_type: 'Bearer',
          expires_in: 900,
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      ),
    )

    const result = await refreshCoordinator.refresh()
    expect(result).toBe('replacement-token')
    expect(fetchMock).toHaveBeenCalledTimes(1)
  })

  it('skips HTTP refresh if another tab updated tokenStore while waiting for the lock', async () => {
    tokenStore.set('old-token', 900)
    Object.defineProperty(navigator, 'locks', {
      configurable: true,
      value: {
        request: async (_name: string, fn: () => Promise<string | null>) => {
          // Simulate TOKEN_UPDATED arriving from another tab before lock acquired
          tokenStore.set('token-from-other-tab', 900)
          return fn()
        },
      },
    })
    const fetchMock = vi.spyOn(globalThis, 'fetch')

    const result = await refreshCoordinator.refresh()
    expect(result).toBe('token-from-other-tab')
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('notifies onSessionExpired when notifyOnFailure is true and refresh fails', async () => {
    const onSessionExpired = vi.fn()
    const unsubscribe = refreshCoordinator.subscribe({ onSessionExpired })
    vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response('', { status: 401 }),
    )

    const result = await refreshCoordinator.refresh({ notifyOnFailure: true })
    unsubscribe()

    expect(result).toBeNull()
    expect(onSessionExpired).toHaveBeenCalledTimes(1)
  })

  it('broadcast logout clears the in-memory token', () => {
    tokenStore.set('stale-token', 900)

    refreshCoordinator.broadcastLogout()

    expect(tokenStore.get()).toBeNull()
  })
})
