import { useState, useEffect, useCallback } from 'react'
import {
  Table as TableIcon,
  Plus,
  MagnifyingGlass,
  ArrowClockwise,
  CircleNotch,
} from '@phosphor-icons/react'
import { useTableStore, type Table as TableType } from '@/stores/tableStore'
import { useTabsStore } from '@/stores/tabsStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { ConfirmDialog } from '@/components/ui/ConfirmDialog'
import { IconButton } from '@/components/ui/IconButton'
import { Input } from '@/components/ui/Input'
import { Notice } from '@/components/ui/Notice'
import { ContextMenu, MenuButton, type MenuAction } from '@/components/ui/Menu'
import { plural } from '@/lib/format'
import { cn } from '@/lib/utils'
import { createClientFromConnection, type TableSummary } from '@/lib/api'
import { onTablesChanged } from '@/lib/data-events'
import { CreateTableDialog } from '@/components/table/CreateTableDialog'
import { EditTableDialog } from '@/components/table/EditTableDialog'

function apiTableToStoreTable(apiTable: TableSummary): TableType {
  return {
    id: apiTable.id,
    name: apiTable.name,
    metadata: {},
    document_count: apiTable.document_count,
    total_nodes: apiTable.total_nodes,
  }
}

interface TableItemProps {
  table: TableType
  isSelected: boolean
  onSelect: () => void
  onEdit: () => void
  onDelete: () => void
}

function TableItem({ table, isSelected, onSelect, onEdit, onDelete }: TableItemProps) {
  const actions: MenuAction[] = [
    { label: 'Open', onSelect },
    { label: 'Edit', onSelect: onEdit },
    { label: 'Delete', onSelect: onDelete, destructive: true, separated: true },
  ]
  const count = table.document_count.toLocaleString()

  return (
    <ContextMenu actions={actions}>
      <li className="group relative">
        <button
          type="button"
          onClick={onSelect}
          aria-current={isSelected || undefined}
          title={table.description ? `${table.name}\n${table.description}` : table.name}
          className={cn(
            'focus-inset flex h-7 w-full items-center gap-2 rounded px-2 text-left text-[13px] transition-colors duration-100',
            isSelected ? 'bg-selected text-text' : 'text-subtext-0 group-hover:bg-surface-1/60 group-hover:text-text',
          )}
        >
          <TableIcon
            size={14}
            className={cn('shrink-0', isSelected ? 'text-primary' : 'text-overlay-0')}
            aria-hidden="true"
          />
          <span className="min-w-0 flex-1 truncate">{table.name}</span>
          <span className="shrink-0 text-xs tabular-nums text-overlay-0 group-focus-within:invisible group-hover:invisible">
            <span className="sr-only">, </span>
            {count}
            <span className="sr-only"> documents</span>
          </span>
        </button>
        <MenuButton
          label={`Actions for ${table.name}`}
          actions={actions}
          className="absolute right-0.5 top-0.5 opacity-0 focus-visible:opacity-100 group-focus-within:opacity-100 group-hover:opacity-100 data-[state=open]:opacity-100"
        />
      </li>
    </ContextMenu>
  )
}

