import { apiRequest } from '../../lib/api/client'
import type {
  ConversationCursor,
  ConversationDetailResponse,
  ConversationListResponse,
  ConversationSummary,
  CreateConversationRequest,
  RenameConversationRequest,
} from '../../lib/api/types'

export const conversationsListKey = (tenantId: string) =>
  ['tenant', tenantId, 'conversations', 'list'] as const

export const conversationDetailKey = (
  tenantId: string,
  conversationId: string,
) => ['tenant', tenantId, 'conversations', 'detail', conversationId] as const

export function listConversations(
  tenantId: string,
  options?: { cursor?: ConversationCursor; limit?: number },
): Promise<ConversationListResponse> {
  const params = new URLSearchParams()
  params.set('limit', String(options?.limit ?? 20))
  if (options?.cursor) {
    params.set('after_updated_at', options.cursor.after_updated_at)
    params.set('after_id', options.cursor.after_id)
  }
  return apiRequest<ConversationListResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/conversations?${params.toString()}`,
  )
}

export function createConversation(
  tenantId: string,
  body: CreateConversationRequest = {},
): Promise<ConversationSummary> {
  return apiRequest<ConversationSummary>(
    `/tenants/${encodeURIComponent(tenantId)}/conversations`,
    {
      method: 'POST',
      body,
    },
  )
}

export function getConversation(
  tenantId: string,
  conversationId: string,
): Promise<ConversationDetailResponse> {
  return apiRequest<ConversationDetailResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/conversations/${encodeURIComponent(conversationId)}`,
  )
}

export function renameConversation(
  tenantId: string,
  conversationId: string,
  body: RenameConversationRequest,
): Promise<ConversationSummary> {
  return apiRequest<ConversationSummary>(
    `/tenants/${encodeURIComponent(tenantId)}/conversations/${encodeURIComponent(conversationId)}`,
    {
      method: 'PATCH',
      body,
    },
  )
}

export function deleteConversation(
  tenantId: string,
  conversationId: string,
): Promise<void> {
  return apiRequest<void>(
    `/tenants/${encodeURIComponent(tenantId)}/conversations/${encodeURIComponent(conversationId)}`,
    {
      method: 'DELETE',
    },
  )
}

export function deriveTitleFromQuestion(question: string): string {
  const cleaned = question.trim().replace(/\s+/g, ' ')
  if (!cleaned) return 'New chat'
  if (cleaned.length <= 80) return cleaned
  return `${cleaned.slice(0, 79).trimEnd()}…`
}
