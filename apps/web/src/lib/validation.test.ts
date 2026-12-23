import { describe, expect, it } from 'vitest'
import {
  validateDateRange,
  validateEmail,
  validateOptionalUuid,
  validatePassword,
  validateQuestion,
  validateRagTopK,
  validateSearchLimit,
  validateSearchQuery,
  validateTenantSlug,
} from './validation'

describe('validation helpers', () => {
  it('validates email shape', () => {
    expect(validateEmail('user@example.com')).toBeNull()
    expect(validateEmail('invalid')).not.toBeNull()
  })

  it('validates password bounds', () => {
    expect(validatePassword('abcdefghijkl')).toBeNull()
    expect(validatePassword('short')).not.toBeNull()
  })

  it('validates tenant slug shape', () => {
    expect(validateTenantSlug('acme-team')).toBeNull()
    expect(validateTenantSlug('ACME')).not.toBeNull()
  })

  it('validates search query and question bounds', () => {
    expect(validateSearchQuery('pricing')).toBeNull()
    expect(validateSearchQuery('x'.repeat(1001))).not.toBeNull()
    expect(validateQuestion('What changed?')).toBeNull()
    expect(validateQuestion('x'.repeat(2001))).not.toBeNull()
  })

  it('validates search limit and rag top_k bounds', () => {
    expect(validateSearchLimit(10)).toBeNull()
    expect(validateSearchLimit(0)).not.toBeNull()
    expect(validateSearchLimit(51)).not.toBeNull()
    expect(validateRagTopK(8)).toBeNull()
    expect(validateRagTopK(0)).not.toBeNull()
    expect(validateRagTopK(21)).not.toBeNull()
  })

  it('validates date ranges and optional UUIDs', () => {
    expect(
      validateDateRange('2026-01-01T00:00:00Z', '2026-01-10T00:00:00Z'),
    ).toBeNull()
    expect(
      validateDateRange('2026-01-10T00:00:00Z', '2026-01-01T00:00:00Z'),
    ).not.toBeNull()
    expect(validateOptionalUuid('')).toBeNull()
    expect(
      validateOptionalUuid('550e8400-e29b-41d4-a716-446655440000'),
    ).toBeNull()
    expect(validateOptionalUuid('not-a-uuid')).not.toBeNull()
  })
})
