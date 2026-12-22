import type { DocumentResponse, TenantRole } from '../../lib/api/types'

export function canManageDocument(
  role: TenantRole,
  userId: string,
  document: DocumentResponse,
): boolean {
  if (role === 'owner' || role === 'admin') return true
  if (role !== 'member') return false
  return document.uploaded_by !== null && document.uploaded_by === userId
}
