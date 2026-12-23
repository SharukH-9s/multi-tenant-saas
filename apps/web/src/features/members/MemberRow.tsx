import { useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ConfirmDialog } from '../../components/ConfirmDialog'
import { ErrorBanner } from '../../components/ErrorBanner'
import type {
  MemberResponse,
  MemberStatus,
  TenantRole,
} from '../../lib/api/types'
import { formatDateTime } from '../../lib/format'
import { assignableRoles, canManageRole } from '../../lib/permissions'
import { membersKey, removeMember, updateMember } from './api'

const statusStyles: Record<MemberStatus, string> = {
  active: 'bg-emerald-100 text-emerald-800',
  invited: 'bg-blue-100 text-blue-800',
  suspended: 'bg-amber-100 text-amber-800',
}

export function MemberRow({
  tenantId,
  member,
  currentUserId,
  currentRole,
}: {
  tenantId: string
  member: MemberResponse
  currentUserId: string
  currentRole: TenantRole
}) {
  const queryClient = useQueryClient()
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<Error | null>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)

  const isSelf = member.user_id === currentUserId
  const canManage = !isSelf && canManageRole(currentRole, member.role)
  const allowedRoles = assignableRoles(currentRole)

  const refresh = () =>
    queryClient.invalidateQueries({ queryKey: membersKey(tenantId) })

  const handleRoleChange = async (nextRole: TenantRole) => {
    if (nextRole === member.role) return
    setPending(true)
    setError(null)
    try {
      await updateMember(tenantId, member.user_id, { role: nextRole })
      await refresh()
    } catch (caught) {
      setError(
        caught instanceof Error ? caught : new Error('Could not update role'),
      )
    } finally {
      setPending(false)
    }
  }

  const handleStatusToggle = async () => {
    const nextStatus = member.status === 'suspended' ? 'active' : 'suspended'
    setPending(true)
    setError(null)
    try {
      await updateMember(tenantId, member.user_id, { status: nextStatus })
      await refresh()
    } catch (caught) {
      setError(
        caught instanceof Error
          ? caught
          : new Error('Could not update member status'),
      )
    } finally {
      setPending(false)
    }
  }

  const handleRemove = async () => {
    setPending(true)
    setError(null)
    try {
      await removeMember(tenantId, member.user_id)
      setConfirmOpen(false)
      await refresh()
    } catch (caught) {
      setConfirmOpen(false)
      setError(
        caught instanceof Error ? caught : new Error('Could not remove member'),
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <article className="rounded-lg border border-slate-200 bg-white p-4">
      {error ? (
        <div className="mb-3">
          <ErrorBanner error={error} />
        </div>
      ) : null}

      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate font-semibold text-slate-900">
              {member.email}
            </h3>
            {isSelf ? (
              <span className="rounded-full bg-slate-100 px-2 py-0.5 text-xs font-medium text-slate-700">
                You
              </span>
            ) : null}
            <span
              className={`inline-flex rounded-full px-2.5 py-0.5 text-xs font-medium ${statusStyles[member.status]}`}
            >
              {member.status}
            </span>
          </div>
          <p className="mt-1 text-xs text-slate-600">
            Role: <span className="font-medium capitalize">{member.role}</span>{' '}
            · Joined {formatDateTime(member.joined_at)}
          </p>
        </div>

        {canManage ? (
          <div className="flex flex-wrap items-center gap-2">
            <label className="flex items-center gap-1.5 text-xs text-slate-600">
              <span className="sr-only">Role for {member.email}</span>
              <select
                aria-label={`Role for ${member.email}`}
                value={member.role}
                disabled={pending}
                onChange={(event) =>
                  void handleRoleChange(event.target.value as TenantRole)
                }
                className="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900 disabled:opacity-60"
              >
                {allowedRoles.map((option) => (
                  <option key={option} value={option}>
                    {option}
                  </option>
                ))}
              </select>
            </label>

            <button
              type="button"
              disabled={pending}
              onClick={() => void handleStatusToggle()}
              className="rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
            >
              {member.status === 'suspended' ? 'Reactivate' : 'Suspend'}
            </button>

            <button
              type="button"
              disabled={pending}
              onClick={() => setConfirmOpen(true)}
              className="rounded-md border border-red-200 bg-white px-3 py-1.5 text-sm font-medium text-red-700 hover:bg-red-50 disabled:opacity-60"
            >
              Remove
            </button>
          </div>
        ) : null}
      </div>

      <ConfirmDialog
        open={confirmOpen}
        title="Remove member?"
        description={`Remove ${member.email} from this workspace? They will lose access immediately.`}
        confirmLabel="Remove"
        onConfirm={() => void handleRemove()}
        onCancel={() => setConfirmOpen(false)}
      />
    </article>
  )
}
