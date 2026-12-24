import { apiRequest } from '../../lib/api/client'
import type {
  InviteMemberRequest,
  MemberResponse,
  MembershipResponse,
  UpdateMemberRequest,
} from '../../lib/api/types'

export function membersKey(tenantId: string) {
  return ['tenant', tenantId, 'members'] as const
}

export function listMembers(tenantId: string): Promise<MemberResponse[]> {
  return apiRequest<MemberResponse[]>(
    `/tenants/${encodeURIComponent(tenantId)}/members`,
  )
}

export function inviteMember(
  tenantId: string,
  body: InviteMemberRequest,
): Promise<void> {
  return apiRequest<void>(
    `/tenants/${encodeURIComponent(tenantId)}/invitations`,
    {
      method: 'POST',
      body,
    },
  )
}

export function updateMember(
  tenantId: string,
  userId: string,
  body: UpdateMemberRequest,
): Promise<MembershipResponse> {
  return apiRequest<MembershipResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/members/${encodeURIComponent(userId)}`,
    {
      method: 'PATCH',
      body,
    },
  )
}

export function removeMember(
  tenantId: string,
  userId: string,
): Promise<void> {
  return apiRequest<void>(
    `/tenants/${encodeURIComponent(tenantId)}/members/${encodeURIComponent(userId)}`,
    {
      method: 'DELETE',
    },
  )
}
