import { Link } from 'react-router-dom'
import type { SourceCitation } from '../../lib/api/types'

export function SourceCardList({
  tenantId,
  sources,
  idPrefix = '',
}: {
  tenantId: string
  sources: SourceCitation[]
  idPrefix?: string
}) {
  if (sources.length === 0) return null
  return (
    <aside className="space-y-3" aria-label="Answer sources">
      {sources.map((source) => {
        const heading =
          source.heading_path.length > 0
            ? source.heading_path.join(' › ')
            : source.heading
        const pages =
          source.page_start === null
            ? null
            : source.page_end === null || source.page_end === source.page_start
              ? `p. ${source.page_start}`
              : `pp. ${source.page_start}–${source.page_end}`
        return (
          <article
            id={`${idPrefix}source-${source.source_id}`}
            key={source.chunk_id}
            className="rounded-lg border border-slate-200 bg-slate-50 p-3"
          >
            <p className="text-xs font-semibold text-blue-700">
              [{source.source_id}]
            </p>
            <Link
              to={`/t/${tenantId}/documents?highlight=${source.document_id}`}
              className="mt-1 block font-medium text-slate-900 underline"
            >
              {source.title}
            </Link>
            {heading ? (
              <p className="mt-1 text-xs text-slate-600">{heading}</p>
            ) : null}
            {pages ? (
              <p className="mt-1 text-xs text-slate-500">{pages}</p>
            ) : null}
          </article>
        )
      })}
    </aside>
  )
}
