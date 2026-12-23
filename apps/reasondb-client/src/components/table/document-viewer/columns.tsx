import type { ColumnDef } from '@tanstack/react-table'
import {
  DateCell,
  IdCell,
  MetadataCell,
  NumberCell,
  TagsCell,
  TitleCell,
} from '@/components/shared/data-table/cells'
import { FIELD_META } from '@/components/shared/data-table/columns'
import type { Document } from '@/stores/tableStore'
import type { SelectedCellData } from './types'

interface ColumnOptions {
  onSelectCell: (cell: SelectedCellData) => void
}

/** Headers are the raw field names because those are what filters and RQL accept. */
export function createColumns({ onSelectCell }: ColumnOptions): ColumnDef<Document>[] {
  return [
    {
      id: 'id',
      accessorFn: (doc) => doc.data.id,
      header: 'id',
      meta: FIELD_META.id,
      cell: ({ getValue }) => <IdCell value={getValue()} />,
    },
    {
      id: 'title',
      accessorFn: (doc) => doc.data.title ?? '',
      header: 'title',
      cell: ({ getValue }) => <TitleCell value={getValue()} />,
    },
    {
      id: 'total_nodes',
      accessorFn: (doc) => doc.data.total_nodes,
      header: 'total_nodes',
      meta: FIELD_META.total_nodes,
      sortDescFirst: false,
      cell: ({ getValue }) => <NumberCell value={getValue()} />,
    },
    {
      id: 'tags',
      accessorFn: (doc) => doc.data.tags,
      header: 'tags',
      meta: FIELD_META.tags,
      enableSorting: false,
      cell: ({ getValue }) => <TagsCell value={getValue()} />,
    },
    {
      id: 'metadata',
      accessorFn: (doc) => doc.data.metadata,
      header: 'metadata',
      meta: FIELD_META.metadata,
      enableSorting: false,
      cell: ({ row, getValue }) => (
        <MetadataCell
          value={getValue()}
          onOpen={() =>
            onSelectCell({
              title: String(row.original.data.title || row.original.id),
              path: 'metadata',
              data: getValue(),
            })
          }
        />
      ),
    },
    {
      id: 'created_at',
      accessorFn: (doc) => doc.data.created_at,
      header: 'created_at',
      meta: FIELD_META.created_at,
      cell: ({ getValue }) => <DateCell value={getValue()} />,
    },
  ]
}
