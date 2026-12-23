import * as React from 'react'
import { cn } from '@/lib/utils'

export interface IconButtonProps extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  /** Accessible name, also shown as the native tooltip. */
  label: string
  size?: 'sm' | 'default'
  active?: boolean
}

const IconButton = React.forwardRef<HTMLButtonElement, IconButtonProps>(
  ({ label, size = 'default', active = false, className, type = 'button', ...props }, ref) => (
    <button
      ref={ref}
      type={type}
      aria-label={label}
      title={label}
      className={cn(
        'inline-flex shrink-0 items-center justify-center rounded text-overlay-0',
        'transition-colors duration-100 hover:bg-surface-1 hover:text-text',
        'disabled:pointer-events-none disabled:opacity-40',
        'data-[state=open]:bg-surface-1 data-[state=open]:text-text',
        size === 'sm' ? 'h-6 w-6' : 'h-7 w-7',
        active && 'bg-surface-1 text-text',
        className,
      )}
      {...props}
    />
  ),
)
IconButton.displayName = 'IconButton'

export { IconButton }
