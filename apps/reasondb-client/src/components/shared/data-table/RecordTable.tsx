import { useCallback, useMemo, useState } from 'react'
import {
  useReactTable,
  getCoreRowModel,
  getSortedRowModel,
  getFilteredRowModel,
  getPaginationRowModel,
  type ColumnDef,
  type SortingState,
} from '@tanstack/react-table'
import { JsonDetailSidebar } from '@/components/table/JsonDetailSidebar'
import { createClientFromConnection, type MatchedNodeResponse } from '@/lib/api'
import { useConnectionStore } from '@/stores/connectionStore'
import { DateCell, EmptyCell, HighlightsCell, IdCell, MetadataCell, NumberCell, TagsCell, TitleCell } from './cells'
import { describeColumn } from './columns'
import { DataTable } from './DataTable'
import { ReasonDetailSidebar } from './ReasonDetailSidebar'
import { TablePagination } from './TablePagination'
import { TableToolbar } from './TableToolbar'

type Row = Record<string, unknown>

export interface RecordTableProps {
  records: Row[]
  /** Shown in this order. Names can contain dots, as in `metadata.region`. */
  columns: string[]
  /** Rows that matched on the server, which LIMIT can make more than `records`. */
  totalCount: number
  executionTime?: number
  /** Rows are groups or totals, so no row opens a document. */
  isAggregate?: boolean
  pageSize?: number
}

type Detail =
  | { kind: 'json'; title: string; path: string; data?: unknown; isLoading?: boolean }
  | { kind: 'reason'; title: string; row: Row; nodes: MatchedNodeResponse[] }

function matchedNodesOf(row: Row): MatchedNodeResponse[] {
  const nodes = row.matched_nodes
  return Array.isArray(nodes) && nodes.every((node) => typeof node?.content === 'string') ? nodes : []
}