export function TableBrowser() {
  const { activeConnectionId, connections } = useConnectionStore()
  const {
    tables,
    setTables,
    selectTable,
    isLoadingTables,
    setLoadingTables,
    setTablesError,
    tablesError,
    deleteTable: deleteTableFromStore,
  } = useTableStore()

  const { tabs, activeTabId, closeTableTabs } = useTabsStore()
  const activeTab = tabs.find(t => t.id === activeTabId)
  const activeTableId = activeTab?.type === 'table' ? activeTab.tableId : undefined

  const [searchQuery, setSearchQuery] = useState('')
  const [showCreateDialog, setShowCreateDialog] = useState(false)
  const [editingTable, setEditingTable] = useState<TableType | null>(null)
  const [deletingTable, setDeletingTable] = useState<TableType | null>(null)
  const activeConnection = connections.find(c => c.id === activeConnectionId)

  const deleteTable = async (table: TableType) => {
    if (!activeConnection) return
    await createClientFromConnection(activeConnection).deleteTable(table.id, true)
    deleteTableFromStore(table.id)
    closeTableTabs(table.id)
  }

  const fetchTables = useCallback(async (forceRefresh: boolean) => {
    if (!activeConnection) return

    setLoadingTables(true)
    setTablesError(null)

    try {
      const client = createClientFromConnection(activeConnection)

      const response = await client.listTables(forceRefresh)
      const storeTables = response.tables.map(apiTableToStoreTable)
      setTables(storeTables)
    } catch (error) {
      console.error('Failed to fetch tables:', error)
      setTablesError(error instanceof Error ? error.message : 'Failed to fetch tables')
      setTables([])
    } finally {
      setLoadingTables(false)
    }
  }, [activeConnection, setLoadingTables, setTables, setTablesError])

  useEffect(() => {
    if (activeConnectionId && activeConnection) {
      fetchTables(false)
    } else {
      setTables([])
    }
  }, [activeConnectionId, activeConnection, fetchTables, setTables])

  useEffect(() => onTablesChanged(() => fetchTables(true)), [fetchTables])

  const filteredTables = tables.filter((t) =>
    t.name.toLowerCase().includes(searchQuery.toLowerCase())
  )

  const showFilter = tables.length > 0
  const isFirstLoad = isLoadingTables && tables.length === 0

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-9 shrink-0 items-center gap-1 pl-4 pr-2.5">
        <h2 className="text-[13px] font-semibold text-text">Tables</h2>
        <div className="ml-auto flex items-center">
          <IconButton label="Refresh tables" size="sm" onClick={() => fetchTables(true)} disabled={isLoadingTables}>
            <ArrowClockwise size={14} className={cn(isLoadingTables && 'animate-spin')} aria-hidden="true" />
          </IconButton>
          <IconButton label="New table" size="sm" onClick={() => setShowCreateDialog(true)}>
            <Plus size={14} aria-hidden="true" />
          </IconButton>
        </div>
      </div>

      {showFilter && (
        <div className="relative px-2 pb-2">
          <MagnifyingGlass
            size={14}
            className="pointer-events-none absolute left-4 top-[7px] text-overlay-0"
            aria-hidden="true"
          />
          <Input
            type="text"
            aria-label="Filter tables"
            placeholder="Filter"
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            className="h-7 pl-7 text-[13px]"
          />
        </div>
      )}

      {tablesError && (
        <div className="px-2 pb-2">
          <Notice kind="error" title="Could not load tables">
            <p className="break-words">{tablesError}</p>
            <button
              type="button"
              onClick={() => fetchTables(true)}
              className="mt-1 rounded-sm text-text underline underline-offset-2"
            >
              Try again
            </button>
          </Notice>
        </div>
      )}

      <div className="min-h-0 flex-1 overflow-auto px-2 pb-2">
        {isFirstLoad ? (
          <div className="flex h-16 items-center justify-center text-overlay-0">
            <CircleNotch size={16} className="animate-spin" aria-label="Loading tables" />
          </div>
        ) : filteredTables.length > 0 ? (
          <ul className="space-y-px">
            {filteredTables.map((table) => (
              <TableItem
                key={table.id}
                table={table}
                isSelected={activeTableId === table.id}
                onSelect={() => selectTable(table.id)}
                onEdit={() => setEditingTable(table)}
                onDelete={() => setDeletingTable(table)}
              />
            ))}
          </ul>
        ) : (
          !tablesError && (
            <p className="px-2 py-1 text-[13px] leading-5 text-overlay-0">
              {searchQuery ? 'No matching tables.' : 'No tables on this server yet.'}
            </p>
          )
        )}
      </div>

      <CreateTableDialog open={showCreateDialog} onOpenChange={setShowCreateDialog} />

      <EditTableDialog
        open={editingTable !== null}
        onOpenChange={(open) => { if (!open) setEditingTable(null) }}
        table={editingTable}
      />

      <ConfirmDialog
        open={deletingTable !== null}
        onClose={() => setDeletingTable(null)}
        title={`Delete ${deletingTable?.name}?`}
        confirmLabel="Delete table"
        onConfirm={() => deleteTable(deletingTable!)}
      >
        {deletingTable && deletingTable.document_count > 0
          ? `Its ${plural(deletingTable.document_count, 'document')} will be deleted too. This cannot be undone.`
          : 'This cannot be undone.'}
      </ConfirmDialog>
    </div>
  )
}
