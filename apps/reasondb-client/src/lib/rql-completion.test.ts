import { describe, expect, it, vi } from 'vitest'
import { completeRql, type CompletionSource } from './rql-completion'

const FIELDS: Record<string, { name: string; type: string }[]> = {
  tbl_1: [
    { name: 'metadata.author', type: 'text' },
    { name: 'metadata.value', type: 'integer' },
    { name: 'metadata.signed', type: 'boolean' },
    { name: 'metadata.parties', type: 'array' },
    { name: 'metadata.order', type: 'text' },
    { name: 'metadata.due date', type: 'text' },
  ],
  tbl_2: [{ name: 'metadata.severity', type: 'text' }],
}

const source: CompletionSource = {
  tables: [
    { id: 'tbl_1', name: 'contracts' },
    { id: 'tbl_2', name: 'group' },
  ],
  getFields: async (table) => FIELDS[table.id],
  getValues: async (_table, column) =>
    column === 'metadata.author' ? ['Ada', "O'Neil"] : column === 'tags' ? ['legal', 'nda'] : [],
}

/** `|` marks the cursor. */
async function complete(marked: string, from: CompletionSource = source) {
  const cursor = marked.indexOf('|')
  const text = marked.replace('|', '')
  const result = await completeRql(text, cursor, from)
  return {
    ...result,
    labels: result.items.map((item) => item.label),
    replaced: text.slice(result.start, result.end),
    item: (label: string) => result.items.find((item) => item.label === label),
  }
}

