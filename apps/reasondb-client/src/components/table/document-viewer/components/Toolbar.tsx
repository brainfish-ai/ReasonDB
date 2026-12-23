import { ArrowClockwise, Code, DownloadSimple, Funnel, Table } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { SearchBar, type ValueFetcher } from '@/components/search'
import { useFilterStore } from '@/stores/filterStore'
import { cn } from '@/lib/utils'
import type { ColumnInfo } from '@/lib/filter-types'
import type { ViewMode } from '../types'

interface ToolbarProps {
  columns: ColumnInfo[]
  valueFetcher?: ValueFetcher
  viewMode: ViewMode
  isLoading: boolean
  exportDisabled: boolean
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
  exportDisabled,
  onViewModeChange,
  onRefresh,
  onExport,
  onAddDocument,
}: ToolbarProps) {
  const { filterBuilderOpen, toggleFilterBuilder } = useFilterStore()

  return (
    <div className="flex h-11 shrink-0 items-center gap-2 border-b border-border px-3">
      <SearchBar
        columns={columns}
        valueFetcher={valueFetcher}
        placeholder={'Search, or filter like title contains "policy"'}
      />
      <IconButton
        label="Filter builder"
        active={filterBuilderOpen}
        aria-expanded={filterBuilderOpen}
        onClick={toggleFilterBuilder}
      >
        <Funnel size={16} aria-hidden="true" />
      </IconButton>

      <div className="ml-auto flex items-center gap-0.5 pl-2" role="group" aria-label="View">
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
        <IconButton label="Export as CSV" onClick={onExport} disabled={exportDisabled}>
          <DownloadSimple size={16} aria-hidden="true" />
        </IconButton>
      </div>
      <Button size="sm" variant="outline" onClick={onAddDocument} className="ml-1 shrink-0">
        Add document
      </Button>
    </div>
  )
}
