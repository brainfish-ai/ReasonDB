import { ArrowClockwise, Code, DownloadSimple, Funnel, Table } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { SearchBar, type ValueFetcher } from '@/components/search'
import { useFilterStore } from '@/stores/filterStore'
import { plural } from '@/lib/format'
import { cn } from '@/lib/utils'
import type { ColumnInfo } from '@/lib/filter-types'
import type { ViewMode } from '../types'

interface ToolbarProps {
  columns: ColumnInfo[]
  valueFetcher?: ValueFetcher
  viewMode: ViewMode
  isLoading: boolean
  exportCount: number
  onViewModeChange: (mode: ViewMode) => void
  onRefresh: () => void
  onExport: () => void
  onAddDocument: () => void
}

export function Toolbar({
  columns,
  valueFetcher,
  viewMode,
  isLoading,
  exportCount,
  onViewModeChange,
  onRefresh,
  onExport,
  onAddDocument,
}: ToolbarProps) {
  const { filterBuilderOpen, toggleFilterBuilder } = useFilterStore()

  return (
    <div className="flex min-h-11 shrink-0 flex-wrap items-center gap-2 border-b border-border px-3 max-sm:py-2">
      <SearchBar
        columns={columns}
        valueFetcher={valueFetcher}
        placeholder={'Search, or filter like title contains "policy"'}
        className="max-sm:basis-[calc(100%-2.5rem)]"
      />
      <IconButton
        label="Filter builder"
        active={filterBuilderOpen}
        aria-expanded={filterBuilderOpen}
        onClick={toggleFilterBuilder}
      >
        <Funnel size={16} aria-hidden="true" />
      </IconButton>

      <div className="flex items-center gap-0.5 sm:pl-2" role="group" aria-label="View">
        <IconButton
          label="Table view"
          active={viewMode === 'table'}
          aria-pressed={viewMode === 'table'}
          onClick={() => onViewModeChange('table')}
        >
          <Table size={16} aria-hidden="true" />
        </IconButton>
        <IconButton
          label="JSON view"
          active={viewMode === 'json'}
          aria-pressed={viewMode === 'json'}
          onClick={() => onViewModeChange('json')}
        >
          <Code size={16} aria-hidden="true" />
        </IconButton>
      </div>

      <div className="ml-2 flex items-center gap-0.5">
        <IconButton label="Refresh" onClick={onRefresh} disabled={isLoading}>
          <ArrowClockwise size={16} className={cn(isLoading && 'animate-spin')} aria-hidden="true" />
        </IconButton>
        <IconButton label={`Export ${plural(exportCount, 'document')} as CSV`} onClick={onExport} disabled={exportCount === 0}>
          <DownloadSimple size={16} aria-hidden="true" />
        </IconButton>
      </div>
      <Button size="sm" variant="outline" onClick={onAddDocument} className="shrink-0 max-sm:ml-auto sm:ml-1">
        Add document
      </Button>
    </div>
  )
}
