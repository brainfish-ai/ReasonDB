import {
  RQL_AGGREGATES,
  RQL_RELATIONS,
  tokenizeRql,
  type RqlToken,
} from '@reasondb/rql-editor'

/**
 * RQL completion. It walks the statement up to the cursor along the same grammar as the server's
 * parser (crates/reasondb-core/src/rql/parser.rs) and offers what that parser accepts next.
 */

export interface CompletionColumn {
  name: string
  type: string
}

export interface CompletionTable {
  id: string
  name: string
}

export type CompletionKind = 'keyword' | 'table' | 'field' | 'function' | 'operator' | 'value' | 'snippet'

export interface CompletionItem {
  label: string
  kind: CompletionKind
  detail?: string
  insertText: string
  /** `insertText` has `${1:...}` placeholders. */
  isSnippet?: boolean
  /** Open the list again once this item is inserted. */
  continues?: boolean
}

export interface CompletionResult {
  items: CompletionItem[]
  /** Text these items replace. */
  start: number
  end: number
}

export interface CompletionSource {
  tables: CompletionTable[]
  /** Metadata fields found in the table's documents, such as `metadata.author`. */
  getFields: (table: CompletionTable) => Promise<CompletionColumn[]>
  getValues: (table: CompletionTable, column: string) => Promise<string[]>
}

/** Before FROM is written, offer the fields of every table, up to this many requests. */
const MAX_TABLES_TO_SCAN = 5

type FieldUse = 'select' | 'filter' | 'sort' | 'group' | 'assign' | 'aggregate'

interface FieldInfo extends CompletionColumn {
  uses: FieldUse[]
  detail?: string
}

/** Fields the server reads outside metadata. A field left out of a use is ignored or always null there. */
const DOCUMENT_FIELDS: FieldInfo[] = [
  { name: 'id', type: 'text', uses: ['select', 'filter'] },
  { name: 'title', type: 'text', uses: ['select', 'filter', 'sort', 'group', 'assign'] },
  { name: 'tags', type: 'array', uses: ['select', 'filter', 'assign'] },
  { name: 'metadata', type: 'object', uses: ['select'] },
  { name: 'total_nodes', type: 'integer', uses: ['select'] },
  { name: 'created_at', type: 'timestamp', uses: ['select', 'sort'] },
  { name: 'updated_at', type: 'timestamp', uses: ['sort'] },
  { name: 'table_id', type: 'text', uses: ['select', 'filter'] },
  { name: 'source_url', type: 'text', uses: ['filter', 'group'] },
  { name: 'language', type: 'text', uses: ['filter', 'group'] },
  { name: 'version', type: 'text', uses: ['filter', 'group'] },
  { name: 'score', type: 'float', uses: ['select'], detail: 'with SEARCH or REASON' },
  { name: 'highlights', type: 'array', uses: ['select'], detail: 'with SEARCH' },
  { name: 'matched_nodes', type: 'array', uses: ['select'], detail: 'with REASON' },
  { name: 'document_summary', type: 'text', uses: ['select'], detail: 'with REASON' },
]

const NUMERIC = new Set(['integer', 'float', 'number'])

const keyword = (label: string, insertText = `${label} `, extra: Partial<CompletionItem> = {}): CompletionItem => ({
  label,
  kind: 'keyword',
  insertText,
  continues: insertText.endsWith(' '),
  ...extra,
})

const template = (label: string, insertText: string, detail?: string): CompletionItem => ({
  label,
  kind: 'keyword',
  insertText,
  isSnippet: true,
  detail,
})

type Expectation =
  | { kind: 'items'; items: CompletionItem[] }
  | { kind: 'start' }
  | { kind: 'table' }
  | { kind: 'field'; use: FieldUse; extra?: CompletionItem[] }
  | { kind: 'operator'; field: string }
  | { kind: 'value'; field: string; like?: boolean }

/** Thrown when the walk reaches the cursor. */
class AtCursor {
  readonly expected: Expectation
  constructor(expected: Expectation) {
    this.expected = expected
  }
}

/** Thrown when the text before the cursor is not RQL, so nothing can follow it. */
class NotRql {}

