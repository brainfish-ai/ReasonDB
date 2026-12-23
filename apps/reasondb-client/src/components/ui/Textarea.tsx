import * as React from 'react'
import { cn } from '@/lib/utils'

export interface TextareaProps
  extends React.TextareaHTMLAttributes<HTMLTextAreaElement> {
  error?: string
}

const Textarea = React.forwardRef<HTMLTextAreaElement, TextareaProps>(
  ({ className, error, id, ...props }, ref) => {
    const errorId = error && id ? `${id}-error` : undefined

    return (
      <>
        <textarea
          id={id}
          className={cn(
            'flex min-h-[80px] w-full rounded-md border border-input bg-base px-3 py-2 text-sm text-text',
            'placeholder:text-overlay-0',
            'disabled:cursor-not-allowed disabled:opacity-50',
            'resize-y',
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
Textarea.displayName = 'Textarea'

export { Textarea }
