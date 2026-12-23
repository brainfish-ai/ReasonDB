import { useState } from 'react'
import { useQueryStore, type SavedQuery } from '@/stores/queryStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { ConfirmDialog } from '@/components/ui/ConfirmDialog'
import { EmptyState } from '@/components/ui/EmptyState'
import { Input } from '@/components/ui/Input'
import { ContextMenu, MenuButton, type MenuAction } from '@/components/ui/Menu'
import { SaveQueryDialog } from './SaveQueryDialog'
import { RqlText } from './RqlText'

export function SavedQueries({ onSelectQuery }: { onSelectQuery: (query: string) => void }) {
  const { savedQueries, deleteSavedQuery } = useQueryStore()
  const connections = useConnectionStore((state) => state.connections)
  const [search, setSearch] = useState('')
  const [deleting, setDeleting] = useState<SavedQuery | null>(null)
  const [editing, setEditing] = useState<SavedQuery | undefined>()

  if (savedQueries.length === 0) {
    return <EmptyState title="No saved queries">Save one from the query editor to reuse it.</EmptyState>
  }

  const needle = search.trim().toLowerCase()
  const visible = savedQueries.filter((item) =>
    [item.name, item.query, item.description].some((text) => text?.toLowerCase().includes(needle)),
  )

  const getActions = (item: SavedQuery): MenuAction[] => [
    { label: 'Open in editor', onSelect: () => onSelectQuery(item.query) },
    { label: 'Rename', onSelect: () => setEditing(item) },
    { label: 'Delete', onSelect: () => setDeleting(item), destructive: true, separated: true },
  ]

  return (
    <>
      <div className="border-b border-border p-2">
        <Input
          type="search"
          placeholder="Search"
          aria-label="Search saved queries"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="h-7 px-2 text-xs"
        />
      </div>
      {visible.length === 0 && <p className="px-3 py-3 text-[13px] text-overlay-0">No matches</p>}
      <ul className="divide-y divide-border">
        {visible.map((item) => {
          const connection = connections.find((candidate) => candidate.id === item.connectionId)
          return (
            <ContextMenu key={item.id} actions={getActions(item)}>
              <li className="relative hover:bg-surface-0">
                <button
                  type="button"
                  onClick={() => onSelectQuery(item.query)}
                  title="Open in editor"
                  className="focus-inset block w-full py-2.5 pl-3 pr-10 text-left"
                >
                  <span className="block truncate text-[13px] font-medium text-text">{item.name}</span>
                  {item.description && (
                    <span className="mt-0.5 line-clamp-2 text-xs text-overlay-0">{item.description}</span>
                  )}
                  <span className="mt-1 line-clamp-2 break-words font-mono text-xs leading-[18px] text-subtext-0">
                    <RqlText query={item.query} />
                  </span>
                  {connection && <span className="mt-1 block text-xs text-overlay-0">{connection.name}</span>}
                </button>
                <MenuButton
                  label={`Actions for ${item.name}`}
                  actions={getActions(item)}
                  className="absolute right-2 top-2"
                />
              </li>
            </ContextMenu>
          )
        })}
      </ul>

      <SaveQueryDialog
        open={editing !== undefined}
        onOpenChange={(open) => !open && setEditing(undefined)}
        editingQuery={editing}
      />
      <ConfirmDialog
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        title={`Delete ${deleting?.name}?`}
        confirmLabel="Delete query"
        onConfirm={() => deleteSavedQuery(deleting!.id)}
      >
        This cannot be undone.
      </ConfirmDialog>
    </>
  )
}
