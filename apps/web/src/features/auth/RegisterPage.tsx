import { useState, type FormEvent } from 'react'
import { Link, useNavigate } from 'react-router-dom'
import { ErrorBanner } from '../../components/ErrorBanner'
import { validateEmail, validatePassword } from '../../lib/validation'
import { useAuth } from './AuthContext'

export function RegisterPage() {
  const { register } = useAuth()
  const navigate = useNavigate()
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [emailTouched, setEmailTouched] = useState(false)
  const [passwordTouched, setPasswordTouched] = useState(false)
  const [submitted, setSubmitted] = useState(false)
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<Error | null>(null)

  const emailError = validateEmail(email)
  const passwordError = validatePassword(password)
  const showEmailInvalid = (emailTouched || submitted) && Boolean(emailError)
  const showPasswordInvalid =
    (passwordTouched || submitted) && Boolean(passwordError)

  const handleSubmit = async (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault()
    setSubmitted(true)
    if (emailError || passwordError) {
      setError(
        new Error(
          emailError ?? passwordError ?? 'Invalid registration details',
        ),
      )
      return
    }
    setPending(true)
    setError(null)
    try {
      const outcome = await register(email.trim().toLowerCase(), password)
      if (outcome === 'authenticated') {
        navigate('/tenants', { state: { autoSelect: true } })
      }
    } catch (caught) {
      setError(
        caught instanceof Error ? caught : new Error('Registration failed'),
      )
    } finally {
      setPending(false)
    }
  }

  return (
    <section className="mx-auto max-w-md rounded-xl border border-slate-200 bg-white p-6 shadow-sm">
      <h1 className="text-2xl font-bold text-slate-900">Create account</h1>
      {error ? (
        <div className="mt-4">
          <ErrorBanner error={error} />
        </div>
      ) : null}
      <form className="mt-6 space-y-4" onSubmit={handleSubmit} noValidate>
        <div>
          <label
            className="block text-sm font-medium text-slate-900"
            htmlFor="register-email"
          >
            Email
          </label>
          <input
            id="register-email"
            type="email"
            autoComplete="email"
            value={email}
            onChange={(event) => setEmail(event.target.value)}
            onBlur={() => setEmailTouched(true)}
            aria-invalid={showEmailInvalid || undefined}
            aria-describedby="register-email-hint"
            className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
          />
          <span id="register-email-hint" className="sr-only">
            Enter a valid email address.
          </span>
        </div>
        <div>
          <label
            className="block text-sm font-medium text-slate-900"
            htmlFor="register-password"
          >
            Password
          </label>
          <input
            id="register-password"
            type="password"
            autoComplete="new-password"
            value={password}
            onChange={(event) => setPassword(event.target.value)}
            onBlur={() => setPasswordTouched(true)}
            aria-invalid={showPasswordInvalid || undefined}
            aria-describedby="register-password-hint"
            className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
          />
          <span
            id="register-password-hint"
            className="mt-1 block text-xs text-slate-600"
          >
            12–128 characters
          </span>
        </div>
        <button
          type="submit"
          disabled={pending}
          className="w-full rounded-md bg-blue-700 px-4 py-2.5 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
        >
          {pending ? 'Creating account…' : 'Create account'}
        </button>
      </form>
      <p className="mt-4 text-sm text-slate-600">
        Already have an account?{' '}
        <Link className="font-medium text-blue-700 underline" to="/login">
          Sign in
        </Link>
      </p>
    </section>
  )
}
