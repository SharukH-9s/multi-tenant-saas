import { createElement, type ReactNode } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { DocumentResponse, TenantRole } from '../../lib/api/types'
import { applyPageLimit, pageKey, pickerKey } from './api'
import { canManageDocument } from './documentPermissions'
import {
  nextPollDelay,
  POLL_DELAYS_MS,
  useDocumentPolling,
} from './useDocumentPolling'

function makeDocument(
  overrides: Partial<DocumentResponse> = {},
): DocumentResponse {
  return {
    id: 'doc-1',
    title: 'Report',
    original_filename: 'report.pdf',
    content_hash: 'hash',
    mime_type: 'application/pdf',
    size_bytes: 10,
    status: 'failed',
    chunk_count: 0,
    uploaded_by: 'member-1',
    failure_code: 'PARSE_FAILED',
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    ...overrides,
  }
}

describe('document pagination', () => {
  it('uses pageSize plus one to determine hasMore', () => {
    const rows = Array.from({ length: 21 }, (_, index) =>
      makeDocument({
        id: `doc-${index}`,
        created_at: `2026-01-${String(index + 1).padStart(2, '0')}T00:00:00Z`,
      }),
    )
    const page = applyPageLimit(rows, 20)

    expect(page.documents).toHaveLength(20)
    expect(page.hasMore).toBe(true)
    expect(page.nextCursor?.after_id).toBe('doc-19')
  })

  it('clamps pageSize 100 to 99 so hasMore remains accurate within backend limit 100', () => {
    const rows = Array.from({ length: 100 }, (_, index) =>
      makeDocument({ id: `doc-${index}` }),
    )
    const page = applyPageLimit(rows, 100)

    expect(page.documents).toHaveLength(99)
    expect(page.hasMore).toBe(true)
    expect(page.nextCursor?.after_id).toBe('doc-98')
  })

  it('does not claim another page for an exact multiple', () => {
    const rows = Array.from({ length: 20 }, (_, index) =>
      makeDocument({ id: `doc-${index}` }),
    )
    const page = applyPageLimit(rows, 20)

    expect(page.hasMore).toBe(false)
    expect(page.nextCursor).toBeNull()
  })
})

describe('document permissions', () => {
  it.each([
    ['owner', 'different-user', 'member-1', true],
    ['admin', 'different-user', 'member-1', true],
    ['member', 'member-1', 'member-1', true],
    ['member', 'different-user', 'member-1', false],
    ['member', 'member-1', null, false],
    ['viewer', 'member-1', 'member-1', false],
  ] as Array<[TenantRole, string, string | null, boolean]>)(
    'applies %s role rules',
    (role, userId, uploadedBy, expected) => {
      expect(
        canManageDocument(
          role,
          userId,
          makeDocument({ uploaded_by: uploadedBy }),
        ),
      ).toBe(expected)
    },
  )
})

describe('document polling backoff & hook behavior', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'visible',
    })
  })

  it('resets on status change and caps at 10 seconds', () => {
    expect(nextPollDelay(4, true)).toBe(POLL_DELAYS_MS[0])
    expect(nextPollDelay(4, false)).toBe(POLL_DELAYS_MS[4])
  })

  it('backs off without tight-looping, survives non-infinite picker cache, pauses/resumes on visibility, and stops on ready', async () => {
    vi.useFakeTimers()
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const pendingDoc = makeDocument({
      id: 'doc-poll-1',
      status: 'pending',
      failure_code: null,
      updated_at: '2026-01-01T00:00:00Z',
    })
    queryClient.setQueryData(pageKey('tenant-1'), {
      pages: [{ documents: [pendingDoc], hasMore: false, nextCursor: null }],
      pageParams: [undefined],
    })
    // Seed a non-infinite cache entry under pickerKey to ensure no TypeError occurs
    queryClient.setQueryData(pickerKey('tenant-1'), {
      documents: [],
      hasMore: false,
      nextCursor: null,
    })

    const fetchMock = vi
      .spyOn(globalThis, 'fetch')
      // Poll 1 at t=2s: still pending (unchanged) -> next delay 3s
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            id: 'doc-poll-1',
            status: 'pending',
            chunk_count: 0,
            failure_code: null,
            updated_at: '2026-01-01T00:00:00Z',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      )
      // Poll 2 at t=5s (after 3s): processing (changed) -> next delay 2s
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            id: 'doc-poll-1',
            status: 'processing',
            chunk_count: 0,
            failure_code: null,
            updated_at: '2026-01-01T00:00:05Z',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      )
      // Poll 3 after tab becomes visible again: ready -> stops
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            id: 'doc-poll-1',
            status: 'ready',
            chunk_count: 4,
            failure_code: null,
            updated_at: '2026-01-01T00:00:10Z',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        ),
      )

    const wrapper = ({ children }: { children: ReactNode }) =>
      createElement(QueryClientProvider, { client: queryClient }, children)

    const { unmount } = renderHook(
      () => useDocumentPolling('tenant-1', [pendingDoc]),
      { wrapper },
    )

    // No immediate tight-loop call at t=0
    expect(fetchMock).toHaveBeenCalledTimes(0)

    await act(async () => {
      await vi.advanceTimersByTimeAsync(2_000)
    })
    expect(fetchMock).toHaveBeenCalledTimes(1)

    // At +2s (total 4s) backoff is 3s so still only 1 call
    await act(async () => {
      await vi.advanceTimersByTimeAsync(2_000)
    })
    expect(fetchMock).toHaveBeenCalledTimes(1)

    // At +1s (total 5s) 2nd poll runs
    await act(async () => {
      await vi.advanceTimersByTimeAsync(1_000)
    })
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Hide tab -> pauses timers
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'hidden',
    })
    act(() => {
      document.dispatchEvent(new Event('visibilitychange'))
    })
    await act(async () => {
      await vi.advanceTimersByTimeAsync(15_000)
    })
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Show tab -> resumes immediately and reaches ready
    Object.defineProperty(document, 'visibilityState', {
      configurable: true,
      value: 'visible',
    })
    await act(async () => {
      document.dispatchEvent(new Event('visibilitychange'))
      await Promise.resolve()
    })
    expect(fetchMock).toHaveBeenCalledTimes(3)

    // After terminal ready, no further polls fire
    await act(async () => {
      await vi.advanceTimersByTimeAsync(20_000)
    })
    expect(fetchMock).toHaveBeenCalledTimes(3)

    unmount()
  })
})
