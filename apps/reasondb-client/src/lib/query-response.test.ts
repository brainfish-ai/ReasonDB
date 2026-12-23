import { describe, expect, it } from 'vitest'
import { createEventParser, readErrorMessage, toQueryResult, type SelectResponse } from './query-response'

const document = (over: Record<string, unknown> = {}) => ({
  id: 'doc_1',
  title: 'Contract A',
  table_id: 'tbl_1',
  tags: ['nda'],
  metadata: { author: 'Ada' },
  total_nodes: 3,
  created_at: '2026-01-01T00:00:00+00:00',
  ...over,
})
const select = (over: Partial<SelectResponse> = {}): SelectResponse => ({
  documents: [],
  total_count: 0,
  execution_time_ms: 4,
  ...over,
})

describe('toQueryResult', () => {
  it('shows document columns for SELECT *', () => {
    const result = toQueryResult('SELECT * FROM legal LIMIT 1', select({ documents: [document()], total_count: 9 }))
    expect(result).toMatchObject({ kind: 'select', table: 'legal', rowCount: 9, executionTime: 4 })
    expect(result.columns).toEqual(['id', 'title', 'total_nodes', 'tags', 'metadata', 'created_at'])
    expect(result.rows).toHaveLength(1)
  })

  it('keeps the order of selected fields, even when every value is missing', () => {
    const result = toQueryResult(
      'SELECT title, metadata.author, id AS doc, table_id FROM legal',
      select({ documents: [{ doc: 'd', 'metadata.author': null, table_id: 't', title: 'A' }], total_count: 1 }),
    )
    expect(result.columns).toEqual(['title', 'metadata.author', 'doc', 'table_id'])
  })

  it('shows score and highlights for SEARCH', () => {
    const result = toQueryResult(
      "SELECT * FROM legal SEARCH 'nda'",
      select({ documents: [document({ score: 1.5, highlights: ['the nda'] })], total_count: 1 }),
    )
    expect(result.columns.slice(0, 3)).toEqual(['title', 'score', 'highlights'])
  })

  it('shows matches and confidence for REASON', () => {
    const result = toQueryResult(
      "SELECT * FROM legal REASON 'who signed?'",
      select({ documents: [document({ matched_nodes: [], confidence: 0.9 })], total_count: 1, trace_id: 'tr_1' }),
    )
    expect(result.columns.slice(0, 3)).toEqual(['title', 'matched_nodes', 'confidence'])
    expect(result).toMatchObject({ hasReason: true, traceId: 'tr_1' })
  })

  it('builds one row per group with full field names', () => {
    const result = toQueryResult(
      'SELECT COUNT(*), AVG(metadata.value) AS mean FROM legal GROUP BY metadata.author, metadata.status',
      select({
        total_count: 3,
        aggregates: [
          { name: 'count', value: 1, group_key: [['metadata.author', 'Bob'], ['metadata.status', null]] },
          { name: 'mean', value: null, group_key: [['metadata.author', 'Bob'], ['metadata.status', null]] },
          { name: 'count', value: 2, group_key: [['metadata.author', 'Ada'], ['metadata.status', 'open']] },
          { name: 'mean', value: 7.5, group_key: [['metadata.author', 'Ada'], ['metadata.status', 'open']] },
        ],
      }),
    )
    expect(result.columns).toEqual(['metadata.author', 'metadata.status', 'count(*)', 'mean'])
    expect(result.rows).toEqual([
      { 'metadata.author': 'Ada', 'metadata.status': 'open', 'count(*)': 2, mean: 7.5 },
      { 'metadata.author': 'Bob', 'metadata.status': null, 'count(*)': 1, mean: null },
    ])
    expect(result).toMatchObject({ isAggregate: true, rowCount: 2 })
  })

  it('sorts numeric groups as numbers with missing ones last', () => {
    const groups = [10, null, 9].map((year) => ({ name: 'count', value: 1, group_key: [['metadata.year', year]] as [string, unknown][] }))
    const result = toQueryResult('SELECT COUNT(*) FROM t GROUP BY metadata.year', select({ aggregates: groups }))
    expect(result.rows.map((row) => row['metadata.year'])).toEqual([9, 10, null])
  })

  it('separates repeated aggregates that share a server name', () => {
    const result = toQueryResult(
      'SELECT SUM(metadata.a), SUM(metadata.b) FROM t',
      select({ aggregates: [{ name: 'sum_metadata', value: 1 }, { name: 'sum_metadata', value: 2 }] }),
    )
    expect(result.rows).toEqual([{ 'sum(metadata.a)': 1, 'sum(metadata.b)': 2 }])
  })

  it('keeps the plan of EXPLAIN and removes repeated indexes', () => {
    const step = { step_type: 'TableScan', description: 'Scan table', estimated_cost: 1 }
    const result = toQueryResult(
      'EXPLAIN SELECT * FROM legal',
      select({ explain: { steps: [step], estimated_rows: 100, indexes_used: ['idx_a', 'idx_a'] } }),
    )
    expect(result.kind).toBe('explain')
    expect(result.plan).toEqual({ steps: [step], estimated_rows: 100, indexes_used: ['idx_a'] })
  })

  it('keeps an abstention and its trace', () => {
    const result = toQueryResult(
      "SELECT title FROM legal REASON 'moon?'",
      select({ abstained: true, abstain_reason: 'insufficient evidence', trace_id: 'tr_2' }),
    )
    expect(result).toMatchObject({ abstention: { reason: 'insufficient evidence' }, traceId: 'tr_2', table: 'legal' })
  })

  it('reports affected rows for UPDATE and DELETE', () => {
    expect(toQueryResult("UPDATE t SET title = 'x'", { rows_affected: 0, execution_time_ms: 1 })).toMatchObject({
      kind: 'update',
      table: 't',
      rowsAffected: 0,
    })
    expect(toQueryResult('DELETE FROM t', { rows_affected: 3, execution_time_ms: 1 })).toMatchObject({
      kind: 'delete',
      rowsAffected: 3,
    })
  })
})

describe('readErrorMessage', () => {
  it('reads every shape the server and proxies send', () => {
    expect(readErrorMessage('{"error":{"code":"NOT_FOUND","message":"Table not found"}}')).toBe('Table not found')
    expect(readErrorMessage('HTTP 400 Bad Request: {"error":{"message":"Bad query"}}')).toBe('Bad query')
    expect(readErrorMessage('{"error":"Unauthorized"}')).toBe('Unauthorized')
    expect(readErrorMessage('Failed to parse the request body')).toBe('Failed to parse the request body')
    expect(readErrorMessage('<html>502</html>', 'Bad Gateway')).toBe('Bad Gateway')
    expect(readErrorMessage('', 'Bad Gateway')).toBe('Bad Gateway')
  })
})

describe('createEventParser', () => {
  const stream = 'event: progress\r\ndata: {"phase":"ranking"}\r\n\r\n: heartbeat\r\n\r\nevent: complete\r\ndata: {"a":1}'

  it('reads the same events however the stream is cut', () => {
    for (let size = 1; size <= stream.length; size += 1) {
      const events: [string, string][] = []
      const parser = createEventParser((type, data) => events.push([type, data]))
      for (let i = 0; i < stream.length; i += size) parser.push(stream.slice(i, i + size))
      parser.end()
      expect(events, `chunks of ${size}`).toEqual([
        ['progress', '{"phase":"ranking"}'],
        ['complete', '{"a":1}'],
      ])
    }
  })
})
