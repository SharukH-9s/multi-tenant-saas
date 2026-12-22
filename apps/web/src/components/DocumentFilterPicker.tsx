import { useMemo, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'
import { listDocuments, type DocumentCursor } from '../lib/api/documents'
import type { DocumentResponse } from '../lib/api/types'

export function DocumentFilterPicker({
  tenantId,
  selectedIds,
  onChange,
}: {
  tenantId: string
  selectedIds: string[]
  onChange: (ids: string[]) => void
}) {
  const [filter, setFilter] = useState('')
  const query = useInfiniteQuery({
    queryKey: ['tenant', tenantId, 'documents', 'picker'],
    queryFn: ({ pageParam }) =>
      listDocuments({
        tenantId,
        status: 'ready',
        cursor: pageParam as DocumentCursor | undefined,
        pageSize: 99,
      }),
    initialPageParam: undefined as DocumentCursor | undefined,
    getNextPageParam: (lastPage) => lastPage.nextCursor ?? undefined,
    enabled: Boolean(tenantId),
  })

  const allDocuments = useMemo(
    () => query.data?.pages.flatMap((page) => page.documents) ?? [],
    [query.data],
  )

  const visible = useMemo(() => {
    const documents: DocumentResponse[] = allDocuments
    const needle = filter.trim().toLowerCase()
    if (!needle) return documents
    return documents.filter((document) =>
      document.title.toLowerCase().includes(needle),
    )
  }, [allDocuments, filter])

  const toggle = (documentId: string) => {
    if (selectedIds.includes(documentId)) {
      onChange(selectedIds.filter((id) => id !== documentId))
      return
    }
    if (selectedIds.length < 100) onChange([...selectedIds, documentId])
  }

  return (
    <fieldset className="rounded-lg border border-slate-200 bg-white p-4">
      <legend className="px-1 text-sm font-medium text-slate-900">
        Document filter
      </legend>
      <div className="flex flex-wrap items-center gap-2">
        <input
          type="search"
          aria-label="Filter ready documents"
          value={filter}
          onChange={(event) => setFilter(event.target.value)}
          placeholder="Filter ready documents"
          className="min-w-0 flex-1 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm text-slate-900"
        />
        {selectedIds.length > 0 ? (
          <button
            type="button"
            onClick={() => onChange([])}
            className="rounded-md border border-slate-300 bg-white px-2.5 py-2 text-xs font-medium text-slate-700 hover:bg-slate-50"
          >
            Clear ({selectedIds.length})
          </button>
        ) : null}
      </div>
      {query.isLoading ? (
        <p className="mt-3 text-sm text-slate-600">Loading ready documents…</p>
      ) : query.isError ? (
        <p role="alert" className="mt-3 text-sm text-red-700">
          Could not load ready documents.
        </p>
      ) : (
        <div className="mt-3 max-h-48 space-y-2 overflow-y-auto">
          {visible.map((document) => (
            <label
              key={document.id}
              className="flex cursor-pointer items-center gap-2 text-sm text-slate-800"
            >
              <input
                type="checkbox"
                checked={selectedIds.includes(document.id)}
                onChange={() => toggle(document.id)}
              />
              <span>{document.title}</span>
            </label>
          ))}
          {visible.length === 0 ? (
            <p className="text-sm text-slate-600">
              No matching ready documents.
            </p>
          ) : null}
        </div>
      )}
      {query.hasNextPage ? (
        <button
          type="button"
          disabled={query.isFetchingNextPage}
          onClick={() => void query.fetchNextPage()}
          className="mt-3 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50 disabled:opacity-60"
        >
          {query.isFetchingNextPage ? 'Loading more…' : 'Load more documents'}
        </button>
      ) : null}
      <p className="mt-2 text-xs text-slate-600">
        Empty selection searches all authorized ready documents (up to 100
        selected).
      </p>
    </fieldset>
  )
}
