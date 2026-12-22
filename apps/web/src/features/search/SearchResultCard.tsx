import { Link } from 'react-router-dom'
import type { SearchResultItem } from '../../lib/api/types'

export function SearchResultCard({
  tenantId,
  result,
}: {
  tenantId: string
  result: SearchResultItem
}) {
  const page =
    result.page_start === null
      ? null
      : result.page_end === null || result.page_end === result.page_start
        ? `p. ${result.page_start}`
        : `pp. ${result.page_start}–${result.page_end}`

  return (
    <article className="rounded-lg border border-slate-200 bg-white p-4">
      <Link
        to={`/t/${tenantId}/documents?highlight=${result.document_id}`}
        className="font-semibold text-blue-700 underline"
      >
        {result.document_title}
      </Link>
      {result.heading ? (
        <p className="mt-1 text-sm text-slate-500">{result.heading}</p>
      ) : null}
      {page ? <p className="mt-1 text-xs text-slate-500">{page}</p> : null}
      <p className="mt-3 whitespace-pre-wrap text-sm text-slate-800">
        {result.snippet}
      </p>
      {result.vector_rank !== null || result.lexical_rank !== null ? (
        <p className="mt-3 text-xs text-slate-500">
          {result.vector_rank !== null
            ? `Vector rank ${result.vector_rank}`
            : ''}
          {result.vector_rank !== null && result.lexical_rank !== null
            ? ' · '
            : ''}
          {result.lexical_rank !== null
            ? `Lexical rank ${result.lexical_rank}`
            : ''}
        </p>
      ) : null}
    </article>
  )
}
