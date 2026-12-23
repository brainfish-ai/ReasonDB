import type { RowData } from '@tanstack/react-table'

declare module '@tanstack/react-table' {
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  interface ColumnMeta<TData extends RowData, TValue> {
    /** Fixed width in pixels. Columns without one share the remaining space. */
    width?: number
    align?: 'right'
  }
}

/** Widths for fields every document table shares. `title` takes what is left. */
export const FIELD_META: Record<string, { width?: number; align?: 'right' }> = {
  id: { width: 104 },
  total_nodes: { width: 116, align: 'right' },
  tags: { width: 140 },
  metadata: { width: 248 },
  created_at: { width: 116 },
  updated_at: { width: 116 },
  matched_nodes: { width: 136, align: 'right' },
  confidence: { width: 104, align: 'right' },
}

export const FLEXIBLE_COLUMN_MIN_WIDTH = 200
