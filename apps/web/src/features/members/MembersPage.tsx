import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { useParams } from 'react-router-dom'
import { AccessRestricted } from '../../components/AccessRestricted'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import type { MemberStatus } from '../../lib/api/types'
import { canManageMembers } from '../../lib/permissions'
import { useAuth } from '../auth/AuthContext'
import { InviteMemberForm } from './InviteMemberForm'
import { MemberRow } from './MemberRow'
import { listMembers, membersKey } from './api'

const STATUS_FILTERS: Array<{ label: string; value?: MemberStatus }> = [
  { label: 'All' },
  { label: 'Active', value: 'active' },
  { label: 'Invited', value: 'invited' },
  { label: 'Suspended', value: 'suspended' },
]

export function MembersPage() {
  const { tenantId } = useParams()
  const { user } = useAuth()
  const [statusFilter, setStatusFilter] = useState<MemberStatus | undefined>()

  const membership =
    tenantId && user
      ? user.memberships.find((item) => item.tenant_id === tenantId)
      : undefined
  const allowed = membership ? canManageMembers(membership.role) : false

  const membersQuery = useQuery({
    queryKey: membersKey(tenantId ?? ''),
    queryFn: () => listMembers(tenantId ?? ''),
    enabled: Boolean(tenantId) && allowed,
  })

  const filteredMembers = useMemo(() => {
    const items = membersQuery.data ?? []
    if (!statusFilter) return items
    return items.filter((member) => member.status === statusFilter)
  }, [membersQuery.data, statusFilter])

  if (!tenantId || !user || !membership) return null

  if (!allowed) {
    return (
      <AccessRestricted
        tenantId={tenantId}
        description="Only workspace owners and admins can view and manage members."
      />
    )
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Members</h1>
        <p className="mt-1 text-sm text-slate-600">
          Invite teammates and manage workspace roles and access.
        </p>
      </div>

      <InviteMemberForm tenantId={tenantId} currentRole={membership.role} />

      <section className="space-y-4">
        <div className="flex flex-wrap gap-2" aria-label="Member status filter">
          {STATUS_FILTERS.map((filter) => (
            <button
              key={filter.label}
              type="button"
              aria-pressed={statusFilter === filter.value}
              onClick={() => setStatusFilter(filter.value)}
              className={`rounded-full px-3 py-1.5 text-sm font-medium ${
                statusFilter === filter.value
                  ? 'bg-slate-900 text-white'
                  : 'border border-slate-300 bg-white text-slate-700 hover:bg-slate-50'
              }`}
            >
              {filter.label}
            </button>
          ))}
        </div>

        {membersQuery.isLoading ? (
          <p role="status" className="text-sm text-slate-600">
            Loading members…
          </p>
        ) : membersQuery.isError ? (
          <ErrorBanner
            error={membersQuery.error}
            onRetry={() => void membersQuery.refetch()}
          />
        ) : filteredMembers.length === 0 ? (
          <EmptyState
            title="No matching members"
            description={
              statusFilter
                ? `No members currently have status "${statusFilter}".`
                : 'No members were found in this workspace.'
            }
          />
        ) : (
          <div className="space-y-3">
            {filteredMembers.map((member) => (
              <MemberRow
                key={member.user_id}
                tenantId={tenantId}
                member={member}
                currentUserId={user.id}
                currentRole={membership.role}
              />
            ))}
          </div>
        )}
      </section>
    </div>
  )
}
