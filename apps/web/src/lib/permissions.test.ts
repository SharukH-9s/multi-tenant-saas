import { describe, expect, it } from 'vitest'
import {
  assignableRoles,
  canManageMembers,
  canManageRole,
  canManageTenantCritical,
  canUpdateTenantSettings,
  canViewAuditLogs,
  canViewAllUsage,
  canViewUsage,
  roleRank,
} from './permissions'

describe('RBAC permissions helpers', () => {
  it('ranks roles consistently from viewer to owner', () => {
    expect(roleRank('viewer')).toBeLessThan(roleRank('member'))
    expect(roleRank('member')).toBeLessThan(roleRank('admin'))
    expect(roleRank('admin')).toBeLessThan(roleRank('owner'))
  })

  it('enforces canManageRole hierarchy matching backend', () => {
    expect(canManageRole('owner', 'owner')).toBe(true)
    expect(canManageRole('owner', 'admin')).toBe(true)
    expect(canManageRole('admin', 'owner')).toBe(false)
    expect(canManageRole('admin', 'admin')).toBe(true)
    expect(canManageRole('admin', 'member')).toBe(true)
    expect(canManageRole('admin', 'viewer')).toBe(true)
    expect(canManageRole('member', 'viewer')).toBe(false)
    expect(canManageRole('viewer', 'viewer')).toBe(false)
  })

  it('computes assignable roles per actor role', () => {
    expect(assignableRoles('owner')).toEqual([
      'owner',
      'admin',
      'member',
      'viewer',
    ])
    expect(assignableRoles('admin')).toEqual(['admin', 'member', 'viewer'])
    expect(assignableRoles('member')).toEqual([])
    expect(assignableRoles('viewer')).toEqual([])
  })

  it('maps feature capabilities accurately across roles', () => {
    expect(canManageMembers('owner')).toBe(true)
    expect(canManageMembers('admin')).toBe(true)
    expect(canManageMembers('member')).toBe(false)
    expect(canManageMembers('viewer')).toBe(false)

    expect(canUpdateTenantSettings('owner')).toBe(true)
    expect(canUpdateTenantSettings('admin')).toBe(true)
    expect(canUpdateTenantSettings('member')).toBe(false)

    expect(canManageTenantCritical('owner')).toBe(true)
    expect(canManageTenantCritical('admin')).toBe(false)

    expect(canViewUsage('owner')).toBe(true)
    expect(canViewUsage('member')).toBe(true)
    expect(canViewUsage('viewer')).toBe(false)
    expect(canViewAllUsage('admin')).toBe(true)
    expect(canViewAllUsage('member')).toBe(false)

    expect(canViewAuditLogs('owner')).toBe(true)
    expect(canViewAuditLogs('admin')).toBe(true)
    expect(canViewAuditLogs('member')).toBe(false)
    expect(canViewAuditLogs('viewer')).toBe(false)
  })
})
