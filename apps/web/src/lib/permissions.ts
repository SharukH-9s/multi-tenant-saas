import type { TenantRole } from './api/types'

const ROLE_RANK: Record<TenantRole, number> = {
  viewer: 0,
  member: 1,
  admin: 2,
  owner: 3,
}

export const ALL_TENANT_ROLES: readonly TenantRole[] = [
  'owner',
  'admin',
  'member',
  'viewer',
]

export function roleRank(role: TenantRole): number {
  return ROLE_RANK[role]
}

/**
 * Mirrors backend `TenantRole::can_manage` in `crates/common-auth`:
 * - Owner can manage all roles (including Owner).
 * - Admin can manage Admin, Member, and Viewer (never Owner).
 * - Member and Viewer manage nobody.
 */
export function canManageRole(
  actorRole: TenantRole,
  targetRole: TenantRole,
): boolean {
  if (actorRole === 'owner') return true
  if (actorRole === 'admin') return targetRole !== 'owner'
  return false
}

export function assignableRoles(actorRole: TenantRole): TenantRole[] {
  return ALL_TENANT_ROLES.filter((role) => canManageRole(actorRole, role))
}

export function canManageMembers(role: TenantRole): boolean {
  return role === 'owner' || role === 'admin'
}

export function canUpdateTenantSettings(role: TenantRole): boolean {
  return role === 'owner' || role === 'admin'
}

export function canManageTenantCritical(role: TenantRole): boolean {
  return role === 'owner'
}

export function canViewUsage(role: TenantRole): boolean {
  return role === 'owner' || role === 'admin' || role === 'member'
}

export function canViewAllUsage(role: TenantRole): boolean {
  return role === 'owner' || role === 'admin'
}

export function canViewAuditLogs(role: TenantRole): boolean {
  return role === 'owner' || role === 'admin'
}
