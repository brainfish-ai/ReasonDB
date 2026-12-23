import { describe, expect, it } from 'vitest'
import { starterQueries } from './starter-queries'

describe('starterQueries', () => {
  it('uses the table with the most documents', () => {
    const queries = starterQueries([
      { id: 'tbl_1', name: 'policies', document_count: 0 },
      { id: 'tbl_2', name: 'contracts', document_count: 12 },
    ])
    expect(queries[0].query).toBe('SELECT * FROM contracts LIMIT 20')
  })

  it('uses the id when RQL cannot spell the name', () => {
    expect(starterQueries([{ id: 'tbl_1', name: 'legal docs' }])[0].query).toBe('SELECT * FROM tbl_1 LIMIT 20')
  })

  it('has nothing to offer without tables', () => {
    expect(starterQueries([])).toEqual([])
  })
})
