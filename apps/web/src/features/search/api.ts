import { apiRequest } from '../../lib/api/client'
import type { SearchRequest, SearchResponse } from '../../lib/api/types'

export function searchDocuments(
  tenantId: string,
  body: SearchRequest,
): Promise<SearchResponse> {
  return apiRequest<SearchResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/search`,
    {
      method: 'POST',
      body,
    },
  )
}