function isRecord(value: unknown): value is Row {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

/** An alias can put any type under any name, so each special cell checks its value first. */
function Cell({ name, value, onOpen }: { name: string; value: unknown; onOpen: () => void }) {
  if (value === undefined) return <EmptyCell />
  if (value === null) return <span className="font-mono text-xs text-overlay-0">null</span>
  if (typeof value === 'number') {
    if (name === 'confidence') return <span className="tabular-nums text-text">{Math.round(value * 100)}%</span>
    if (name === 'score') return <span className="tabular-nums text-text">{value.toFixed(2)}</span>
    return <NumberCell value={value} />
  }
  if (typeof value === 'boolean') return <span className="font-mono text-xs">{String(value)}</span>
  if (Array.isArray(value)) {
    if (name === 'matched_nodes') return value.length > 0 ? <NumberCell value={value.length} /> : <EmptyCell />
    if (name === 'highlights') return <HighlightsCell value={value} />
    if (value.every((item) => typeof item !== 'object')) return <TagsCell value={value} />
    return <span className="font-mono text-xs text-overlay-0">[{value.length}]</span>
  }
  if (isRecord(value)) return <MetadataCell value={value} label={name} onOpen={onOpen} />
  if (name === 'id') return <IdCell value={value} />
  if (name === 'title') return <TitleCell value={value} />
  if (name.endsWith('_at')) return <DateCell value={value} />
  const text = String(value)
  return <span title={text}>{text}</span>
}

export function RecordTable({
  records,
  columns: columnNames,
  totalCount,
  executionTime,
  isAggregate = false,
  pageSize = 50,
}: RecordTableProps) {
  const [sorting, setSorting] = useState<SortingState>([])
  const [filter, setFilter] = useState('')
  const [selectedRow, setSelectedRow] = useState<Row | null>(null)
  const [detail, setDetail] = useState<Detail | null>(null)
  const connection = useConnectionStore((state) =>
    state.connections.find((candidate) => candidate.id === state.activeConnectionId),
  )

  const closeDetail = () => {
    setDetail(null)
    setSelectedRow(null)
  }

  const openRow = async (row: Row) => {
    const title = String(row.title || row.id || 'Record')
    const nodes = matchedNodesOf(row)
    if (nodes.length > 0) {
      setSelectedRow(row)
      setDetail({ kind: 'reason', title, row, nodes })
      return
    }
    if (typeof row.id !== 'string' || !connection) return
    setSelectedRow(row)
    const pending: Detail = { kind: 'json', title, path: 'document tree', isLoading: true }
    setDetail(pending)
    let data: unknown
    try {
      data = await createClientFromConnection(connection).getDocumentTree(row.id)
    } catch (error) {
      data = { error: error instanceof Error ? error.message : 'Could not load the document tree' }
    }
    // Another row may have been opened while this one was loading.
    setDetail((current) => (current === pending ? { ...pending, data, isLoading: false } : current))
  }

  const openValue = useCallback((row: Row, name: string) => {
    setSelectedRow(row)
    setDetail({ kind: 'json', title: String(row.title || row.id || name), path: name, data: row[name] })
  }, [])

  const columns = useMemo<ColumnDef<Row>[]>(
    () =>
      columnNames.map((name) => ({
        id: name,
        accessorFn: (row) => row[name],
        header: name,
        meta: describeColumn(
          name,
          records.map((row) => row[name]),
          isAggregate,
        ),
        sortDescFirst: false,
        sortUndefined: 'last',
        enableSorting: !records.some((row) => typeof row[name] === 'object' && row[name] !== null),
        cell: ({ row, getValue }) => (
          <Cell name={name} value={getValue()} onOpen={() => openValue(row.original, name)} />
        ),
      })),
    [columnNames, records, isAggregate, openValue],
  )

  const table = useReactTable({
    data: records,
    columns,
    state: { sorting, globalFilter: filter },
    onSortingChange: setSorting,
    onGlobalFilterChange: setFilter,
    // Search what a cell holds, including tags and metadata, not only plain text columns.
    getColumnCanGlobalFilter: () => true,
    globalFilterFn: (row, columnId, needle: string) => {
      const value = row.getValue(columnId)
      const text = typeof value === 'object' && value !== null ? JSON.stringify(value) : String(value ?? '')
      return text.toLowerCase().includes(needle.toLowerCase())
    },
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getFilteredRowModel: getFilteredRowModel(),
    getPaginationRowModel: getPaginationRowModel(),
    initialState: { pagination: { pageSize } },
  })

  const visibleRows = table.getSortedRowModel().rows
  const rowIds = useMemo(() => new Map(records.map((row, index) => [row, String(index)])), [records])
  const canOpenRows =
    !isAggregate && records.some((row) => typeof row.id === 'string' || matchedNodesOf(row).length > 0)

  return (
    <div className="flex h-full min-w-0 flex-col bg-base">
      <TableToolbar
        loadedCount={records.length}
        matchedCount={totalCount}
        executionTime={executionTime}
        filterValue={filter}
        onFilterChange={setFilter}
        columns={columnNames}
        rows={visibleRows.map((row) => row.original)}
      />

      <div className="min-h-0 flex-1 overflow-auto">
        <DataTable
          table={table}
          onRowClick={canOpenRows ? openRow : undefined}
          getRowId={(row) => rowIds.get(row) ?? ''}
          selectedRowId={selectedRow && rowIds.get(selectedRow)}
        />
        {visibleRows.length === 0 && (
          <p className="px-4 py-3 text-[13px] text-overlay-0" role="status">
            No loaded rows contain “{filter}”.
          </p>
        )}
      </div>

      <TablePagination table={table} />

      <JsonDetailSidebar
        isOpen={detail?.kind === 'json'}
        onClose={closeDetail}
        title={detail?.title ?? ''}
        path={detail?.kind === 'json' ? detail.path : undefined}
        data={detail?.kind === 'json' ? detail.data : undefined}
        isLoading={detail?.kind === 'json' && detail.isLoading}
      />
      <ReasonDetailSidebar
        isOpen={detail?.kind === 'reason'}
        onClose={closeDetail}
        documentTitle={detail?.title ?? ''}
        confidence={detail?.kind === 'reason' && typeof detail.row.confidence === 'number' ? detail.row.confidence : undefined}
        summary={detail?.kind === 'reason' && typeof detail.row.document_summary === 'string' ? detail.row.document_summary : undefined}
        matchedNodes={detail?.kind === 'reason' ? detail.nodes : []}
      />
    </div>
  )
}
