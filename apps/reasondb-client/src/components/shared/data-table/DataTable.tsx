import type { KeyboardEvent } from 'react'
import { CaretDown, CaretUp, Check } from '@phosphor-icons/react'
import { flexRender, type Header, type Table, type RowData } from '@tanstack/react-table'
import { ContextMenu, MenuButton, type MenuAction } from '@/components/ui/Menu'
import { cn } from '@/lib/utils'
import { FLEXIBLE_COLUMN_MIN_WIDTH } from './columns'

const ACTIONS_WIDTH = 40

export interface DataTableProps<TData extends RowData> {
  table: Table<TData>
  onRowClick?: (row: TData) => void
  getRowId?: (row: TData) => string
  selectedRowId?: string | null
  /** Offered on right-click and from the overflow button at the end of the row. */
  getRowActions?: (row: TData) => MenuAction[]
  getRowLabel?: (row: TData) => string
  /** Row that was just copied. Its overflow button briefly shows a check mark. */
  copiedRowId?: string | null
}

export function DataTable<TData extends RowData>({
  table,
  onRowClick,
  getRowId,
  selectedRowId,
  getRowActions,
  getRowLabel,
  copiedRowId,
}: DataTableProps<TData>) {
  const columns = table.getVisibleLeafColumns()
  const minWidth =
    columns.reduce((sum, column) => sum + (column.columnDef.meta?.width ?? FLEXIBLE_COLUMN_MIN_WIDTH), 0) +
    (getRowActions ? ACTIONS_WIDTH : 0)

  // With only fixed widths, a spare column takes the rest. Otherwise the browser stretches them all.
  const needsFiller = columns.every((column) => column.columnDef.meta?.width !== undefined)

  const handleRowKeyDown = (event: KeyboardEvent<HTMLTableRowElement>, row: TData) => {
    if (event.target !== event.currentTarget) return
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      onRowClick?.(row)
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      const sibling =
        event.key === 'ArrowDown'
          ? event.currentTarget.nextElementSibling
          : event.currentTarget.previousElementSibling
      if (sibling instanceof HTMLElement) {
        event.preventDefault()
        sibling.focus()
      }
    }
  }

  return (
    <table className="w-full table-fixed border-separate border-spacing-0 text-[13px]" style={{ minWidth }}>
      <colgroup>
        {columns.map((column) => (
          <col key={column.id} style={{ width: column.columnDef.meta?.width }} />
        ))}
        {needsFiller && <col />}
        {getRowActions && <col style={{ width: ACTIONS_WIDTH }} />}
      </colgroup>
      <thead>
        {table.getHeaderGroups().map((headerGroup) => (
          <tr key={headerGroup.id}>
            {headerGroup.headers.map((header) => (
              <HeaderCell key={header.id} header={header} />
            ))}
            {needsFiller && <td className="sticky top-0 z-10 border-b border-border bg-mantle p-0" />}
            {getRowActions && (
              <th scope="col" className="sticky right-0 top-0 z-20 border-b border-border bg-mantle">
                <span className="sr-only">Actions</span>
              </th>
            )}
          </tr>
        ))}
      </thead>
      <tbody>
        {table.getRowModel().rows.map((row) => {
          const rowId = getRowId ? getRowId(row.original) : row.id
          const isSelected = selectedRowId === rowId
          const actions = getRowActions?.(row.original)

          const tableRow = (
            <tr
              key={row.id}
              tabIndex={onRowClick ? 0 : undefined}
              aria-current={isSelected || undefined}
              onClick={onRowClick ? () => onRowClick(row.original) : undefined}
              onKeyDown={onRowClick ? (event) => handleRowKeyDown(event, row.original) : undefined}
              className={cn(
                'focus-inset group',
                onRowClick && 'cursor-default',
                isSelected ? 'bg-selected' : 'bg-base hover:bg-surface-0',
              )}
            >
              {row.getVisibleCells().map((cell) => (
                <td
                  key={cell.id}
                  className={cn(
                    'h-8 border-b border-border/70 px-3 py-0 text-text first:pl-4',
                    cell.column.columnDef.meta?.align === 'right' && 'text-right',
                  )}
                >
                  <div className="truncate">{flexRender(cell.column.columnDef.cell, cell.getContext())}</div>
                </td>
              ))}
              {needsFiller && <td className="border-b border-border/70 p-0" />}
              {actions && (
                <td
                  className="sticky right-0 border-b border-border/70 bg-inherit px-2 py-0"
                  onClick={(event) => event.stopPropagation()}
                >
                  {copiedRowId === rowId ? (
                    <span className="flex h-6 w-6 items-center justify-center text-primary" role="status">
                      <Check size={14} aria-hidden="true" />
                      <span className="sr-only">Copied</span>
                    </span>
                  ) : (
                    <MenuButton
                      label={`Actions for ${getRowLabel?.(row.original) ?? rowId}`}
                      actions={actions}
                      className={cn(
                        'focus-visible:opacity-100 group-hover:opacity-100 group-focus-visible:opacity-100 data-[state=open]:opacity-100 pointer-coarse:opacity-100',
                        !isSelected && 'opacity-0',
                      )}
                    />
                  )}
                </td>
              )}
            </tr>
          )

          return actions ? (
            <ContextMenu key={row.id} actions={actions}>
              {tableRow}
            </ContextMenu>
          ) : (
            tableRow
          )
        })}
      </tbody>
    </table>
  )
}

function HeaderCell<TData extends RowData>({ header }: { header: Header<TData, unknown> }) {
  const { column } = header
  const sorted = column.getIsSorted()
  const alignRight = column.columnDef.meta?.align === 'right'
  const label = flexRender(column.columnDef.header, header.getContext())
  const SortIcon = sorted === 'desc' ? CaretDown : CaretUp

  return (
    <th
      scope="col"
      aria-sort={sorted === 'asc' ? 'ascending' : sorted === 'desc' ? 'descending' : undefined}
      className={cn(
        'sticky top-0 z-10 h-8 border-b border-border bg-mantle px-3 py-0 text-xs font-medium text-overlay-0 first:pl-4',
        alignRight ? 'text-right' : 'text-left',
      )}
    >
      {column.getCanSort() ? (
        <button
          type="button"
          onClick={column.getToggleSortingHandler()}
          className={cn(
            'group/sort flex max-w-full items-center gap-1 rounded-sm transition-colors duration-100 hover:text-text',
            alignRight && 'ml-auto flex-row-reverse',
            sorted && 'text-text',
          )}
        >
          <span className="truncate">{label}</span>
          <SortIcon
            size={10}
            weight="bold"
            className={cn('shrink-0', !sorted && 'opacity-0 group-hover/sort:opacity-60')}
            aria-hidden="true"
          />
        </button>
      ) : (
        <span className="block truncate">{label}</span>
      )}
    </th>
  )
}
