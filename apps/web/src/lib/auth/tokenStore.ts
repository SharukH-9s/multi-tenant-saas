export interface StoredAccessToken {
  accessToken: string
  expiresAt: number
}

let storedToken: StoredAccessToken | null = null

export const tokenStore = {
  get(): StoredAccessToken | null {
    return storedToken
  },

  set(accessToken: string, expiresInSecs: number): StoredAccessToken {
    storedToken = {
      accessToken,
      expiresAt: Date.now() + expiresInSecs * 1000,
    }
    return storedToken
  },

  setExisting(accessToken: string, expiresAt: number): StoredAccessToken {
    storedToken = { accessToken, expiresAt }
    return storedToken
  },

  clear(): void {
    storedToken = null
  },

  isExpiringSoon(bufferMs = 15_000): boolean {
    return (
      storedToken === null || storedToken.expiresAt <= Date.now() + bufferMs
    )
  },
}
