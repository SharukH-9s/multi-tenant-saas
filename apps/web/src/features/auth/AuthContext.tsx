import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from 'react'
import { useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { apiRequest } from '../../lib/api/client'
import { ApiError } from '../../lib/api/errors'
import { refreshCoordinator } from '../../lib/auth/refreshCoordinator'
import { tokenStore } from '../../lib/auth/tokenStore'
import type {
  AccessTokenResponse,
  CredentialsRequest,
  MeResponse,
  RegisteredUser,
} from '../../lib/api/types'

type AuthStatus = 'bootstrapping' | 'authenticated' | 'unauthenticated'
export type RegisterOutcome = 'authenticated' | 'rate_limited'

interface AuthContextValue {
  status: AuthStatus
  user: MeResponse | null
  login: (email: string, password: string) => Promise<void>
  register: (email: string, password: string) => Promise<RegisterOutcome>
  logout: () => Promise<void>
  refreshMe: () => Promise<MeResponse>
  selectTenant: (tenantId: string) => void
}

const AuthContext = createContext<AuthContextValue | null>(null)

export function AuthProvider({ children }: { children: ReactNode }) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const [status, setStatus] = useState<AuthStatus>('bootstrapping')
  const [user, setUser] = useState<MeResponse | null>(null)

  const clearLocalSession = useCallback(() => {
    tokenStore.clear()
    setUser(null)
    setStatus('unauthenticated')
    queryClient.clear()
    navigate('/login', { replace: true })
  }, [navigate, queryClient])

  const loadMe = useCallback(async (): Promise<MeResponse> => {
    const me = await apiRequest<MeResponse>('/auth/me')
    setUser(me)
    setStatus('authenticated')
    return me
  }, [])

  useEffect(() => {
    let active = true
    refreshCoordinator
      .refresh()
      .then(async (accessToken) => {
        if (!active) return
        if (!accessToken) {
          tokenStore.clear()
          setUser(null)
          setStatus('unauthenticated')
          return
        }
        await loadMe()
      })
      .catch(() => {
        if (!active) return
        tokenStore.clear()
        setUser(null)
        setStatus('unauthenticated')
      })
    return () => {
      active = false
    }
  }, [loadMe])

  useEffect(
    () =>
      refreshCoordinator.subscribe({
        onSignedOut: clearLocalSession,
        onSessionExpired: clearLocalSession,
      }),
    [clearLocalSession],
  )

  const login = useCallback(
    async (email: string, password: string) => {
      const response = await apiRequest<AccessTokenResponse>('/auth/login', {
        method: 'POST',
        headers: { 'X-Auth-Mode': 'cookie' },
        credentials: 'same-origin',
        body: { email, password } satisfies CredentialsRequest,
      })
      refreshCoordinator.broadcastLogin(
        response.access_token,
        response.expires_in,
      )
      await loadMe()
    },
    [loadMe],
  )

  const register = useCallback(
    async (email: string, password: string): Promise<RegisterOutcome> => {
      await apiRequest<RegisteredUser>('/auth/register', {
        method: 'POST',
        body: { email, password } satisfies CredentialsRequest,
      })
      try {
        await login(email, password)
        return 'authenticated'
      } catch (error) {
        if (error instanceof ApiError && error.status === 429) {
          navigate('/login', {
            replace: true,
            state: { notice: 'Account created. Please sign in.' },
          })
          return 'rate_limited'
        }
        throw error
      }
    },
    [login, navigate],
  )

  const logout = useCallback(async () => {
    try {
      await apiRequest<void>('/auth/logout', {
        method: 'POST',
        headers: { 'X-Auth-Mode': 'cookie' },
        credentials: 'same-origin',
      })
    } finally {
      refreshCoordinator.broadcastLogout()
      tokenStore.clear()
      setUser(null)
      setStatus('unauthenticated')
      queryClient.clear()
      localStorage.removeItem('last_tenant_id')
      navigate('/login', { replace: true })
    }
  }, [navigate, queryClient])

  const selectTenant = useCallback(
    (tenantId: string) => {
      localStorage.setItem('last_tenant_id', tenantId)
      queryClient.removeQueries({ queryKey: ['tenant'] })
      navigate(`/t/${tenantId}/documents`)
    },
    [navigate, queryClient],
  )

  const value = useMemo<AuthContextValue>(
    () => ({
      status,
      user,
      login,
      register,
      logout,
      refreshMe: loadMe,
      selectTenant,
    }),
    [status, user, login, register, logout, loadMe, selectTenant],
  )

  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>
}

export function useAuth(): AuthContextValue {
  const context = useContext(AuthContext)
  if (!context) throw new Error('useAuth must be used inside AuthProvider')
  return context
}
