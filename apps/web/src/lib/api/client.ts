import { refreshCoordinator } from '../auth/refreshCoordinator'
import { tokenStore } from '../auth/tokenStore'
import { parseApiError } from './errors'

export interface ApiRequestOptions extends Omit<RequestInit, 'body'> {
  body?: unknown
}

const NON_REFRESHABLE_PATHS = new Set([
  '/auth/login',
  '/auth/register',
  '/auth/refresh',
  '/auth/logout',
])

function isRefreshablePath(path: string): boolean {
  const withoutQuery = path.split('?')[0] ?? path
  const normalized = withoutQuery.startsWith('/api/v1')
    ? withoutQuery.slice('/api/v1'.length)
    : withoutQuery
  return !NON_REFRESHABLE_PATHS.has(normalized)
}

export async function apiRequest<T>(
  path: string,
  options: ApiRequestOptions = {},
): Promise<T> {
  return apiRequestOnce<T>(path, options, false)
}

async function apiRequestOnce<T>(
  path: string,
  options: ApiRequestOptions,
  retried: boolean,
): Promise<T> {
  const headers = new Headers(options.headers)
  const accessToken = tokenStore.get()?.accessToken
  if (accessToken) headers.set('Authorization', `Bearer ${accessToken}`)

  let body = options.body as BodyInit | null | undefined
  if (options.body !== undefined && typeof options.body !== 'string') {
    if (!headers.has('Content-Type')) {
      headers.set('Content-Type', 'application/json')
    }
    body = JSON.stringify(options.body)
  }

  const response = await fetch(
    path.startsWith('/api/') ? path : `/api/v1${path}`,
    {
      ...options,
      headers,
      body,
    },
  )

  if (response.status === 401 && !retried && isRefreshablePath(path)) {
    const newToken = await refreshCoordinator.refresh({
      notifyOnFailure: true,
    })
    if (!newToken) throw await responseToApiError(response)
    return apiRequestOnce<T>(path, options, true)
  }

  if (!response.ok) throw await responseToApiError(response)
  if (response.status === 204) return undefined as T

  const text = await response.text()
  return text ? (JSON.parse(text) as T) : (undefined as T)
}

async function responseToApiError(response: Response) {
  const bodyText = await response.text()
  return parseApiError(response.status, bodyText, response.headers)
}
