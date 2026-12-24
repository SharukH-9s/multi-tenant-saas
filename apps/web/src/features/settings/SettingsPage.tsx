import { useState, type FormEvent } from 'react'
import { useNavigate, useParams } from 'react-router-dom'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ConfirmDialog } from '../../components/ConfirmDialog'
import { ErrorBanner } from '../../components/ErrorBanner'
import type {
  PatchTenantRequest,
  TenantDetailResponse,
} from '../../lib/api/types'
import { formatDateTime } from '../../lib/format'
import {
  canManageTenantCritical,
  canUpdateTenantSettings,
} from '../../lib/permissions'
import { validateTenantName, validateTenantSlug } from '../../lib/validation'
import { useAuth } from '../auth/AuthContext'
import { removeMember } from '../members/api'
import {
  getTenant,
  tenantDetailKey,
  tenantsListKey,
  updateTenant,
} from '../tenants/api'

export function SettingsPage() {
  const { tenantId } = useParams()
  const { user } = useAuth()

  const detailQuery = useQuery({
    queryKey: tenantDetailKey(tenantId ?? ''),
    queryFn: () => getTenant(tenantId ?? ''),
    enabled: Boolean(tenantId),
  })

  if (!tenantId || !user) return null

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">
          Workspace settings
        </h1>
        <p className="mt-1 text-sm text-slate-600">
          View workspace details, update configuration, or manage your
          membership.
        </p>
      </div>

      {detailQuery.isLoading ? (
        <p role="status" className="text-sm text-slate-600">
          Loading workspace settings…
        </p>
      ) : detailQuery.isError ? (
        <ErrorBanner
          error={detailQuery.error}
          onRetry={() => void detailQuery.refetch()}
        />
      ) : detailQuery.data ? (
        <SettingsContent
          key={`${detailQuery.data.id}-${detailQuery.data.updated_at}`}
          detail={detailQuery.data}
          userId={user.id}
        />
      ) : null}
    </div>
  )
}

