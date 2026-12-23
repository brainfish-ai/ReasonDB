import { useState, type ReactNode } from 'react'
import { CaretRight } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'

interface DisclosureProps {
  label: ReactNode
  /** Right-aligned summary, visible open or closed. */
  trailing?: ReactNode
  defaultOpen?: boolean
  className?: string
  children?: ReactNode
}

/** One expandable row. Without children it renders as a plain row at the same indent. */
export function Disclosure({ label, trailing, defaultOpen = false, className, children }: DisclosureProps) {
  const [open, setOpen] = useState(defaultOpen)
  const rowClass = cn('flex min-h-8 w-full items-center gap-2 px-4 py-1.5 text-left text-[13px] leading-5', className)

  const row = (
    <>
      <CaretRight
        size={12}
        aria-hidden="true"
        className={cn(
          'shrink-0 text-overlay-0 transition-transform duration-100',
          open && 'rotate-90',
          !children && 'invisible',
        )}
      />
      <span className="min-w-0 flex-1 text-text">{label}</span>
      {trailing}
    </>
  )

  if (!children) return <div className={rowClass}>{row}</div>

  return (
    <>
      <button
        type="button"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
        className={cn(rowClass, 'focus-inset transition-colors duration-100 hover:bg-surface-0')}
      >
        {row}
      </button>
      {open && children}
    </>
  )
}
