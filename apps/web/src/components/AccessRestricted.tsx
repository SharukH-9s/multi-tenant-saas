import { Link } from 'react-router-dom'

export function AccessRestricted({
  tenantId,
  title = 'Access restricted',
  description,
}: {
  tenantId: string
  title?: string
  description: string
}) {
  return (
    <section className="rounded-lg border border-slate-200 bg-white p-8 text-center">
      <h1 className="text-xl font-semibold text-slate-900">{title}</h1>
      <p className="mt-2 text-sm text-slate-600">{description}</p>
      <div className="mt-5">
        <Link
          to={`/t/${tenantId}/documents`}
          className="inline-block rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800"
        >
          Back to Documents
        </Link>
      </div>
    </section>
  )
}