class Walker {
  private index = 0
  private readonly tokens: RqlToken[]
  constructor(tokens: RqlToken[]) {
    this.tokens = tokens
  }

  private get token(): RqlToken | undefined {
    return this.tokens[this.index]
  }

  /** Stops here if the cursor is next. */
  private expecting(expected: Expectation | CompletionItem[]): void {
    if (!this.token) throw new AtCursor(Array.isArray(expected) ? { kind: 'items', items: expected } : expected)
  }

  private at(value: string): boolean {
    const token = this.token
    if (!token) return false
    return token.type === 'keyword' || token.type === 'aggregate' ? token.value === value : token.text === value && token.type !== 'string'
  }

  private take(value: string): boolean {
    if (!this.at(value)) return false
    this.index += 1
    return true
  }

  private need(value: string): void {
    if (!this.take(value)) throw this.token ? new NotRql() : new AtCursor({ kind: 'items', items: [] })
  }

  private needType(type: RqlToken['type']): RqlToken {
    const token = this.token
    if (!token) throw new AtCursor({ kind: 'items', items: [] })
    if (token.type !== type) throw new NotRql()
    this.index += 1
    return token
  }

  private path(): string {
    let path = this.needType('identifier').text
    for (;;) {
      if (this.take('.')) path += `.${this.needType('identifier').text}`
      else if (this.take('[')) {
        path += `[${this.needType('number').text}]`
        this.need(']')
      } else return path
    }
  }

  statement(): void {
    this.expecting({ kind: 'start' })
    if (this.take('EXPLAIN')) {
      this.expecting([keyword('SELECT')])
      this.need('SELECT')
      this.select()
    } else if (this.take('SELECT')) this.select()
    else if (this.take('UPDATE')) this.update()
    else if (this.take('DELETE')) {
      this.expecting([keyword('FROM')])
      this.need('FROM')
      this.table()
      this.expecting([keyword('WHERE')])
      this.where([])
    } else throw new NotRql()
  }

  private table(): void {
    this.expecting({ kind: 'table' })
    this.needType('identifier')
  }

  private alias(): boolean {
    if (!this.take('AS')) return false
    this.expecting([])
    this.needType('identifier')
    return true
  }

  private select(): void {
    const functions = RQL_AGGREGATES.map((name): CompletionItem => ({
      label: name === 'COUNT' ? 'COUNT(*)' : `${name}()`,
      kind: 'function',
      insertText: name === 'COUNT' ? 'COUNT(*)' : `${name}(\${1})`,
      isSnippet: name !== 'COUNT',
      continues: name !== 'COUNT',
    }))
    this.expecting({ kind: 'field', use: 'select', extra: [{ ...keyword('*', '*'), detail: 'every field' }, ...functions] })

    const from = keyword('FROM')
    const as = template('AS', 'AS ${1:name}')
    let aggregated = false

    if (this.take('*')) this.expecting([from])
    else if (this.token?.type === 'aggregate') {
      aggregated = true
      do {
        this.expecting({ kind: 'items', items: functions })
        const name = this.needType('aggregate').value
        this.need('(')
        if (!(name === 'COUNT' && this.take('*'))) {
          this.expecting({ kind: 'field', use: 'aggregate' })
          this.path()
        }
        this.need(')')
        this.expecting([from, as])
        if (this.alias()) this.expecting([from])
      } while (this.take(','))
    } else {
      do {
        this.expecting({ kind: 'field', use: 'select' })
        this.path()
        this.expecting([from, as])
        if (this.alias()) this.expecting([from])
      } while (this.take(','))
    }

    this.need('FROM')
    this.table()
    this.clauses(aggregated)
  }

