import { tokenStore } from './tokenStore'
import type { AccessTokenResponse } from '../api/types'

let inFlight: Promise<string | null> | null = null
type AuthBroadcast =
  | { type: 'TOKEN_UPDATED'; accessToken: string; expiresAt: number }
  | { type: 'SIGNED_OUT' }

export interface AuthBroadcastHandlers {
  onTokenUpdated?: (accessToken: string, expiresAt: number) => void
  onSignedOut?: () => void
  onSessionExpired?: () => void
}

export interface RefreshOptions {
  /** Notify subscribers (e.g. AuthContext) if refresh fails after a mid-session 401. */
  notifyOnFailure?: boolean
}

let channel: BroadcastChannel | null = null
const handlers = new Set<AuthBroadcastHandlers>()

function getChannel(): BroadcastChannel | null {
  if (typeof BroadcastChannel === 'undefined') return null
  if (!channel) {
    channel = new BroadcastChannel('portfolio-engine-auth')
    channel.onmessage = (event: MessageEvent<AuthBroadcast>) => {
      const message = event.data
      if (message.type === 'TOKEN_UPDATED') {
        tokenStore.setExisting(message.accessToken, message.expiresAt)
        handlers.forEach((handler) =>
          handler.onTokenUpdated?.(message.accessToken, message.expiresAt),
        )
      }
      if (message.type === 'SIGNED_OUT') {
        tokenStore.clear()
        handlers.forEach((handler) => handler.onSignedOut?.())
      }
    }
  }
  return channel
}

async function performRefresh(): Promise<string | null> {
  try {
    const response = await fetch('/api/v1/auth/refresh', {
      method: 'POST',
      headers: { 'X-Auth-Mode': 'cookie' },
      credentials: 'same-origin',
    })
    if (!response.ok) {
      tokenStore.clear()
      return null
    }
    const payload = (await response.json()) as AccessTokenResponse
    const stored = tokenStore.set(payload.access_token, payload.expires_in)
    getChannel()?.postMessage({
      type: 'TOKEN_UPDATED',
      accessToken: stored.accessToken,
      expiresAt: stored.expiresAt,
    } satisfies AuthBroadcast)
    return stored.accessToken
  } catch {
    tokenStore.clear()
    return null
  }
}

export const refreshCoordinator = {
  async refresh(options: RefreshOptions = {}): Promise<string | null> {
    getChannel()
    const tokenBeforeLock = tokenStore.get()?.accessToken ?? null

    if (!inFlight) {
      inFlight = (async () => {
        if (
          typeof navigator !== 'undefined' &&
          'locks' in navigator &&
          typeof navigator.locks?.request === 'function'
        ) {
          return navigator.locks.request(
            'portfolio-engine-auth-refresh',
            () => {
              const current = tokenStore.get()
              // Skip refresh only if another tab delivered a genuinely newer token while we waited
              if (
                current &&
                current.accessToken !== tokenBeforeLock &&
                !tokenStore.isExpiringSoon()
              ) {
                return current.accessToken
              }
              return performRefresh()
            },
          )
        }
        return performRefresh()
      })().finally(() => {
        inFlight = null
      })
    }

    const token = await inFlight
    if (!token && options.notifyOnFailure) {
      handlers.forEach((handler) => handler.onSessionExpired?.())
    }
    return token
  },

  broadcastLogin(accessToken: string, expiresIn: number): void {
    const stored = tokenStore.set(accessToken, expiresIn)
    getChannel()?.postMessage({
      type: 'TOKEN_UPDATED',
      accessToken: stored.accessToken,
      expiresAt: stored.expiresAt,
    } satisfies AuthBroadcast)
  },

  broadcastLogout(): void {
    tokenStore.clear()
    getChannel()?.postMessage({ type: 'SIGNED_OUT' } satisfies AuthBroadcast)
  },

  subscribe(handler: AuthBroadcastHandlers): () => void {
    getChannel()
    handlers.add(handler)
    return () => {
      handlers.delete(handler)
    }
  },
}
