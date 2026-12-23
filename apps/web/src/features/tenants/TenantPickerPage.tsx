import { useEffect, useMemo, useState } from 'react'
import { useLocation } from 'react-router-dom'
import {
  useInfiniteQuery,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import { useAuth } from '../auth/AuthContext'
import {
  acceptInvitation,
  listPendingInvitations,
  listTenants,
  tenantsListKey,
} from './api'
import { CreateTenantForm } from './CreateTenantForm'

export function TenantPickerPage() {
  const { status, user, selectTenant, refreshMe } = useAuth()
  const location = useLocation()
  const queryClient = useQueryClient()
  const [acceptingId, setAcceptingId] = useState<string | null>(null)
  const [acceptError, setAcceptError] = useState<Error | null>(null)

  const tenantsQuery = useInfiniteQuery({
    queryKey: [...tenantsListKey()],
    queryFn: ({ pageParam }) => listTenants({ after: pageParam }),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (lastPage) => lastPage.nextAfter ?? undefined,
    enabled: status === 'authenticated',
  })

  const invitations = useQuery({
    queryKey: ['invitations'],
    queryFn: listPendingInvitations,
    enabled: status === 'authenticated',
  })

  const tenants = useMemo(
    () => tenantsQuery.data?.pages.flatMap((page) => page.tenants) ?? [],
    [tenantsQuery.data],
  )

  const shouldAutoSelect =
    typeof location.state === 'object' &&
    location.state !== null &&
    'autoSelect' in location.state &&
    Boolean(location.state.autoSelect)

  useEffect(() => {
    if (!shouldAutoSelect || status !== 'authenticated' || !user) return
    const lastTenantId = localStorage.getItem('last_tenant_id')
    if (
      lastTenantId &&
      user.memberships.some(
        (membership) => membership.tenant_id === lastTenantId,
      )
    ) {
      selectTenant(lastTenantId)
      return
    }
    if (user.memberships.length === 1) {
      selectTenant(user.memberships[0]!.tenant_id)
    }
  }, [shouldAutoSelect, status, user, selectTenant])

  const accept = async (tenantId: string) => {
    setAcceptingId(tenantId)
    setAcceptError(null)
    try {
      await acceptInvitation(tenantId)
      await refreshMe()
      await queryClient.invalidateQueries({ queryKey: ['invitations'] })
      await queryClient.invalidateQueries({ queryKey: [...tenantsListKey()] })
      selectTenant(tenantId)
    } catch (caught) {
      setAcceptError(
        caught instanceof Error
          ? caught
          : new Error('Could not accept invitation'),
      )
    } finally {
      setAcceptingId(null)
    }
  }

  if (status !== 'authenticated' || !user) {
    return (
      <EmptyState
        title="Loading workspaces"
        description="Restoring your workspace session…"
      />
    )
  }

  return (
    <div className="space-y-8">
      <section>
        <h1 className="text-2xl font-bold text-slate-900">
          Choose a workspace
        </h1>
        {tenantsQuery.isLoading ? (
          <p role="status" className="mt-4 text-sm text-slate-600">
            Loading workspaces…
          </p>
        ) : tenantsQuery.isError ? (
          <div className="mt-4">
            <ErrorBanner
              error={tenantsQuery.error}
              onRetry={() => void tenantsQuery.refetch()}
            />
          </div>
        ) : tenants.length === 0 ? (
          <div className="mt-4">
            <EmptyState
              title="No workspaces yet"
              description="Create your first workspace or accept a pending invitation."
            />
          </div>
        ) : (
          <>
            <div className="mt-4 grid gap-3 sm:grid-cols-2">
              {tenants.map((tenant) => (
                <button
                  key={tenant.tenant_id}
                  type="button"
                  onClick={() => selectTenant(tenant.tenant_id)}
                  className="rounded-lg border border-slate-200 bg-white p-4 text-left shadow-sm transition-colors hover:border-blue-400"
                >
                  <span className="block font-semibold text-slate-900">
                    {tenant.name}
                  </span>
                  <span className="mt-1 block text-sm text-slate-600">
                    {tenant.slug}
                  </span>
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    <span className="inline-block rounded-full bg-slate-100 px-2.5 py-0.5 text-xs font-medium text-slate-700">
                      {tenant.role}
                    </span>
                    <span className="inline-block rounded-full bg-blue-50 px-2.5 py-0.5 text-xs font-medium text-blue-800">
                      {tenant.plan}
                    </span>
                    {tenant.status !== 'active' ? (
                      <span className="inline-block rounded-full bg-amber-100 px-2.5 py-0.5 text-xs font-medium text-amber-800">
                        {tenant.status}
                      </span>
                    ) : null}
                  </div>
                </button>
              ))}
            </div>
            {tenantsQuery.hasNextPage ? (
              <button
                type="button"
                disabled={tenantsQuery.isFetchingNextPage}
                onClick={() => void tenantsQuery.fetchNextPage()}
                className="mt-4 rounded-md border border-slate-300 bg-white px-4 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
              >
                {tenantsQuery.isFetchingNextPage
                  ? 'Loading…'
                  : 'Load more workspaces'}
              </button>
            ) : null}
          </>
        )}
      </section>

      <section className="rounded-lg border border-slate-200 bg-white p-5">
        <h2 className="text-lg font-semibold text-slate-900">
          Create workspace
        </h2>
        <div className="mt-4">
          <CreateTenantForm />
        </div>
      </section>

      <section>
        <h2 className="text-lg font-semibold text-slate-900">
          Pending invitations
        </h2>
        {acceptError ? (
          <div className="mt-3">
            <ErrorBanner error={acceptError} />
          </div>
        ) : null}
        {invitations.isLoading ? (
          <p className="mt-3 text-sm text-slate-600">Loading invitations…</p>
        ) : invitations.isError ? (
          <div className="mt-3">
            <ErrorBanner
              error={invitations.error}
              onRetry={() => void invitations.refetch()}
            />
          </div>
        ) : invitations.data?.length ? (
          <div className="mt-3 space-y-3">
            {invitations.data.map((invitation) => (
              <div
                key={invitation.tenant_id}
                className="flex flex-col gap-3 rounded-lg border border-slate-200 bg-white p-4 sm:flex-row sm:items-center sm:justify-between"
              >
                <div>
                  <p className="font-medium text-slate-900">
                    {invitation.tenant_name}
                  </p>
                  <p className="text-sm text-slate-600">
                    {invitation.tenant_slug} · {invitation.role}
                  </p>
                </div>
                <button
                  type="button"
                  disabled={acceptingId !== null}
                  onClick={() => void accept(invitation.tenant_id)}
                  className="rounded-md bg-blue-700 px-3 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
                >
                  {acceptingId === invitation.tenant_id
                    ? 'Accepting…'
                    : 'Accept'}
                </button>
              </div>
            ))}
          </div>
        ) : (
          <p className="mt-3 text-sm text-slate-600">No pending invitations.</p>
        )}
      </section>
    </div>
  )
}