describe('completeRql', () => {
  it('starts with statements the server can run', async () => {
    const { labels, item } = await complete('|')
    expect(labels).toEqual([
      'SELECT',
      'SELECT rows',
      'SELECT with SEARCH',
      'SELECT with REASON',
      'SELECT with GROUP BY',
      'EXPLAIN',
      'UPDATE',
      'DELETE FROM',
    ])
    expect(item('SELECT with SEARCH')?.insertText).toBe("SELECT * FROM ${1:contracts} SEARCH '${2:keywords}'")
    expect(item('SELECT with REASON')?.insertText).toBe("SELECT * FROM ${1:contracts} REASON '${2:question}'")
  })

  it('never offers SQL that RQL does not have', async () => {
    const positions = [
      '|',
      'SELECT |',
      'SELECT * |',
      'SELECT * FROM contracts |',
      'SELECT * FROM contracts WHERE |',
      'SELECT * FROM contracts WHERE metadata.author |',
      "SELECT * FROM contracts WHERE title = 'a' |",
      'SELECT COUNT(*) FROM contracts |',
    ]
    for (const position of positions) {
      const { labels } = await complete(position)
      expect(labels.join('\n')).not.toMatch(/JOIN|HAVING|BETWEEN|INSERT|CREATE|DISTINCT|NOT LIKE|NOT IN|REASON ABOUT/)
      expect(labels).not.toContain('CONTAINS')
    }
  })

  it('names tables, and uses the id when the name is a keyword', async () => {
    const { labels, item } = await complete('SELECT * FROM |')
    expect(labels).toEqual(['contracts', 'group'])
    expect(item('group')?.insertText).toBe('tbl_2 ')
    expect((await complete('SELECT * FROM con|')).replaced).toBe('con')
    expect((await complete('UPDATE |')).labels).toContain('contracts')
    expect((await complete('DELETE FROM |')).labels).toContain('contracts')
  })

  it('offers clauses in the order the parser accepts', async () => {
    const afterTable = (await complete('SELECT * FROM contracts |')).labels
    expect(afterTable.slice(0, 5)).toEqual(['WHERE', 'SEARCH', 'REASON', 'ORDER BY', 'LIMIT'])
    expect(afterTable).toContain('RELATED TO')
    expect(afterTable).toContain('SUPERSEDES')
    expect(afterTable).not.toContain('GROUP BY')

    const afterSearch = (await complete("SELECT * FROM contracts SEARCH 'x' |")).labels
    expect(afterSearch).toContain('REASON')
    expect(afterSearch).not.toContain('WHERE')
    expect(afterSearch).not.toContain('ORDER BY')

    expect((await complete("SELECT * FROM contracts REASON 'x' |")).labels).toContain('WITH CONFIDENCE')
    expect((await complete("SELECT * FROM contracts REASON 'x' WITH CONFIDENCE > 0.5 |")).labels).toEqual([
      'ORDER BY',
      'LIMIT',
    ])
    expect((await complete('SELECT * FROM contracts LIMIT 10 |')).labels).toEqual(['OFFSET'])
    expect((await complete('SELECT * FROM contracts ORDER BY title |')).labels).toEqual(['ASC', 'DESC', 'LIMIT'])
    expect((await complete("SELECT * FROM contracts RELATED TO 'd' AS |")).labels).toContain('REFERENCED_BY')
    expect((await complete('EXPLAIN |')).labels).toEqual(['SELECT'])
  })

  it('offers GROUP BY only for aggregates', async () => {
    expect((await complete('SELECT COUNT(*) FROM contracts |')).labels).toContain('GROUP BY')
    expect((await complete('SELECT COUNT(*) FROM contracts GROUP BY |')).labels).toContain('metadata.author')
    expect((await complete('SELECT COUNT(*) FROM contracts |')).labels).not.toContain('LIMIT')
  })

  it('offers only numbers to numeric aggregates', async () => {
    expect((await complete('SELECT SUM(|) FROM contracts')).labels).toEqual(['metadata.value'])
  })

  it('completes fields before FROM from the table named later', async () => {
    const { labels } = await complete('SELECT | FROM contracts')
    expect(labels).toContain('metadata.author')
    expect(labels).not.toContain('metadata.severity')
    expect(labels).toContain('COUNT(*)')
  })

  it('replaces a whole dotted path', async () => {
    const { replaced, labels } = await complete('SELECT * FROM contracts WHERE metadata.au|')
    expect(replaced).toBe('metadata.au')
    expect(labels).toContain('metadata.author')
  })

  it('skips fields RQL cannot spell', async () => {
    const { labels } = await complete('SELECT * FROM contracts WHERE |')
    expect(labels).not.toContain('metadata.order')
    expect(labels).not.toContain('metadata.due date')
    expect(labels).not.toContain('content')
  })

  it('offers only fields that sort or change', async () => {
    expect((await complete('SELECT * FROM contracts ORDER BY |')).labels).toEqual([
      'title',
      'created_at',
      'updated_at',
      'metadata.author',
      'metadata.value',
      'metadata.signed',
      'metadata.parties',
    ])
    const assigned = (await complete('UPDATE contracts SET |')).labels
    expect(assigned).toContain('tags')
    expect(assigned).not.toContain('id')
  })

  it('matches operators to the field type', async () => {
    const on = async (field: string) => (await complete(`SELECT * FROM contracts WHERE ${field} |`)).labels
    expect(await on('tags')).toEqual(['CONTAINS ANY', 'CONTAINS ALL', 'IS NULL', 'IS NOT NULL'])
    expect(await on('metadata.value')).toContain('>=')
    expect(await on('metadata.author')).toEqual(['=', '!=', 'LIKE', 'IN', 'IS NULL', 'IS NOT NULL'])
    expect((await complete('SELECT * FROM contracts WHERE tags |')).item('CONTAINS ANY')?.insertText).toBe(
      "CONTAINS ANY ('${1}')",
    )
  })

  it('quotes text values and leaves booleans bare', async () => {
    const { items } = await complete('SELECT * FROM contracts WHERE metadata.author = |')
    expect(items.map((item) => item.insertText)).toEqual(["'Ada'", "'O\\'Neil'"])
    expect((await complete('SELECT * FROM contracts WHERE metadata.signed = |')).items[0].insertText).toBe('true')
  })

  it('completes values inside quotes, closed or not', async () => {
    const closed = await complete("SELECT * FROM contracts WHERE metadata.author = 'A|'")
    expect(closed.replaced).toBe('A')
    expect(closed.items.map((item) => item.insertText)).toEqual(['Ada', "O\\'Neil"])
    expect((await complete("SELECT * FROM contracts WHERE metadata.author = 'A|")).labels).toContain('Ada')
    expect((await complete("SELECT * FROM contracts WHERE tags CONTAINS ANY ('|')")).labels).toEqual(['legal', 'nda'])
    expect((await complete("SELECT * FROM contracts WHERE tags CONTAINS ANY ('legal', '|')")).labels).toContain('nda')
  })

  it('stays quiet in questions, comments and numbers', async () => {
    for (const text of [
      "SELECT * FROM contracts REASON 'what |'",
      "SELECT * FROM contracts SEARCH '|'",
      '-- SELECT |',
      'SELECT * FROM contracts LIMIT 1|',
      'SELECT * FROM contracts JOIN |',
      'SELECT title AS |',
    ]) {
      expect((await complete(text)).labels, text).toEqual([])
    }
  })

  it('completes each statement on its own', async () => {
    expect((await complete('SELECT * FROM contracts; |')).labels).toContain('SELECT with SEARCH')
    expect((await complete('SELECT * FROM contracts\nSELECT * FROM |')).labels).toContain('contracts')
    const newLine = (await complete('SELECT * FROM contracts\n|')).labels
    expect(newLine[0]).toBe('WHERE')
    expect(newLine).toContain('SELECT')
    expect((await complete('EXPLAIN\nSELECT * FROM contracts |')).labels).toContain('WHERE')
  })

  it('closes groups and continues conditions', async () => {
    const { labels } = await complete("SELECT * FROM contracts WHERE (title = 'a' |")
    expect(labels).toEqual(['AND', 'OR', ')'])
    expect((await complete("SELECT * FROM contracts WHERE (title = 'a') |")).labels).toContain('SEARCH')
    const negated = await complete('SELECT * FROM contracts WHERE NOT |')
    expect(negated.labels).toContain('title')
    expect(negated.labels).not.toContain('NOT')
  })

  it('does not scan every table when there are many', async () => {
    const getFields = vi.fn(async () => [])
    const tables = Array.from({ length: 20 }, (_, i) => ({ id: `tbl_${i}`, name: `t${i}` }))
    await complete('SELECT |', { ...source, tables, getFields })
    expect(getFields).not.toHaveBeenCalled()
    await complete('SELECT | FROM t3', { ...source, tables, getFields })
    expect(getFields).toHaveBeenCalledTimes(1)
  })

  it('keeps working when the server cannot list fields', async () => {
    const failing: CompletionSource = { ...source, getFields: () => Promise.reject(new Error('429')) }
    expect((await complete('SELECT * FROM contracts WHERE |', failing)).labels).toContain('title')
  })
})
