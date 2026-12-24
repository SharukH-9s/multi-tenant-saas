import { useMemo, useState, type FormEvent } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useParams } from 'react-router-dom'
import { AccessRestricted } from '../../components/AccessRestricted'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import { formatDateTime, formatNumber, formatUsd } from '../../lib/format'
import { canViewUsage } from '../../lib/permissions'
import { validateDateRange } from '../../lib/validation'
import { useAuth } from '../auth/AuthContext'
import { getUsage, usageKey, type UsageParams } from './api'

type RangePreset = '7d' | '30d' | '90d' | 'custom'

function computePresetRange(days: number): UsageParams {
  const now = new Date()
  const from = new Date(now.getTime() - days * 24 * 60 * 60 * 1000)
  return {
    from: from.toISOString(),
    to: now.toISOString(),
  }
}

export function UsagePage() {
  const { tenantId } = useParams()
  const { user } = useAuth()
  const [preset, setPreset] = useState<RangePreset>('30d')
  const [appliedParams, setAppliedParams] = useState<UsageParams>({})
  const [customFrom, setCustomFrom] = useState('')
  const [customTo, setCustomTo] = useState('')
  const [rangeError, setRangeError] = useState<string | null>(null)

  const membership =
    tenantId && user
      ? user.memberships.find((item) => item.tenant_id === tenantId)
      : undefined
  const allowed = membership ? canViewUsage(membership.role) : false

  const usageQuery = useQuery({
    queryKey: usageKey(tenantId ?? '', appliedParams),
    queryFn: () => getUsage(tenantId ?? '', appliedParams),
    enabled: Boolean(tenantId) && allowed,
  })

  const selectPreset = (next: Exclude<RangePreset, 'custom'>) => {
    setPreset(next)
    setRangeError(null)
    if (next === '30d') {
      // Backend defaults to trailing 30 days when from/to are omitted
      setAppliedParams({})
    } else if (next === '7d') {
      setAppliedParams(computePresetRange(7))
    } else {
      setAppliedParams(computePresetRange(90))
    }
  }

  const applyCustomRange = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    const fromIso = customFrom ? `${customFrom}T00:00:00Z` : undefined
    const toIso = customTo ? `${customTo}T23:59:59Z` : undefined
    const validationError = validateDateRange(fromIso, toIso)
    if (validationError) {
      setRangeError(validationError)
      return
    }
    setRangeError(null)
    setPreset('custom')
    setAppliedParams({ from: fromIso, to: toIso })
  }

  const totalTokens = useMemo(() => {
    if (!usageQuery.data) return 0
    return (
      usageQuery.data.total_input_tokens +
      usageQuery.data.total_output_tokens +
      usageQuery.data.total_embedding_tokens
    )
  }, [usageQuery.data])

  if (!tenantId || !user || !membership) return null

  if (!allowed) {
    return (
      <AccessRestricted
        tenantId={tenantId}
        description="Viewers do not have permission to view AI usage metrics."
      />
    )
  }

  const data = usageQuery.data

  return (
    <div className="space-y-6">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h1 className="text-2xl font-bold text-slate-900">AI Usage</h1>
          <p className="mt-1 text-sm text-slate-600">
            Token consumption and estimated telemetry cost across RAG and
            ingestion operations.
          </p>
        </div>
        {data ? (
          <span className="self-start rounded-full bg-blue-50 px-3 py-1 text-xs font-medium text-blue-800">
            {data.scope === 'tenant'
              ? 'Scope: Workspace-wide'
              : 'Scope: Your usage only'}
          </span>
        ) : null}
      </div>

      <section className="rounded-lg border border-slate-200 bg-white p-5 space-y-4">
        <div className="flex flex-wrap gap-2" aria-label="Usage date presets">
          {(
            [
              { id: '7d', label: 'Last 7 days' },
              { id: '30d', label: 'Last 30 days' },
              { id: '90d', label: 'Last 90 days' },
            ] as const
          ).map((item) => (
            <button
              key={item.id}
              type="button"
              aria-pressed={preset === item.id}
              onClick={() => selectPreset(item.id)}
              className={`rounded-full px-3 py-1.5 text-sm font-medium ${
                preset === item.id
                  ? 'bg-slate-900 text-white'
                  : 'border border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
              }`}
            >
              {item.label}
            </button>
          ))}
        </div>

        <form
          className="flex flex-wrap items-end gap-3"
          onSubmit={applyCustomRange}
          noValidate
        >
          <div>
            <label
              htmlFor="usage-from"
              className="block text-xs font-medium text-slate-700"
            >
              From (UTC date)
            </label>
            <input
              id="usage-from"
              type="date"
              value={customFrom}
              onChange={(event) => setCustomFrom(event.target.value)}
              className="mt-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
            />
          </div>
          <div>
            <label
              htmlFor="usage-to"
              className="block text-xs font-medium text-slate-700"
            >
              To (UTC date)
            </label>
            <input
              id="usage-to"
              type="date"
              value={customTo}
              onChange={(event) => setCustomTo(event.target.value)}
              className="mt-1 rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
            />
          </div>
          <button
            type="submit"
            className="rounded-md bg-blue-700 px-3 py-2 text-sm font-medium text-white hover:bg-blue-800"
          >
            Apply range
          </button>
        </form>

        {rangeError ? (
          <p role="alert" className="text-sm text-red-700">
            {rangeError}
          </p>
        ) : null}
      </section>

      {usageQuery.isLoading ? (
        <p role="status" className="text-sm text-slate-600">
          Loading usage summary…
        </p>
      ) : usageQuery.isError ? (
        <ErrorBanner
          error={usageQuery.error}
          onRetry={() => void usageQuery.refetch()}
        />
      ) : data ? (
        <>
          <p className="text-xs text-slate-600">
            Window: {formatDateTime(data.from)} — {formatDateTime(data.to)}
          </p>

          <section
            aria-label="Usage totals"
            className="grid gap-4 sm:grid-cols-2 lg:grid-cols-5"
          >
            <div className="rounded-lg border border-slate-200 bg-white p-4">
              <p className="text-xs font-medium text-slate-500">Requests</p>
              <p className="mt-1 text-2xl font-bold text-slate-900">
                {formatNumber(data.total_requests)}
              </p>
            </div>
            <div className="rounded-lg border border-slate-200 bg-white p-4">
              <p className="text-xs font-medium text-slate-500">Input tokens</p>
              <p className="mt-1 text-2xl font-bold text-slate-900">
                {formatNumber(data.total_input_tokens)}
              </p>
            </div>
            <div className="rounded-lg border border-slate-200 bg-white p-4">
              <p className="text-xs font-medium text-slate-500">
                Output tokens
              </p>
              <p className="mt-1 text-2xl font-bold text-slate-900">
                {formatNumber(data.total_output_tokens)}
              </p>
            </div>
            <div className="rounded-lg border border-slate-200 bg-white p-4">
              <p className="text-xs font-medium text-slate-500">
                Embedding tokens
              </p>
              <p className="mt-1 text-2xl font-bold text-slate-900">
                {formatNumber(data.total_embedding_tokens)}
              </p>
            </div>
            <div className="rounded-lg border border-slate-200 bg-white p-4">
              <p className="text-xs font-medium text-slate-500">
                Estimated cost
              </p>
              <p className="mt-1 text-2xl font-bold text-slate-900">
                {formatUsd(data.total_estimated_cost_usd)}
              </p>
              <p className="mt-1 text-[11px] text-slate-500">
                Telemetry estimate · {formatNumber(totalTokens)} total tokens
              </p>
            </div>
          </section>

          <section className="space-y-3">
            <h2 className="text-lg font-semibold text-slate-900">
              Breakdown by model and outcome
            </h2>
            {data.by_model.length === 0 ? (
              <EmptyState
                title="No usage recorded"
                description="No AI operations occurred during this time window."
              />
            ) : (
              <div className="overflow-x-auto rounded-lg border border-slate-200 bg-white">
                <table className="min-w-full divide-y divide-slate-200 text-left text-sm">
                  <thead className="bg-slate-50 text-xs font-semibold text-slate-700">
                    <tr>
                      <th className="px-4 py-3">Provider</th>
                      <th className="px-4 py-3">Model</th>
                      <th className="px-4 py-3">Outcome</th>
                      <th className="px-4 py-3 text-right">Requests</th>
                      <th className="px-4 py-3 text-right">Input</th>
                      <th className="px-4 py-3 text-right">Output</th>
                      <th className="px-4 py-3 text-right">Embedding</th>
                      <th className="px-4 py-3 text-right">Est. Cost</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-slate-200 text-slate-900">
                    {data.by_model.map((row) => (
                      <tr
                        key={`${row.provider}-${row.model}-${row.outcome}`}
                        className="hover:bg-slate-50"
                      >
                        <td className="px-4 py-3 font-medium">
                          {row.provider}
                        </td>
                        <td className="px-4 py-3 font-mono text-xs">
                          {row.model}
                        </td>
                        <td className="px-4 py-3">
                          <span className="inline-flex rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-700">
                            {row.outcome}
                          </span>
                        </td>
                        <td className="px-4 py-3 text-right">
                          {formatNumber(row.requests)}
                        </td>
                        <td className="px-4 py-3 text-right">
                          {formatNumber(row.input_tokens)}
                        </td>
                        <td className="px-4 py-3 text-right">
                          {formatNumber(row.output_tokens)}
                        </td>
                        <td className="px-4 py-3 text-right">
                          {formatNumber(row.embedding_tokens)}
                        </td>
                        <td className="px-4 py-3 text-right font-mono text-xs">
                          {formatUsd(row.estimated_cost_usd)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </section>
        </>
      ) : null}
    </div>
  )
}
