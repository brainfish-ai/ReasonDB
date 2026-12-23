import { useEffect, useRef, useState } from 'react'
import { MagnifyingGlass } from '@phosphor-icons/react'
import { formatDuration } from '@/lib/format'
import { Button } from '@/components/ui/Button'
import { Input } from '@/components/ui/Input'
import { downloadCsv, toTsv } from '@/lib/csv'

export interface TableToolbarProps {
  rowCount: number
  filteredCount?: number
  executionTime?: number
  filterValue: string
  onFilterChange: (value: string) => void
  columns: string[]
  rows: Record<string, unknown>[]
}

export function TableToolbar({
  rowCount,
  filteredCount,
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

  const isFiltered = filteredCount !== undefined && filteredCount !== rowCount
  const noun = rowCount === 1 ? 'row' : 'rows'

  return (
    <div className="flex h-9 shrink-0 items-center gap-1 border-b border-border pl-4 pr-2 text-xs">
      <p className="mr-auto flex gap-3 truncate tabular-nums text-overlay-0" role="status">
        <span className="text-subtext-0">
          {isFiltered && `${filteredCount.toLocaleString()} of `}
          {rowCount.toLocaleString()} {noun}
        </span>
        {executionTime !== undefined && <span>{formatDuration(executionTime)}</span>}
      </p>

      <div className="relative mr-1 w-44">
        <MagnifyingGlass
          size={14}
          className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-overlay-0"
          aria-hidden="true"
        />
        <Input
          type="text"
          aria-label="Filter rows"
          placeholder="Filter rows"
          value={filterValue}
          onChange={(event) => onFilterChange(event.target.value)}
          className="h-7 pl-7 text-xs"
        />
      </div>
      <Button size="sm" variant="ghost" onClick={handleCopy} className="w-16">
        <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
      </Button>
      <Button size="sm" variant="ghost" onClick={() => downloadCsv('query_results', columns, rows)}>
        Export CSV
      </Button>
    </div>
  )
}
