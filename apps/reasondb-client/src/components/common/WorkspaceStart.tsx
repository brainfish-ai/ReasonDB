import { RqlText } from '@/components/query/RqlText'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { starterQueries } from '@/lib/starter-queries'
import { useTableStore } from '@/stores/tableStore'

interface WorkspaceStartProps {
  onOpenQuery: (query: string) => void
  onNewQuery: () => void
}

/** Shown while no tab is open. */
export function WorkspaceStart({ onOpenQuery, onNewQuery }: WorkspaceStartProps) {
  const { tables, isLoadingTables, tablesError } = useTableStore()
  if (isLoadingTables && tables.length === 0) return null

  const starters = starterQueries(tables)
  if (starters.length === 0) {
    return (
      <EmptyState
        title={tablesError ? 'Tables did not load' : 'No tables yet'}
        action={
          <Button variant="outline" onClick={onNewQuery}>
            New query
          </Button>
        }
      >
        {tablesError ?? 'Create a table from the sidebar, then add documents to it.'}
      </EmptyState>
    )
  }

  return (
    <div className="h-full overflow-auto">
      <div className="mx-auto max-w-2xl px-4 pb-8 pt-[min(6rem,12vh)]">
        <div className="flex items-end justify-between gap-4">
          <div>
            <h1 className="text-sm font-medium text-text">Start with a query</h1>
            <p className="mt-0.5 text-[13px] leading-5 text-overlay-0">Or pick a table to browse its documents.</p>
          </div>
          <Button variant="outline" onClick={onNewQuery}>
            New query
          </Button>
        </div>
        <ul className="mt-4 divide-y divide-border border-y border-border">
          {starters.map(({ label, query }) => (
            <li key={label}>
              <button
                type="button"
                onClick={() => onOpenQuery(query)}
                className="focus-inset flex w-full flex-col gap-x-4 gap-y-0.5 px-2 py-2.5 text-left transition-colors duration-100 hover:bg-surface-0 sm:flex-row sm:items-baseline"
              >
                <span className="w-36 shrink-0 text-[13px] leading-5 text-text">{label}</span>
                <span className="min-w-0 font-mono text-xs leading-5 text-subtext-1 [overflow-wrap:anywhere]">
                  <RqlText query={query} />
                </span>
              </button>
            </li>
          ))}
        </ul>
      </div>
    </div>
  )
}
