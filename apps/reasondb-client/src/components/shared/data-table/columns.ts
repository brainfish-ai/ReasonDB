import type { RowData } from '@tanstack/react-table'

declare module '@tanstack/react-table' {
  // eslint-disable-next-line @typescript-eslint/no-unused-vars
  interface ColumnMeta<TData extends RowData, TValue> {
    /** Fixed width in pixels. Columns without one share the remaining space. */
    width?: number
    align?: 'right'
  }
}

interface FieldMeta {
  width?: number
  align?: 'right'
}

/** Widths for fields every document table shares. `title` takes what is left. */
export const FIELD_META: Record<string, FieldMeta> = {
  id: { width: 104 },
  total_nodes: { width: 116, align: 'right' },
  tags: { width: 140 },
  metadata: { width: 248 },
  created_at: { width: 116 },
  updated_at: { width: 116 },
  matched_nodes: { width: 136, align: 'right' },
  confidence: { width: 104, align: 'right' },
  score: { width: 88, align: 'right' },
  highlights: { width: 360 },
}

export const FLEXIBLE_COLUMN_MIN_WIDTH = 200

/** Layout for a column whose name and type come from the query. Numbers line up on the right. */
export function describeColumn(name: string, values: unknown[], isAggregate: boolean): FieldMeta | undefined {
  if (!isAggregate && FIELD_META[name]) return FIELD_META[name]
  const isNumeric = values.some((value) => typeof value === 'number') &&
    values.every((value) => typeof value === 'number' || value === null || value === undefined)
  // 7.2px is one header character at 12px, 40px the padding and the sort arrow.
  const width = Math.min(320, Math.max(isNumeric ? 112 : 200, Math.ceil(name.length * 7.2) + 40))
  if (isNumeric) return { width, align: 'right' }
  return isAggregate ? { width } : undefined
}
