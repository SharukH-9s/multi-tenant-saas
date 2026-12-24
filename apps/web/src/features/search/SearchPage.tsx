import { useState, type FormEvent } from 'react'
import { useParams } from 'react-router-dom'
import { DocumentFilterPicker } from '../../components/DocumentFilterPicker'
import { EmptyState } from '../../components/EmptyState'
import { ErrorBanner } from '../../components/ErrorBanner'
import { validateSearchLimit, validateSearchQuery } from '../../lib/validation'
import type { SearchResponse } from '../../lib/api/types'
import { searchDocuments } from './api'
import { SearchResultCard } from './SearchResultCard'

export function SearchPage() {
  const { tenantId } = useParams()
  if (!tenantId) return null
  return <SearchWorkspace key={tenantId} tenantId={tenantId} />
}

function SearchWorkspace({ tenantId }: { tenantId: string }) {
  const [query, setQuery] = useState('')
  const [limitInput, setLimitInput] = useState('10')
  const [documentIds, setDocumentIds] = useState<string[]>([])
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<Error | null>(null)
  const [response, setResponse] = useState<SearchResponse | null>(null)

  const submit = async (event: FormEvent) => {
    event.preventDefault()
    const validationError = validateSearchQuery(query)
    if (validationError) {
      setError(new Error(validationError))
      return
    }
    const parsedLimit = Number(limitInput)
    const limitError = validateSearchLimit(parsedLimit)
    if (limitError) {
      setError(new Error(limitError))
      return
    }
    setPending(true)
    setError(null)
    try {
      const result = await searchDocuments(tenantId, {
        query: query.trim(),
        limit: parsedLimit,
        document_ids: documentIds.length ? documentIds : undefined,
      })
      setResponse(result)
    } catch (caught) {
      setError(caught instanceof Error ? caught : new Error('Search failed'))
    } finally {
      setPending(false)
    }
  }

  return (
    <div className="space-y-6">
      <div>
        <h1 className="text-2xl font-bold text-slate-900">Hybrid search</h1>
        <p className="mt-1 text-sm text-slate-600">
          Search indexed document content across this workspace.
        </p>
      </div>
      {error ? <ErrorBanner error={error} /> : null}
      <form className="space-y-4" onSubmit={submit} noValidate>
        <div>
          <label
            className="block text-sm font-medium text-slate-900"
            htmlFor="search-query"
          >
            Search query
          </label>
          <textarea
            id="search-query"
            rows={3}
            maxLength={1000}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
          />
          <p className="mt-1 text-xs text-slate-600">
            {query.trim().length}/1000
          </p>
        </div>
        <div className="max-w-xs">
          <label
            className="block text-sm font-medium text-slate-900"
            htmlFor="search-limit"
          >
            Max results (1–50)
          </label>
          <input
            id="search-limit"
            type="number"
            min={1}
            max={50}
            value={limitInput}
            onChange={(event) => setLimitInput(event.target.value)}
            className="mt-1 w-28 rounded-md border border-slate-300 bg-white px-3 py-1.5 text-sm text-slate-900"
          />
        </div>
        <DocumentFilterPicker
          tenantId={tenantId}
          selectedIds={documentIds}
          onChange={setDocumentIds}
        />
        <button
          type="submit"
          disabled={pending}
          className="rounded-md bg-blue-700 px-4 py-2 text-sm font-medium text-white hover:bg-blue-800 disabled:opacity-60"
        >
          {pending ? 'Searching…' : 'Search'}
        </button>
      </form>

      {response ? (
        <section className="space-y-4">
          {response.mode === 'lexical_only' ? (
            <p
              role="status"
              className="rounded-md border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
            >
              Showing keyword-only results because semantic search was
              temporarily unavailable.
            </p>
          ) : null}
          {response.results.length === 0 ? (
            <EmptyState
              title="No results"
              description="Try a broader query or adjust the document filter."
            />
          ) : (
            response.results.map((result) => (
              <SearchResultCard
                key={result.chunk_id}
                tenantId={tenantId}
                result={result}
              />
            ))
          )}
        </section>
      ) : null}
    </div>
  )
}
