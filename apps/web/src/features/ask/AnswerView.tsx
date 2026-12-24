import { parseCitationSegments } from '../../lib/citations'
import type { SourceCitation } from '../../lib/api/types'

export function AnswerView({
  text,
  sources,
  idPrefix = '',
}: {
  text: string
  sources: SourceCitation[]
  idPrefix?: string
}) {
  const allowed = new Set(sources.map((source) => source.source_id))
  const segments = parseCitationSegments(text, allowed)

  const scrollToSource = (sourceId: string) => {
    document
      .getElementById(`${idPrefix}source-${sourceId}`)
      ?.scrollIntoView({
        block: 'center',
      })
  }

  return (
    <div className="whitespace-pre-wrap text-sm leading-7 text-slate-800">
      {segments.map((segment, index) =>
        segment.type === 'citation' ? (
          <button
            key={`${segment.sourceId}-${index}`}
            type="button"
            onClick={() => scrollToSource(segment.sourceId)}
            className="mx-0.5 inline rounded bg-blue-100 px-1 py-0.5 align-baseline text-xs font-semibold text-blue-800"
          >
            [{segment.sourceId}]
          </button>
        ) : (
          <span key={`text-${index}`}>{segment.value}</span>
        ),
      )}
    </div>
  )
}
