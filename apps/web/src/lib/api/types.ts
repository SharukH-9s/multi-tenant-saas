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

export interface UserTenantResponse {
  tenant_id: string
  name: string
  slug: string
  plan: string
  status: 'active' | 'suspended'
  role: TenantRole
}

export interface TenantDetailResponse extends TenantResponse {
  role: TenantRole
}

export interface PatchTenantRequest {
  name?: string
  slug?: string
  status?: 'active' | 'suspended'
}

export type MemberStatus = 'active' | 'invited' | 'suspended'

export interface MemberResponse {
  user_id: string
  email: string
  role: TenantRole
  status: MemberStatus
  joined_at: string
}

export interface UpdateMemberRequest {
  role?: TenantRole
  status?: 'active' | 'suspended'
}

export interface MembershipResponse {
  id: string
  user_id: string
  role: TenantRole
  status: MemberStatus
  updated_at: string
}

export interface InviteMemberRequest {
  email: string
  role: TenantRole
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
  conversation_id?: string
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
  conversation_id?: string
  model: string
  prompt_version: string
  retrieval_mode: 'hybrid' | 'lexical_only'
  sources: SourceCitation[]
}

export interface RagAnswerResponse {
  request_id: string
  conversation_id?: string
  model: string
  prompt_version: string
  retrieval_mode: 'hybrid' | 'lexical_only'
  answer: string
  citations: SourceCitation[]
  usage: RagUsageSummary
  finish_reason: FinishReason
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

export interface ConversationSummary {
  id: string
  title: string
  has_summary: boolean
  summary_up_to_seq: number
  next_seq: number
  created_at: string
  updated_at: string
}

export interface ConversationCursor {
  after_updated_at: string
  after_id: string
}

export interface ConversationListResponse {
  items: ConversationSummary[]
  next_cursor: ConversationCursor | null
}

export interface ConversationMessage {
  id: string
  seq: number
  role: 'user' | 'assistant'
  content: string
  citations: SourceCitation[]
  retrieval_mode: 'hybrid' | 'lexical_only' | null
  model: string | null
  finish_reason: FinishReason | 'cancelled' | null
  usage: RagUsageSummary | null
  created_at: string
}

export interface ConversationDetailResponse {
  conversation: ConversationSummary
  messages: ConversationMessage[]
}

export interface CreateConversationRequest {
  title?: string
}

export interface RenameConversationRequest {
  title: string
}

export type UsageScope = 'tenant' | 'self'

export interface ModelUsageRow {
  provider: string
  model: string
  outcome: string
  requests: number
  input_tokens: number
  output_tokens: number
  embedding_tokens: number
  estimated_cost_usd: number
}

export interface UsageResponse {
  scope: UsageScope
  from: string
  to: string
  total_requests: number
  total_input_tokens: number
  total_output_tokens: number
  total_embedding_tokens: number
  total_estimated_cost_usd: number
  by_model: ModelUsageRow[]
}

export type AuditAction =
  | 'tenant.created'
  | 'tenant.updated'
  | 'member.invited'
  | 'member.joined'
  | 'member.role_changed'
  | 'member.removed'
  | 'document.uploaded'
  | 'document.deleted'
  | 'document.retried'
  | 'quota.exceeded'
  | 'tenant.promoted'
  | 'tenant.promotion_rolled_back'

export type AuditResourceType = 'tenant' | 'membership' | 'document' | 'quota'

export interface AuditLogItem {
  id: string
  tenant_id: string
  actor_user_id: string | null
  action: AuditAction | string
  resource_type: AuditResourceType | string
  resource_id: string | null
  request_id: string | null
  source_ip: string | null
  metadata: Record<string, unknown>
  created_at: string
}

export interface AuditCursor {
  after_created_at: string
  after_id: string
}

export interface AuditLogsResponse {
  items: AuditLogItem[]
  next_cursor: AuditCursor | null
}
