import type { ReactNode } from 'react'
import { CheckCircle, WarningCircle } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'

export type NoticeKind = 'success' | 'warning' | 'error'

interface NoticeProps {
  kind: NoticeKind
  title: ReactNode
  children?: ReactNode
  className?: string
}

const TONE: Record<NoticeKind, { surface: string; icon: string }> = {
  success: { surface: 'bg-query/8', icon: 'text-query' },
  warning: { surface: 'bg-decision/8', icon: 'text-decision' },
  error: { surface: 'bg-red/8', icon: 'text-red' },
}

export function Notice({ kind, title, children, className }: NoticeProps) {
  const Icon = kind === 'success' ? CheckCircle : WarningCircle
  const tone = TONE[kind]

  return (
    <div
      role={kind === 'error' ? 'alert' : 'status'}
      className={cn('flex gap-2.5 rounded-md px-3 py-2.5 text-[13px] leading-5', tone.surface, className)}
    >
      <Icon size={16} className={cn('mt-0.5 shrink-0', tone.icon)} aria-hidden="true" />
      <div className="min-w-0 flex-1">
        <p className="break-words font-medium text-text">{title}</p>
        {children && <div className="mt-0.5 text-subtext-0">{children}</div>}
      </div>
    </div>
  )
}
