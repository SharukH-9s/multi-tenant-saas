import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { ConfirmDialog } from '../../components/ConfirmDialog'
import { StatusBadge } from '../../components/StatusBadge'
import { formatBytes, formatFailureCode } from '../../lib/format'
import type { DocumentResponse, TenantRole } from '../../lib/api/types'
import { canManageDocument } from './documentPermissions'
import { deleteDocument, getDocumentStatus, retryDocument } from './api'
import { ApiError } from '../../lib/api/errors'

export function DocumentRow({
  tenantId,
  document,
  role,
  userId,
  highlighted,
}: {
  tenantId: string
  document: DocumentResponse
  role: TenantRole
  userId: string
  highlighted: boolean
}) {
  const queryClient = useQueryClient()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [failureCode, setFailureCode] = useState(document.failure_code)
  const [actionError, setActionError] = useState<Error | null>(null)
  const [acting, setActing] = useState(false)
  const displayedFailureCode =
    document.failure_code !== undefined ? document.failure_code : failureCode

  useEffect(() => {
    if (
      document.failure_code !== undefined ||
      !['failed', 'retry_scheduled'].includes(document.status)
    ) {
      return
    }
    let active = true
    void getDocumentStatus(tenantId, document.id)
      .then((status) => {
        if (active) setFailureCode(status.failure_code)
      })
      .catch(() => undefined)
    return () => {
      active = false
    }
  }, [tenantId, document.id, document.status, document.failure_code])

  const manage = canManageDocument(role, userId, document)

  const refresh = () =>
    queryClient.invalidateQueries({
      queryKey: ['tenant', tenantId, 'documents'],
    })

  const retry = async () => {
    setActing(true)
    setActionError(null)
    try {
      await retryDocument(tenantId, document.id)
      await refresh()
    } catch (caught) {
      if (
        caught instanceof ApiError &&
        ['DOCUMENT_NOT_RETRYABLE', 'INGESTION_ALREADY_ACTIVE'].includes(
          caught.code,
        )
      ) {
        await refresh()
      } else {
        setActionError(
          caught instanceof Error ? caught : new Error('Retry failed'),
        )
      }
    } finally {
      setActing(false)
    }
  }

  const remove = async () => {
    setActing(true)
    setActionError(null)
    try {
      await deleteDocument(tenantId, document.id)
      setConfirmOpen(false)
      await refresh()
    } catch (caught) {
      setActionError(
        caught instanceof Error ? caught : new Error('Delete failed'),
      )
    } finally {
      setActing(false)
    }
  }

  return (
    <article
      id={`document-${document.id}`}
      className={`rounded-lg border bg-white p-4 ${
        highlighted
          ? 'border-blue-500 ring-2 ring-blue-100'
          : 'border-slate-200'
      }`}
    >
      {actionError ? (
        <p role="alert" className="mb-3 text-sm text-red-700">
          {actionError.message}
        </p>
      ) : null}
      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0">
          <h3 className="font-semibold text-slate-900">
            <Link
              to={`/t/${tenantId}/documents/${document.id}`}
              className="hover:text-blue-700 hover:underline"
            >
              {document.title}
            </Link>
          </h3>
          <p className="truncate text-sm text-slate-600">
            {document.original_filename}
          </p>
          {['failed', 'retry_scheduled'].includes(document.status) ? (
            <p className="mt-2 text-sm text-slate-700">
              {formatFailureCode(displayedFailureCode)}
              {displayedFailureCode ? (
                <span className="ml-2 text-xs text-slate-500">
                  {displayedFailureCode}
                </span>
              ) : null}
            </p>
          ) : null}
        </div>
        <StatusBadge status={document.status} />
      </div>
      <dl className="mt-4 grid grid-cols-2 gap-3 text-sm sm:grid-cols-3">
        <div>
          <dt className="text-slate-500">Chunks</dt>
          <dd className="font-medium">{document.chunk_count}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Size</dt>
          <dd className="font-medium">{formatBytes(document.size_bytes)}</dd>
        </div>
        <div>
          <dt className="text-slate-500">Uploaded</dt>
          <dd className="font-medium">
            {new Date(document.created_at).toLocaleDateString()}
          </dd>
        </div>
      </dl>
      {manage ? (
        <div className="mt-4 flex gap-2">
          {document.status === 'failed' ? (
            <button
              type="button"
              disabled={acting}
              onClick={() => void retry()}
              className="rounded-md border border-slate-300 px-3 py-2 text-sm"
            >
              Retry
            </button>
          ) : null}
          <button
            type="button"
            disabled={acting}
            onClick={() => setConfirmOpen(true)}
            className="rounded-md border border-red-200 px-3 py-2 text-sm text-red-700"
          >
            Delete
          </button>
        </div>
      ) : null}
      <ConfirmDialog
        open={confirmOpen}
        title="Delete document?"
        description="This removes the document and its indexed data."
        confirmLabel="Delete"
        onConfirm={() => void remove()}
        onCancel={() => setConfirmOpen(false)}
      />
    </article>
  )
}
