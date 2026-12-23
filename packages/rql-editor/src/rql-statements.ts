import { tokenizeRql, type RqlToken } from './rql-syntax'

export interface RqlStatement {
  /** Without the semicolon, because the server rejects it. */
  text: string
  start: number
  end: number
  /** True when another statement starts in this text with nothing to separate the two. */
  runsTogether: boolean
}

export type RqlStatementKind = 'select' | 'explain' | 'update' | 'delete' | 'unknown'

export interface RqlStatementInfo {
  kind: RqlStatementKind
  table: string | null
  hasWhere: boolean
  hasReason: boolean
  /** Column names in SELECT order. Null for `*`, aggregates, and anything other than SELECT. */
  columns: string[] | null
  /** One label per aggregate: its alias, or an expression such as `sum(metadata.value)`. */
  aggregates: string[]
  groupBy: string[]
}

const STATEMENT_STARTS = new Set(['SELECT', 'EXPLAIN', 'UPDATE', 'DELETE'])

const startsStatement = (token: RqlToken) => token.type === 'keyword' && STATEMENT_STARTS.has(token.value)

/** `EXPLAIN SELECT` is one statement, even over two lines. */
const continuesExplain = (previous: RqlToken | undefined, token: RqlToken) =>
  token.value === 'SELECT' && previous?.type === 'keyword' && previous.value === 'EXPLAIN'

/**
 * Splits editor text into the single statements the server accepts. A semicolon ends a statement,
 * and so does a line that opens with SELECT, EXPLAIN, UPDATE or DELETE. Neither counts inside a
 * string or a comment.
 */
export function splitRqlStatements(text: string): RqlStatement[] {
  const statements: RqlStatement[] = []
  let current: RqlToken[] = []

  const flush = () => {
    if (current.length === 0) return
    const start = current[0].start
    const end = current[current.length - 1].end
    statements.push({
      text: text.slice(start, end),
      start,
      end,
      runsTogether: current.some(
        (token, i) => i > 0 && startsStatement(token) && !continuesExplain(current[i - 1], token),
      ),
    })
    current = []
  }

  for (const token of tokenizeRql(text)) {
    if (token.type === 'comment') continue
    if (token.type === 'semicolon') {
      flush()
      continue
    }
    const previous = current[current.length - 1]
    if (previous && startsStatement(token) && !continuesExplain(previous, token)) {
      const lineStart = text.lastIndexOf('\n', token.start - 1) + 1
      if (previous.end <= lineStart) flush()
    }
    current.push(token)
  }
  flush()
  return statements
}

/** The statement a cursor belongs to. Between two statements, the nearer one wins. */
export function statementAt(statements: RqlStatement[], offset: number): RqlStatement | null {
  let nearest: RqlStatement | null = null
  let distance = Infinity
  for (const statement of statements) {
    const gap = Math.max(statement.start - offset, offset - statement.end, 0)
    if (gap < distance) {
      nearest = statement
      distance = gap
    }
  }
  return nearest
}

/** Reads `a.b[0].c` from `index`. Returns the server's spelling of the path and the next index. */
function readPath(tokens: RqlToken[], index: number): { path: string; next: number } | null {
  if (tokens[index]?.type !== 'identifier') return null
  let path = tokens[index].text
  let next = index + 1
  for (;;) {
    if (tokens[next]?.text === '.' && tokens[next + 1]?.type === 'identifier') {
      path += `.${tokens[next + 1].text}`
      next += 2
    } else if (tokens[next]?.text === '[' && tokens[next + 1]?.type === 'number' && tokens[next + 2]?.text === ']') {
      path += `[${Math.trunc(Number(tokens[next + 1].text))}]`
      next += 3
    } else {
      return { path, next }
    }
  }
}

function readSelectColumns(tokens: RqlToken[], start: number): string[] | null {
  const columns: string[] = []
  let index = start
  for (;;) {
    const field = readPath(tokens, index)
    if (!field) return null
    let name = field.path
    index = field.next
    if (tokens[index]?.value === 'AS' && tokens[index + 1]?.type === 'identifier') {
      name = tokens[index + 1].text
      index += 2
    }
    columns.push(name)
    if (tokens[index]?.text !== ',') return columns
    index += 1
  }
}

function readAggregates(tokens: RqlToken[], start: number): string[] {
  const labels: string[] = []
  let index = start
  while (tokens[index]?.type === 'aggregate' && tokens[index + 1]?.text === '(') {
    const field = readPath(tokens, index + 2)
    const close = field?.next ?? index + 3
    if (tokens[close]?.text !== ')') break
    let label = `${tokens[index].value.toLowerCase()}(${field?.path ?? tokens[index + 2].text})`
    index = close + 1
    if (tokens[index]?.value === 'AS' && tokens[index + 1]?.type === 'identifier') {
      label = tokens[index + 1].text
      index += 2
    }
    labels.push(label)
    if (tokens[index]?.text !== ',') break
    index += 1
  }
  return labels
}

/** What a single statement does. Reads tokens only, so it also works on a statement with errors. */
export function describeRqlStatement(text: string): RqlStatementInfo {
  const tokens = tokenizeRql(text).filter((token) => token.type !== 'comment' && token.type !== 'semicolon')
  const findKeyword = (value: string) =>
    tokens.findIndex((token) => token.type === 'keyword' && token.value === value)

  const first = tokens[0]?.type === 'keyword' ? tokens[0].value.toLowerCase() : ''
  const kind = (['select', 'explain', 'update', 'delete'] as const).find((name) => name === first) ?? 'unknown'

  const tableToken = kind === 'update' ? tokens[1] : tokens[findKeyword('FROM') + 1]
  const hasTable = tableToken?.type === 'identifier' && (kind === 'update' || findKeyword('FROM') >= 0)

  const groupBy: string[] = []
  const group = findKeyword('GROUP')
  if (group >= 0 && tokens[group + 1]?.value === 'BY') {
    let field = readPath(tokens, group + 2)
    while (field) {
      groupBy.push(field.path)
      field = tokens[field.next]?.text === ',' ? readPath(tokens, field.next + 1) : null
    }
  }

  return {
    kind,
    table: hasTable ? tableToken.text : null,
    hasWhere: findKeyword('WHERE') >= 0,
    hasReason: findKeyword('REASON') >= 0,
    columns: kind === 'select' ? readSelectColumns(tokens, 1) : null,
    aggregates: kind === 'select' ? readAggregates(tokens, 1) : [],
    groupBy,
  }
}
