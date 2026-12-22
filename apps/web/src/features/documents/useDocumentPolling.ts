import { useEffect, useRef } from 'react'
import { useQueryClient, type InfiniteData } from '@tanstack/react-query'
import type { DocumentResponse, DocumentStatus } from '../../lib/api/types'
import {
  documentsListPrefix,
  getDocumentStatus,
  pickerKey,
  type DocumentPage,
} from './api'

export const POLL_DELAYS_MS = [2_000, 3_000, 5_000, 8_000, 10_000] as const
const MAX_CONCURRENT_POLLS = 5
const ACTIVE_STATUSES = new Set<DocumentStatus>([
  'pending',
  'processing',
  'retry_scheduled',
])

export function nextPollDelay(
  previousIndex: number,
  statusChanged: boolean,
): number {
  if (statusChanged) return POLL_DELAYS_MS[0] ?? 2_000
  return (
    POLL_DELAYS_MS[Math.min(previousIndex + 1, POLL_DELAYS_MS.length - 1)] ??
    10_000
  )
}

interface TrackedState {
  delayIndex: number
  status: DocumentStatus
  chunkCount: number
  failureCode: string | null | undefined
  updatedAt: string
}

export function useDocumentPolling(
  tenantId: string,
  documents: DocumentResponse[],
) {
  const queryClient = useQueryClient()
  const trackedMetaRef = useRef<Map<string, TrackedState>>(new Map())

  const activeDocs = documents.filter((doc) => ACTIVE_STATUSES.has(doc.status))
  const activeIdsKey = activeDocs
    .map((doc) => doc.id)
    .sort()
    .join(',')

  // Keep latest known metadata synced inside an effect without re-triggering timers
  const latestDocsRef = useRef<Map<string, DocumentResponse>>(new Map())
  useEffect(() => {
    latestDocsRef.current = new Map(
      documents
        .filter((doc) => ACTIVE_STATUSES.has(doc.status))
        .map((doc) => [doc.id, doc]),
    )
  }, [documents])

  useEffect(() => {
    const activeIds = activeIdsKey ? activeIdsKey.split(',') : []
    const activeSet = new Set(activeIds)

    // Prune tracking metadata for documents that left the active set
    for (const id of trackedMetaRef.current.keys()) {
      if (!activeSet.has(id)) {
        trackedMetaRef.current.delete(id)
      }
    }
    for (const id of activeIds) {
      if (!trackedMetaRef.current.has(id)) {
        const doc = latestDocsRef.current.get(id)
        if (doc) {
          trackedMetaRef.current.set(id, {
            delayIndex: 0,
            status: doc.status,
            chunkCount: doc.chunk_count,
            failureCode: doc.failure_code,
            updatedAt: doc.updated_at,
          })
        }
      }
    }

    if (!tenantId || activeIds.length === 0) return

    let cancelled = false
    const timers = new Map<string, number>()
    const queue: string[] = []
    const inQueue = new Set<string>()
    let inFlight = 0

    const clearAllTimers = () => {
      timers.forEach((timer) => window.clearTimeout(timer))
      timers.clear()
      queue.length = 0
      inQueue.clear()
    }

    const scheduleDoc = (docId: string, delayMs: number) => {
      if (cancelled || document.visibilityState === 'hidden') return
      if (!trackedMetaRef.current.has(docId)) return
      const existing = timers.get(docId)
      if (existing !== undefined) window.clearTimeout(existing)
      const timer = window.setTimeout(() => {
        timers.delete(docId)
        enqueue(docId)
      }, delayMs)
      timers.set(docId, timer)
    }

    const drainQueue = () => {
      while (
        !cancelled &&
        document.visibilityState !== 'hidden' &&
        inFlight < MAX_CONCURRENT_POLLS &&
        queue.length > 0
      ) {
        const docId = queue.shift()!
        inQueue.delete(docId)
        void pollOne(docId)
      }
    }

    const enqueue = (docId: string) => {
      if (cancelled || document.visibilityState === 'hidden') return
      if (!trackedMetaRef.current.has(docId) || inQueue.has(docId)) return
      inQueue.add(docId)
      queue.push(docId)
      drainQueue()
    }

    const pollOne = async (docId: string) => {
      const prev = trackedMetaRef.current.get(docId)
      if (!prev) return
      inFlight += 1
      try {
        const next = await getDocumentStatus(tenantId, docId)
        if (cancelled) return

        const changed =
          prev.status !== next.status ||
          prev.chunkCount !== next.chunk_count ||
          prev.failureCode !== next.failure_code ||
          prev.updatedAt !== next.updated_at

        if (changed) {
          queryClient.setQueriesData<InfiniteData<DocumentPage>>(
            { queryKey: documentsListPrefix(tenantId) },
            (current) => {
              if (!current || !Array.isArray(current.pages)) return current
              return {
                ...current,
                pages: current.pages.map((page) => ({
                  ...page,
                  documents: page.documents.map((doc) =>
                    doc.id === docId
                      ? {
                          ...doc,
                          status: next.status,
                          chunk_count: next.chunk_count,
                          failure_code: next.failure_code,
                          updated_at: next.updated_at,
                        }
                      : doc,
                  ),
                })),
              }
            },
          )
        }

        if (next.status === 'ready' || next.status === 'failed') {
          trackedMetaRef.current.delete(docId)
          if (next.status === 'ready') {
            void queryClient.invalidateQueries({
              queryKey: pickerKey(tenantId),
            })
          }
          return
        }

        const nextDelayIndex = changed
          ? 0
          : Math.min(prev.delayIndex + 1, POLL_DELAYS_MS.length - 1)
        const delayMs = nextPollDelay(prev.delayIndex, changed)
        trackedMetaRef.current.set(docId, {
          delayIndex: nextDelayIndex,
          status: next.status,
          chunkCount: next.chunk_count,
          failureCode: next.failure_code,
          updatedAt: next.updated_at,
        })
        scheduleDoc(docId, delayMs)
      } catch {
        if (cancelled) return
        const nextDelayIndex = Math.min(
          prev.delayIndex + 1,
          POLL_DELAYS_MS.length - 1,
        )
        const delayMs = nextPollDelay(prev.delayIndex, false)
        trackedMetaRef.current.set(docId, {
          ...prev,
          delayIndex: nextDelayIndex,
        })
        scheduleDoc(docId, delayMs)
      } finally {
        inFlight -= 1
        drainQueue()
      }
    }

    const startAll = () => {
      if (cancelled || document.visibilityState === 'hidden') return
      for (const id of activeIds) {
        if (trackedMetaRef.current.has(id)) {
          const meta = trackedMetaRef.current.get(id)!
          const initialDelay = POLL_DELAYS_MS[meta.delayIndex] ?? 2_000
          scheduleDoc(id, initialDelay)
        }
      }
    }

    const handleVisibility = () => {
      if (document.visibilityState === 'hidden') {
        clearAllTimers()
      } else if (document.visibilityState === 'visible') {
        clearAllTimers()
        for (const id of activeIds) {
          if (trackedMetaRef.current.has(id)) {
            enqueue(id)
          }
        }
      }
    }

    startAll()
    document.addEventListener('visibilitychange', handleVisibility)

    return () => {
      cancelled = true
      document.removeEventListener('visibilitychange', handleVisibility)
      clearAllTimers()
    }
  }, [tenantId, activeIdsKey, queryClient])
}
