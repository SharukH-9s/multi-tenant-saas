import { apiRequest } from '../../lib/api/client'
import type {
  CreateTenantRequest,
  InvitationResponse,
  TenantResponse,
} from '../../lib/api/types'

export function createTenant(
  body: CreateTenantRequest,
): Promise<TenantResponse> {
  return apiRequest<TenantResponse>('/tenants', {
    method: 'POST',
    body,
  })
}

export function listPendingInvitations(): Promise<InvitationResponse[]> {
  return apiRequest<InvitationResponse[]>('/invitations')
}

export function acceptInvitation(tenantId: string): Promise<void> {
  return apiRequest<void>(`/invitations/${tenantId}/accept`, {
    method: 'POST',
  })
}
