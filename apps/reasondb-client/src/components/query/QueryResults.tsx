import { useEffect, useState } from 'react'
import { CircleNotch } from '@phosphor-icons/react'
import { RecordTable } from '@/components/shared/data-table'
import { JsonViewer } from '@/components/shared/JsonViewer'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { Notice } from '@/components/ui/Notice'
import { TabStrip } from '@/components/ui/TabStrip'
import type { QueryResult } from '@/lib/api'
import { formatDuration } from '@/lib/format'
import { cn } from '@/lib/utils'
import { useQueryStore } from '@/stores/queryStore'
import { PlanView } from './PlanView'
import { AbstainedState, MutationState, NoRowsState } from './ResultStates'
import { TracePanel } from './TracePanel'

type ResultView = 'result' | 'json' | 'trace'

function Elapsed({ since }: { since: number }) {
  const [elapsed, setElapsed] = useState(() => Date.now() - since)

  useEffect(() => {
    const timer = setInterval(() => setElapsed(Date.now() - since), 100)
    return () => clearInterval(timer)
  }, [since])

  return <span className="tabular-nums">{formatDuration(elapsed)}</span>
}

function Running() {
  const { executionStartedAt, reasonProgress } = useQueryStore()
  return (
    <div className="flex h-full items-center justify-center gap-2.5 px-4 text-[13px] text-overlay-0" role="status">
      <CircleNotch size={16} className="shrink-0 animate-spin" aria-hidden="true" />
      <span className="min-w-0 truncate text-subtext-0">{reasonProgress?.message ?? 'Running query'}</span>
      {executionStartedAt && <Elapsed since={executionStartedAt} />}
    </div>
  )
}

function ResultContent({ result, onOpenTrace }: { result: QueryResult; onOpenTrace?: () => void }) {
  if (result.plan) return <PlanView result={result} />
  if (result.rowsAffected !== undefined) return <MutationState result={result} />
  if (result.abstention) return <AbstainedState result={result} onOpenTrace={onOpenTrace} />
  if (result.rows.length === 0) return <NoRowsState result={result} onOpenTrace={onOpenTrace} />
  return (
    <RecordTable
      records={result.rows}
      columns={result.columns}
      totalCount={result.rowCount}
      executionTime={result.executionTime}
      isAggregate={result.isAggregate}
    />
  )
}

export function QueryResults() {
  const { results, activeResultIndex, setActiveResultIndex, error, isExecuting } = useQueryStore()
  const [selectedView, setSelectedView] = useState<ResultView>('result')

  // An error takes the place after the statements that ran before it.
  const count = results.length + (error ? 1 : 0)
  const result: QueryResult | undefined = results[activeResultIndex]
  const hasTrace = Boolean(result?.traceId && result.table)
  const view = !result || (selectedView === 'trace' && !hasTrace) ? 'result' : selectedView

  const body = () => {
    if (isExecuting) return <Running />
    if (error && activeResultIndex === results.length) {
      return (
        <div className="h-full overflow-auto p-3">
          <Notice kind="error" title="The query failed" className="max-w-2xl">
            <p className="whitespace-pre-wrap break-words">{error}</p>
          </Notice>
        </div>
      )
    }
    if (!result) return <EmptyState title="No results yet">Run a query to see its rows here.</EmptyState>
    if (view === 'trace') return <TracePanel key={result.traceId} table={result.table!} traceId={result.traceId!} />
    if (view === 'json') return <JsonViewer data={result.raw} />
    return (
      <ResultContent
        key={activeResultIndex}
        result={result}
        onOpenTrace={hasTrace ? () => setSelectedView('trace') : undefined}
      />
    )
  }

  return (
    <div className="flex h-full flex-col bg-base">
      <TabStrip<ResultView>
        label="Results view"
        idPrefix="results"
        active={view}
        onChange={setSelectedView}
        tabs={[
          { id: 'result', label: result?.plan ? 'Plan' : 'Results' },
          { id: 'json', label: 'JSON' },
          ...(hasTrace ? [{ id: 'trace' as const, label: 'Trace' }] : []),
        ]}
        trailing={
          count > 1 &&
          Array.from({ length: count }, (_, index) => (
            <Button
              key={index}
              size="sm"
              variant="ghost"
              aria-pressed={index === activeResultIndex}
              onClick={() => setActiveResultIndex(index)}
              className={cn(
                'shrink-0',
                index === activeResultIndex && 'bg-surface-1 text-text',
                index === results.length && 'text-red',
              )}
            >
              Statement {index + 1}
            </Button>
          ))
        }
      />
      <div role="tabpanel" id={`results-panel-${view}`} aria-labelledby={`results-tab-${view}`} className="min-h-0 flex-1">
        {body()}
      </div>
    </div>
  )
}
