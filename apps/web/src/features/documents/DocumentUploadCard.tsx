import { useRef, useState, type DragEvent, type RefObject } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ErrorBanner } from '../../components/ErrorBanner'
import { ApiError } from '../../lib/api/errors'
import { uploadDocumentFile } from '../../lib/api/upload'
import type { TenantRole } from '../../lib/api/types'

const MAX_UPLOAD_BYTES = 20_971_520

export function DocumentUploadCard({
  tenantId,
  role,
  fileInputRef,
}: {
  tenantId: string
  role: TenantRole
  fileInputRef?: RefObject<HTMLInputElement | null>
}) {
  const queryClient = useQueryClient()
  const internalRef = useRef<HTMLInputElement>(null)
  const inputRef = fileInputRef ?? internalRef
  const abortRef = useRef<AbortController | null>(null)
  const [title, setTitle] = useState('')
  const [progress, setProgress] = useState<number | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [error, setError] = useState<Error | null>(null)
  const [dragging, setDragging] = useState(false)

  if (role === 'viewer') return null

  const upload = async (file: File) => {
    setError(null)
    setNotice(null)
    const extension = file.name.split('.').at(-1)?.toLowerCase()
    if (!extension || !['pdf', 'txt', 'md', 'markdown'].includes(extension)) {
      setError(new Error('Choose a PDF, TXT, MD, or Markdown file.'))
      return
    }
    if (file.size === 0) {
      setError(new Error('The selected file is empty.'))
      return
    }
    if (file.size > MAX_UPLOAD_BYTES) {
      setError(new Error('The selected file exceeds the 20 MiB upload limit.'))
      return
    }
    if (title.trim().length > 200) {
      setError(new Error('Title must be 200 characters or fewer.'))
      return
    }

    const controller = new AbortController()
    abortRef.current = controller
    setProgress(0)
    try {
      const result = await uploadDocumentFile({
        tenantId,
        file,
        title: title.trim() || undefined,
        signal: controller.signal,
        onProgress: setProgress,
      })
      if (result.deduplicated) {
        setNotice(
          `This file was already uploaded as "${result.document.title}" (status: ${result.document.status}).`,
        )
      } else {
        setNotice('Uploaded and queued for indexing')
      }
      await queryClient.invalidateQueries({
        queryKey: ['tenant', tenantId, 'documents'],
      })
    } catch (caught) {
      if (caught instanceof DOMException && caught.name === 'AbortError') {
        setNotice('Upload cancelled.')
      } else if (caught instanceof ApiError) {
        setError(caught)
      } else {
        setError(caught instanceof Error ? caught : new Error('Upload failed'))
      }
    } finally {
      abortRef.current = null
      setProgress(null)
      if (inputRef.current) inputRef.current.value = ''
    }
  }

  const handleDrop = (event: DragEvent<HTMLDivElement>) => {
    event.preventDefault()
    setDragging(false)
    const file = event.dataTransfer.files[0]
    if (file) void upload(file)
  }

  return (
    <section className="rounded-lg border border-slate-200 bg-white p-5">
      <h2 className="text-lg font-semibold text-slate-900">Upload document</h2>
      {error ? (
        <div className="mt-3">
          <ErrorBanner error={error} />
        </div>
      ) : null}
      {notice ? (
        <p
          role="status"
          className="mt-3 rounded-md border border-blue-200 bg-blue-50 p-3 text-sm text-blue-900"
        >
          {notice}
        </p>
      ) : null}
      <div className="mt-4">
        <label
          className="block text-sm font-medium text-slate-900"
          htmlFor="upload-title"
        >
          Title override <span className="text-slate-500">(optional)</span>
        </label>
        <input
          id="upload-title"
          value={title}
          maxLength={200}
          onChange={(event) => setTitle(event.target.value)}
          className="mt-1 w-full rounded-md border border-slate-300 bg-white px-3 py-2 text-slate-900"
          placeholder="Defaults to the filename"
        />
      </div>
      <div
        onDragOver={(event) => {
          event.preventDefault()
          setDragging(true)
        }}
        onDragLeave={() => setDragging(false)}
        onDrop={handleDrop}
        className={`mt-4 rounded-lg border-2 border-dashed p-6 text-center ${
          dragging ? 'border-blue-500 bg-blue-50' : 'border-slate-300'
        }`}
      >
        <input
          ref={inputRef}
          id="document-file"
          type="file"
          accept=".pdf,.txt,.md,.markdown"
          className="sr-only"
          onChange={(event) => {
            const file = event.target.files?.[0]
            if (file) void upload(file)
          }}
        />
        {progress !== null ? (
          <div>
            <p className="text-sm font-medium text-slate-900">
              Uploading… {progress}%
            </p>
            <div className="mt-3 h-2 overflow-hidden rounded-full bg-slate-200">
              <div
                className="h-full bg-blue-600 transition-[width]"
                style={{ width: `${progress}%` }}
              />
            </div>
            <button
              type="button"
              onClick={() => abortRef.current?.abort()}
              className="mt-3 rounded-md border border-slate-300 bg-white px-3 py-2 text-sm font-medium text-slate-700 hover:bg-slate-50"
            >
              Cancel
            </button>
          </div>
        ) : (
          <label
            htmlFor="document-file"
            className="cursor-pointer rounded-md text-sm font-medium text-blue-700 underline"
          >
            Choose a PDF, TXT, MD, or Markdown file
          </label>
        )}
      </div>
    </section>
  )
}
