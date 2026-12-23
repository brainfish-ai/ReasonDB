import { useEffect, useState, type FormEvent } from 'react'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
  DialogFooter,
} from '@/components/ui/Dialog'
import { Input } from '@/components/ui/Input'
import { Button } from '@/components/ui/Button'
import { Label } from '@/components/ui/Label'
import { RememberKeyField } from '@/components/connection/RememberKeyField'

interface ApiKeyPromptDialogProps {
  open: boolean
  connectionName: string
  /** Called with the submitted key and remember preference; return false to show an error. */
  onSubmit: (apiKey: string, remember: boolean) => Promise<boolean>
  onCancel: () => void
}

export function ApiKeyPromptDialog({
  open,
  connectionName,
  onSubmit,
  onCancel,
}: ApiKeyPromptDialogProps) {
  const [apiKey, setApiKey] = useState('')
  const [remember, setRemember] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | undefined>()

  useEffect(() => {
    if (!open) return
    setApiKey('')
    setRemember(false)
    setError(undefined)
    setLoading(false)
  }, [open])

  const handleSubmit = async (event: FormEvent) => {
    event.preventDefault()
    if (!apiKey.trim()) {
      setError('Enter an API key')
      return
    }

    setLoading(true)
    setError(undefined)
    try {
      const accepted = await onSubmit(apiKey.trim(), remember)
      if (!accepted) setError('The server rejected this key')
    } catch {
      setError('Could not reach the server. Try again.')
    } finally {
      setLoading(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(next) => { if (!next) onCancel() }}>
      <DialogContent className="sm:max-w-[400px]">
        <DialogHeader>
          <DialogTitle>Enter an API key</DialogTitle>
          <DialogDescription>
            <span className="font-medium text-text">{connectionName}</span> requires one to connect.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-4" noValidate>
          <div className="space-y-1.5">
            <Label htmlFor="api-key-input">API key</Label>
            <Input
              id="api-key-input"
              type="password"
              value={apiKey}
              onChange={(e) => {
                setApiKey(e.target.value)
                setError(undefined)
              }}
              className="font-mono text-[13px]"
              autoComplete="off"
              autoFocus
              error={error}
            />
          </div>

          <RememberKeyField id="prompt-remember-key" checked={remember} onChange={setRemember} disabled={loading} />

          <DialogFooter className="pt-1">
            <Button type="button" variant="outline" onClick={onCancel} disabled={loading}>
              Cancel
            </Button>
            <Button type="submit" loading={loading}>
              Connect
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
