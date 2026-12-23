import { apiRequest } from './client'
import type {
  DocumentResponse,
  DocumentStatus,
  DocumentStatusResponse,
} from './types'

export interface DocumentCursor {
  after_created_at: string
  after_id: string
}

export interface DocumentPage {
  documents: DocumentResponse[]
  hasMore: boolean
  nextCursor: DocumentCursor | null
}

export interface ListDocumentsParams {
  tenantId: string
  status?: DocumentStatus
  cursor?: DocumentCursor
  pageSize?: number
}

const MAX_API_LIMIT = 100

export function applyPageLimit(
  rows: DocumentResponse[],
  pageSize: number,
): DocumentPage {
  const effectiveSize = Math.min(Math.max(1, pageSize), MAX_API_LIMIT - 1)
  const hasMore = rows.length > effectiveSize
  const documents = rows.slice(0, effectiveSize)
  const last = documents.at(-1)
  return {
    documents,
    hasMore,
    nextCursor:
      hasMore && last
        ? { after_created_at: last.created_at, after_id: last.id }
        : null,
  }
}

export async function listDocuments({
  tenantId,
  status,
  cursor,
  pageSize = 20,
}: ListDocumentsParams): Promise<DocumentPage> {
  const effectiveSize = Math.min(Math.max(1, pageSize), MAX_API_LIMIT - 1)
  const params = new URLSearchParams({
    limit: String(effectiveSize + 1),
  })
  if (status) params.set('status', status)
  if (cursor) {
    params.set('after_created_at', cursor.after_created_at)
    params.set('after_id', cursor.after_id)
  }
  const rows = await apiRequest<DocumentResponse[]>(
    `/tenants/${encodeURIComponent(tenantId)}/documents?${params}`,
  )
  return applyPageLimit(rows, effectiveSize)
}

export function getDocument(
  tenantId: string,
  documentId: string,
): Promise<DocumentResponse> {
  return apiRequest<DocumentResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/documents/${encodeURIComponent(documentId)}`,
  )
}

export function getDocumentStatus(
  tenantId: string,
  documentId: string,
): Promise<DocumentStatusResponse> {
  return apiRequest<DocumentStatusResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/documents/${encodeURIComponent(documentId)}/status`,
  )
}

export function retryDocument(
  tenantId: string,
  documentId: string,
): Promise<DocumentStatusResponse> {
  return apiRequest<DocumentStatusResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/documents/${encodeURIComponent(documentId)}/retry`,
    { method: 'POST' },
  )
}

export function deleteDocument(
  tenantId: string,
  documentId: string,
): Promise<void> {
  return apiRequest<void>(
    `/tenants/${encodeURIComponent(tenantId)}/documents/${encodeURIComponent(documentId)}`,
    { method: 'DELETE' },
  )
}
