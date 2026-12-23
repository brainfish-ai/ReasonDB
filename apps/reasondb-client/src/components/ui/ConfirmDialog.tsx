import { useRef, useState, type ReactNode } from 'react'
import * as AlertDialog from '@radix-ui/react-alert-dialog'
import { Button } from './Button'
import { Notice } from './Notice'

interface ConfirmDialogProps {
  open: boolean
  onClose: () => void
  title: string
  /** What is lost, in one or two sentences. */
  children: ReactNode
  /** Names the action, such as "Delete table". */
  confirmLabel: string
  /** The dialog stays open until this settles, and shows the error if it fails. */
  onConfirm: () => void | Promise<void>
}

/** Asks before something that cannot be undone. Focus starts on Cancel. */
export function ConfirmDialog({ open, onClose, title, children, confirmLabel, onConfirm }: ConfirmDialogProps) {
  const [isPending, setIsPending] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const cancelRef = useRef<HTMLButtonElement>(null)

  const close = () => {
    setError(null)
    onClose()
  }

  const confirm = async () => {
    setIsPending(true)
    setError(null)
    try {
      await onConfirm()
      close()
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : 'Something went wrong')
    } finally {
      setIsPending(false)
    }
  }

  return (
    <AlertDialog.Root open={open} onOpenChange={(next) => !next && !isPending && close()}>
      <AlertDialog.Portal>
        <AlertDialog.Overlay className="fixed inset-0 z-50 animate-[fadeIn_120ms_ease-out] bg-black/50" />
        <AlertDialog.Content
          onOpenAutoFocus={(event) => {
            event.preventDefault()
            cancelRef.current?.focus()
          }}
          className="fixed left-1/2 top-1/2 z-50 grid max-h-[calc(100dvh-2rem)] w-[calc(100vw-2rem)] max-w-[400px] -translate-x-1/2 -translate-y-1/2 animate-[fadeIn_120ms_ease-out] gap-4 overflow-y-auto rounded-lg border border-border bg-popover p-5 shadow-lg"
        >
          <div className="grid gap-1.5">
            <AlertDialog.Title className="break-words text-[15px] font-semibold leading-5 text-text">
              {title}
            </AlertDialog.Title>
            <AlertDialog.Description asChild>
              <div className="min-w-0 text-[13px] leading-5 text-subtext-0">{children}</div>
            </AlertDialog.Description>
          </div>
          {error && <Notice kind="error" title={error} />}
          <div className="flex justify-end gap-2">
            <Button ref={cancelRef} variant="outline" onClick={close} disabled={isPending}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={confirm} loading={isPending}>
              {confirmLabel}
            </Button>
          </div>
        </AlertDialog.Content>
      </AlertDialog.Portal>
    </AlertDialog.Root>
  )
}
