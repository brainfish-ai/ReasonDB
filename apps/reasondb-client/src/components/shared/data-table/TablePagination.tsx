import type { ReactNode } from 'react'
import { type Table, type RowData } from '@tanstack/react-table'
import { CaretLeft, CaretRight } from '@phosphor-icons/react'
import { IconButton } from '@/components/ui/IconButton'

export interface TablePaginationProps<TData extends RowData> {
  table: Table<TData>
  /** Summary on the left. With one, the bar stays visible even for a single page. */
  children?: ReactNode
}

export function TablePagination<TData extends RowData>({ table, children }: TablePaginationProps<TData>) {
  const { pageIndex, pageSize } = table.getState().pagination
  const pageCount = table.getPageCount()
  const rowCount = table.getFilteredRowModel().rows.length

  if (pageCount <= 1 && !children) return null

  const first = pageIndex * pageSize + 1
  const last = Math.min(first + pageSize - 1, rowCount)

  return (
    <div className="flex h-8 shrink-0 items-center gap-3 border-t border-border pl-4 pr-2 text-xs tabular-nums text-overlay-0">
      {children}
      {pageCount > 1 && (
        <div className="ml-auto flex items-center gap-0.5">
          <span className="mr-1.5">
            {first.toLocaleString()} to {last.toLocaleString()}
          </span>
          <IconButton
            label="Previous page"
            size="sm"
            onClick={() => table.previousPage()}
            disabled={!table.getCanPreviousPage()}
          >
            <CaretLeft size={12} aria-hidden="true" />
          </IconButton>
          <IconButton
            label="Next page"
            size="sm"
            onClick={() => table.nextPage()}
            disabled={!table.getCanNextPage()}
          >
            <CaretRight size={12} aria-hidden="true" />
          </IconButton>
        </div>
      )}
    </div>
  )
}
