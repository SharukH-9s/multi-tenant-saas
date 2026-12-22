import { useEffect, useMemo, useRef, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { useParams, useSearchParams } from 'react-router-dom'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import type { DocumentStatus } from '../../lib/api/types'
import { useAuth } from '../auth/AuthContext'
import { DocumentRow } from './DocumentRow'
import { DocumentUploadCard } from './DocumentUploadCard'
import { listDocuments, pageKey, type DocumentCursor } from './api'
import { useDocumentPolling } from './useDocumentPolling'

const FILTERS: Array<{ label: string; value?: DocumentStatus }> = [
  { label: 'All' },
  { label: 'Pending', value: 'pending' },
  { label: 'Processing', value: 'processing' },
  { label: 'Retry scheduled', value: 'retry_scheduled' },
  { label: 'Ready', value: 'ready' },
  { label: 'Failed', value: 'failed' },
]

export function DocumentsPage() {
  const { tenantId } = useParams()
  const [searchParams] = useSearchParams()
  const { user } = useAuth()
  const [status, setStatus] = useState<DocumentStatus | undefined>()
  const uploadFocusRef = useRef<HTMLInputElement>(null)
  const highlightedId = searchParams.get('highlight')

  const query = useInfiniteQuery({
    queryKey: [...pageKey(tenantId ?? '', status)],
    queryFn: ({ pageParam }) =>
      listDocuments({
        tenantId: tenantId ?? '',
        status,
        cursor: pageParam as DocumentCursor | undefined,
      }),
    initialPageParam: undefined as DocumentCursor | undefined,
    getNextPageParam: (lastPage) => lastPage.nextCursor ?? undefined,
    enabled: Boolean(tenantId),
  })

  const documents = useMemo(
    () => query.data?.pages.flatMap((page) => page.documents) ?? [],
    [query.data],
  )

  useDocumentPolling(tenantId ?? '', documents)

  useEffect(() => {
    if (!highlightedId) return
    const element = document.getElementById(`document-${highlightedId}`)
    element?.scrollIntoView({ block: 'center' })
  }, [highlightedId, documents])

  if (!tenantId || !user) return null
  const membership = user.memberships.find(
    (item) => item.tenant_id === tenantId,
  )
  if (!membership) return null

  const canUpload = membership.role !== 'viewer'

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Documents</h1>
        <p className="mt-1 text-sm text-slate-600">
          Upload and manage documents for this workspace.
        </p>
      </div>

      <DocumentUploadCard
        tenantId={tenantId}
        role={membership.role}
        fileInputRef={uploadFocusRef}
      />

      <section>
        <div
          className="flex flex-wrap gap-2"
          aria-label="Document status filter"
        >
          {FILTERS.map((filter) => (
            <button
              key={filter.label}
              type="button"
              aria-pressed={status === filter.value}
              onClick={() => setStatus(filter.value)}
              className={`rounded-full px-3 py-1.5 text-sm font-medium ${
                status === filter.value
                  ? 'bg-slate-900 text-white'
                  : 'border border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
              }`}
            >
              {filter.label}
            </button>
          ))}
        </div>

        {query.isLoading ? (
          <p role="status" className="mt-5 text-sm text-slate-600">
            Loading documents…
          </p>
        ) : query.isError ? (
          <div className="mt-5">
            <ErrorBanner
              error={query.error}
              onRetry={() => void query.refetch()}
            />
          </div>
        ) : documents.length === 0 ? (
          <div className="mt-5 space-y-3">
            <EmptyState
              title="No documents"
              description={
                canUpload
                  ? 'Upload the first document to start indexing.'
                  : 'This workspace does not have documents yet.'
              }
            />
            {canUpload ? (
              <div className="text-center">
                <button
                  type="button"
                  onClick={() => uploadFocusRef.current?.focus()}
                  className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800"
                >
                  Upload your first document
                </button>
              </div>
            ) : null}
          </div>
        ) : (
          <div className="mt-5 space-y-3">
            {documents.map((document) => (
              <DocumentRow
                key={document.id}
                tenantId={tenantId}
                document={document}
                role={membership.role}
                userId={user.id}
                highlighted={highlightedId === document.id}
              />
            ))}
          </div>
        )}

        {query.hasNextPage ? (
          <button
            type="button"
            disabled={query.isFetchingNextPage}
            onClick={() => void query.fetchNextPage()}
            className="mt-5 rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
          >
            {query.isFetchingNextPage ? 'Loading…' : 'Load more'}
          </button>
        ) : null}
      </section>
    </div>
  )
}
