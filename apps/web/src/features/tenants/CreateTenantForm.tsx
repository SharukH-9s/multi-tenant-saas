import { useState, type FormEvent } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ErrorBanner } from '../../components/ErrorBanner'
import { validateTenantName, validateTenantSlug } from '../../lib/validation'
import { useAuth } from '../auth/AuthContext'
import { createTenant, tenantsListKey } from './api'

function suggestedSlug(name: string): string {
  return name
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 50)
}

export function CreateTenantForm() {
  const { refreshMe, selectTenant } = useAuth()
  const queryClient = useQueryClient()
  const [name, setName] = useState('')
  const [slug, setSlug] = useState('')
  const [slugEdited, setSlugEdited] = useState(false)
  const [nameTouched, setNameTouched] = useState(false)
  const [slugTouched, setSlugTouched] = useState(false)
  const [submitted, setSubmitted] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<Error | null>(null)

  const nameError = validateTenantName(name)
  const slugError = validateTenantSlug(slug)
  const showNameInvalid = (nameTouched || submitted) && Boolean(nameError)
  const showSlugInvalid = (slugTouched || submitted) && Boolean(slugError)

  const handleNameChange = (value: string) => {
    setName(value)
    if (!slugEdited) setSlug(suggestedSlug(value))
  }

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)
    if (nameError || slugError) {
      setError(new Error(nameError ?? slugError ?? 'Invalid tenant details'))
      return
    }
    setPending(true)
    setError(null)
    try {
      const tenant = await createTenant({ name: name.trim(), slug })
      await refreshMe()
      await queryClient.invalidateQueries({ queryKey: [...tenantsListKey()] })
      selectTenant(tenant.id)
    } catch (caught) {
      setError(
        caught instanceof Error ? caught : new Error('Could not create tenant'),
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <form className="space-y-4" onSubmit={handleSubmit} noValidate>
      {error ? <ErrorBanner error={error} /> : null}
      <div>
        <label
          className="block text-sm font-medium text-slate-900"
          htmlFor="tenant-name"
        >
          Workspace name
        </label>
        <input
          id="tenant-name"
          value={name}
          onChange={(event) => handleNameChange(event.target.value)}
          onBlur={() => setNameTouched(true)}
          aria-invalid={showNameInvalid || undefined}
          className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
        />
      </div>
      <div>
        <label
          className="block text-sm font-medium text-slate-900"
          htmlFor="tenant-slug"
        >
          Slug
        </label>
        <input
          id="tenant-slug"
          value={slug}
          onChange={(event) => {
            setSlugEdited(true)
            setSlug(event.target.value)
          }}
          onBlur={() => setSlugTouched(true)}
          aria-invalid={showSlugInvalid || undefined}
          aria-describedby="tenant-slug-hint"
          className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
        />
        <p id="tenant-slug-hint" className="mt-1 text-xs text-slate-600">
          3–50 lowercase letters, numbers, or hyphens
        </p>
      </div>
      <button
        type="submit"
        disabled={pending}
        className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
      >
        {pending ? 'Creating…' : 'Create workspace'}
      </button>
    </form>
  )
}
