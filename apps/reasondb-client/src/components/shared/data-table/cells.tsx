import { cn } from '@/lib/utils'
import { formatDate, formatTimestamp } from '@/lib/format'

/** Missing values stay blank so real data carries the row. */
export function EmptyCell() {
  return <span className="sr-only">empty</span>
}

export function IdCell({ value }: { value: unknown }) {
  const text = String(value ?? '')
  return (
    <span title={text} className="font-mono text-xs text-overlay-0">
      {text}
    </span>
  )
}

export function TitleCell({ value }: { value: unknown }) {
  const text = String(value ?? '')
  return (
    <span title={text} className="font-medium text-text">
      {text}
    </span>
  )
}

export function NumberCell({ value }: { value: unknown }) {
  if (typeof value !== 'number') return <EmptyCell />
  return (
    <span title={String(value)} className="tabular-nums text-subtext-0">
      {value.toLocaleString()}
    </span>
  )
}

export function DateCell({ value }: { value: unknown }) {
  if (!value) return <EmptyCell />
  const text = String(value)
  return (
    <time dateTime={text} title={formatTimestamp(text)} className="tabular-nums text-subtext-0">
      {formatDate(text)}
    </time>
  )
}

export function TagsCell({ value }: { value: unknown }) {
  if (!Array.isArray(value) || value.length === 0) return <EmptyCell />
  const text = value.join(', ')
  return (
    <span title={text} className="text-subtext-0">
      {text}
    </span>
  )
}

function inlineValue(value: unknown): string {
  if (Array.isArray(value)) return `[${value.length}]`
  if (value !== null && typeof value === 'object') return '{…}'
  return String(value)
}

/** The start of each section that matched a SEARCH, as plain Markdown. */
export function HighlightsCell({ value }: { value: unknown[] }) {
  if (value.length === 0) return <EmptyCell />
  const text = value.join('\n\n')
  return (
    <span title={text} className="text-subtext-0">
      {text
        // Each excerpt opens with the section title, often followed by the same heading.
        .replace(/(^|\n)([^\n]+)\n#+ \2(?=\n)/g, '$1$2:')
        .replace(/(^|\n)#+ /g, '$1')
        .replace(/\s+/g, ' ')}
    </span>
  )
}

interface MetadataCellProps {
  value: unknown
  /** Column name, for screen readers. */
  label?: string
  onOpen: () => void
}

export function MetadataCell({ value, label = 'metadata', onOpen }: MetadataCellProps) {
  // The server keeps no field order, so sorting is what lines the rows up.
  const entries =
    value && typeof value === 'object' ? Object.entries(value).sort(([a], [b]) => a.localeCompare(b)) : []
  if (entries.length === 0) return <EmptyCell />

  return (
    <button
      type="button"
      onClick={(event) => {
        event.stopPropagation()
        onOpen()
      }}
      aria-label={`Open ${label}, ${entries.length} ${entries.length === 1 ? 'field' : 'fields'}`}
      className={cn(
        'focus-inset -mx-1.5 block max-w-[calc(100%+0.75rem)] truncate rounded px-1.5 text-left font-mono text-xs leading-5',
        'transition-colors duration-100 hover:bg-surface-1',
      )}
    >
      {entries.map(([key, entry], index) => (
        <span key={key} className={cn(index > 0 && 'ml-3')}>
          <span className="text-overlay-0">{key}</span> <span className="text-subtext-1">{inlineValue(entry)}</span>
        </span>
      ))}
    </button>
  )
}
