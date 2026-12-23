import type { ReactNode } from 'react'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { Notice } from '@/components/ui/Notice'
import type { QueryResult } from '@/lib/api'
import { formatDuration, plural } from '@/lib/format'
import { useTableStore } from '@/stores/tableStore'

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex gap-2">
      <dt className="text-overlay-0">{label}</dt>
      <dd className="tabular-nums text-text">{children}</dd>
    </div>
  )
}

/** The server found sections, but the LLM was not confident enough in them to answer. */
export function AbstainedState({ result, onOpenTrace }: { result: QueryResult; onOpenTrace?: () => void }) {
  const reason = result.abstention?.reason
  const best = reason?.match(/best_confidence=([\d.]+)/)?.[1]

  return (
    <div className="h-full overflow-auto p-3">
      <Notice kind="warning" title="Not enough evidence to answer" className="max-w-2xl">
        <p>
          Nothing in {result.table} supports an answer to this question, so the server returned no documents instead of
          weak matches. Try a more specific question, or check that the table covers the topic.
        </p>
        <dl className="mt-2 flex flex-wrap gap-x-5 gap-y-1">
          {best ? (
            <Fact label="Best confidence">{Math.round(Number(best) * 100)}%</Fact>
          ) : (
            reason && <Fact label="Reason">{reason}</Fact>
          )}
          <Fact label="Time">{formatDuration(result.executionTime)}</Fact>
        </dl>
        {onOpenTrace && (
          <Button size="sm" variant="outline" onClick={onOpenTrace} className="mb-1 mt-3">
            Open trace
          </Button>
        )}
      </Notice>
    </div>
  )
}

/** UPDATE and DELETE return a count, not rows. */
export function MutationState({ result }: { result: QueryResult }) {
  const table = useTableStore((state) =>
    state.tables.find((entry) => entry.name === result.table || entry.id === result.table),
  )
  const selectTable = useTableStore((state) => state.selectTable)
  const count = result.rowsAffected ?? 0
  const verb = result.kind === 'delete' ? 'deleted' : 'updated'

  if (count === 0) {
    return (
      <EmptyState title="Nothing changed">
        No documents in {result.table} matched this statement.
      </EmptyState>
    )
  }
  return (
    <div className="h-full overflow-auto p-3">
      <Notice kind="success" title={`${plural(count, 'document')} ${verb}`} className="max-w-2xl">
        <dl className="flex flex-wrap gap-x-5 gap-y-1">
          <Fact label="Table">{result.table}</Fact>
          <Fact label="Time">{formatDuration(result.executionTime)}</Fact>
        </dl>
        {table && (
          <Button size="sm" variant="outline" onClick={() => selectTable(table.id)} className="mb-1 mt-3">
            Open {table.name}
          </Button>
        )}
      </Notice>
    </div>
  )
}

export function NoRowsState({ result, onOpenTrace }: { result: QueryResult; onOpenTrace?: () => void }) {
  return (
    <EmptyState
      title="No rows"
      action={
        onOpenTrace && (
          <Button size="sm" variant="outline" onClick={onOpenTrace}>
            Open trace
          </Button>
        )
      }
    >
      {result.rowCount > 0
        ? `${plural(result.rowCount, 'document')} matched, but LIMIT or OFFSET skipped past them.`
        : `No documents in ${result.table} matched this query.`}
    </EmptyState>
  )
}
