/**
 * RQL as the server's lexer reads it (crates/reasondb-core/src/rql/lexer.rs).
 * `rql-syntax.test.ts` compares these lists with that file, so change both together.
 */

export const RQL_RELATIONS = [
  'REFERENCES', 'REFERENCED_BY', 'FOLLOWS_UP', 'FOLLOWED_UP_BY',
  'SUPERSEDES', 'SUPERSEDED_BY', 'PARENT_OF', 'CHILD_OF',
] as const

export const RQL_AGGREGATES = ['COUNT', 'SUM', 'AVG', 'MIN', 'MAX'] as const

export const RQL_KEYWORDS = [
  'SELECT', 'FROM', 'WHERE', 'UPDATE', 'DELETE', 'SET', 'EXPLAIN',
  'AND', 'OR', 'NOT', 'IN', 'LIKE', 'IS', 'NULL', 'TRUE', 'FALSE',
  'CONTAINS', 'ALL', 'ANY',
  'SEARCH', 'REASON', 'WITH', 'CONFIDENCE',
  'RELATED', 'TO', ...RQL_RELATIONS,
  'GROUP', 'ORDER', 'BY', 'ASC', 'DESC', 'LIMIT', 'OFFSET', 'AS',
] as const

export const RQL_OPERATORS = ['=', '!=', '<>', '<', '>', '<=', '>='] as const

export const RQL_SYMBOLS = ['*', ',', '.', '(', ')', '[', ']'] as const

export type RqlTokenType =
  | 'keyword'
  | 'aggregate'
  | 'identifier'
  | 'string'
  | 'number'
  | 'operator'
  | 'symbol'
  | 'comment'
  /** Separates statements in an editor. The server takes one statement at a time and rejects it. */
  | 'semicolon'
  | 'invalid'

export interface RqlToken {
  type: RqlTokenType
  /** Exact source text. */
  text: string
  /** Upper case for keywords and aggregates, the unescaped content for strings, the source text otherwise. */
  value: string
  start: number
  end: number
  /** False for a string with no closing quote. */
  closed: boolean
}

const KEYWORD_SET: ReadonlySet<string> = new Set(RQL_KEYWORDS)
const AGGREGATE_SET: ReadonlySet<string> = new Set(RQL_AGGREGATES)
const ESCAPES: Record<string, string> = { n: '\n', t: '\t', r: '\r' }

/** Never throws: text the server would reject comes back as an `invalid` token or an unclosed string. */
export function tokenizeRql(text: string): RqlToken[] {
  const tokens: RqlToken[] = []
  let position = 0

  const push = (type: RqlTokenType, end: number, value?: string, closed = true) => {
    const source = text.slice(position, end)
    tokens.push({ type, text: source, value: value ?? source, start: position, end, closed })
    position = end
  }

  while (position < text.length) {
    const char = text[position]

    if (/\s/.test(char)) {
      position += 1
      continue
    }

    if (char === '-' && text[position + 1] === '-') {
      const newline = text.indexOf('\n', position)
      push('comment', newline === -1 ? text.length : newline)
      continue
    }

    if (char === "'" || char === '"') {
      let end = position + 1
      let value = ''
      while (end < text.length && text[end] !== char) {
        if (text[end] === '\\') {
          end += 1
          if (end < text.length) value += ESCAPES[text[end]] ?? text[end]
        } else {
          value += text[end]
        }
        end += 1
      }
      const closed = end < text.length
      push('string', Math.min(end + 1, text.length), value, closed)
      continue
    }

    const rest = text.slice(position)

    const number = rest.match(/^-?\d+(?:\.\d*)?/)
    if (number) {
      push('number', position + number[0].length)
      continue
    }

    const word = rest.match(/^[A-Za-z_][A-Za-z0-9_]*/)
    if (word) {
      const upper = word[0].toUpperCase()
      const end = position + word[0].length
      if (KEYWORD_SET.has(upper)) push('keyword', end, upper)
      else if (AGGREGATE_SET.has(upper)) push('aggregate', end, upper)
      else push('identifier', end)
      continue
    }

    const operator = rest.match(/^(?:!=|<>|<=|>=|=|<|>)/)
    if (operator) {
      push('operator', position + operator[0].length)
      continue
    }

    if (char === ';') push('semicolon', position + 1)
    else if ((RQL_SYMBOLS as readonly string[]).includes(char)) push('symbol', position + 1)
    else push('invalid', position + 1)
  }

  return tokens
}
