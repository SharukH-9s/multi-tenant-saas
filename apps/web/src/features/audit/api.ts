import { apiRequest } from '../../lib/api/client'
import type {
  AuditAction,
  AuditCursor,
  AuditLogsResponse,
  AuditResourceType,
} from '../../lib/api/types'

export const AUDIT_ACTIONS: readonly AuditAction[] = [
  'tenant.created',
  'tenant.updated',
  'member.invited',
  'member.joined',
  'member.role_changed',
  'member.removed',
  'document.uploaded',
  'document.deleted',
  'document.retried',
  'quota.exceeded',
  'tenant.promoted',
  'tenant.promotion_rolled_back',
]

export const AUDIT_RESOURCE_TYPES: readonly AuditResourceType[] = [
  'tenant',
  'membership',
  'document',
  'quota',
]

export interface AuditLogFilters {
  action?: AuditAction
  resource_type?: AuditResourceType
  actor_user_id?: string
  from?: string
  to?: string
}

export interface ListAuditLogsParams extends AuditLogFilters {
  tenantId: string
  cursor?: AuditCursor
  limit?: number
}

export function auditLogsKey(tenantId: string, filters: AuditLogFilters) {
  return [
    'tenant',
    tenantId,
    'audit',
    filters.action ?? '',
    filters.resource_type ?? '',
    filters.actor_user_id ?? '',
    filters.from ?? '',
    filters.to ?? '',
  ] as const
}

export function listAuditLogs({
  tenantId,
  action,
  resource_type,
  actor_user_id,
  from,
  to,
  cursor,
  limit = 50,
}: ListAuditLogsParams): Promise<AuditLogsResponse> {
  const params = new URLSearchParams({
    limit: String(Math.min(Math.max(1, limit), 100)),
  })
  if (action) params.set('action', action)
  if (resource_type) params.set('resource_type', resource_type)
  if (actor_user_id) params.set('actor_user_id', actor_user_id)
  if (from) params.set('from', from)
  if (to) params.set('to', to)
  if (cursor) {
    params.set('after_created_at', cursor.after_created_at)
    params.set('after_id', cursor.after_id)
  }
  return apiRequest<AuditLogsResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/audit-logs?${params}`,
  )
}
