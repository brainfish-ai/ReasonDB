import { tokenizeRql, type RqlToken } from '@reasondb/rql-editor'

/** Rust names of lexer tokens whose spelling differs from the keyword. */
const TOKEN_TEXT: Record<string, string> = {
  Eq: '=',
  Ne: '!=',
  Lt: '<',
  Gt: '>',
  Le: '<=',
  Ge: '>=',
  LParen: '(',
  RParen: ')',
  LBracket: '[',
  RBracket: ']',
  Comma: ',',
  Dot: '.',
  Star: '*',
}

const KINDS: Record<string, string | undefined> = {
  identifier: 'a name',
  number: 'a number',
  string: 'text in quotes',
  value: 'a value',
}

const keywordText = (name: string) => name.replace(/([a-z])([A-Z])/g, '$1_$2').toUpperCase()

/** What the parser stopped at, from its debug output: `Identifier("JOIN")`, `Eof`, `Gt`, `Select`. */
function readFound(found: string): { text: string | null; isEnd: boolean } {
  if (found === 'Eof') return { text: null, isEnd: true }
  const number = found.match(/^Number\((.*)\)$/)?.[1]
  if (number) return { text: String(Number(number)), isEnd: false }
  const literal = found.match(/^(?:Identifier|String)\("([\s\S]*)"\)$/)?.[1]
  if (literal !== undefined) return { text: literal.replace(/\\(.)/g, '$1'), isEnd: false }
  return { text: TOKEN_TEXT[found] ?? keywordText(found), isEnd: false }
}

const PREFIX = /^(?:(?:Invalid (?:request|query)|Query error|Parse error|Parser error|Lexer error):\s*)+/i

/** The server's parser message in plain words, or the message unchanged when it is about something else. */
export function describeRqlError(message: string): string {
  const isLexer = /Lexer error:/i.test(message)
  let text = message.trim().replace(PREFIX, '')
  if (text === message.trim()) return message

  const found = text.match(/\s*\(found ([\s\S]*)\)$/)
  if (found) text = text.slice(0, found.index)
  text = text.replace(/\s+at line \d+, column \d+$/, '')
  const expected = text.match(/\s*\(expected ([\s\S]*)\)$/)
  if (expected) text = text.slice(0, expected.index)

  if (isLexer) {
    if (/Unterminated string/i.test(text)) return 'This text has no closing quote.'
    const character = text.match(/^Unexpected character '([\s\S])'/)?.[1]
    return character ? `RQL does not use the character ${character}` : text
  }

  const stop = found ? readFound(found[1]) : null
  const where = stop?.isEnd ? ' at the end of the query' : stop?.text ? `, but found ${stop.text}` : ''
  if (/^Unexpected tokens after query/.test(text)) return `${stop?.text ?? 'This'} is not valid here.`
  if (/after CONTAINS/.test(text)) return "Expected CONTAINS ANY ('...') or CONTAINS ALL ('...')."
  if (/comparison operator/i.test(text)) {
    if (stop?.text === 'NOT') return 'Put NOT before the field, as in NOT title = \'...\'.'
    return `Expected an operator such as =, != or LIKE${where}.`
  }
  const kind = KINDS[text.match(/^Expected ([a-z]+)$/)?.[1] ?? '']
  if (kind) return `Expected ${kind}${where}.`
  const single = text.match(/^Expected ([A-Z]\w*)$/)
  if (single) return `Expected ${TOKEN_TEXT[single[1]] ?? keywordText(single[1])}${where}.`
  return `${text}${where}.`.replace(/\.\.$/, '.')
}

function spelling(token: RqlToken): string {
  if (token.type === 'number') return String(Number(token.text))
  return token.text === '<>' ? '!=' : token.value
}

/**
 * Where in the statement the error is. The server reports every parser error at line 1, column 1, so
 * this finds the token the message names. Falls back to the whole statement when that is ambiguous.
 */
export function locateRqlError(statement: string, message: string): { start: number; end: number } {
  const whole = { start: 0, end: statement.length }
  const span = (token?: RqlToken) => (token ? { start: token.start, end: token.end } : whole)
  const tokens = tokenizeRql(statement).filter((token) => token.type !== 'comment')

  if (/Lexer error:/i.test(message)) {
    return span(tokens.find((token) => token.type === 'invalid' || token.type === 'semicolon' || !token.closed))
  }
  const found = message.match(/\(found ([\s\S]*)\)$/)?.[1]
  if (!found) return whole
  const { text, isEnd } = readFound(found)
  if (isEnd) return span(tokens[tokens.length - 1])
  const matches = tokens.filter((token) => spelling(token) === text)
  return matches.length === 1 ? span(matches[0]) : whole
}
