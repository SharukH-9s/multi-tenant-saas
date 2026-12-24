import type { DocumentStatus } from '../../lib/api/types'
export {
  applyPageLimit,
  deleteDocument,
  getDocument,
  getDocumentStatus,
  listDocuments,
  retryDocument,
  type DocumentCursor,
  type DocumentPage,
  type ListDocumentsParams,
} from '../../lib/api/documents'

export function documentsListPrefix(tenantId: string) {
  return ['tenant', tenantId, 'documents', 'list'] as const
}

export function documentDetailKey(tenantId: string, documentId: string) {
  return ['tenant', tenantId, 'documents', 'detail', documentId] as const
}

export function pageKey(tenantId: string, status?: DocumentStatus) {
  return ['tenant', tenantId, 'documents', 'list', status ?? 'all'] as const
}

export function pickerKey(tenantId: string) {
  return ['tenant', tenantId, 'documents', 'picker'] as const
}
