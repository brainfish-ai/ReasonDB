import { type Table as TableType } from '@tanstack/react-table'
import { DataTable } from '@/components/shared/data-table'
import type { MenuAction } from '@/components/ui/Menu'
import type { Document } from '@/stores/tableStore'

interface TableViewProps {
  table: TableType<Document>
  selectedDocumentId: string | null
  copiedId: string | null
  onSelectDocument: (id: string) => void
  getActions: (doc: Document) => MenuAction[]
}

export function TableView({ table, selectedDocumentId, copiedId, onSelectDocument, getActions }: TableViewProps) {
  return (
    <DataTable
      table={table}
      onRowClick={(row) => onSelectDocument(row.id)}
      getRowId={(row) => row.id}
      getRowLabel={(row) => String(row.data.title || row.id)}
      selectedRowId={selectedDocumentId}
      copiedRowId={copiedId}
      getRowActions={getActions}
    />
  )
}
