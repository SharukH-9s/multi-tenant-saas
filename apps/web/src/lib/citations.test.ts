import { describe, expect, it } from 'vitest'
import { parseCitationSegments } from './citations'

describe('citation tokenizer', () => {
  it('creates verified citation segments', () => {
    const segments = parseCitationSegments(
      'Use [S1] and [S1, S2].',
      new Set(['S1', 'S2']),
    )

    expect(segments).toContainEqual({
      type: 'citation',
      sourceId: 'S1',
      index: 1,
    })
    expect(segments).toContainEqual({
      type: 'citation',
      sourceId: 'S2',
      index: 2,
    })
  })

  it('keeps unverified and normal brackets as text', () => {
    const segments = parseCitationSegments('[S99] [11] [note]', new Set(['S1']))

    expect(
      segments
        .map((segment) =>
          segment.type === 'text' ? segment.value : `[${segment.sourceId}]`,
        )
        .join(''),
    ).toContain('[S99]')
    expect(
      segments
        .map((segment) =>
          segment.type === 'text' ? segment.value : `[${segment.sourceId}]`,
        )
        .join(''),
    ).toContain('[11]')
  })
})
