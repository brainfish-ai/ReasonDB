import { describeRqlStatement } from '@reasondb/rql-editor'

/** DELETE always asks. UPDATE asks only when it has no WHERE and would change the whole table. */
export function needsConfirmation(statement: string): boolean {
  const { kind, hasWhere } = describeRqlStatement(statement)
  return kind === 'delete' || (kind === 'update' && !hasWhere)
}

/** Counts what the statement would touch, by turning its table and WHERE into a COUNT. */
export function toCountQuery(statement: string): string | null {
  const { kind, table } = describeRqlStatement(statement)
  if (kind === 'delete') return statement.replace(/^\s*DELETE/i, 'SELECT COUNT(*)')
  return table && kind === 'update' ? `SELECT COUNT(*) FROM ${table}` : null
}
