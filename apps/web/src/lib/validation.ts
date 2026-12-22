export function validateEmail(email: string): string | null {
  const trimmed = email.trim().toLowerCase()
  if (trimmed.length === 0 || trimmed.length > 254)
    return 'Enter a valid email address.'
  const parts = trimmed.split('@')
  const localPart = parts[0]
  const domainPart = parts[1]
  if (
    parts.length !== 2 ||
    localPart === undefined ||
    domainPart === undefined ||
    localPart.length === 0 ||
    domainPart.length === 0 ||
    !domainPart.includes('.')
  ) {
    return 'Enter a valid email address.'
  }
  return null
}

export function validatePassword(password: string): string | null {
  if (password.length < 12 || password.length > 128) {
    return 'Password must be between 12 and 128 characters.'
  }
  return null
}

export function validateTenantName(name: string): string | null {
  const trimmed = name.trim()
  const hasControlCharacter = Array.from(trimmed).some((character) => {
    const code = character.charCodeAt(0)
    return code <= 31 || code === 127
  })
  if (trimmed.length < 1 || trimmed.length > 100 || hasControlCharacter) {
    return 'Tenant name must be 1–100 characters without control characters.'
  }
  return null
}

export function validateTenantSlug(slug: string): string | null {
  if (
    slug.length < 3 ||
    slug.length > 50 ||
    !/^[a-z0-9](?:[a-z0-9-]{1,48}[a-z0-9])?$/.test(slug)
  ) {
    return 'Slug must be 3–50 lowercase letters, numbers, or hyphens.'
  }
  return null
}

export function validateSearchQuery(query: string): string | null {
  const length = query.trim().length
  if (length < 1 || length > 1000)
    return 'Search query must be between 1 and 1000 characters.'
  return null
}

export function validateQuestion(question: string): string | null {
  const length = question.trim().length
  if (length < 1 || length > 2000)
    return 'Question must be between 1 and 2000 characters.'
  return null
}
