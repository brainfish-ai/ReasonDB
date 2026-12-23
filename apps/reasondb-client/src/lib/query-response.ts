import { describeRqlStatement, type RqlStatementKind } from '@reasondb/rql-editor'

/**
 * Turns the server's answer to one RQL statement into what the results panel shows.
 * The wire types mirror crates/reasondb-server/src/routes/query.rs.
 */

export interface ReasoningStepResponse {
  node_title: string
  decision: string
  confidence: number
}

export interface CrossRefSection {
  node_id: string
  title: string
  content: string
}

export interface MatchedNodeResponse {
  node_id: string
  title: string
  content: string
  path: string[]
  confidence: number
  /** Left out by the server when empty, as are `cross_ref_sections`. */
  reasoning_trace?: ReasoningStepResponse[]
  cross_ref_sections?: CrossRefSection[]
}

export interface AggregateResponse {
  name: string
  value: number | null
  /** `[field, value]` for each GROUP BY field. */
  group_key?: [string, unknown][]
}

export interface PlanStepResponse {
  step_type: string
  description: string
  estimated_cost: number
}

export interface QueryPlanResponse {
  steps: PlanStepResponse[]
  estimated_rows: number
  indexes_used: string[]
}

/** SELECT and EXPLAIN. Documents hold only the selected fields when the query names them. */
export interface SelectResponse {
  documents: Record<string, unknown>[]
  total_count: number
  execution_time_ms: number
  aggregates?: AggregateResponse[]
  explain?: QueryPlanResponse
  trace_id?: string
  abstained?: boolean
  abstain_reason?: string
}

/** UPDATE and DELETE. */
export interface MutationResponse {
  rows_affected: number
  execution_time_ms: number
}

export type StatementResponse = SelectResponse | MutationResponse

export interface QueryResult {
  query: string
  kind: RqlStatementKind
  /** Table named in the statement, by name or id. */
  table: string | null
  /** Columns to show, in order. */
  columns: string[]
  rows: Record<string, unknown>[]
  /** Rows that matched on the server. LIMIT can make this more than `rows.length`. */
  rowCount: number
  executionTime: number
  hasReason: boolean
  /** Rows are groups or totals, not documents. */
  isAggregate: boolean
  traceId?: string
  plan?: QueryPlanResponse
  /** The LLM did not find enough evidence, so the server withheld its matches. */
  abstention?: { reason: string | null }
  rowsAffected?: number
  /** The server's answer without any change, for the JSON view. */
  raw: StatementResponse
}

const DOCUMENT_COLUMNS = ['id', 'title', 'total_nodes', 'tags', 'metadata', 'created_at']
const SEARCH_COLUMNS = ['title', 'score', 'highlights', 'id', 'total_nodes', 'tags', 'metadata', 'created_at']
const REASON_COLUMNS = ['title', 'matched_nodes', 'confidence', 'id', 'total_nodes', 'tags', 'metadata', 'created_at']

/** Columns for SELECT *. Fields that are always the same or empty are left to the JSON view. */
function starColumns(rows: Record<string, unknown>[], hasReason: boolean): string[] {
  const has = (column: string) => rows.some((row) => row[column] !== undefined)
  if (hasReason || has('matched_nodes')) return REASON_COLUMNS.filter((column) => column === 'title' || has(column))
  if (has('score') || has('highlights')) return SEARCH_COLUMNS.filter((column) => column === 'title' || has(column))
  return DOCUMENT_COLUMNS
}

function compareKeys(a: unknown, b: unknown): number {
  const missing = Number(a === null || a === undefined) - Number(b === null || b === undefined)
  if (missing || a === null || a === undefined) return missing
  if (typeof a === 'number' && typeof b === 'number') return a - b
  return String(a).localeCompare(String(b), undefined, { numeric: true })
}

function uniqueNames(names: string[], taken: Set<string>): string[] {
  return names.map((name) => {
    let unique = name
    for (let n = 2; taken.has(unique); n += 1) unique = `${name} (${n})`
    taken.add(unique)
    return unique
  })
}

