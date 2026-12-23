import { describe, expect, it } from 'vitest'
import { describeRqlError, locateRqlError } from './rql-errors'

/** Messages copied from the server's /v1/query/validate. */
const CASES: [query: string, message: string, text: string, marked: string][] = [
  [
    'SELECT * FROM a JOIN b',
    'Parse error: Unexpected tokens after query (found Identifier("JOIN"))',
    'JOIN is not valid here.',
    'JOIN',
  ],
  [
    'SELECT * FROM',
    'Parse error: Expected identifier (found Eof)',
    'Expected a name at the end of the query.',
    'FROM',
  ],
  [
    "SELECT * FROM a WHERE title NOT IN ('x')",
    'Parse error: Expected comparison operator (expected =, !=, <, >, <=, >=) (found Not)',
    "Put NOT before the field, as in NOT title = '...'.",
    'NOT',
  ],
  [
    "SELECT * FROM a WHERE title = 'abc",
    "Lexer error: Unterminated string literal at line 1, column 31 (found 'abc')",
    'This text has no closing quote.',
    "'abc",
  ],
  [
    'SELECT * FROM a # b',
    "Lexer error: Unexpected character '#' at line 1, column 17 (found '#')",
    'RQL does not use the character #',
    '#',
  ],
  ['FOO', 'Parse error: Expected Select (expected Select) (found Identifier("FOO"))', 'Expected SELECT, but found FOO.', 'FOO'],
  [
    "SELECT * FROM a REASON 'q' WITH CONFIDENCE >= 0.5",
    'Parse error: Expected Gt (expected Gt) (found Ge)',
    'Expected >, but found >=.',
    '>=',
  ],
  [
    "SELECT * FROM a WHERE tags CONTAINS 'x'",
    'Parse error: Expected ALL or ANY after CONTAINS (expected ALL or ANY)',
    "Expected CONTAINS ANY ('...') or CONTAINS ALL ('...').",
    "SELECT * FROM a WHERE tags CONTAINS 'x'",
  ],
]

describe('RQL errors', () => {
  it.each(CASES)('%s', (query, message, text, marked) => {
    expect(describeRqlError(message)).toBe(text)
    expect(describeRqlError(`Invalid request: Invalid query: ${message}`)).toBe(text)
    const { start, end } = locateRqlError(query, message)
    expect(query.slice(start, end)).toBe(marked)
  })

  it('marks the whole statement when the named token appears twice', () => {
    const query = 'SELECT title title FROM a title'
    const message = 'Parse error: Expected From (expected From) (found Identifier("title"))'
    expect(locateRqlError(query, message)).toEqual({ start: 0, end: query.length })
  })

  it.each([
    ['Expected number (found String("x"))', 'Expected a number, but found x.'],
    ['Expected string (found Identifier("foo"))', 'Expected text in quotes, but found foo.'],
    ['Expected value (expected string, number, true, false, or null) (found Eof)', 'Expected a value at the end of the query.'],
    ['Expected RParen (expected RParen) (found Eof)', 'Expected ) at the end of the query.'],
    ['Expected identifier (found Star)', 'Expected a name, but found *.'],
    ['Expected aggregate function (found Identifier("title"))', 'Expected aggregate function, but found title.'],
    ['Expected relation type (expected references, referenced_by, supersedes, etc.) (found String("y"))', 'Expected relation type, but found y.'],
  ])('%s', (message, text) => {
    expect(describeRqlError(`Parse error: ${message}`)).toBe(text)
  })

  it('leaves other errors alone', () => {
    expect(describeRqlError('Resource not found: Table not found: x')).toBe('Resource not found: Table not found: x')
  })
})
