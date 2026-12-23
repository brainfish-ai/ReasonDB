import * as React from 'react'
import { CircleNotch } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'

export interface ButtonProps
  extends React.ButtonHTMLAttributes<HTMLButtonElement> {
  variant?: 'default' | 'secondary' | 'outline' | 'ghost' | 'destructive'
  size?: 'default' | 'sm' | 'lg' | 'icon'
  /** Shows a spinner over the label and blocks clicks. The button keeps its width. */
  loading?: boolean
}

const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(
  (
    { className, variant = 'default', size = 'default', loading = false, disabled, children, ...props },
    ref,
  ) => {
    return (
      <button
        className={cn(
          'relative inline-flex items-center justify-center gap-1.5 whitespace-nowrap rounded-md font-medium',
          'transition-colors duration-100',
          'disabled:pointer-events-none',
          loading ? 'pointer-events-none' : 'disabled:opacity-50',
          {
            'bg-action text-white hover:bg-action-hover': variant === 'default',
            'bg-surface-1 text-text hover:bg-surface-2': variant === 'secondary',
            'border border-input bg-base text-text hover:bg-surface-0': variant === 'outline',
            'text-subtext-0 hover:bg-surface-0 hover:text-text': variant === 'ghost',
            'bg-danger text-white hover:bg-danger-hover': variant === 'destructive',
          },
          {
            'h-8 px-3 text-[13px]': size === 'default',
            'h-7 px-2.5 text-xs': size === 'sm',
            'h-9 px-4 text-sm': size === 'lg',
            'h-8 w-8': size === 'icon',
          },
          className,
        )}
        ref={ref}
        disabled={disabled || loading}
        aria-busy={loading || undefined}
        {...props}
      >
        {loading ? (
          <>
            <span className="inline-flex items-center gap-1.5 opacity-0">{children}</span>
            <CircleNotch size={14} className="absolute animate-spin" aria-hidden="true" />
          </>
        ) : (
          children
        )}
      </button>
    )
  },
)
Button.displayName = 'Button'

export { Button }
