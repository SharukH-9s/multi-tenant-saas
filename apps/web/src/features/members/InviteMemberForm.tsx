import { useState, type FormEvent } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ErrorBanner } from '../../components/ErrorBanner'
import type { TenantRole } from '../../lib/api/types'
import { assignableRoles } from '../../lib/permissions'
import { validateEmail } from '../../lib/validation'
import { inviteMember, membersKey } from './api'

export function InviteMemberForm({
  tenantId,
  currentRole,
}: {
  tenantId: string
  currentRole: TenantRole
}) {
  const queryClient = useQueryClient()
  const allowedRoles = assignableRoles(currentRole)
  const defaultRole: TenantRole = allowedRoles.includes('member')
    ? 'member'
    : (allowedRoles[0] ?? 'viewer')

  const [email, setEmail] = useState('')
  const [role, setRole] = useState<TenantRole>(defaultRole)
  const [touched, setTouched] = useState(false)
  const [submitted, setSubmitted] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<Error | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  const emailError = validateEmail(email)
  const showEmailInvalid = (touched || submitted) && Boolean(emailError)

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)
    setError(null)
    setNotice(null)

    if (emailError) {
      setError(new Error(emailError))
      return
    }

    setPending(true)
    try {
      await inviteMember(tenantId, {
        email: email.trim(),
        role,
      })
      setEmail('')
      setTouched(false)
      setSubmitted(false)
      setNotice(
        'Invitation request accepted. If that email is registered and not already an active member, a pending invitation has been created.',
      )
      await queryClient.invalidateQueries({ queryKey: membersKey(tenantId) })
    } catch (caught) {
      setError(
        caught instanceof Error ? caught : new Error('Could not send invite'),
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <section className="rounded-lg border border-slate-200 bg-white p-5">
      <h2 className="text-lg font-semibold text-slate-900">Invite member</h2>
      <p className="mt-1 text-sm text-slate-600">
        Invited users must already have an account and accept the invitation
        from their Workspaces page.
      </p>
      <form
        className="mt-4 space-y-4"
        onSubmit={handleSubmit}
        noValidate
      >
        {error ? <ErrorBanner error={error} /> : null}
        {notice ? (
          <p
            role="status"
            className="rounded-md border border-emerald-200 bg-emerald-50 p-3 text-sm text-emerald-900"
          >
            {notice}
          </p>
        ) : null}

        <div className="grid gap-4 sm:grid-cols-[1fr_auto_auto] sm:items-end">
          <div>
            <label
              htmlFor="invite-email"
              className="block text-sm font-medium text-slate-900"
            >
              Email address
            </label>
            <input
              id="invite-email"
              type="email"
              value={email}
              onChange={(event) => setEmail(event.target.value)}
              onBlur={() => setTouched(true)}
              aria-invalid={showEmailInvalid || undefined}
              placeholder="colleague@example.com"
              className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
            />
          </div>

          <div>
            <label
              htmlFor="invite-role"
              className="block text-sm font-medium text-slate-900"
            >
              Role
            </label>
            <select
              id="invite-role"
              value={role}
              onChange={(event) => setRole(event.target.value as TenantRole)}
              className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900"
            >
              {allowedRoles.map((option) => (
                <option key={option} value={option}>
                  {option}
                </option>
              ))}
            </select>
          </div>

          <button
            type="submit"
            disabled={pending}
            className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
          >
            {pending ? 'Sending…' : 'Send invite'}
          </button>
        </div>
      </form>
    </section>
  )
}
