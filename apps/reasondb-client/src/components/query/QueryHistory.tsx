import { useState } from 'react'
import { formatDistanceToNow } from 'date-fns'
import { X } from '@phosphor-icons/react'
import { formatDuration, plural } from '@/lib/format'
import { useQueryStore } from '@/stores/queryStore'
import { Button } from '@/components/ui/Button'
import { ConfirmDialog } from '@/components/ui/ConfirmDialog'
import { EmptyState } from '@/components/ui/EmptyState'
import { IconButton } from '@/components/ui/IconButton'
import { RqlText } from './RqlText'

export function QueryHistory({ onSelectQuery }: { onSelectQuery: (query: string) => void }) {
  const { history, removeFromHistory, clearHistory } = useQueryStore()
  const [isClearing, setIsClearing] = useState(false)

  if (history.length === 0) {
    return <EmptyState title="No recent queries">Queries you run show up here.</EmptyState>
  }

  return (
    <>
      <div className="flex h-9 items-center justify-between border-b border-border pl-3 pr-2 text-xs text-overlay-0">
        <span className="tabular-nums">
          {history.length === 1 ? '1 query' : `${history.length} queries`}
        </span>
        <Button size="sm" variant="ghost" onClick={() => setIsClearing(true)}>
          Clear all
        </Button>
      </div>
      <ul className="divide-y divide-border">
        {history.map((item) => (
          <li key={item.id} className="group relative hover:bg-surface-0">
            <button
              type="button"
              onClick={() => onSelectQuery(item.query)}
              title="Open in editor"
              className="focus-inset block w-full py-2.5 pl-3 pr-10 text-left"
            >
              <span className="line-clamp-3 whitespace-pre-wrap break-words font-mono text-xs leading-[18px] text-text">
                <RqlText query={item.query} />
              </span>
              <span className="mt-1 flex gap-3 text-xs tabular-nums text-overlay-0">
                <span>{formatDistanceToNow(new Date(item.executedAt), { addSuffix: true })}</span>
                <span>{formatDuration(item.executionTime)}</span>
                {item.error ? (
                  <span className="text-red">Failed</span>
                ) : (
                  <span>{item.outcome ?? plural(item.rowCount, 'row')}</span>
                )}
              </span>
              {item.error && <span className="mt-1 line-clamp-2 break-words text-xs text-red">{item.error}</span>}
            </button>
            <IconButton
              size="sm"
              label="Remove from history"
              onClick={() => removeFromHistory(item.id)}
              className="absolute right-2 top-2 opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
            >
              <X size={12} aria-hidden="true" />
            </IconButton>
          </li>
        ))}
      </ul>
      <ConfirmDialog
        open={isClearing}
        onClose={() => setIsClearing(false)}
        title="Clear recent queries?"
        confirmLabel="Clear history"
        onConfirm={clearHistory}
      >
        This removes the list for every connection on this device. Saved queries are kept.
      </ConfirmDialog>
    </>
  )
}
