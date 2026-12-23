import { useMemo, useState } from 'react'
import { CaretRight, CircleNotch } from '@phosphor-icons/react'
import { ConfirmDialog } from '@/components/ui/ConfirmDialog'
import { ContextMenu, MenuButton, type MenuAction } from '@/components/ui/Menu'
import { useConnectionStore, type Connection } from '@/stores/connectionStore'
import { formatServerUrl } from '@/lib/runtime'
import { cn } from '@/lib/utils'

interface ConnectionListProps {
  connectingId: string | null
  onEdit: (connection: Connection) => void
  onConnect: (connection: Connection) => void
}

const UNGROUPED = ''

export function ConnectionList({ connectingId, onEdit, onConnect }: ConnectionListProps) {
  const { connections, deleteConnection } = useConnectionStore()
  const [deleting, setDeleting] = useState<Connection | null>(null)
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(new Set())

  const groups = useMemo(() => {
    const byGroup = new Map<string, Connection[]>()
    for (const connection of connections) {
      const group = connection.group ?? UNGROUPED
      byGroup.set(group, [...(byGroup.get(group) ?? []), connection])
    }
    return [...byGroup.entries()]
      .map(([group, items]) => ({
        group,
        items: items.sort((a, b) => a.name.localeCompare(b.name)),
      }))
      .sort((a, b) => {
        if (a.group === UNGROUPED) return -1
        if (b.group === UNGROUPED) return 1
        return a.group.localeCompare(b.group)
      })
  }, [connections])

  const toggleGroup = (group: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (!next.delete(group)) next.add(group)
      return next
    })
  }

  if (connections.length === 0) {
    return (
      <p className="px-2 py-1 text-[13px] leading-5 text-overlay-0">
        Servers you connect to are saved here.
      </p>
    )
  }

  return (
    <div className="space-y-2">
      {groups.map(({ group, items }) => {
        const collapsed = collapsedGroups.has(group)
        return (
          <section key={group} aria-label={group || 'Connections'}>
            {group !== UNGROUPED && (
              <button
                type="button"
                onClick={() => toggleGroup(group)}
                aria-expanded={!collapsed}
                className="flex h-6 w-full items-center gap-1 rounded px-2 text-xs text-overlay-0 transition-colors duration-100 hover:text-text"
              >
                <span className="truncate">{group}</span>
                <CaretRight
                  size={10}
                  className={cn('shrink-0 transition-transform duration-100', !collapsed && 'rotate-90')}
                  aria-hidden="true"
                />
              </button>
            )}
            {!collapsed && (
              <ul>
                {items.map((connection) => (
                  <ConnectionItem
                    key={connection.id}
                    connection={connection}
                    isConnecting={connectingId === connection.id}
                    disabled={connectingId !== null}
                    onConnect={() => onConnect(connection)}
                    onEdit={() => onEdit(connection)}
                    onDelete={() => setDeleting(connection)}
                  />
                ))}
              </ul>
            )}
          </section>
        )
      })}
      <ConfirmDialog
        open={deleting !== null}
        onClose={() => setDeleting(null)}
        title={`Delete ${deleting?.name}?`}
        confirmLabel="Delete connection"
        onConfirm={() => deleteConnection(deleting!.id)}
      >
        This removes the saved address and API key from this device. The server and its data stay as they are.
      </ConfirmDialog>
    </div>
  )
}

interface ConnectionItemProps {
  connection: Connection
  isConnecting: boolean
  disabled: boolean
  onConnect: () => void
  onEdit: () => void
  onDelete: () => void
}

function ConnectionItem({ connection, isConnecting, disabled, onConnect, onEdit, onDelete }: ConnectionItemProps) {
  const actions: MenuAction[] = [
    { label: 'Connect', onSelect: onConnect },
    { label: 'Edit', onSelect: onEdit },
    { label: 'Delete', onSelect: onDelete, destructive: true, separated: true },
  ]

  return (
    <ContextMenu actions={actions}>
      <li className="group relative">
        <button
          type="button"
          onClick={onConnect}
          disabled={disabled}
          aria-busy={isConnecting || undefined}
          className="focus-inset block w-full rounded-md py-1.5 pl-2 pr-9 text-left transition-colors duration-100 group-hover:bg-surface-1/60"
        >
          <span className="block truncate text-[13px] font-medium leading-[18px] text-text">{connection.name}</span>
          <span className="block truncate font-mono text-[11px] leading-4 text-overlay-0">
            {formatServerUrl(connection)}
          </span>
        </button>
        <div className="absolute right-1.5 top-1/2 -translate-y-1/2">
          {isConnecting ? (
            <span className="flex h-6 w-6 items-center justify-center text-overlay-0">
              <CircleNotch size={14} className="animate-spin" aria-label="Connecting" />
            </span>
          ) : (
            <MenuButton
              label={`Actions for ${connection.name}`}
              actions={actions}
              className="opacity-0 focus-visible:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100 pointer-coarse:opacity-100"
            />
          )}
        </div>
      </li>
    </ContextMenu>
  )
}
