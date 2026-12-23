import * as React from 'react'
import { cn } from '@/lib/utils'

export interface InputProps
  extends React.InputHTMLAttributes<HTMLInputElement> {
  error?: string
}

const Input = React.forwardRef<HTMLInputElement, InputProps>(
  ({ className, type, error, id, ...props }, ref) => {
    const errorId = error && id ? `${id}-error` : undefined

    return (
      <>
        <input
          type={type}
          id={id}
          className={cn(
            'flex h-9 w-full rounded-md border border-input bg-base px-3 text-sm text-text',
            'file:border-0 file:bg-transparent file:text-sm file:font-medium',
            'placeholder:text-overlay-0',
            'disabled:cursor-not-allowed disabled:opacity-50',
            error && 'border-red',
            className
          )}
          ref={ref}
          aria-invalid={error ? true : undefined}
          aria-describedby={errorId}
          {...props}
        />
        {error && (
          <p id={errorId} className="text-xs text-red" role="alert">
            {error}
          </p>
        )}
      </>
    )
  }
)
Input.displayName = 'Input'

export { Input }
