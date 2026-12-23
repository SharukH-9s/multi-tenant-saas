import { useState } from 'react'
import { Link, useNavigate, useParams } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ConfirmDialog } from '../../components/ConfirmDialog'
import { ErrorBanner } from '../../components/ErrorBanner'
import { StatusBadge } from '../../components/StatusBadge'
import { ApiError } from '../../lib/api/errors'
import {
  formatBytes,
  formatDateTime,
  formatFailureCode,
} from '../../lib/format'
import { useAuth } from '../auth/AuthContext'
import {
  deleteDocument,
  documentDetailKey,
  getDocument,
  retryDocument,
} from './api'
import { canManageDocument } from './documentPermissions'

export function DocumentDetailPage() {
  const { tenantId, documentId } = useParams()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const { user } = useAuth()

  const [confirmOpen, setConfirmOpen] = useState(false)
  const [acting, setActing] = useState(false)
  const [actionError, setActionError] = useState<Error | null>(null)
  const [copiedHash, setCopiedHash] = useState(false)

  const docQuery = useQuery({
    queryKey: documentDetailKey(tenantId ?? '', documentId ?? ''),
    queryFn: () => getDocument(tenantId ?? '', documentId ?? ''),
    enabled: Boolean(tenantId && documentId),
  })

  if (!tenantId || !documentId || !user) return null
  const membership = user.memberships.find(
    (item) => item.tenant_id === tenantId,
  )
  if (!membership) return null

  const doc = docQuery.data
  const canManage = doc
    ? canManageDocument(membership.role, user.id, doc)
    : false

  const refreshCaches = () =>
    queryClient.invalidateQueries({
      queryKey: ['tenant', tenantId, 'documents'],
    })

  const handleRetry = async () => {
    setActing(true)
    setActionError(null)
    try {
      await retryDocument(tenantId, documentId)
      await refreshCaches()
    } catch (caught) {
      if (
        caught instanceof ApiError &&
        ['DOCUMENT_NOT_RETRYABLE', 'INGESTION_ALREADY_ACTIVE'].includes(
          caught.code,
        )
      ) {
        await refreshCaches()
      } else {
        setActionError(
          caught instanceof Error ? caught : new Error('Retry failed'),
        )
      }
    } finally {
      setActing(false)
    }
  }

  const handleDelete = async () => {
    setActing(true)
    setActionError(null)
    try {
      await deleteDocument(tenantId, documentId)
      setConfirmOpen(false)
      await refreshCaches()
      navigate(`/t/${tenantId}/documents`, { replace: true })
    } catch (caught) {
      setConfirmOpen(false)
      setActionError(
        caught instanceof Error ? caught : new Error('Delete failed'),
      )
    } finally {
      setActing(false)
    }
  }

  const copyHash = async (hash: string) => {
    if (!navigator.clipboard?.writeText) return
    try {
      await navigator.clipboard.writeText(hash)
      setCopiedHash(true)
      window.setTimeout(() => setCopiedHash(false), 2000)
    } catch {
      setCopiedHash(false)
    }
  }

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Link
          to={`/t/${tenantId}/documents`}
          className="text-sm font-medium text-blue-700 hover:underline"
        >
          ← Back to Documents
        </Link>
        <div className="flex gap-2">
          <Link
            to={`/t/${tenantId}/search`}
            className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
          >
            Search workspace
          </Link>
          <Link
            to={`/t/${tenantId}/ask`}
            className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50"
          >
            Ask workspace
          </Link>
        </div>
      </div>

      {docQuery.isLoading ? (
        <p role="status" className="text-sm text-slate-600">
          Loading document details…
        </p>
      ) : docQuery.isError ? (
        <ErrorBanner
          error={docQuery.error}
          onRetry={() => void docQuery.refetch()}
        />
      ) : doc ? (
        <article className="space-y-6 rounded-lg border border-slate-200 bg-white p-6">
          {actionError ? <ErrorBanner error={actionError} /> : null}

          <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
            <div className="min-w-0">
              <h1 className="text-2xl font-bold text-slate-900">{doc.title}</h1>
              <p className="mt-1 text-sm text-slate-600 break-all">
                {doc.original_filename}
              </p>
            </div>
            <StatusBadge status={doc.status} />
          </div>

          {['failed', 'retry_scheduled'].includes(doc.status) ? (
            <div
              role="status"
              className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
            >
              <p className="font-medium">
                {formatFailureCode(doc.failure_code)}
              </p>
              {doc.failure_code ? (
                <p className="mt-1 font-mono text-xs">{doc.failure_code}</p>
              ) : null}
            </div>
          ) : null}

          <dl className="grid gap-4 text-sm sm:grid-cols-2 lg:grid-cols-3">
            <div>
              <dt className="text-slate-500">Document ID</dt>
              <dd className="mt-1 font-mono text-xs text-slate-900 break-all">
                {doc.id}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">MIME type</dt>
              <dd className="mt-1 font-medium text-slate-900">
                {doc.mime_type}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Size</dt>
              <dd className="mt-1 font-medium text-slate-900">
                {formatBytes(doc.size_bytes)}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Indexed chunks</dt>
              <dd className="mt-1 font-medium text-slate-900">
                {doc.chunk_count}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Uploaded by</dt>
              <dd className="mt-1 font-mono text-xs text-slate-900 break-all">
                {doc.uploaded_by ?? 'System / unavailable'}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Created</dt>
              <dd className="mt-1 text-slate-900">
                {formatDateTime(doc.created_at)}
              </dd>
            </div>
            <div>
              <dt className="text-slate-500">Last updated</dt>
              <dd className="mt-1 text-slate-900">
                {formatDateTime(doc.updated_at)}
              </dd>
            </div>
            <div className="sm:col-span-2">
              <dt className="text-slate-500">Content hash (SHA-256)</dt>
              <dd className="mt-1 flex flex-wrap items-center gap-2">
                <code className="font-mono text-xs text-slate-900 break-all">
                  {doc.content_hash}
                </code>
                <button
                  type="button"
                  onClick={() => void copyHash(doc.content_hash)}
                  className="rounded border border-slate-300 bg-white px-2 py-0.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                >
                  {copiedHash ? 'Copied' : 'Copy hash'}
                </button>
              </dd>
            </div>
          </dl>

          {canManage ? (
            <div className="flex flex-wrap gap-2 border-t border-slate-200 pt-4">
              {doc.status === 'failed' ? (
                <button
                  type="button"
                  disabled={acting}
                  onClick={() => void handleRetry()}
                  className="rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
                >
                  {acting ? 'Retrying…' : 'Retry ingestion'}
                </button>
              ) : null}
              <button
                type="button"
                disabled={acting}
                onClick={() => setConfirmOpen(true)}
                className="rounded-md border border-red-200 bg-white px-3 py-2 text-sm font-medium text-red-700 hover:bg-red-50 disabled:opacity-60"
              >
                Delete document
              </button>
            </div>
          ) : null}

          <ConfirmDialog
            open={confirmOpen}
            title="Delete document?"
            description="This removes the document and its indexed data."
            confirmLabel="Delete"
            onConfirm={() => void handleDelete()}
            onCancel={() => setConfirmOpen(false)}
          />
        </article>
      ) : null}
    </div>
  )
}
