import { useEffect, useState, type ReactNode } from 'react'
import * as DialogPrimitive from '@radix-ui/react-dialog'
import { ArrowsIn, ArrowsOut, X } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'
import { IconButton } from './IconButton'

const MIN_WIDTH = 320
const MAX_RATIO = 0.85

interface DrawerProps {
  open: boolean
  onClose: () => void
  title: string
  subtitle?: ReactNode
  /** Extra controls placed before expand and close. */
  actions?: ReactNode
  defaultWidth?: number
  children: ReactNode
}

/** Right-hand detail panel over the page. Drag the left edge to resize it. */
export function Drawer({ open, onClose, title, subtitle, actions, defaultWidth = 440, children }: DrawerProps) {
  const [width, setWidth] = useState(defaultWidth)
  const [isExpanded, setIsExpanded] = useState(false)
  const [isDragging, setIsDragging] = useState(false)

  useEffect(() => {
    if (!isDragging) return
    const handleMove = (event: PointerEvent) => {
      const next = window.innerWidth - event.clientX
      setIsExpanded(false)
      setWidth(Math.min(window.innerWidth * MAX_RATIO, Math.max(MIN_WIDTH, next)))
    }
    const handleUp = () => setIsDragging(false)
    window.addEventListener('pointermove', handleMove)
    window.addEventListener('pointerup', handleUp)
    return () => {
      window.removeEventListener('pointermove', handleMove)
      window.removeEventListener('pointerup', handleUp)
    }
  }, [isDragging])

  return (
    <DialogPrimitive.Root open={open} onOpenChange={(next) => !next && onClose()}>
      <DialogPrimitive.Portal>
        <DialogPrimitive.Overlay className="fixed inset-0 z-40 animate-[fadeIn_120ms_ease-out] bg-black/25" />
        <DialogPrimitive.Content
          aria-describedby={undefined}
          onOpenAutoFocus={(event) => {
            // Focus the panel itself so Copy does not open with a focus ring.
            event.preventDefault()
            ;(event.currentTarget as HTMLElement).focus()
          }}
          className={cn(
            'fixed inset-y-0 right-0 z-50 flex max-w-full animate-[fadeIn_120ms_ease-out] flex-col border-l border-border bg-base shadow-lg outline-none focus-visible:outline-none',
            isDragging && 'select-none',
          )}
          style={{ width: isExpanded ? `${MAX_RATIO * 100}vw` : width }}
        >
          <div
            onPointerDown={(event) => {
              event.preventDefault()
              setIsDragging(true)
            }}
            className={cn(
              'absolute inset-y-0 -left-1 z-10 w-2 cursor-col-resize touch-none after:absolute after:inset-y-0 after:left-1 after:w-px after:transition-colors after:duration-100 hover:after:bg-primary',
              isDragging && 'after:bg-primary',
            )}
            aria-hidden="true"
          />
          <header className="flex shrink-0 items-start gap-1 border-b border-border py-2 pl-4 pr-2">
            <div className="mr-2 min-w-0 flex-1 py-1">
              <DialogPrimitive.Title className="truncate text-[13px] font-semibold leading-5 text-text" title={title}>
                {title}
              </DialogPrimitive.Title>
              {subtitle && <div className="text-xs leading-4 text-overlay-0">{subtitle}</div>}
            </div>
            {actions}
            <IconButton label={isExpanded ? 'Collapse' : 'Expand'} onClick={() => setIsExpanded(!isExpanded)}>
              {isExpanded ? <ArrowsIn size={14} aria-hidden="true" /> : <ArrowsOut size={14} aria-hidden="true" />}
            </IconButton>
            <DialogPrimitive.Close asChild>
              <IconButton label="Close">
                <X size={14} aria-hidden="true" />
              </IconButton>
            </DialogPrimitive.Close>
          </header>
          <div className="min-h-0 flex-1 overflow-auto">{children}</div>
        </DialogPrimitive.Content>
      </DialogPrimitive.Portal>
    </DialogPrimitive.Root>
  )
}
