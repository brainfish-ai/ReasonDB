import type { ColumnInfo, ColumnType } from '@/lib/filter-types'

export type SearchContext =
  | { kind: 'column'; prefix: string }
  | { kind: 'operator'; column: string; prefix: string }
  | { kind: 'value'; column: string; columnType?: ColumnType; prefix: string; hasQuote: boolean }
  | { kind: 'text'; prefix: string }

export interface Suggestion {
  label: string
  detail?: string
  /** Input text once this suggestion is accepted. */
  text: string
  /** The text is a finished filter, so accepting it runs the search. */
  complete: boolean
}

const VALUE_OPERATORS = [
  '!=', '>=', '<=', '<>', '=', '>', '<',
  'not contains', 'contains', 'starts with', 'ends with',
]

const OPERATORS: { operator: string; detail?: string; types: ColumnType[] }[] = [
  { operator: 'contains', types: ['text', 'array', 'json'] },
  { operator: '=', detail: 'equals', types: ['text', 'number', 'date', 'boolean'] },
  { operator: '!=', detail: 'does not equal', types: ['text', 'number', 'date', 'boolean'] },
  { operator: 'starts with', types: ['text'] },
  { operator: 'ends with', types: ['text'] },
  { operator: '>', detail: 'greater than', types: ['number', 'date'] },
  { operator: '>=', detail: 'at least', types: ['number', 'date'] },
  { operator: '<', detail: 'less than', types: ['number', 'date'] },
  { operator: '<=', detail: 'at most', types: ['number', 'date'] },
  { operator: 'is null', types: ['text', 'number', 'date', 'boolean', 'array', 'json'] },
  { operator: 'is not null', types: ['text', 'number', 'date', 'boolean', 'array', 'json'] },
]

const MAX_SUGGESTIONS = 10

function findColumn(name: string, columns: ColumnInfo[]): ColumnInfo | undefined {
  const target = name.toLowerCase()
  return columns.find(
    (column) => column.name.toLowerCase() === target || column.path.toLowerCase() === target,
  )
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
}

/** Works out whether the user is typing a field, an operator, a value, or plain text. */
export function detectSearchContext(input: string, columns: ColumnInfo[]): SearchContext {
  // The trailing space is meaningful: "title " is a finished field name.
  const text = input.trimStart()

  for (const operator of VALUE_OPERATORS) {
    const isWord = /[a-z]/.test(operator)
    const source = escapeRegExp(operator).replace(/ /g, '\\s+')
    const match = text.match(new RegExp(`^([\\w.]+)${isWord ? '\\s+' : '\\s*'}${source}${isWord ? '\\s+' : '\\s*'}(.*)$`, 'i'))
    if (!match) continue
    const column = findColumn(match[1], columns)
    return {
      kind: 'value',
      column: column?.path ?? match[1],
      columnType: column?.type,
      prefix: match[2].replace(/^["']|["']$/g, ''),
      hasQuote: /^["']/.test(match[2]),
    }
  }

  const operatorMatch = text.match(/^([\w.]+)\s+(.*)$/)
  if (operatorMatch && findColumn(operatorMatch[1], columns)) {
    const prefix = operatorMatch[2].toLowerCase()
    if (OPERATORS.some(({ operator }) => operator.startsWith(prefix))) {
      return { kind: 'operator', column: operatorMatch[1], prefix }
    }
  }

  if (/^[\w.]*$/.test(text)) return { kind: 'column', prefix: text }
  return { kind: 'text', prefix: text.trim() }
}

export function getSuggestions(
  input: string,
  context: SearchContext,
  columns: ColumnInfo[],
  values: string[] | undefined,
): Suggestion[] {
  const prefix = context.prefix.toLowerCase()

  switch (context.kind) {
    case 'column':
      return columns
        .filter((column) => column.name.toLowerCase().includes(prefix))
        .slice(0, MAX_SUGGESTIONS)
        .map((column) => ({
          label: column.name,
          detail: column.type,
          text: `${column.name} `,
          complete: false,
        }))

    case 'operator': {
      const type = findColumn(context.column, columns)?.type ?? 'unknown'
      return OPERATORS.filter(
        ({ operator, types }) =>
          (type === 'unknown' || types.includes(type)) && operator.startsWith(prefix),
      ).map(({ operator, detail }) => {
        const complete = operator.endsWith('null')
        return {
          label: operator,
          detail,
          text: `${context.column} ${operator}${complete ? '' : ' '}`,
          complete,
        }
      })
    }

    case 'value': {
      const options = context.columnType === 'boolean' ? ['true', 'false'] : values ?? []
      const typed = context.prefix.length + (context.hasQuote ? 1 : 0)
      const hasClosingQuote = context.hasQuote && context.prefix !== '' && /["']$/.test(input)
      const before = input.slice(0, input.length - typed - (hasClosingQuote ? 1 : 0))
      return options
        .filter((value) => value.toLowerCase().includes(prefix))
        .slice(0, MAX_SUGGESTIONS)
        .map((value) => ({
          label: value,
          text: before + (/^[\w.-]+$/.test(value) ? value : `"${value}"`),
          complete: true,
        }))
    }

    case 'text':
      return []
  }
}

/** A short reason the text cannot run as a filter yet, or null when it can. */
export function validateQuery(input: string, columns: ColumnInfo[]): string | null {
  const text = input.trim()
  if (!text) return null

  if (/^[\w.]+\s*(==|===|><)/.test(text)) return 'Use = to compare values.'
  if (/^[\w.]+\s*([!<>]?=|<>|<|>)$/.test(text) || /^[\w.]+\s+(contains|starts\s+with|ends\s+with)$/i.test(text)) {
    return 'Add a value after the operator.'
  }

  const filter = text.match(/^([\w.]+)\s*(?:!=|<>|>=?|<=?|=|\s(?:contains|starts\s+with|ends\s+with|is\s+(?:not\s+)?null)\b)/i)
  if (filter) {
    const name = filter[1].toLowerCase()
    const known = findColumn(name, columns) || columns.some((column) => column.path.toLowerCase().endsWith(`.${name}`))
    if (columns.length > 0 && !known) return `No field named "${filter[1]}".`
  }
  return null
}