  /** Clauses after the table. Each is optional, but the parser only accepts them in this order. */
  private clauses(aggregated: boolean): void {
    const limit = template('LIMIT', 'LIMIT ${1:20}')
    const order = aggregated ? [] : [keyword('ORDER BY')]
    const afterGroup = aggregated ? [] : [...order, limit]
    const group = aggregated ? [keyword('GROUP BY')] : []
    const related = [
      template('RELATED TO', "RELATED TO '${1:document id}'"),
      ...RQL_RELATIONS.map((relation) => template(relation, `${relation} '\${1:document id}'`)),
    ]
    const afterRelated = [...group, ...afterGroup]
    const reason = aggregated ? [] : [template('REASON', "REASON '${1:question}'", 'answered by the LLM')]
    const search = template('SEARCH', "SEARCH '${1:keywords}'", 'full text')

    this.expecting([keyword('WHERE'), search, ...reason, ...group, ...afterGroup, ...related])
    this.where([search, ...reason, ...afterRelated, ...related])

    let ranked = false
    if (this.take('SEARCH')) {
      ranked = true
      this.needType('string')
      this.expecting([...reason, ...group, ...(aggregated ? [] : [limit]), ...related])
    }
    if (this.take('REASON')) {
      this.needType('string')
      const next = [...order, ...(aggregated ? [] : [limit])]
      this.expecting([template('WITH CONFIDENCE', 'WITH CONFIDENCE > ${1:0.7}'), ...next])
      if (this.take('WITH')) {
        this.expecting([template('CONFIDENCE', 'CONFIDENCE > ${1:0.7}')])
        this.need('CONFIDENCE')
        this.expecting([{ label: '>', kind: 'operator', insertText: '> ' }])
        this.need('>')
        this.needType('number')
        this.expecting(next)
      }
    }
    if (this.take('RELATED')) {
      this.expecting([keyword('TO', "TO '${1:document id}'", { isSnippet: true, continues: false })])
      this.need('TO')
      this.needType('string')
      this.expecting([keyword('AS'), ...afterRelated])
      if (this.take('AS')) {
        this.expecting(RQL_RELATIONS.map((relation) => keyword(relation)))
        this.index += 1
        this.expecting(afterRelated)
      }
    } else if (this.token?.type === 'keyword' && (RQL_RELATIONS as readonly string[]).includes(this.token.value)) {
      this.index += 1
      this.needType('string')
      this.expecting(afterRelated)
    }
    if (this.take('GROUP')) {
      this.expecting([keyword('BY')])
      this.need('BY')
      do {
        this.expecting({ kind: 'field', use: 'group' })
        this.path()
        this.expecting(afterGroup)
      } while (this.take(','))
    }
    if (this.take('ORDER')) {
      this.expecting([keyword('BY')])
      this.need('BY')
      this.expecting({ kind: 'field', use: 'sort' })
      this.path()
      this.expecting([keyword('ASC'), keyword('DESC'), limit])
      if (this.take('ASC') || this.take('DESC')) this.expecting([limit])
    }
    if (this.take('LIMIT')) {
      this.needType('number')
      this.expecting(ranked || !aggregated ? [template('OFFSET', 'OFFSET ${1:20}')] : [])
      if (this.take('OFFSET')) {
        this.needType('number')
        this.expecting([])
      }
    }
    throw new NotRql()
  }

  private update(): void {
    this.table()
    this.expecting([keyword('SET')])
    this.need('SET')
    do {
      this.expecting({ kind: 'field', use: 'assign' })
      const field = this.path()
      this.expecting([{ label: '=', kind: 'operator', insertText: '= ', continues: true }])
      this.need('=')
      this.expecting({ kind: 'value', field })
      if (this.at('(')) this.list(field)
      else this.value()
      this.expecting([keyword('WHERE')])
    } while (this.take(','))
    this.where([])
  }

  private where(next: CompletionItem[]): void {
    if (!this.take('WHERE')) return
    this.condition(next, 0)
  }

  private condition(next: CompletionItem[], depth: number): void {
    const close: CompletionItem = { label: ')', kind: 'operator', insertText: ') ', continues: true }
    do {
      this.primary(next, depth)
      this.expecting([keyword('AND'), keyword('OR'), ...(depth > 0 ? [close] : next)])
    } while (this.take('AND') || this.take('OR'))
  }