function SettingsContent({
  detail,
  userId,
}: {
  detail: TenantDetailResponse
  userId: string
}) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const { refreshMe } = useAuth()

  const canEditSettings = canUpdateTenantSettings(detail.role)
  const canEditCritical = canManageTenantCritical(detail.role)

  const [name, setName] = useState(detail.name)
  const [slug, setSlug] = useState(detail.slug)
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<Error | null>(null)
  const [saveNotice, setSaveNotice] = useState<string | null>(null)

  const [leaveOpen, setLeaveOpen] = useState(false)
  const [leaving, setLeaving] = useState(false)
  const [leaveError, setLeaveError] = useState<Error | null>(null)

  const [suspendOpen, setSuspendOpen] = useState(false)
  const [suspending, setSuspending] = useState(false)
  const [suspendError, setSuspendError] = useState<Error | null>(null)

  const handleSave = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSaveError(null)
    setSaveNotice(null)

    const trimmedName = name.trim()
    const trimmedSlug = slug.trim()

    const patch: PatchTenantRequest = {}
    if (trimmedName !== detail.name) {
      const nameErr = validateTenantName(trimmedName)
      if (nameErr) {
        setSaveError(new Error(nameErr))
        return
      }
      patch.name = trimmedName
    }
    if (canEditCritical && trimmedSlug !== detail.slug) {
      const slugErr = validateTenantSlug(trimmedSlug)
      if (slugErr) {
        setSaveError(new Error(slugErr))
        return
      }
      patch.slug = trimmedSlug
    }

    if (Object.keys(patch).length === 0) {
      setSaveNotice('No changes to save.')
      return
    }

    setSaving(true)
    try {
      await updateTenant(detail.id, patch)
      await queryClient.invalidateQueries({
        queryKey: tenantDetailKey(detail.id),
      })
      await queryClient.invalidateQueries({ queryKey: [...tenantsListKey()] })
      await refreshMe()
      setSaveNotice('Workspace settings updated.')
    } catch (caught) {
      setSaveError(
        caught instanceof Error
          ? caught
          : new Error('Could not update workspace settings'),
      )
    } finally {
      setSaving(false)
    }
  }

  const exitWorkspace = async () => {
    if (localStorage.getItem('last_tenant_id') === detail.id) {
      localStorage.removeItem('last_tenant_id')
    }
    queryClient.removeQueries({ queryKey: ['tenant'] })
    await queryClient.invalidateQueries({ queryKey: [...tenantsListKey()] })
    await refreshMe()
    navigate('/tenants', { replace: true })
  }

  const handleLeave = async () => {
    setLeaving(true)
    setLeaveError(null)
    try {
      await removeMember(detail.id, userId)
      setLeaveOpen(false)
      await exitWorkspace()
    } catch (caught) {
      setLeaveOpen(false)
      setLeaveError(
        caught instanceof Error
          ? caught
          : new Error('Could not leave workspace'),
      )
    } finally {
      setLeaving(false)
    }
  }

  const handleSuspend = async () => {
    setSuspending(true)
    setSuspendError(null)
    try {
      await updateTenant(detail.id, { status: 'suspended' })
      setSuspendOpen(false)
      await exitWorkspace()
    } catch (caught) {
      setSuspendOpen(false)
      setSuspendError(
        caught instanceof Error
          ? caught
          : new Error('Could not suspend workspace'),
      )
    } finally {
      setSuspending(false)
    }
  }

  return (
    <div className="space-y-6">
      <section className="rounded-lg border border-slate-200 bg-white p-5">
        <h2 className="text-lg font-semibold text-slate-900">Overview</h2>
        <dl className="mt-4 grid gap-4 text-sm sm:grid-cols-2 lg:grid-cols-3">
          <div>
            <dt className="text-slate-500">Workspace ID</dt>
            <dd className="mt-1 font-mono text-xs text-slate-900 break-all">
              {detail.id}
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Plan</dt>
            <dd className="mt-1 font-medium capitalize text-slate-900">
              {detail.plan}
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Status</dt>
            <dd className="mt-1">
              <span
                className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${
                  detail.status === 'active'
                    ? 'bg-emerald-100 text-emerald-800'
                    : 'bg-amber-100 text-amber-800'
                }`}
              >
                {detail.status}
              </span>
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Your role</dt>
            <dd className="mt-1 font-medium capitalize text-slate-900">
              {detail.role}
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Created</dt>
            <dd className="mt-1 text-slate-900">
              {formatDateTime(detail.created_at)}
            </dd>
          </div>
          <div>
            <dt className="text-slate-500">Last updated</dt>
            <dd className="mt-1 text-slate-900">
              {formatDateTime(detail.updated_at)}
            </dd>
          </div>
        </dl>
      </section>

      {canEditSettings ? (
        <section className="rounded-lg border border-slate-200 bg-white p-5">
          <h2 className="text-lg font-semibold text-slate-900">
            General settings
          </h2>
          <form className="mt-4 space-y-4" onSubmit={handleSave} noValidate>
            {saveError ? <ErrorBanner error={saveError} /> : null}
            {saveNotice ? (
              <p
                role="status"
                className="rounded-md border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-900"
              >
                {saveNotice}
              </p>
            ) : null}
            <div>
              <label
                htmlFor="settings-tenant-name"
                className="block text-sm font-medium text-slate-900"
              >
                Workspace name
              </label>
              <input
                id="settings-tenant-name"
                value={name}
                onChange={(event) => setName(event.target.value)}
                className="mt-1 w-full max-w-md rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
              />
            </div>

            <div>
              <label
                htmlFor="settings-tenant-slug"
                className="block text-sm font-medium text-slate-900"
              >
                Workspace slug
              </label>
              <input
                id="settings-tenant-slug"
                value={slug}
                disabled={!canEditCritical}
                onChange={(event) => setSlug(event.target.value)}
                aria-describedby="settings-slug-hint"
                className="mt-1 w-full max-w-md rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900 disabled:bg-slate-100 disabled:text-slate-600"
              />
              <p
                id="settings-slug-hint"
                className="mt-1 text-xs text-slate-600"
              >
                {canEditCritical
                  ? '3–50 lowercase letters, numbers, or hyphens.'
                  : 'Only workspace owners can change the slug.'}
              </p>
            </div>

            <button
              type="submit"
              disabled={saving}
              className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
            >
              {saving ? 'Saving…' : 'Save changes'}
            </button>
          </form>
        </section>
      ) : null}

      <section className="rounded-lg border border-slate-200 bg-white p-5">
        <h2 className="text-lg font-semibold text-slate-900">Membership</h2>
        <p className="mt-1 text-sm text-slate-600">
          Leave this workspace to revoke your own access. The last active owner
          cannot leave without transferring ownership first.
        </p>
        {leaveError ? (
          <div className="mt-3">
            <ErrorBanner error={leaveError} />
          </div>
        ) : null}
        <button
          type="button"
          disabled={leaving}
          onClick={() => setLeaveOpen(true)}
          className="mt-4 rounded-md border border-red-300 bg-white px-4 py-2 text-sm font-medium text-red-700 hover:bg-red-50 disabled:opacity-60"
        >
          {leaving ? 'Leaving…' : 'Leave workspace'}
        </button>
        <ConfirmDialog
          open={leaveOpen}
          title="Leave workspace?"
          description={`You will lose access to "${detail.name}" unless an owner or admin invites you again.`}
          confirmLabel="Leave workspace"
          onConfirm={() => void handleLeave()}
          onCancel={() => setLeaveOpen(false)}
        />
      </section>

      {canEditCritical ? (
        <section className="rounded-lg border border-red-200 bg-white p-5">
          <h2 className="text-lg font-semibold text-red-900">Danger zone</h2>
          <p className="mt-1 text-sm text-slate-600">
            Suspending this workspace immediately blocks all API access and
            removes it from active workspace lists for every member.
          </p>
          {suspendError ? (
            <div className="mt-3">
              <ErrorBanner error={suspendError} />
            </div>
          ) : null}
          <button
            type="button"
            disabled={suspending || detail.status === 'suspended'}
            onClick={() => setSuspendOpen(true)}
            className="mt-4 rounded-md bg-red-700 px-4 py-2 text-sm font-medium text-white hover:bg-red-800 disabled:opacity-60"
          >
            {suspending ? 'Suspending…' : 'Suspend workspace'}
          </button>
          <ConfirmDialog
            open={suspendOpen}
            title="Suspend workspace?"
            description={`Suspending "${detail.name}" will immediately block access for all members. Re-activation requires operator intervention.`}
            confirmLabel="Suspend workspace"
            onConfirm={() => void handleSuspend()}
            onCancel={() => setSuspendOpen(false)}
          />
        </section>
      ) : null}
    </div>
  )
}
