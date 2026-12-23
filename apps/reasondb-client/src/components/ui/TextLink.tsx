import type { ReactNode } from 'react'
import { isTauriRuntime, openExternalUrl } from '@/lib/runtime'
import { cn } from '@/lib/utils'

interface TextLinkProps {
  href: string
  children: ReactNode
  /** Drops the underline until hover, for link rows where the context is clear. */
  quiet?: boolean
}

export function TextLink({ href, children, quiet = false }: TextLinkProps) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noopener noreferrer"
      onClick={(e) => {
        if (!isTauriRuntime()) return
        e.preventDefault()
        void openExternalUrl(href)
      }}
      className={cn(
        'rounded-sm underline-offset-2 transition-colors duration-100 hover:text-text',
        quiet
          ? 'hover:underline'
          : 'text-subtext-0 underline decoration-surface-2 hover:decoration-overlay-0',
      )}
    >
      {children}
    </a>
  )
}
