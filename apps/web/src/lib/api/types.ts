export type TenantRole = 'owner' | 'admin' | 'member' | 'viewer'

export interface ErrorEnvelope {
  error: {
    code: string
    message: string
    request_id?: string
  }
}

export interface CredentialsRequest {
  email: string
  password: string
}

export interface RegisteredUser {
  id: string
  email: string
  created_at: string
}

export interface AccessTokenResponse {
  access_token: string
  token_type: 'Bearer'
  expires_in: number
  refresh_token?: string
}

export interface MembershipSummary {
  tenant_id: string
  slug: string
  name: string
  role: TenantRole
}

export interface MeResponse {
  id: string
  email: string
  created_at: string
  memberships: MembershipSummary[]
}

export interface CreateTenantRequest {
  name: string
  slug: string
}

export interface TenantResponse {
  id: string
  name: string
  slug: string
  plan: string
  status: 'active' | 'suspended'
  created_at: string
  updated_at: string
}

export interface InvitationResponse {
  tenant_id: string
  tenant_name: string
  tenant_slug: string
  role: TenantRole
  invited_by: string | null
  created_at: string
}

export type DocumentStatus =
  'pending' | 'processing' | 'retry_scheduled' | 'ready' | 'failed'

export interface DocumentResponse {
  id: string
  title: string
  original_filename: string
  content_hash: string
  mime_type: string
  size_bytes: number
  status: DocumentStatus
  chunk_count: number
  uploaded_by: string | null
  failure_code?: string | null
  created_at: string
  updated_at: string
}

export interface DocumentStatusResponse {
  id: string
  status: DocumentStatus
  chunk_count: number
  failure_code: string | null
  updated_at: string
}

export interface SearchRequest {
  query: string
  limit?: number
  document_ids?: string[]
}

export interface SearchResultItem {
  document_id: string
  chunk_index: number
  chunk_id: string
  document_title: string
  snippet: string
  page_start: number | null
  page_end: number | null
  heading: string | null
  score: number
  vector_rank: number | null
  lexical_rank: number | null
}

export interface SearchResponse {
  mode: 'hybrid' | 'lexical_only'
  results: SearchResultItem[]
}

export interface RagAskRequest {
  question: string
  top_k?: number
  document_ids?: string[]
}

export interface SourceCitation {
  index: number
  source_id: string
  document_id: string
  chunk_index: number
  chunk_id: string
  title: string
  page_start: number | null
  page_end: number | null
  heading: string | null
  heading_path: string[]
  embedding_version: string
}

export interface RagUsageSummary {
  input_tokens: number
  output_tokens: number
  embedding_tokens: number
  estimated_cost_usd: number
}

export interface MessageStartPayload {
  request_id: string
  model: string
  prompt_version: 'rag-v2'
  retrieval_mode: 'hybrid' | 'lexical_only'
  sources: SourceCitation[]
}

export interface TokenPayload {
  text: string
}

export interface StreamErrorPayload {
  code: string
  message: string
  request_id: string
}

export type FinishReason =
  'stop' | 'length' | 'no_context' | 'error' | 'shutdown'

export interface MessageEndPayload {
  finish_reason: FinishReason
}
