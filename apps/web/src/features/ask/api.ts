import { apiRequest } from '../../lib/api/client'
import type { RagAnswerResponse, RagAskRequest } from '../../lib/api/types'

export function askRag(
  tenantId: string,
  body: RagAskRequest,
  signal?: AbortSignal,
): Promise<RagAnswerResponse> {
  return apiRequest<RagAnswerResponse>(
    `/tenants/${encodeURIComponent(tenantId)}/rag/ask`,
    {
      method: 'POST',
      body,
      signal,
    },
  )
}
