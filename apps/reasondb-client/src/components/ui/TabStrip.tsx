import type { KeyboardEvent, ReactNode } from 'react'
import { cn } from '@/lib/utils'

interface TabStripProps<T extends string> {
  label: string
  idPrefix: string
  tabs: { id: T; label: ReactNode }[]
  active: T
  onChange: (id: T) => void
  /** Controls at the right end of the strip. */
  trailing?: ReactNode
}

/** Text tabs for switching views inside a panel. Pair each with `${idPrefix}-panel-${id}`. */
export function TabStrip<T extends string>({ label, idPrefix, tabs, active, onChange, trailing }: TabStripProps<T>) {
  const handleKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0
    if (!step) return
    event.preventDefault()
    const index = tabs.findIndex((tab) => tab.id === active)
    const next = (index + step + tabs.length) % tabs.length
    onChange(tabs[next].id)
    event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="tab"]')[next]?.focus()
  }

  return (
    <div className="flex h-9 shrink-0 items-stretch gap-4 border-b border-border pl-4 pr-2">
      <div role="tablist" aria-label={label} onKeyDown={handleKeyDown} className="flex shrink-0 gap-4">
        {tabs.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            id={`${idPrefix}-tab-${tab.id}`}
            aria-selected={tab.id === active}
            aria-controls={`${idPrefix}-panel-${tab.id}`}
            tabIndex={tab.id === active ? 0 : -1}
            onClick={() => onChange(tab.id)}
            className={cn(
              '-mb-px flex items-center gap-1.5 border-b text-[13px] transition-colors duration-100',
              tab.id === active
                ? 'border-text text-text'
                : 'border-transparent text-overlay-0 hover:text-text',
            )}
          >
            {tab.label}
          </button>
        ))}
      </div>
      {trailing && <div className="scrollbar-none ml-auto flex min-w-0 items-center gap-0.5 overflow-x-auto">{trailing}</div>}
    </div>
  )
}
