import { Link, Outlet } from 'react-router-dom'
import type { MembershipSummary } from '../lib/api/types'
import {
  canManageMembers,
  canViewAuditLogs,
  canViewUsage,
} from '../lib/permissions'

export interface AppShellProps {
  authenticated: boolean
  userEmail?: string | null
  activeTenant?: MembershipSummary | null
  memberships?: MembershipSummary[]
  activePath: string
  onSelectTenant?: (tenantId: string) => void
  onLogout?: () => void
}

export function AppShell({
  authenticated,
  userEmail,
  activeTenant,
  memberships = [],
  activePath,
  onSelectTenant,
  onLogout,
}: AppShellProps) {
  const tenantLinks = activeTenant
    ? [
        {
          label: 'Documents',
          to: `/t/${activeTenant.tenant_id}/documents`,
        },
        {
          label: 'Search',
          to: `/t/${activeTenant.tenant_id}/search`,
        },
        {
          label: 'Ask',
          to: `/t/${activeTenant.tenant_id}/ask`,
        },
        ...(canViewUsage(activeTenant.role)
          ? [
              {
                label: 'Usage',
                to: `/t/${activeTenant.tenant_id}/usage`,
              },
            ]
          : []),
        ...(canManageMembers(activeTenant.role)
          ? [
              {
                label: 'Members',
                to: `/t/${activeTenant.tenant_id}/members`,
              },
            ]
          : []),
        ...(canViewAuditLogs(activeTenant.role)
          ? [
              {
                label: 'Audit Logs',
                to: `/t/${activeTenant.tenant_id}/audit-logs`,
              },
            ]
          : []),
        {
          label: 'Settings',
          to: `/t/${activeTenant.tenant_id}/settings`,
        },
      ]
    : []

  return (
    <div className="min-h-screen bg-slate-50 text-slate-900">
      <header className="border-b border-slate-200 bg-white">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-x-6 gap-y-3 px-4 py-3">
          <div className="flex flex-wrap items-center gap-x-6 gap-y-2">
            <Link
              to={
                authenticated
                  ? activeTenant
                    ? `/t/${activeTenant.tenant_id}/documents`
                    : '/tenants'
                  : '/login'
              }
              className="text-base font-semibold tracking-tight text-slate-900"
            >
              Portfolio Engine
            </Link>

            {authenticated && tenantLinks.length > 0 ? (
              <nav
                aria-label="Workspace navigation"
                className="flex flex-wrap items-center gap-1 text-sm"
              >
                {tenantLinks.map((item) => {
                  const isCurrent =
                    activePath === item.to ||
                    activePath.startsWith(`${item.to}/`)
                  return (
                    <Link
                      key={item.to}
                      to={item.to}
                      aria-current={isCurrent ? 'page' : undefined}
                      className={`rounded-md px-3 py-1.5 font-medium transition-colors ${
                        isCurrent
                          ? 'bg-blue-50 text-blue-800'
                          : 'text-slate-700 hover:bg-slate-100 hover:text-slate-900'
                      }`}
                    >
                      {item.label}
                    </Link>
                  )
                })}
              </nav>
            ) : null}
          </div>

          <nav
            aria-label="Account and workspace"
            className="flex flex-wrap items-center gap-3 text-sm"
          >
            {authenticated && activeTenant && memberships.length > 1 && onSelectTenant ? (
              <label className="flex items-center gap-2">
                <span className="sr-only">Switch workspace</span>
                <select
                  aria-label="Switch workspace"
                  value={activeTenant.tenant_id}
                  onChange={(event) => onSelectTenant(event.target.value)}
                  className="rounded-md border border-slate-300 bg-white px-2.5 py-1.5 text-sm text-slate-900"
                >
                  {memberships.map((membership) => (
                    <option key={membership.tenant_id} value={membership.tenant_id}>
                      {membership.name} ({membership.role})
                    </option>
                  ))}
                </select>
              </label>
            ) : authenticated && activeTenant ? (
              <span className="rounded-full bg-slate-100 px-2.5 py-1 text-xs font-medium text-slate-700">
                {activeTenant.name} · {activeTenant.role}
              </span>
            ) : null}

            {authenticated ? (
              <>
                <Link
                  to="/tenants"
                  aria-current={activePath === '/tenants' ? 'page' : undefined}
                  className={`rounded-md px-2.5 py-1.5 font-medium ${
                    activePath === '/tenants'
                      ? 'bg-blue-50 text-blue-800'
                      : 'text-slate-700 hover:bg-slate-100 hover:text-slate-900'
                  }`}
                >
                  Workspaces
                </Link>
                {userEmail ? (
                  <span className="hidden text-xs text-slate-600 md:inline">
                    {userEmail}
                  </span>
                ) : null}
                <button
                  type="button"
                  onClick={onLogout}
                  className="rounded-md border border-slate-300 bg-white px-3 py-1.5 font-medium text-slate-700 hover:bg-slate-100 hover:text-slate-900"
                >
                  Sign out
                </button>
              </>
            ) : (
              <Link
                to="/login"
                className="rounded-md px-2.5 py-1.5 font-medium text-slate-700 hover:bg-slate-100 hover:text-slate-900"
              >
                Sign in
              </Link>
            )}
          </nav>
        </div>
      </header>
      <main className="mx-auto max-w-6xl px-4 py-6">
        <Outlet />
      </main>
    </div>
  )
}
