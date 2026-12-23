import { describe, expect, it } from 'vitest'
import { describeRqlStatement, splitRqlStatements, statementAt } from './rql-statements'

const split = (text: string) => splitRqlStatements(text).map((statement) => statement.text)

describe('splitRqlStatements', () => {
  it('splits on semicolons and drops them', () => {
    expect(split('SELECT * FROM a; SELECT * FROM b;;')).toEqual(['SELECT * FROM a', 'SELECT * FROM b'])
  })

  it('ignores semicolons and keywords inside strings and comments', () => {
    const query = "SELECT * FROM a -- first; SELECT\nWHERE title = 'x; y\nSELECT z'"
    expect(split(query)).toEqual([query])
  })

  it.each([
    ['SELECT * FROM b'],
    ['EXPLAIN SELECT * FROM b'],
    ["UPDATE b SET title = 'x'"],
    ['DELETE FROM b'],
    ['  delete from b'],
  ])('starts a new statement at a line opening with %s', (second) => {
    expect(split(`SELECT * FROM a\n${second}`)).toEqual(['SELECT * FROM a', second.trim()])
  })

  it('keeps EXPLAIN with the SELECT on the next line', () => {
    expect(split('EXPLAIN\nSELECT * FROM a')).toEqual(['EXPLAIN\nSELECT * FROM a'])
  })

  it('flags two statements on one line instead of guessing', () => {
    const [statement, ...rest] = splitRqlStatements('SELECT * FROM a DELETE FROM b')
    expect(rest).toEqual([])
    expect(statement.runsTogether).toBe(true)
    expect(splitRqlStatements('EXPLAIN SELECT * FROM a')[0].runsTogether).toBe(false)
  })

  it('skips text that is only comments', () => {
    expect(split('-- nothing here\n;')).toEqual([])
    expect(split('-- note\nSELECT * FROM a')).toEqual(['SELECT * FROM a'])
  })

  it('reports offsets into the original text', () => {
    const text = '\n SELECT * FROM a ;\nDELETE FROM b'
    for (const statement of splitRqlStatements(text)) {
      expect(text.slice(statement.start, statement.end)).toBe(statement.text)
    }
  })
})

describe('statementAt', () => {
  const text = 'SELECT * FROM a;\n\n\nDELETE FROM b'
  const statements = splitRqlStatements(text)

  it('finds the statement under or nearest to the cursor', () => {
    expect(statementAt(statements, 3)?.text).toBe('SELECT * FROM a')
    expect(statementAt(statements, 16)?.text).toBe('SELECT * FROM a')
    expect(statementAt(statements, text.length)?.text).toBe('DELETE FROM b')
    expect(statementAt([], 0)).toBeNull()
  })
})

describe('describeRqlStatement', () => {
  it.each([
    ['SELECT * FROM legal', 'select', 'legal'],
    ['explain select * from legal', 'explain', 'legal'],
    ["UPDATE legal SET title = 'SELECT x FROM y'", 'update', 'legal'],
    ['DELETE FROM legal', 'delete', 'legal'],
    ['DROP TABLE legal', 'unknown', null],
    ['SELECT *', 'select', null],
  ])('reads the kind and table of %s', (text, kind, table) => {
    expect(describeRqlStatement(text)).toMatchObject({ kind, table })
  })

  it('finds WHERE and REASON clauses but not the words in strings', () => {
    expect(describeRqlStatement("DELETE FROM a WHERE title = 'x'").hasWhere).toBe(true)
    expect(describeRqlStatement("SELECT * FROM a WHERE title = 'REASON'").hasReason).toBe(false)
    expect(describeRqlStatement("SELECT * FROM a REASON 'why?'").hasReason).toBe(true)
  })

  it('lists projected columns in order, as the server names them', () => {
    expect(describeRqlStatement('SELECT title, metadata.a[0].b AS b, metadata.c FROM t').columns).toEqual([
      'title', 'b', 'metadata.c',
    ])
    expect(describeRqlStatement('SELECT * FROM t').columns).toBeNull()
    expect(describeRqlStatement('SELECT COUNT(*) FROM t').columns).toBeNull()
  })

  it('labels aggregates by alias or expression', () => {
    expect(
      describeRqlStatement('SELECT COUNT(*), SUM(metadata.value), AVG(metadata.value) AS mean FROM t').aggregates,
    ).toEqual(['count(*)', 'sum(metadata.value)', 'mean'])
    expect(describeRqlStatement('SELECT * FROM t').aggregates).toEqual([])
  })

  it('lists full GROUP BY paths', () => {
    expect(describeRqlStatement('SELECT COUNT(*) FROM t GROUP BY metadata.author, metadata.status LIMIT 5').groupBy).toEqual([
      'metadata.author', 'metadata.status',
    ])
  })
})
