import { useState, useMemo, useCallback } from 'react'
import {
  useReactTable,
  getCoreRowModel,
  getSortedRowModel,
  getFilteredRowModel,
  getPaginationRowModel,
  type ColumnDef,
  type SortingState,
} from '@tanstack/react-table'
import { cn } from '@/lib/utils'
import { DateCell, EmptyCell, IdCell, MetadataCell, NumberCell, TagsCell, TitleCell } from './cells'
import { FIELD_META } from './columns'
import { DataTable } from './DataTable'
import { TableToolbar } from './TableToolbar'
import { TablePagination } from './TablePagination'
import { JsonDetailSidebar } from '@/components/table/JsonDetailSidebar'
import { ReasonDetailSidebar } from './ReasonDetailSidebar'
import { useConnectionStore } from '@/stores/connectionStore'
import { createClientFromConnection } from '@/lib/api'
import type { MatchedNodeResponse } from '@/lib/api'

// ==================== Types ====================

export interface RecordTableProps {
  /** Records to display */
  records: Record<string, unknown>[]
  /** Column names to display (auto-detected if not provided) */
  columns?: string[]
  /** Total record count (for server-side pagination) */
  totalCount?: number
  /** Execution time in ms (shown in toolbar) */
  executionTime?: number
  /** Page size */
  pageSize?: number
  /** Custom class */
  className?: string
}

interface SidebarState {
  isOpen: boolean
  title: string
  path: string
  data: unknown
  isLoading: boolean
}

// Preferred column order for regular queries
const COLUMN_ORDER = ['id', 'title', 'total_nodes', 'tags', 'metadata', 'created_at']

// Preferred column order when REASON fields are present (matched_nodes first)
const REASON_COLUMN_ORDER = ['title', 'matched_nodes', 'confidence', 'id', 'total_nodes', 'tags', 'metadata', 'created_at']

// Columns always excluded
const BASE_EXCLUDED = ['table_id', 'score', 'highlights']

// Additional columns excluded only when NOT a REASON result
const NON_REASON_EXCLUDED = ['matched_nodes', 'confidence']

// ==================== Cell Renderers ====================

interface CellRendererProps {
  columnName: string
  value: unknown
  onMetadataClick: () => void
}

function CellRenderer({ columnName, value, onMetadataClick }: CellRendererProps) {
  if (value === undefined) return <EmptyCell />
  if (value === null) return <span className="font-mono text-xs text-overlay-0">null</span>

  switch (columnName) {
    case 'id':
      return <IdCell value={value} />
    case 'title':
      return <TitleCell value={value} />
    case 'tags':
      return <TagsCell value={value} />
    case 'metadata':
      return <MetadataCell value={value} onOpen={onMetadataClick} />
    case 'matched_nodes': {
      const count = (value as MatchedNodeResponse[]).length
      return count > 0 ? <NumberCell value={count} /> : <EmptyCell />
    }
    case 'confidence':
      return <span className="tabular-nums text-text">{Math.round((value as number) * 100)}%</span>
  }

  if (columnName.endsWith('_at')) return <DateCell value={value} />
  if (typeof value === 'number') return <NumberCell value={value} />
  if (typeof value === 'boolean') return <span className="font-mono text-xs">{String(value)}</span>
  if (typeof value === 'object') {
    const label = Array.isArray(value) ? `[${value.length}]` : `{${Object.keys(value).length}}`
    return <span className="font-mono text-xs text-overlay-0">{label}</span>
  }
  const text = String(value)
  return <span title={text}>{text}</span>
}

// ==================== Main Component ====================

