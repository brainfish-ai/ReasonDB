import { useEffect, useRef } from 'react'
import { X } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'
import { IconButton } from './IconButton'

interface SidePanelProps {
  open: boolean
  onClose: () => void
  title: string
  children: React.ReactNode
  width?: number
}

export function SidePanel({ open, onClose, title, children, width = 380 }: SidePanelProps) {
  const panelRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!open) return

    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) onClose()
    }
    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [open, onClose])

  if (!open) return null

  return (
    <>
      {/* Backdrop */}
      <div
        className="absolute inset-0 z-30 bg-black/30"
        onClick={onClose}
        aria-hidden="true"
      />

      {/* Panel */}
      <div
        ref={panelRef}
        role="dialog"
        aria-label={title}
        className={cn(
          'absolute right-0 top-0 z-40 flex h-full max-w-full flex-col',
          'bg-mantle border-l border-border shadow-lg'
        )}
        style={{ width }}
      >
        {/* Header */}
        <div className="flex items-center justify-between h-10 px-3 border-b border-border">
          <h2 className="text-[13px] font-semibold text-text">{title}</h2>
          <IconButton label="Close panel" onClick={onClose}>
            <X size={14} aria-hidden="true" />
          </IconButton>
        </div>

        {/* Content */}
        <div className="flex-1 min-h-0 overflow-auto">
          {children}
        </div>
      </div>
    </>
  )
}
