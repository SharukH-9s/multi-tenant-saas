import {
  createBrowserRouter,
  Navigate,
  Outlet,
  useParams,
} from 'react-router-dom'
import { AuthProvider, useAuth } from '../features/auth/AuthContext'
import { LoginPage } from '../features/auth/LoginPage'
import { RegisterPage } from '../features/auth/RegisterPage'
import { TenantPickerPage } from '../features/tenants/TenantPickerPage'
import { DocumentsPage } from '../features/documents/DocumentsPage'
import { SearchPage } from '../features/search/SearchPage'
import { AskPage } from '../features/ask/AskPage'
import { AppLayout } from './AppLayout'
import { NotFoundPage } from './NotFoundPage'

function RootLayout() {
  return (
    <AuthProvider>
      <AppLayout />
    </AuthProvider>
  )
}

function HomeRedirect() {
  const { status } = useAuth()
  if (status === 'bootstrapping') {
    return (
      <div role="status" className="py-12 text-center text-sm text-slate-600">
        Restoring session…
      </div>
    )
  }
  if (status === 'unauthenticated') return <Navigate to="/login" replace />
  return <Navigate to="/tenants" state={{ autoSelect: true }} replace />
}

function RequireAuth() {
  const { status } = useAuth()
  if (status === 'bootstrapping') {
    return (
      <div role="status" className="py-12 text-center text-sm text-slate-600">
        Restoring session…
      </div>
    )
  }
  if (status === 'unauthenticated') return <Navigate to="/login" replace />
  return <Outlet />
}

function RequireTenant() {
  const { status, user } = useAuth()
  const { tenantId } = useParams()
  if (status === 'bootstrapping') {
    return (
      <div role="status" className="py-12 text-center text-sm text-slate-600">
        Loading workspace…
      </div>
    )
  }
  if (status === 'unauthenticated') return <Navigate to="/login" replace />
  if (
    !tenantId ||
    !user?.memberships.some((membership) => membership.tenant_id === tenantId)
  ) {
    return <Navigate to="/tenants" replace />
  }
  return <Outlet />
}

export const appRoutes = [
  {
    element: <RootLayout />,
    children: [
      { path: '/', element: <HomeRedirect /> },
      { path: '/login', element: <LoginPage /> },
      { path: '/register', element: <RegisterPage /> },
      {
        element: <RequireAuth />,
        children: [{ path: '/tenants', element: <TenantPickerPage /> }],
      },
      {
        element: <RequireTenant />,
        children: [
          {
            path: '/t/:tenantId/documents',
            element: <DocumentsPage />,
          },
          {
            path: '/t/:tenantId/search',
            element: <SearchPage />,
          },
          { path: '/t/:tenantId/ask', element: <AskPage /> },
        ],
      },
      {
        path: '/404',
        element: <NotFoundPage />,
      },
      {
        path: '*',
        element: <NotFoundPage />,
      },
    ],
  },
]

export const router = createBrowserRouter(appRoutes)
