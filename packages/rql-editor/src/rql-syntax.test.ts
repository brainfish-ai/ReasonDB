import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { RQL_AGGREGATES, RQL_KEYWORDS, RQL_OPERATORS, RQL_RELATIONS, RQL_SYMBOLS, tokenizeRql } from './rql-syntax'
import { rqlLanguageConfig, rqlTokensProvider } from './rql-language'

const lexer = readFileSync(
  fileURLToPath(new URL('../../../crates/reasondb-core/src/rql/lexer.rs', import.meta.url)),
  'utf8',
)

const sorted = (items: Iterable<string>) => [...items].sort()

/** The spellings documented beside each variant of the Rust `Token` enum, such as `Ne, // != or <>`. */
function spellings(section: string, nextSection: string): string[] {
  const block = lexer.slice(lexer.indexOf(`    // ${section}`), lexer.indexOf(`    // ${nextSection}`))
  return [...block.matchAll(/^\s+\w+,\s*\/\/ (.+)$/gm)].flatMap((match) => match[1].trim().split(' or '))
}

describe('RQL syntax matches lexer.rs', () => {
  const rustKeywords = [...lexer.matchAll(/^\s+"([A-Z_]+)" => Token::/gm)].map((match) => match[1])

  it('reads the keyword table from the Rust source', () => {
    expect(rustKeywords.length).toBeGreaterThan(40)
  })

  it('has the same keywords', () => {
    expect(sorted([...RQL_KEYWORDS, ...RQL_AGGREGATES])).toEqual(sorted(rustKeywords))
  })

  it('has the same operators and symbols', () => {
    expect(sorted(RQL_OPERATORS)).toEqual(sorted(spellings('Operators', 'Literals')))
    expect(sorted(RQL_SYMBOLS)).toEqual(sorted(spellings('Symbols', 'Operators')))
  })

  it('uses the same lists for highlighting', () => {
    expect(rqlTokensProvider.keywords).toEqual([...RQL_KEYWORDS])
    expect(rqlTokensProvider.builtinFunctions).toEqual([...RQL_AGGREGATES])
    expect(rqlTokensProvider.operators).toEqual([...RQL_OPERATORS])
  })

  it('has line comments only', () => {
    expect(lexer).not.toContain("'/'")
    expect(rqlLanguageConfig.comments).toEqual({ lineComment: '--' })
    expect(tokenizeRql('/* x */').map((token) => token.type)).toContain('invalid')
  })
})

describe('tokenizeRql', () => {
  const types = (text: string) => tokenizeRql(text).map((token) => token.type)

  it('reads keywords in any case and leaves unknown words as identifiers', () => {
    expect(types('select x_1 From JOIN count')).toEqual(['keyword', 'identifier', 'keyword', 'identifier', 'aggregate'])
    expect(RQL_RELATIONS.every((relation) => tokenizeRql(relation)[0].type === 'keyword')).toBe(true)
  })

  it('unescapes strings like the server', () => {
    const [token] = tokenizeRql("'It\\'s\\n\\q'")
    expect(token).toMatchObject({ type: 'string', value: "It's\nq", closed: true })
  })

  it('treats a doubled quote as two strings', () => {
    expect(types("'a''b'")).toEqual(['string', 'string'])
  })

  it('marks an unclosed string instead of throwing', () => {
    expect(tokenizeRql("WHERE a = 'b")[3]).toMatchObject({ type: 'string', value: 'b', closed: false })
    expect(tokenizeRql("'b\\")[0]).toMatchObject({ closed: false, end: 3 })
  })

  it('reads numbers and operators', () => {
    expect(tokenizeRql('a>=-1.5 b<>2').map((token) => token.text)).toEqual(['a', '>=', '-1.5', 'b', '<>', '2'])
    expect(types('a == 1')).toEqual(['identifier', 'operator', 'operator', 'number'])
    expect(types('a && b')).toEqual(['identifier', 'invalid', 'invalid', 'identifier'])
  })

  it('keeps comments out of strings and strings out of comments', () => {
    expect(types("'-- no' -- it's\n1")).toEqual(['string', 'comment', 'number'])
  })
})
