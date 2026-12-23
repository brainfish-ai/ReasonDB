import type { ReactNode } from 'react'
import { cn } from '@/lib/utils'

interface EmptyStateProps {
  title: string
  children?: ReactNode
  action?: ReactNode
  className?: string
}

export function EmptyState({ title, children, action, className }: EmptyStateProps) {
  return (
    <div className={cn('flex h-full flex-col items-center justify-center px-6 py-8 text-center', className)}>
      <p className="text-sm font-medium text-text">{title}</p>
      {children && <p className="mt-1 max-w-xs text-balance text-[13px] leading-5 text-overlay-0">{children}</p>}
      {action && <div className="mt-4">{action}</div>}
    </div>
  )
}
