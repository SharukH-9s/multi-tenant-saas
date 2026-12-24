import { useMemo, useState, type FormEvent } from 'react'
import {
  useInfiniteQuery,
  useMutation,
  useQueryClient,
} from '@tanstack/react-query'
import { ConfirmDialog } from '../../components/ConfirmDialog'
import { ErrorBanner } from '../../components/ErrorBanner'
import type { ConversationCursor, ConversationSummary } from '../../lib/api/types'
import { formatDateTime } from '../../lib/format'
import {
  conversationDetailKey,
  conversationsListKey,
  deleteConversation,
  listConversations,
  renameConversation,
} from './conversationsApi'

export function ConversationSidebar({
  tenantId,
  activeConversationId,
  onSelectConversation,
  onNewChat,
  onDeletedActive,
}: {
  tenantId: string
  activeConversationId: string | null
  onSelectConversation: (conversationId: string) => void
  onNewChat: () => void
  onDeletedActive: () => void
}) {
  const queryClient = useQueryClient()
  const [editingId, setEditingId] = useState<string | null>(null)
  const [draftTitle, setDraftTitle] = useState('')
  const [renameError, setRenameError] = useState<string | null>(null)
  const [confirmDeleteTarget, setConfirmDeleteTarget] =
    useState<ConversationSummary | null>(null)

  const listQuery = useInfiniteQuery({
    queryKey: conversationsListKey(tenantId),
    queryFn: ({ pageParam }) =>
      listConversations(tenantId, {
        cursor: pageParam as ConversationCursor | undefined,
        limit: 20,
      }),
    initialPageParam: undefined as ConversationCursor | undefined,
    getNextPageParam: (lastPage) => lastPage.next_cursor ?? undefined,
  })

  const items = useMemo(
    () => listQuery.data?.pages.flatMap((page) => page.items) ?? [],
    [listQuery.data],
  )

  const renameMutation = useMutation({
    mutationFn: ({ id, title }: { id: string; title: string }) =>
      renameConversation(tenantId, id, { title }),
    onSuccess: async (updated) => {
      setEditingId(null)
      setRenameError(null)
      await Promise.all([
        queryClient.invalidateQueries({
          queryKey: conversationsListKey(tenantId),
        }),
        queryClient.invalidateQueries({
          queryKey: conversationDetailKey(tenantId, updated.id),
        }),
      ])
    },
    onError: (err) => {
      setRenameError(
        err instanceof Error ? err.message : 'Failed to rename conversation.',
      )
    },
  })

  const deleteMutation = useMutation({
    mutationFn: (id: string) => deleteConversation(tenantId, id),
    onSuccess: async (_data, deletedId) => {
      setConfirmDeleteTarget(null)
      queryClient.removeQueries({
        queryKey: conversationDetailKey(tenantId, deletedId),
      })
      await queryClient.invalidateQueries({
        queryKey: conversationsListKey(tenantId),
      })
      if (activeConversationId === deletedId) {
        onDeletedActive()
      }
    },
  })

  const startRename = (conv: ConversationSummary) => {
    setEditingId(conv.id)
    setDraftTitle(conv.title)
    setRenameError(null)
  }

  const submitRename = (event: FormEvent, id: string) => {
    event.preventDefault()
    const trimmed = draftTitle.trim()
    if (!trimmed || trimmed.length > 200) {
      setRenameError('Title must be between 1 and 200 characters.')
      return
    }
    renameMutation.mutate({ id, title: trimmed })
  }

  return (
    <aside
      aria-label="Conversation history"
      className="flex flex-col rounded-lg border border-slate-200 bg-white p-3 lg:w-72 lg:shrink-0"
    >
      <button
        type="button"
        onClick={onNewChat}
        className="w-full rounded-md bg-blue-700 px-3 py-2 text-sm font-medium text-white hover:bg-blue-800"
      >
        + New chat
      </button>

      {listQuery.isError && listQuery.error instanceof Error ? (
        <div className="mt-3">
          <ErrorBanner
            error={listQuery.error}
            onRetry={() => void listQuery.refetch()}
          />
        </div>
      ) : null}

      {deleteMutation.isError && deleteMutation.error instanceof Error ? (
        <div className="mt-3">
          <ErrorBanner error={deleteMutation.error} />
        </div>
      ) : null}

      <div className="mt-3 max-h-[28rem] space-y-1.5 overflow-y-auto pr-1">
        {listQuery.isLoading ? (
          <p className="px-2 py-3 text-xs text-slate-600">
            Loading conversations…
          </p>
        ) : items.length === 0 ? (
          <p className="px-2 py-3 text-xs text-slate-600">
            No saved conversations yet. Ask a question to start one.
          </p>
        ) : (
          items.map((conv) => {
            const isActive = conv.id === activeConversationId
            const isEditing = editingId === conv.id
            return (
              <div
                key={conv.id}
                className={`rounded-md border p-2 transition-colors ${
                  isActive
                    ? 'border-blue-300 bg-blue-50'
                    : 'border-slate-200 bg-slate-50 hover:bg-slate-100'
                }`}
              >
                {isEditing ? (
                  <form
                    className="space-y-2"
                    onSubmit={(event) => submitRename(event, conv.id)}
                  >
                    <label className="sr-only" htmlFor={`rename-${conv.id}`}>
                      Conversation title
                    </label>
                    <input
                      id={`rename-${conv.id}`}
                      type="text"
                      maxLength={200}
                      value={draftTitle}
                      onChange={(event) => setDraftTitle(event.target.value)}
                      className="w-full rounded border border-slate-300 bg-white px-2 py-1 text-xs text-slate-900"
                    />
                    {renameError ? (
                      <p role="alert" className="text-xs text-red-700">
                        {renameError}
                      </p>
                    ) : null}
                    <div className="flex gap-2">
                      <button
                        type="submit"
                        disabled={renameMutation.isPending}
                        className="rounded bg-blue-700 px-2 py-1 text-xs font-medium text-white hover:bg-blue-800"
                      >
                        Save
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          setEditingId(null)
                          setRenameError(null)
                        }}
                        className="rounded border border-slate-300 bg-white px-2 py-1 text-xs font-medium text-slate-700 hover:bg-slate-50"
                      >
                        Cancel
                      </button>
                    </div>
                  </form>
                ) : (
                  <div>
                    <button
                      type="button"
                      onClick={() => onSelectConversation(conv.id)}
                      aria-current={isActive ? 'true' : undefined}
                      className="w-full text-left"
                    >
                      <p className="truncate text-sm font-medium text-slate-900">
                        {conv.title}
                      </p>
                      <p className="mt-0.5 text-xs text-slate-600">
                        {formatDateTime(conv.updated_at)}
                      </p>
                    </button>
                    <div className="mt-2 flex items-center gap-2">
                      <button
                        type="button"
                        onClick={() => startRename(conv)}
                        aria-label={`Rename ${conv.title}`}
                        className="rounded border border-slate-300 bg-white px-2 py-0.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
                      >
                        Rename
                      </button>
                      <button
                        type="button"
                        onClick={() => setConfirmDeleteTarget(conv)}
                        aria-label={`Delete ${conv.title}`}
                        className="rounded border border-red-200 bg-white px-2 py-0.5 text-xs font-medium text-red-700 hover:bg-red-50"
                      >
                        Delete
                      </button>
                    </div>
                  </div>
                )}
              </div>
            )
          })
        )}
      </div>

      {listQuery.hasNextPage ? (
        <button
          type="button"
          onClick={() => void listQuery.fetchNextPage()}
          disabled={listQuery.isFetchingNextPage}
          className="mt-3 w-full rounded-md border border-slate-300 bg-white px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-50"
        >
          {listQuery.isFetchingNextPage ? 'Loading…' : 'Load more'}
        </button>
      ) : null}

      <ConfirmDialog
        open={confirmDeleteTarget !== null}
        title="Delete conversation"
        description={
          confirmDeleteTarget
            ? `Delete "${confirmDeleteTarget.title}" and all of its messages? This action cannot be undone.`
            : ''
        }
        confirmLabel={deleteMutation.isPending ? 'Deleting…' : 'Delete'}
        onConfirm={() => {
          if (confirmDeleteTarget) {
            deleteMutation.mutate(confirmDeleteTarget.id)
          }
        }}
        onCancel={() => setConfirmDeleteTarget(null)}
      />
    </aside>
  )
}
