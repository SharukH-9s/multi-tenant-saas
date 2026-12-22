import { describe, expect, it } from 'vitest'
import {
  validateEmail,
  validatePassword,
  validateQuestion,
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
})
