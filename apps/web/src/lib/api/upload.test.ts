import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { uploadDocumentFile } from './upload'

vi.mock('../auth/refreshCoordinator', () => ({
  refreshCoordinator: {
    refresh: vi.fn(),
  },
}))

class MockXMLHttpRequest {
  static instances: MockXMLHttpRequest[] = []
  status = 0
  responseText = ''
  upload: {
    onprogress: ((event: ProgressEvent) => void) | null
  } = { onprogress: null }
  onload: (() => void) | null = null
  onerror: (() => void) | null = null
  onabort: (() => void) | null = null
  sentBody: BodyInit | null = null

  constructor() {
    MockXMLHttpRequest.instances.push(this)
  }

  open() {}
  setRequestHeader() {}
  send(body: BodyInit | null) {
    this.sentBody = body
  }
  abort() {
    this.onabort?.()
  }
  getResponseHeader() {
    return null
  }
  succeed(status: number, body: object) {
    this.status = status
    this.responseText = JSON.stringify(body)
    this.onload?.()
  }
}

describe('uploadDocumentFile', () => {
  beforeEach(() => {
    MockXMLHttpRequest.instances = []
    vi.stubGlobal('XMLHttpRequest', MockXMLHttpRequest)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('distinguishes new and deduplicated uploads', async () => {
    const document = {
      id: 'doc-1',
      title: 'Report',
      original_filename: 'report.pdf',
      content_hash: 'hash',
      mime_type: 'application/pdf',
      size_bytes: 10,
      status: 'pending',
      chunk_count: 0,
      uploaded_by: null,
      created_at: '2026-01-01T00:00:00Z',
      updated_at: '2026-01-01T00:00:00Z',
    }
    const newUpload = uploadDocumentFile({
      tenantId: 'tenant-1',
      file: new File(['pdf'], 'report.pdf'),
    })
    const xhr = MockXMLHttpRequest.instances[0]
    xhr?.succeed(202, document)
    await expect(newUpload).resolves.toMatchObject({ deduplicated: false })

    const duplicate = uploadDocumentFile({
      tenantId: 'tenant-1',
      file: new File(['pdf'], 'report.pdf'),
    })
    MockXMLHttpRequest.instances[1]?.succeed(200, document)
    await expect(duplicate).resolves.toMatchObject({ deduplicated: true })
  })

  it('reports upload progress', async () => {
    const onProgress = vi.fn()
    const upload = uploadDocumentFile({
      tenantId: 'tenant-1',
      file: new File(['pdf'], 'report.pdf'),
      onProgress,
    })
    const xhr = MockXMLHttpRequest.instances[0]
    xhr?.upload.onprogress?.({
      lengthComputable: true,
      loaded: 25,
      total: 100,
    } as ProgressEvent)

    expect(onProgress).toHaveBeenCalledWith(25)
    xhr?.succeed(202, { id: 'doc-1' })
    await upload
  })

  it('supports AbortSignal cancellation', async () => {
    const controller = new AbortController()
    const upload = uploadDocumentFile({
      tenantId: 'tenant-1',
      file: new File(['pdf'], 'report.pdf'),
      signal: controller.signal,
    })
    controller.abort()
    await expect(upload).rejects.toMatchObject({ name: 'AbortError' })
  })
})