export function RecordTable({
  records,
  columns: columnNames,
  totalCount,
  executionTime,
  pageSize = 50,
  className,
}: RecordTableProps) {
  const [sorting, setSorting] = useState<SortingState>([])
  const [globalFilter, setGlobalFilter] = useState('')
  const [selectedRowId, setSelectedRowId] = useState<string | null>(null)
  const [sidebar, setSidebar] = useState<SidebarState>({
    isOpen: false,
    title: '',
    path: '',
    data: null,
    isLoading: false,
  })
  const [reasonSidebar, setReasonSidebar] = useState<{
    isOpen: boolean
    documentTitle: string
    documentId: string
    confidence?: number
    matchedNodes: MatchedNodeResponse[]
  }>({
    isOpen: false,
    documentTitle: '',
    documentId: '',
    matchedNodes: [],
  })
  
  const { activeConnectionId, connections } = useConnectionStore()
  const activeConnection = connections.find((c) => c.id === activeConnectionId)

  // Close sidebars
  const closeSidebar = useCallback(() => {
    setSidebar(prev => ({ ...prev, isOpen: false }))
    setSelectedRowId(null)
  }, [])

  const closeReasonSidebar = useCallback(() => {
    setReasonSidebar(prev => ({ ...prev, isOpen: false }))
    setSelectedRowId(null)
  }, [])

  // Handle metadata click - show metadata in sidebar
  const handleMetadataClick = useCallback((row: Record<string, unknown>) => {
    const title = String(row.title || row.id || 'Record')
    const metadata = row.metadata as Record<string, unknown>
    
    setReasonSidebar(prev => ({ ...prev, isOpen: false }))
    setSidebar({
      isOpen: true,
      title,
      path: 'metadata',
      data: metadata,
      isLoading: false,
    })
  }, [])

  // Handle content click - opens reason sidebar for REASON results, document tree otherwise
  const handleContentClick = useCallback(async (row: Record<string, unknown>) => {
    const docId = String(row.id || '')
    const title = String(row.title || row.id || 'Record')
    const matchedNodes = row.matched_nodes as MatchedNodeResponse[] | undefined

    if (!docId) return
    setSelectedRowId(docId)

    if (matchedNodes && matchedNodes.length > 0) {
      setSidebar(prev => ({ ...prev, isOpen: false }))
      setReasonSidebar({
        isOpen: true,
        documentTitle: title,
        documentId: docId,
        confidence: row.confidence as number | undefined,
        matchedNodes,
      })
      return
    }

    if (!activeConnection) return

    setReasonSidebar(prev => ({ ...prev, isOpen: false }))
    setSidebar({
      isOpen: true,
      title,
      path: 'document tree',
      data: null,
      isLoading: true,
    })

    try {
      const client = createClientFromConnection(activeConnection)

      const tree = await client.getDocumentTree(docId)
      
      setSidebar({
        isOpen: true,
        title,
        path: 'document tree',
        data: tree,
        isLoading: false,
      })
    } catch (error) {
      console.error('Failed to load document tree:', error)
      setSidebar({
        isOpen: true,
        title,
        path: 'document tree',
        data: { error: error instanceof Error ? error.message : 'Failed to load document tree' },
        isLoading: false,
      })
    }
  }, [activeConnection])

  // Row click handler
  const handleRowClick = useCallback((row: Record<string, unknown>) => {
    handleContentClick(row)
  }, [handleContentClick])

  // Detect whether results contain REASON fields
  const isReasonResult = useMemo(() => {
    if (records.length === 0) return false
    return records.some(r => {
      const nodes = r.matched_nodes as unknown[] | undefined
      return (nodes != null && nodes.length > 0) || r.confidence != null
    })
  }, [records])

  // Order and filter columns
  const orderedColumns = useMemo(() => {
    let availableColumns: string[]
    if (columnNames) {
      availableColumns = columnNames
    } else if (records.length > 0) {
      availableColumns = Object.keys(records[0])
    } else {
      return []
    }

    const excluded = isReasonResult
      ? BASE_EXCLUDED
      : [...BASE_EXCLUDED, ...NON_REASON_EXCLUDED]

    const filtered = availableColumns.filter(col => !excluded.includes(col))

    const preferredOrder = isReasonResult ? REASON_COLUMN_ORDER : COLUMN_ORDER
    const ordered: string[] = []
    const remaining: string[] = []

    for (const col of preferredOrder) {
      if (filtered.includes(col)) {
        ordered.push(col)
      }
    }

    for (const col of filtered) {
      if (!preferredOrder.includes(col)) {
        remaining.push(col)
      }
    }

    return [...ordered, ...remaining]
  }, [columnNames, records, isReasonResult])

  // Generate column definitions
  const columns = useMemo<ColumnDef<Record<string, unknown>>[]>(() => {
    return orderedColumns.map((col) => ({
      accessorKey: col,
      header: col,
      meta: FIELD_META[col],
      sortDescFirst: false,
      enableSorting: col !== 'tags' && col !== 'metadata',
      cell: ({ row, getValue }) => (
        <CellRenderer
          columnName={col}
          value={getValue()}
          onMetadataClick={() => handleMetadataClick(row.original)}
        />
      ),
    }))
  }, [orderedColumns, handleMetadataClick])

  const table = useReactTable({
    data: records,
    columns,
    state: {
      sorting,
      globalFilter,
    },
    onSortingChange: setSorting,
    onGlobalFilterChange: setGlobalFilter,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getFilteredRowModel: getFilteredRowModel(),
    getPaginationRowModel: getPaginationRowModel(),
    initialState: {
      pagination: { pageSize },
    },
  })

  const rowCount = totalCount ?? records.length

  return (
    <div className={cn('flex h-full bg-base', className)}>
      {/* Main table area */}
      <div className="flex flex-col flex-1 min-w-0">
        <TableToolbar
          rowCount={rowCount}
          filteredCount={table.getFilteredRowModel().rows.length}
          executionTime={executionTime}
          filterValue={globalFilter}
          onFilterChange={setGlobalFilter}
          columns={orderedColumns}
          rows={records}
        />

        <div className="min-h-0 flex-1 overflow-auto">
          <DataTable
            table={table}
            onRowClick={handleRowClick}
            getRowId={(row) => String(row.id || '')}
            selectedRowId={selectedRowId}
          />
        </div>

        <TablePagination table={table} />
      </div>

      {/* JSON Detail Sidebar (metadata, document tree for non-REASON) */}
      <JsonDetailSidebar
        isOpen={sidebar.isOpen}
        onClose={closeSidebar}
        title={sidebar.title}
        path={sidebar.path}
        data={sidebar.data}
        isLoading={sidebar.isLoading}
      />

      {/* Reason Detail Sidebar (matched nodes for REASON results) */}
      <ReasonDetailSidebar
        isOpen={reasonSidebar.isOpen}
        onClose={closeReasonSidebar}
        documentTitle={reasonSidebar.documentTitle}
        documentId={reasonSidebar.documentId}
        confidence={reasonSidebar.confidence}
        matchedNodes={reasonSidebar.matchedNodes}
      />
    </div>
  )
}