  private primary(next: CompletionItem[], depth: number): void {
    const not = { ...keyword('NOT'), detail: 'before the field' }
    this.expecting({ kind: 'field', use: 'filter', extra: [not] })
    // The server takes one NOT per condition.
    if (this.take('NOT')) this.expecting({ kind: 'field', use: 'filter' })
    if (this.take('(')) {
      this.condition(next, depth + 1)
      this.need(')')
      return
    }
    if (this.token?.type === 'string') {
      this.index += 1
      this.expecting([keyword('IN')])
      this.need('IN')
      this.expecting({ kind: 'field', use: 'filter' })
      this.path()
      return
    }

    const field = this.path()
    this.expecting({ kind: 'operator', field })
    if (this.take('IS')) {
      this.expecting([keyword('NULL'), keyword('NOT NULL')])
      if (this.take('NOT')) this.expecting([keyword('NULL')])
      this.need('NULL')
    } else if (this.take('CONTAINS')) {
      this.expecting([template('ANY', "ANY ('${1}')"), template('ALL', "ALL ('${1}')")])
      if (!this.take('ANY')) this.need('ALL')
      this.list(field)
    } else if (this.take('IN')) this.list(field)
    else if (this.take('LIKE')) {
      this.expecting({ kind: 'value', field, like: true })
      this.value()
    } else {
      if (this.token?.type !== 'operator') throw new NotRql()
      this.index += 1
      this.expecting({ kind: 'value', field })
      this.value()
    }
  }

  private list(field: string): void {
    this.expecting([{ label: '( )', kind: 'operator', insertText: "('${1}')", isSnippet: true }])
    this.need('(')
    do {
      this.expecting({ kind: 'value', field })
      this.value()
    } while (this.take(','))
    this.need(')')
  }

  private value(): void {
    const token = this.token
    if (!token) throw new AtCursor({ kind: 'items', items: [] })
    const literal = token.type === 'string' || token.type === 'number' || this.at('TRUE') || this.at('FALSE') || this.at('NULL')
    if (!literal) throw new NotRql()
    this.index += 1
  }
}

function expectedAfter(tokens: RqlToken[]): Expectation | null {
  try {
    new Walker(tokens).statement()
  } catch (stop) {
    if (stop instanceof AtCursor) return stop.expected
    if (!(stop instanceof NotRql)) throw stop
  }
  return null
}

/** True when RQL can spell the path. It has no quoted identifiers, and keywords cannot be names. */
function isAddressable(path: string): boolean {
  const tokens = tokenizeRql(path)
  return tokens.length > 0 && tokens.every((token, i) => (i % 2 === 0 ? token.type === 'identifier' : token.text === '.'))
}

/** The server accepts a table's name or its id. The id covers names that are not plain words. */
export function tableReference(table: CompletionTable): string | null {
  return [table.name, table.id].find((name) => /^\w+$/.test(name) && isAddressable(name)) ?? null
}

function findTable(tokens: RqlToken[], source: CompletionSource): CompletionTable | undefined {
  const index = tokens.findIndex((token) => token.type === 'keyword' && (token.value === 'FROM' || token.value === 'UPDATE'))
  const name = index >= 0 && tokens[index + 1]?.type === 'identifier' ? tokens[index + 1].text : null
  if (name) return source.tables.find((table) => table.name === name || table.id === name)
  return source.tables.length === 1 ? source.tables[0] : undefined
}

async function metadataFields(table: CompletionTable | undefined, source: CompletionSource): Promise<CompletionColumn[]> {
  const tables = table ? [table] : source.tables.length <= MAX_TABLES_TO_SCAN ? source.tables : []
  const found = await Promise.all(tables.map((entry) => source.getFields(entry).catch(() => [])))
  const byName = new Map<string, CompletionColumn>()
  for (const column of found.flat()) if (!byName.has(column.name)) byName.set(column.name, column)
  return [...byName.values()]
}

