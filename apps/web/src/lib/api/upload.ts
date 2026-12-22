import { refreshCoordinator } from '../auth/refreshCoordinator'
import { tokenStore } from '../auth/tokenStore'
import { parseApiError } from './errors'
import type { DocumentResponse } from './types'

export interface UploadDocumentParams {
  tenantId: string
  file: File
  title?: string
  onProgress?: (percent: number) => void
  signal?: AbortSignal
}

export interface UploadDocumentResult {
  document: DocumentResponse
  deduplicated: boolean
}

export function uploadDocumentFile(
  params: UploadDocumentParams,
): Promise<UploadDocumentResult> {
  return sendUpload(params, false)
}

function sendUpload(
  params: UploadDocumentParams,
  retried: boolean,
): Promise<UploadDocumentResult> {
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest()
    const form = new FormData()
    form.append('file', params.file)
    if (params.title?.trim()) form.append('title', params.title.trim())

    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) {
        params.onProgress?.(Math.round((event.loaded / event.total) * 100))
      }
    }

    const abortHandler = () => xhr.abort()
    params.signal?.addEventListener('abort', abortHandler, { once: true })

    xhr.onload = async () => {
      params.signal?.removeEventListener('abort', abortHandler)
      if (xhr.status === 401 && !retried) {
        void refreshCoordinator
          .refresh({ notifyOnFailure: true })
          .then((token) => {
            if (!token) {
              reject(
                parseApiError(
                  xhr.status,
                  xhr.responseText,
                  headersFromXhr(xhr),
                ),
              )
              return
            }
            sendUpload(params, true).then(resolve, reject)
          })
        return
      }

      if (xhr.status < 200 || xhr.status >= 300) {
        reject(parseApiError(xhr.status, xhr.responseText, headersFromXhr(xhr)))
        return
      }

      try {
        const document = JSON.parse(xhr.responseText) as DocumentResponse
        resolve({ document, deduplicated: xhr.status === 200 })
      } catch {
        reject(parseApiError(xhr.status, xhr.responseText, headersFromXhr(xhr)))
      }
    }

    xhr.onerror = () => {
      params.signal?.removeEventListener('abort', abortHandler)
      reject(parseApiError(503, xhr.responseText, headersFromXhr(xhr)))
    }
    xhr.onabort = () => {
      params.signal?.removeEventListener('abort', abortHandler)
      const abortError = new DOMException(
        'The upload was cancelled.',
        'AbortError',
      )
      reject(abortError)
    }

    xhr.open(
      'POST',
      `/api/v1/tenants/${encodeURIComponent(params.tenantId)}/documents`,
    )
    const token = tokenStore.get()?.accessToken
    if (token) xhr.setRequestHeader('Authorization', `Bearer ${token}`)
    xhr.send(form)
  })
}

function headersFromXhr(xhr: XMLHttpRequest): Headers {
  const headers = new Headers()
  const retryAfter = xhr.getResponseHeader('Retry-After')
  if (retryAfter) headers.set('Retry-After', retryAfter)
  return headers
}
