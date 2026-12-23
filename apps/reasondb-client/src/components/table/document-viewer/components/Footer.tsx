import type { Table } from '@tanstack/react-table'
import { TablePagination } from '@/components/shared/data-table'
import type { Document } from '@/stores/tableStore'

interface FooterProps {
  table: Table<Document>
  totalDocuments: number
  filteredCount: number
  isFiltered: boolean
}

export function Footer({ table, totalDocuments, filteredCount, isFiltered }: FooterProps) {
  const total = totalDocuments.toLocaleString()
  const noun = totalDocuments === 1 ? 'document' : 'documents'

  return (
    <TablePagination table={table}>
      <span role="status">
        {isFiltered ? `${filteredCount.toLocaleString()} of ${total} ${noun}` : `${total} ${noun}`}
      </span>
    </TablePagination>
  )
}
