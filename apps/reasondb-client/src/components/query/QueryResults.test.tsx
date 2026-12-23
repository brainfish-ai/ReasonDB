import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { toQueryResult } from '@/lib/query-response'
import { useConnectionStore } from '@/stores/connectionStore'
import { useQueryStore } from '@/stores/queryStore'
import { QueryResults } from './QueryResults'

const getTrace = vi.fn()
vi.mock('@/lib/api', () => ({ createClientFromConnection: () => ({ getTrace }) }))

const show = (query: string, response: object) => {
  useQueryStore.getState().setResults([toQueryResult(query, response as Parameters<typeof toQueryResult>[1])])
  render(<QueryResults />)
}
const empty = { documents: [], total_count: 0, execution_time_ms: 2 }

const trace = {
  id: 'tr_1',
  table_id: 'tbl_1',
  query: 'zebra?',
  created_at: '2026-01-01T00:00:00Z',
  duration_ms: 12,
  bm25_selection: { total_candidates: 0, hits: [] },
  structural_filter: { terms: [], filtered_count: 0, scores: [] },
  llm_ranking: { input_count: 0, selected_count: 0, skipped_llm: true, rankings: [] },
  beam_reasoning: { documents_processed: 0, total_llm_calls: 0, documents: [] },
  final_results: [],
}

beforeEach(() => {
  useQueryStore.getState().reset()
  getTrace.mockReset().mockResolvedValue(trace)
  useConnectionStore.setState({
    connections: [{ id: 'c', name: 'Local', url: 'http://localhost:4444' }],
    activeConnectionId: 'c',
  } as unknown as Parameters<typeof useConnectionStore.setState>[0])
})

describe('QueryResults', () => {
  it('shows an EXPLAIN plan with the table name instead of its id', () => {
    show('EXPLAIN SELECT * FROM legal LIMIT 5', {
      ...empty,
      explain: {
        steps: [
          { step_type: 'TableScan', description: "Scan table 'tbl_9f2'", estimated_cost: 10 },
          { step_type: 'Limit', description: 'Return 5 rows (offset 0)', estimated_cost: 1 },
        ],
        estimated_rows: 100,
        indexes_used: ['idx_table_docs'],
      },
    })
    expect(screen.getByRole('tab', { name: 'Plan' })).toBeInTheDocument()
    expect(screen.getByText('Read the documents in legal')).toBeInTheDocument()
    expect(screen.getByText('idx_table_docs')).toBeInTheDocument()
    expect(screen.queryByText(/tbl_9f2/)).not.toBeInTheDocument()
  })

  it('explains an abstention and loads its trace by table name, without any rows', async () => {
    show("SELECT * FROM legal REASON 'zebra?'", {
      ...empty,
      abstained: true,
      abstain_reason: 'insufficient evidence after verify (best_confidence=0.12); abstaining',
      trace_id: 'tr_1',
    })
    expect(screen.getByText('Not enough evidence to answer')).toBeInTheDocument()
    expect(screen.getByText('12%')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Open trace' }))
    await waitFor(() => expect(getTrace).toHaveBeenCalledWith('legal', 'tr_1'))
    expect(await screen.findByText('zebra?')).toBeInTheDocument()
  })

  it('offers the trace for projected rows, which carry no table_id', async () => {
    show("SELECT title FROM legal REASON 'who?'", {
      ...empty,
      documents: [{ title: 'Contract A' }],
      total_count: 1,
      trace_id: 'tr_1',
    })
    await userEvent.click(screen.getByRole('tab', { name: 'Trace' }))
    await waitFor(() => expect(getTrace).toHaveBeenCalledWith('legal', 'tr_1'))
  })

  it('reports affected rows for DELETE and UPDATE', () => {
    show("DELETE FROM legal WHERE id = 'x'", { rows_affected: 3, execution_time_ms: 2 })
    expect(screen.getByText('3 documents deleted')).toBeInTheDocument()
  })

  it('says when an UPDATE matched nothing', () => {
    show("UPDATE legal SET title = 'x' WHERE id = 'y'", { rows_affected: 0, execution_time_ms: 2 })
    expect(screen.getByText('Nothing changed')).toBeInTheDocument()
  })

  it('tells an OFFSET past the end from a query without matches', () => {
    show('SELECT * FROM legal LIMIT 5 OFFSET 90', { ...empty, total_count: 12 })
    expect(screen.getByText(/12 documents matched/)).toBeInTheDocument()
  })

  it('keeps earlier results when a later statement fails', async () => {
    const done = toQueryResult("UPDATE legal SET title = 'x' WHERE id = 'y'", { rows_affected: 1, execution_time_ms: 2 })
    useQueryStore.getState().setError('Table not found: nope', [done])
    render(<QueryResults />)
    expect(screen.getByText('Table not found: nope')).toBeInTheDocument()

    await userEvent.click(screen.getByRole('button', { name: 'Statement 1' }))
    expect(screen.getByText('1 document updated')).toBeInTheDocument()
  })
})
