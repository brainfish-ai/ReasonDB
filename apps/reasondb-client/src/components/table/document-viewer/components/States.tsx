import { CircleNotch } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { EmptyState as EmptyStateLayout } from '@/components/ui/EmptyState'
import { Notice } from '@/components/ui/Notice'

export function LoadingState() {
  return (
    <div className="flex h-full items-center justify-center text-overlay-0">
      <CircleNotch size={18} className="animate-spin" aria-label="Loading documents" />
    </div>
  )
}

export function EmptyState({ onAddDocument }: { onAddDocument?: () => void }) {
  return (
    <EmptyStateLayout
      title="No documents yet"
      action={
        <Button variant="outline" onClick={onAddDocument}>
          Add document
        </Button>
      }
    >
      Paste text or Markdown to start this table.
    </EmptyStateLayout>
  )
}

export function NoMatchesState({ onClear }: { onClear: () => void }) {
  return (
    <EmptyStateLayout
      title="No matching documents"
      action={
        <Button variant="outline" onClick={onClear}>
          Clear search
        </Button>
      }
    />
  )
}

export function ErrorState({ message, onRetry }: { message: string; onRetry: () => void }) {
  return (
    <div className="p-3">
      <Notice kind="error" title="Could not load documents">
        <p className="break-words">{message}</p>
        <button type="button" onClick={onRetry} className="mt-1 rounded-sm text-text underline underline-offset-2">
          Try again
        </button>
      </Notice>
    </div>
  )
}

export function NoTableState() {
  return <EmptyStateLayout title="No table selected">Pick one from the sidebar.</EmptyStateLayout>
}