/** One row per group. The server returns one entry per group and aggregate, in no fixed group order. */
function aggregateRows(aggregates: AggregateResponse[], groupBy: string[], labels: string[]) {
  const keyOf = (entry: AggregateResponse) => JSON.stringify(entry.group_key ?? [])
  const perGroup = aggregates.findIndex((entry) => keyOf(entry) !== keyOf(aggregates[0]))
  const width = labels.length > 0 ? labels.length : perGroup > 0 ? perGroup : aggregates.length

  const taken = new Set<string>()
  const groupColumns = uniqueNames(groupBy.length > 0 ? groupBy : (aggregates[0].group_key ?? []).map(([name]) => name), taken)
  const valueColumns = uniqueNames(labels.length > 0 ? labels : aggregates.slice(0, width).map((entry) => entry.name), taken)

  const rows: Record<string, unknown>[] = []
  for (let start = 0; start < aggregates.length; start += width) {
    const group = aggregates.slice(start, start + width)
    const row: Record<string, unknown> = {}
    groupColumns.forEach((column, i) => {
      row[column] = group[0].group_key?.[i]?.[1] ?? null
    })
    valueColumns.forEach((column, i) => {
      row[column] = group[i]?.value ?? null
    })
    rows.push(row)
  }
  rows.sort((a, b) => {
    for (const column of groupColumns) {
      const order = compareKeys(a[column], b[column])
      if (order) return order
    }
    return 0
  })
  return { columns: [...groupColumns, ...valueColumns], rows }
}

export function toQueryResult(query: string, response: StatementResponse): QueryResult {
  const statement = describeRqlStatement(query)
  const base = {
    query,
    kind: statement.kind,
    table: statement.table,
    executionTime: response.execution_time_ms,
    hasReason: statement.hasReason,
    isAggregate: false,
    columns: [],
    rows: [],
    rowCount: 0,
    raw: response,
  }

  if ('rows_affected' in response) return { ...base, rowsAffected: response.rows_affected }

  if (response.explain) {
    const { steps, estimated_rows, indexes_used } = response.explain
    return { ...base, plan: { steps, estimated_rows, indexes_used: [...new Set(indexes_used)] } }
  }

  if (response.aggregates) {
    const table =
      response.aggregates.length > 0
        ? aggregateRows(response.aggregates, statement.groupBy, statement.aggregates)
        : { columns: [...statement.groupBy, ...statement.aggregates], rows: [] }
    return { ...base, ...table, rowCount: table.rows.length, isAggregate: true, traceId: response.trace_id }
  }

  const rows = response.documents
  return {
    ...base,
    columns: statement.columns ? [...new Set(statement.columns)] : starColumns(rows, statement.hasReason),
    rows,
    rowCount: response.total_count,
    traceId: response.trace_id,
    ...(response.abstained && { abstention: { reason: response.abstain_reason ?? null } }),
  }
}

/** The readable part of an error body. The server sends JSON, proxies and the framework send plain text. */
export function readErrorMessage(body: string, fallback = 'Request failed'): string {
  const text = body.trim().replace(/^HTTP \d{3}[^:]*:\s*/, '')
  if (!text) return fallback
  try {
    const json = JSON.parse(text) as { message?: unknown; error?: unknown }
    const error = json.error as { message?: unknown } | string | undefined
    const message = json.message ?? (typeof error === 'string' ? error : error?.message)
    return typeof message === 'string' && message ? message : fallback
  } catch {
    return text.startsWith('<') ? fallback : text
  }
}

/** Reads server-sent events from text that can be cut anywhere, including inside a line. */
export function createEventParser(onEvent: (type: string, data: string) => void) {
  let buffer = ''
  let type = ''
  let data: string[] = []

  const dispatch = () => {
    if (data.length > 0) onEvent(type || 'message', data.join('\n'))
    type = ''
    data = []
  }
  const readLine = (line: string) => {
    if (line === '') return dispatch()
    if (line.startsWith(':')) return
    const colon = line.indexOf(':')
    const field = colon < 0 ? line : line.slice(0, colon)
    const value = colon < 0 ? '' : line.slice(colon + 1).replace(/^ /, '')
    if (field === 'event') type = value
    else if (field === 'data') data.push(value)
  }

  return {
    push(chunk: string) {
      buffer += chunk
      const lines = buffer.split('\n')
      buffer = lines.pop() ?? ''
      for (const line of lines) readLine(line.replace(/\r$/, ''))
    },
    /** Delivers a last event that was not followed by a blank line. */
    end() {
      if (buffer) readLine(buffer.replace(/\r$/, ''))
      buffer = ''
      dispatch()
    },
  }
}
