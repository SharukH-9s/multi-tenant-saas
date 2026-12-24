import { useMemo, useState, type FormEvent } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { Link, useParams } from 'react-router-dom'
import { AccessRestricted } from '../../components/AccessRestricted'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import type {
  AuditAction,
  AuditCursor,
  AuditResourceType,
} from '../../lib/api/types'
import { formatDateTime } from '../../lib/format'
import { canViewAuditLogs } from '../../lib/permissions'
import { validateDateRange, validateOptionalUuid } from '../../lib/validation'
import { useAuth } from '../auth/AuthContext'
import {
  AUDIT_ACTIONS,
  AUDIT_RESOURCE_TYPES,
  auditLogsKey,
  listAuditLogs,
  type AuditLogFilters,
} from './api'

function formatMetadataValue(value: unknown): string {
  if (typeof value === 'string') return value
  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }
  if (Array.isArray(value)) return value.map(formatMetadataValue).join(', ')
  return JSON.stringify(value)
}

export function AuditLogsPage() {
  const { tenantId } = useParams()
  const { user } = useAuth()

  const [actionInput, setActionInput] = useState('')
  const [resourceTypeInput, setResourceTypeInput] = useState('')
  const [actorInput, setActorInput] = useState('')
  const [fromInput, setFromInput] = useState('')
  const [toInput, setToInput] = useState('')
  const [filterError, setFilterError] = useState<string | null>(null)
  const [appliedFilters, setAppliedFilters] = useState<AuditLogFilters>({})

  const membership =
    tenantId && user
      ? user.memberships.find((item) => item.tenant_id === tenantId)
      : undefined
  const allowed = membership ? canViewAuditLogs(membership.role) : false

  const query = useInfiniteQuery({
    queryKey: [...auditLogsKey(tenantId ?? '', appliedFilters)],
    queryFn: ({ pageParam }) =>
      listAuditLogs({
        tenantId: tenantId ?? '',
        ...appliedFilters,
        cursor: pageParam as AuditCursor | undefined,
      }),
    initialPageParam: undefined as AuditCursor | undefined,
    getNextPageParam: (lastPage) => lastPage.next_cursor ?? undefined,
    enabled: Boolean(tenantId) && allowed,
  })

  const items = useMemo(
    () => query.data?.pages.flatMap((page) => page.items) ?? [],
    [query.data],
  )

  const handleApplyFilters = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const uuidErr = validateOptionalUuid(actorInput)
    if (uuidErr) {
      setFilterError(uuidErr)
      return
    }
    const fromIso = fromInput ? `${fromInput}T00:00:00Z` : undefined
    const toIso = toInput ? `${toInput}T23:59:59Z` : undefined
    const dateErr = validateDateRange(fromIso, toIso)
    if (dateErr) {
      setFilterError(dateErr)
      return
    }

    setFilterError(null)
    setAppliedFilters({
      action: (actionInput || undefined) as AuditAction | undefined,
      resource_type: (resourceTypeInput || undefined) as
        | AuditResourceType
        | undefined,
      actor_user_id: actorInput.trim() || undefined,
      from: fromIso,
      to: toIso,
    })
  }

  const handleResetFilters = () => {
    setActionInput('')
    setResourceTypeInput('')
    setActorInput('')
    setFromInput('')
    setToInput('')
    setFilterError(null)
    setAppliedFilters({})
  }

  if (!tenantId || !user || !membership) return null

  if (!allowed) {
    return (
      <AccessRestricted
        tenantId={tenantId}
        description="Only workspace owners and admins can view audit logs."
      />
    )
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Audit logs</h1>
        <p className="mt-1 text-sm text-slate-600">
          Immutable record of workspace membership, document, settings, and
          quota events.
        </p>
      </div>

      <section className="rounded-lg border border-slate-200 bg-white p-5">
        <form
          className="space-y-4"
          onSubmit={handleApplyFilters}
          noValidate
        >
          {filterError ? (
            <p role="alert" className="text-sm text-red-700">
              {filterError}
            </p>
          ) : null}

          <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-5">
            <div>
              <label
                htmlFor="audit-action"
                className="block text-xs font-medium text-slate-700"
              >
                Action
              </label>
              <select
                id="audit-action"
                value={actionInput}
                onChange={(event) => setActionInput(event.target.value)}
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
              >
                <option value="">All actions</option>
                {AUDIT_ACTIONS.map((action) => (
                  <option key={action} value={action}>
                    {action}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label
                htmlFor="audit-resource-type"
                className="block text-xs font-medium text-slate-700"
              >
                Resource type
              </label>
              <select
                id="audit-resource-type"
                value={resourceTypeInput}
                onChange={(event) => setResourceTypeInput(event.target.value)}
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
              >
                <option value="">All resources</option>
                {AUDIT_RESOURCE_TYPES.map((rt) => (
                  <option key={rt} value={rt}>
                    {rt}
                  </option>
                ))}
              </select>
            </div>

            <div>
              <label
                htmlFor="audit-actor"
                className="block text-xs font-medium text-slate-700"
              >
                Actor user ID
              </label>
              <input
                id="audit-actor"
                value={actorInput}
                onChange={(event) => setActorInput(event.target.value)}
                placeholder="Optional UUID"
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
              />
            </div>

            <div>
              <label
                htmlFor="audit-from"
                className="block text-xs font-medium text-slate-700"
              >
                From (UTC date)
              </label>
              <input
                id="audit-from"
                type="date"
                value={fromInput}
                onChange={(event) => setFromInput(event.target.value)}
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
              />
            </div>

            <div>
              <label
                htmlFor="audit-to"
                className="block text-xs font-medium text-slate-700"
              >
                To (UTC date)
              </label>
              <input
                id="audit-to"
                type="date"
                value={toInput}
                onChange={(event) => setToInput(event.target.value)}
                className="mt-1 w-full rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
              />
            </div>
          </div>

          <div className="flex flex-wrap gap-2">
            <button
              type="submit"
              className="rounded-md bg-blue-700 px-3 py-2 text-sm font-medium text-white hover:bg-blue-800"
            >
              Apply filters
            </button>
            <button
              type="button"
              onClick={handleResetFilters}
              className="rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
            >
              Reset
            </button>
          </div>
        </form>
      </section>

      {query.isLoading ? (
        <p role="status" className="text-sm text-slate-600">
          Loading audit logs…
        </p>
      ) : query.isError ? (
        <ErrorBanner
          error={query.error}
          onRetry={() => void query.refetch()}
        />
      ) : items.length === 0 ? (
        <EmptyState
          title="No audit events"
          description="No audit events matched the selected filters."
        />
      ) : (
        <div className="space-y-3">
          {items.map((item) => {
            const metadataEntries = Object.entries(item.metadata ?? {})
            return (
              <article
                key={item.id}
                className="rounded-lg border border-slate-200 bg-white p-4"
              >
                <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="rounded-md bg-slate-900 px-2 py-0.5 font-mono text-xs font-medium text-white">
                      {item.action}
                    </span>
                    <span className="rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-700">
                      {item.resource_type}
                    </span>
                    {item.resource_id ? (
                      item.resource_type === 'document' ? (
                        <Link
                          to={`/t/${tenantId}/documents/${item.resource_id}`}
                          className="font-mono text-xs text-blue-700 hover:underline break-all"
                        >
                          {item.resource_id}
                        </Link>
                      ) : (
                        <code className="font-mono text-xs text-slate-700 break-all">
                          {item.resource_id}
                        </code>
                      )
                    ) : null}
                  </div>
                  <time
                    dateTime={item.created_at}
                    className="text-xs text-slate-600"
                  >
                    {formatDateTime(item.created_at)}
                  </time>
                </div>

                <dl className="mt-3 grid gap-2 text-xs text-slate-600 sm:grid-cols-3">
                  <div>
                    <dt className="inline font-medium text-slate-700">
                      Actor:{' '}
                    </dt>
                    <dd className="inline font-mono break-all">
                      {item.actor_user_id ?? 'system'}
                    </dd>
                  </div>
                  {item.source_ip ? (
                    <div>
                      <dt className="inline font-medium text-slate-700">
                        Source IP:{' '}
                      </dt>
                      <dd className="inline font-mono">{item.source_ip}</dd>
                    </div>
                  ) : null}
                  {item.request_id ? (
                    <div>
                      <dt className="inline font-medium text-slate-700">
                        Request ID:{' '}
                      </dt>
                      <dd className="inline font-mono break-all">
                        {item.request_id}
                      </dd>
                    </div>
                  ) : null}
                </dl>

                {metadataEntries.length > 0 ? (
                  <div className="mt-3 flex flex-wrap gap-1.5">
                    {metadataEntries.map(([key, value]) => (
                      <span
                        key={key}
                        className="rounded border border-slate-200 bg-slate-50 px-2 py-0.5 text-xs text-slate-700"
                      >
                        <span className="font-medium">{key}:</span>{' '}
                        {formatMetadataValue(value)}
                      </span>
                    ))}
                  </div>
                ) : null}
              </article>
            )
          })}

          {query.hasNextPage ? (
            <button
              type="button"
              disabled={query.isFetchingNextPage}
              onClick={() => void query.fetchNextPage()}
              className="rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
            >
              {query.isFetchingNextPage ? 'Loading…' : 'Load more events'}
            </button>
          ) : null}
        </div>
      )}
    </div>
  )
}