async function fieldItems(
  use: FieldUse,
  table: CompletionTable | undefined,
  source: CompletionSource,
): Promise<CompletionItem[]> {
  const after = use === 'filter' || use === 'assign' ? ' ' : ''
  const item = (name: string, detail: string): CompletionItem => ({
    label: name,
    kind: 'field',
    detail,
    insertText: `${name}${after}`,
    continues: after !== '',
  })

  return [
    ...DOCUMENT_FIELDS.filter((field) => field.uses.includes(use)).map((field) =>
      item(field.name, field.detail ? `${field.type}, ${field.detail}` : field.type),
    ),
    ...(await metadataFields(table, source))
      .filter(({ name, type }) => isAddressable(name) && (use !== 'aggregate' || NUMERIC.has(type)))
      .map(({ name, type }) => item(name, type)),
  ]
}

async function columnType(
  field: string,
  table: CompletionTable | undefined,
  source: CompletionSource,
): Promise<string | undefined> {
  const known = DOCUMENT_FIELDS.find((column) => column.name === field)
  if (known) return known.type
  return (await metadataFields(table, source)).find((column) => column.name === field)?.type
}

function operatorItems(type: string | undefined): CompletionItem[] {
  const operator = (label: string, detail?: string): CompletionItem => ({
    label,
    kind: 'operator',
    detail,
    insertText: `${label} `,
    continues: true,
  })
  const isNull = [keyword('IS NULL'), keyword('IS NOT NULL')]
  if (type === 'array') {
    return [
      template('CONTAINS ANY', "CONTAINS ANY ('${1}')", 'at least one'),
      template('CONTAINS ALL', "CONTAINS ALL ('${1}')", 'every one'),
      ...isNull,
    ]
  }
  const equality = [operator('='), operator('!=')]
  if (type === 'boolean') return [...equality, ...isNull]
  // The server compares numbers only. On text these never match.
  const ordering = [operator('>'), operator('>='), operator('<'), operator('<=')]
  const list = template('IN', "IN ('${1}')", 'any of a list')
  if (type && NUMERIC.has(type)) return [...equality, ...ordering, template('IN', 'IN (${1})', 'any of a list'), ...isNull]
  const text = [template('LIKE', "LIKE '%${1}%'", '% matches any text'), list]
  return [...equality, ...text, ...(type === undefined ? ordering : []), ...isNull]
}

const quote = (value: string) => `'${value.replace(/[\\']/g, '\\$&')}'`

async function valueItems(
  field: string,
  table: CompletionTable | undefined,
  source: CompletionSource,
): Promise<{ value: string; type: string | undefined }[]> {
  const type = await columnType(field, table, source)
  if (type === 'boolean') return ['true', 'false'].map((value) => ({ value, type }))
  const searchable = field === 'title' || field === 'tags' || field.startsWith('metadata.')
  if (!table || !searchable) return []
  const values = await source.getValues(table, field).catch(() => [])
  return values.map((value) => ({ value, type }))
}

function startItems(source: CompletionSource): CompletionItem[] {
  const table = source.tables.map(tableReference).find(Boolean) ?? 'table_name'
  const snippet = (label: string, insertText: string, detail: string): CompletionItem => ({
    label,
    kind: 'snippet',
    insertText,
    isSnippet: true,
    detail,
  })
  return [
    keyword('SELECT'),
    snippet('SELECT rows', `SELECT * FROM \${1:${table}} LIMIT \${2:20}`, 'browse documents'),
    snippet('SELECT with SEARCH', `SELECT * FROM \${1:${table}} SEARCH '\${2:keywords}'`, 'full text'),
    snippet('SELECT with REASON', `SELECT * FROM \${1:${table}} REASON '\${2:question}'`, 'answered by the LLM'),
    snippet('SELECT with GROUP BY', `SELECT COUNT(*) FROM \${1:${table}} GROUP BY \${2:metadata.field}`, 'count per value'),
    { ...keyword('EXPLAIN', 'EXPLAIN SELECT '), detail: 'show the plan without running it' },
    snippet('UPDATE', `UPDATE \${1:${table}} SET \${2:title} = '\${3:value}' WHERE \${4:id} = '\${5}'`, 'change documents'),
    snippet('DELETE FROM', `DELETE FROM \${1:${table}} WHERE \${2:id} = '\${3}'`, 'delete documents'),
  ]
}

