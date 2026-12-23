import { useEffect, useState } from 'react'
import { CircleNotch } from '@phosphor-icons/react'
import { useQueryStore, type QueryResult } from '@/stores/queryStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { RecordTable } from '@/components/shared/data-table'
import { JsonViewer } from '@/components/shared/JsonViewer'
import { TraceViewer } from '@/components/shared/TraceViewer'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { Notice } from '@/components/ui/Notice'
import { TabStrip } from '@/components/ui/TabStrip'
import { createClientFromConnection, type QueryTrace } from '@/lib/api'
import { formatDuration } from '@/lib/format'
import { cn } from '@/lib/utils'

type ResultView = 'table' | 'json' | 'trace'

function Elapsed({ since }: { since: number }) {
  const [elapsed, setElapsed] = useState(() => Date.now() - since)

  useEffect(() => {
    const timer = setInterval(() => setElapsed(Date.now() - since), 100)
    return () => clearInterval(timer)
  }, [since])

  return <span className="tabular-nums">{formatDuration(elapsed)}</span>
}

function TracePanel({ result }: { result: QueryResult }) {
  const connection = useConnectionStore((state) =>
    state.connections.find((candidate) => candidate.id === state.activeConnectionId),
  )
  const [state, setState] = useState<{ trace?: QueryTrace; error?: string }>({})
  const [attempt, setAttempt] = useState(0)
  const tableId = result.rows[0]?.table_id as string | undefined
  const canLoad = Boolean(connection && tableId && result.traceId)

  useEffect(() => {
    if (!connection || !tableId || !result.traceId) return
    let cancelled = false
    createClientFromConnection(connection)
      .getTrace(tableId, result.traceId)
      .then((trace) => !cancelled && setState({ trace }))
      .catch((error) => {
        if (!cancelled) setState({ error: error instanceof Error ? error.message : 'Unknown error' })
      })
    return () => {
      cancelled = true
    }
  }, [connection, tableId, result.traceId, attempt])

  if (!canLoad) {
    return <EmptyState title="No trace">Traces are looked up from the first row, and this query returned none.</EmptyState>
  }
  if (state.error) {
    return (
      <div className="p-3">
        <Notice kind="error" title="Could not load the trace">
          <p className="break-words">{state.error}</p>
          <button
            type="button"
            onClick={() => {
              setState({})
              setAttempt(attempt + 1)
            }}
            className="mt-1 rounded-sm text-text underline underline-offset-2"
          >
            Try again
          </button>
        </Notice>
      </div>
    )
  }
  if (!state.trace) {
    return (
      <div className="flex h-full items-center justify-center text-overlay-0">
        <CircleNotch size={18} className="animate-spin" aria-label="Loading trace" />
      </div>
    )
  }
  return <TraceViewer trace={state.trace} />
}

function ResultBody({ view, result }: { view: ResultView; result?: QueryResult }) {
  const { error, isExecuting, executionStartedAt, reasonProgress } = useQueryStore()

  if (isExecuting) {
    return (
      <div className="flex h-full items-center justify-center gap-2.5 text-[13px] text-overlay-0" role="status">
        <CircleNotch size={16} className="animate-spin" aria-hidden="true" />
        <span className="text-subtext-0">{reasonProgress?.message ?? 'Running query'}</span>
        {executionStartedAt && <Elapsed since={executionStartedAt} />}
      </div>
    )
  }
  if (error) {
    return (
      <div className="h-full overflow-auto p-3">
        <Notice kind="error" title="Query failed">
          <pre className="whitespace-pre-wrap break-words font-mono text-xs leading-5">{error}</pre>
        </Notice>
      </div>
    )
  }
  if (!result) return <EmptyState title="No results yet">Run a query to see its rows here.</EmptyState>
  if (view === 'trace') return <TracePanel key={result.traceId} result={result} />
  if (view === 'json') return <JsonViewer data={result.rows} emptyMessage="No rows" />
  return (
    <RecordTable
      records={result.rows}
      columns={result.columns}
      totalCount={result.rowCount}
      executionTime={result.executionTime}
    />
  )
}

export function QueryResults() {
  const { results, activeResultIndex, setActiveResultIndex } = useQueryStore()
  const [selectedView, setSelectedView] = useState<ResultView>('table')

  const result = results[activeResultIndex] ?? results[0]
  const hasTrace = Boolean(result?.traceId)
  const view = selectedView === 'trace' && !hasTrace ? 'table' : selectedView

  return (
    <div className="flex h-full flex-col bg-base">
      <TabStrip<ResultView>
        label="Results view"
        idPrefix="results"
        active={view}
        onChange={setSelectedView}
        tabs={[
          { id: 'table', label: 'Results' },
          { id: 'json', label: 'JSON' },
          ...(hasTrace ? [{ id: 'trace' as const, label: 'Trace' }] : []),
        ]}
        trailing={
          results.length > 1 &&
          results.map((_, index) => (
            <Button
              key={index}
              size="sm"
              variant="ghost"
              aria-pressed={index === activeResultIndex}
              onClick={() => setActiveResultIndex(index)}
              className={cn(index === activeResultIndex && 'bg-surface-1 text-text')}
            >
              Query {index + 1}
            </Button>
          ))
        }
      />
      <div role="tabpanel" id={`results-panel-${view}`} aria-labelledby={`results-tab-${view}`} className="min-h-0 flex-1">
        <ResultBody view={view} result={result} />
      </div>
    </div>
  )
}
