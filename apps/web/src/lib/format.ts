export function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  const unitIndex = Math.min(
    Math.floor(Math.log(bytes) / Math.log(1024)),
    units.length - 1,
  )
  const value = bytes / 1024 ** unitIndex
  return `${value.toFixed(unitIndex === 0 ? 0 : 1)} ${units[unitIndex]}`
}

export function formatFailureCode(code: string | null | undefined): string {
  const labels: Record<string, string> = {
    PARSE_FAILED: 'Document could not be parsed',
    DOCUMENT_EMPTY: 'No extractable text was found',
    DOCUMENT_TOO_LARGE: 'Document exceeds processing limits',
    UNSUPPORTED_FORMAT: 'Unsupported document format',
    OBJECT_MISSING: 'Stored document is missing',
    OBJECT_CORRUPT: 'Stored document is corrupted',
    EMBEDDING_REJECTED: 'Embedding provider rejected the document',
    EMBEDDING_INVALID_RESPONSE:
      'Embedding provider returned an invalid response',
    ATTEMPTS_EXHAUSTED: 'Processing attempts were exhausted',
    STORAGE_UNAVAILABLE: 'Temporary storage unavailable',
    EMBEDDING_UNAVAILABLE: 'Temporary embedding service unavailable',
    DATABASE_UNAVAILABLE: 'Temporary database unavailable',
    PARSER_UNAVAILABLE: 'Temporary document parser unavailable',
    PARSE_TIMEOUT: 'Document parsing timed out',
    INTERNAL_ERROR: 'Temporary processing error',
  }
  return code ? (labels[code] ?? 'Document processing failed') : 'No failure'
}

export function formatNumber(value: number): string {
  return new Intl.NumberFormat('en-US').format(value)
}

export function formatUsd(value: number): string {
  if (value === 0) return '$0.00'
  if (value < 0.01) return `$${value.toFixed(6)}`
  return `$${value.toFixed(4)}`
}

export function formatDateTime(iso: string): string {
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  return date.toLocaleString()
}
