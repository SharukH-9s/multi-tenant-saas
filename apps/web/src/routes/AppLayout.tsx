import { useLocation, useParams } from 'react-router-dom'
import { AppShell } from '../components/AppShell'
import { useAuth } from '../features/auth/AuthContext'

export function AppLayout() {
  const { status, user, selectTenant, logout } = useAuth()
  const { tenantId } = useParams()
  const location = useLocation()

  const activeTenant =
    tenantId && user
      ? (user.memberships.find((m) => m.tenant_id === tenantId) ?? null)
      : null

  return (
    <AppShell
      authenticated={status === 'authenticated'}
      userEmail={user?.email ?? null}
      activeTenant={activeTenant}
      memberships={user?.memberships ?? []}
      activePath={location.pathname}
      onSelectTenant={selectTenant}
      onLogout={() => void logout()}
    />
  )
}
