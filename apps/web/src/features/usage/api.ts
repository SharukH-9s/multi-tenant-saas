import { apiRequest } from '../../lib/api/client'
import type { UsageResponse } from '../../lib/api/types'

export interface UsageParams {
  from?: string
  to?: string
}

export function usageKey(tenantId: string, params: UsageParams) {
  return [
    'tenant',
    tenantId,
    'usage',
    params.from ?? '',
    params.to ?? '',
  ] as const
}

export function getUsage(
  tenantId: string,
  params: UsageParams = {},
): Promise<UsageResponse> {
  const search = new URLSearchParams()
  if (params.from) search.set('from', params.from)
  if (params.to) search.set('to', params.to)
  const qs = search.toString()
  return apiRequest<UsageResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/usage${qs ? `?${qs}` : ''}`,
  )
}
