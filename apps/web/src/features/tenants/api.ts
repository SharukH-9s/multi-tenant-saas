import { apiRequest } from '../../lib/api/client'
import type {
  CreateTenantRequest,
  InvitationResponse,
  PatchTenantRequest,
  TenantDetailResponse,
  TenantResponse,
  UserTenantResponse,
} from '../../lib/api/types'

export interface TenantPage {
  tenants: UserTenantResponse[]
  hasMore: boolean
  nextAfter: string | null
}

const MAX_API_LIMIT = 100

export function tenantsListKey() {
  return ['tenants', 'list'] as const
}

export function tenantDetailKey(tenantId: string) {
  return ['tenant', tenantId, 'detail'] as const
}

export function applyTenantPageLimit(
  rows: UserTenantResponse[],
  pageSize: number,
): TenantPage {
  const effectiveSize = Math.min(Math.max(1, pageSize), MAX_API_LIMIT - 1)
  const hasMore = rows.length > effectiveSize
  const tenants = rows.slice(0, effectiveSize)
  const last = tenants.at(-1)
  return {
    tenants,
    hasMore,
    nextAfter: hasMore && last ? last.tenant_id : null,
  }
}

export async function listTenants({
  after,
  pageSize = 20,
}: {
  after?: string
  pageSize?: number
} = {}): Promise<TenantPage> {
  const effectiveSize = Math.min(Math.max(1, pageSize), MAX_API_LIMIT - 1)
  const params = new URLSearchParams({ limit: String(effectiveSize + 1) })
  if (after) params.set('after', after)
  const rows = await apiRequest<UserTenantResponse[]>(`/tenants?${params}`)
  return applyTenantPageLimit(rows, effectiveSize)
}

export function createTenant(
  body: CreateTenantRequest,
): Promise<TenantResponse> {
  return apiRequest<TenantResponse>('/tenants', {
    method: 'POST',
    body,
  })
}

export function getTenant(tenantId: string): Promise<TenantDetailResponse> {
  return apiRequest<TenantDetailResponse>(
    `/tenants/${encodeURIComponent(tenantId)}`,
  )
}

export function updateTenant(
  tenantId: string,
  body: PatchTenantRequest,
): Promise<TenantResponse> {
  return apiRequest<TenantResponse>(
    `/tenants/${encodeURIComponent(tenantId)}`,
    {
      method: 'PATCH',
      body,
    },
  )
}

export function listPendingInvitations(): Promise<InvitationResponse[]> {
  return apiRequest<InvitationResponse[]>('/invitations')
}

export function acceptInvitation(tenantId: string): Promise<void> {
  return apiRequest<void>(`/invitations/${encodeURIComponent(tenantId)}/accept`, {
    method: 'POST',
  })
}
