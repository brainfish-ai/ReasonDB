import { useEffect, useRef, useState } from 'react'
import { MagnifyingGlass } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { Input } from '@/components/ui/Input'
import { downloadCsv, toTsv } from '@/lib/csv'
import { formatDuration, plural } from '@/lib/format'

export interface TableToolbarProps {
  /** Rows the query returned. */
  loadedCount: number
  /** Rows that matched on the server. More than `loadedCount` when LIMIT cut the result. */
  matchedCount: number
  executionTime?: number
  filterValue: string
  onFilterChange: (value: string) => void
  columns: string[]
  /** What Copy and Export write: the loaded rows after filtering and sorting. */
  rows: Record<string, unknown>[]
}

export function TableToolbar({
  loadedCount,
  matchedCount,
  executionTime,
  filterValue,
  onFilterChange,
  columns,
  rows,
}: TableToolbarProps) {
  const [copied, setCopied] = useState(false)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current)
  }, [])

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(toTsv(columns, rows))
    } catch {
      return
    }
    setCopied(true)
    if (timer.current) clearTimeout(timer.current)
    timer.current = setTimeout(() => setCopied(false), 2000)
  }

  const isPartial = matchedCount > loadedCount
  const scope = `the ${plural(rows.length, rows.length < loadedCount ? 'filtered row' : 'loaded row')}`
  const partialNote = isPartial
    ? ` ${matchedCount.toLocaleString()} matched on the server. Raise LIMIT to load more.`
    : ''

  return (
    <div className="flex h-9 shrink-0 items-center gap-1 border-b border-border pl-4 pr-2 text-xs">
      <p className="mr-auto flex min-w-0 gap-3 whitespace-nowrap tabular-nums text-overlay-0" role="status">
        <span className="text-subtext-0">
          {rows.length < loadedCount && `${rows.length.toLocaleString()} of `}
          {plural(loadedCount, 'row')}
        </span>
        {isPartial && (
          <span title={`LIMIT returned ${loadedCount.toLocaleString()} of them. Raise it to load more.`}>
            {matchedCount.toLocaleString()} matched
          </span>
        )}
        {executionTime !== undefined && <span className="max-sm:hidden">{formatDuration(executionTime)}</span>}
      </p>

      <div className="relative mr-1 w-44 min-w-20 shrink">
        <MagnifyingGlass
          size={14}
          className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-overlay-0"
          aria-hidden="true"
        />
        <Input
          type="text"
          aria-label="Filter loaded rows"
          placeholder="Filter rows"
          value={filterValue}
          onChange={(event) => onFilterChange(event.target.value)}
          className="h-7 pl-7 text-xs"
        />
      </div>
      <Button
        size="sm"
        variant="ghost"
        onClick={handleCopy}
        disabled={rows.length === 0}
        title={`Copy ${scope} for a spreadsheet.${partialNote}`}
        className="w-16"
      >
        <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
      </Button>
      <Button
        size="sm"
        variant="ghost"
        onClick={() => downloadCsv('query_results', columns, rows)}
        disabled={rows.length === 0}
        title={`Save ${scope} as a CSV file.${partialNote}`}
        aria-label={`Export ${plural(rows.length, 'row')} as CSV`}
        className="tabular-nums"
      >
        <span>
          <span className="max-sm:hidden">Export {plural(rows.length, 'row')} as </span>CSV
        </span>
      </Button>
    </div>
  )
}