/** Tokens of the statement the cursor is in, up to `end`. */
function statementTokens(text: string, end: number): RqlToken[] {
  let tokens: RqlToken[] = []
  for (const token of tokenizeRql(text.slice(0, end))) {
    if (token.type === 'comment') continue
    if (token.type === 'semicolon') {
      tokens = []
      continue
    }
    const previous = tokens[tokens.length - 1]
    const opens = token.type === 'keyword' && ['SELECT', 'EXPLAIN', 'UPDATE', 'DELETE'].includes(token.value)
    const isNewLine = previous && /\n/.test(text.slice(previous.end, token.start))
    if (opens && isNewLine && !(token.value === 'SELECT' && previous.value === 'EXPLAIN')) tokens = []
    tokens.push(token)
  }
  return tokens
}

export async function completeRql(text: string, cursor: number, source: CompletionSource): Promise<CompletionResult> {
  const none: CompletionResult = { items: [], start: cursor, end: cursor }
  const all = tokenizeRql(text)
  const inside = all.find((token) => token.start < cursor && (cursor < token.end || (cursor === token.end && !token.closed)))
  if (inside?.type === 'comment' || all.some((token) => token.type === 'comment' && token.end === cursor)) return none

  if (inside?.type === 'string') {
    const before = statementTokens(text, inside.start)
    const expected = expectedAfter(before)
    if (expected?.kind !== 'value') return none
    const table = findTable(statementTokens(text, text.length), source) ?? findTable(before, source)
    const quoteMark = inside.text[0]
    const values = await valueItems(expected.field, table, source)
    return {
      start: inside.start + 1,
      end: inside.closed ? inside.end - 1 : inside.end,
      items: values.map(({ value }) => ({
        label: value,
        kind: 'value',
        insertText: value.replace(quoteMark === '"' ? /[\\"]/g : /[\\']/g, '\\$&'),
      })),
    }
  }

  const prefix = text.slice(0, cursor).match(/[A-Za-z_][\w.[\]]*$/)?.[0] ?? ''
  const start = cursor - prefix.length
  const tokens = statementTokens(text, start)
  const last = tokens[tokens.length - 1]
  // "LIMIT 10" with the cursor right after the 0 is still a number being typed.
  if (last && last.end === start && !(last.type === 'operator' || ['(', ','].includes(last.text))) return none

  const expected = expectedAfter(tokens)
  const result = (items: CompletionItem[]): CompletionResult => ({ items, start, end: cursor })

  // A word on a line of its own can also begin the next statement.
  const onNewLine = last !== undefined && /\n\s*$/.test(text.slice(last.end, start))
  const namesTable = tokens.some((token) => token.value === 'FROM' || token.value === 'UPDATE')
  const starters = onNewLine && namesTable && !prefix.includes('.') ? startItems(source) : []

  if (!expected) return result(starters)

  // The statement may already name its table further on, as in "SELECT | FROM legal".
  const rest = all.filter((token) => token.start >= start && token.type !== 'comment')
  const boundary = rest.findIndex((token) => token.type === 'semicolon')
  const table = findTable([...tokens, ...(boundary >= 0 ? rest.slice(0, boundary) : rest)], source)

  switch (expected.kind) {
    case 'start':
      return result(startItems(source))
    case 'items':
      return result([...expected.items, ...starters])
    case 'table':
      return result(
        source.tables.flatMap((entry) => {
          const reference = tableReference(entry)
          return reference
            ? [{ label: entry.name, kind: 'table' as const, detail: 'table', insertText: `${reference} `, continues: true }]
            : []
        }),
      )
    case 'field':
      return result([...(await fieldItems(expected.use, table, source)), ...(expected.extra ?? [])])
    case 'operator':
      return result(operatorItems(await columnType(expected.field, table, source)))
    case 'value': {
      const values = await valueItems(expected.field, table, source)
      const items = values.map(({ value, type }): CompletionItem => ({
        label: value,
        kind: 'value',
        insertText: type === 'boolean' || (type && NUMERIC.has(type)) ? value : quote(value),
      }))
      const pattern = template("'%text%'", "'%${1:text}%'", '% matches any text')
      return result(expected.like ? [pattern, ...items] : items)
    }
  }
}
