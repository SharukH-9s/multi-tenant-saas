export type CitationSegment =
  | { type: 'text'; value: string }
  | { type: 'citation'; sourceId: string; index: number }

export function parseCitationSegments(
  text: string,
  allowedSourceIds: ReadonlySet<string>,
): CitationSegment[] {
  const segments: CitationSegment[] = []
  const pattern = /\[(S(\d+))(?:,\s*(S\d+))*\]/g
  let cursor = 0
  for (const match of text.matchAll(pattern)) {
    const full = match[0]
    const index = match.index ?? 0
    if (index > cursor) {
      segments.push({ type: 'text', value: text.slice(cursor, index) })
    }
    const ids = full
      .slice(1, -1)
      .split(',')
      .map((value) => value.trim())
    for (const sourceId of ids) {
      if (allowedSourceIds.has(sourceId)) {
        segments.push({
          type: 'citation',
          sourceId,
          index: Number(sourceId.slice(1)),
        })
      } else {
        segments.push({ type: 'text', value: `[${sourceId}]` })
      }
    }
    cursor = index + full.length
  }
  if (cursor < text.length) {
    segments.push({ type: 'text', value: text.slice(cursor) })
  }
  return segments
}
