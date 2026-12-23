import { useState, useEffect } from 'react'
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
import { Switch } from '@/components/ui/Switch'
import { Key, CircleNotch, WarningCircle } from '@phosphor-icons/react'
import { isTauriRuntime } from '@/lib/runtime'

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
  const isBrowser = !isTauriRuntime()
  const [apiKey, setApiKey] = useState('')
  const [remember, setRemember] = useState(false)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (open) {
      setApiKey('')
      setRemember(false)
      setError(null)
      setLoading(false)
    }
  }, [open])

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault()
    if (!apiKey.trim()) {
      setError('API key is required')
      return
    }

    setLoading(true)
    setError(null)

    try {
      const ok = await onSubmit(apiKey.trim(), remember)
      if (!ok) {
        setError('Invalid API key. Authentication failed.')
      }
    } catch {
      setError('Connection error. Check the key and try again.')
    } finally {
      setLoading(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(v) => { if (!v) onCancel() }}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Key size={18} weight="duotone" className="text-ingest" />
            Authentication Required
          </DialogTitle>
          <DialogDescription>
            <strong>{connectionName}</strong> requires an API key. Keys are sent directly from this browser to the server.
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-4 py-2">
          <div className="space-y-1.5">
            <Label htmlFor="api-key-input">API Key</Label>
            <Input
              id="api-key-input"
              type="password"
              placeholder="Enter your API key"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              className="font-mono"
              autoComplete="off"
              autoFocus
              disabled={loading}
            />
          </div>

          {isBrowser && (
            <div className="flex items-center justify-between gap-4 rounded-md border border-border bg-surface-0/50 px-3 py-2.5">
              <div className="space-y-0.5">
                <Label htmlFor="prompt-remember-key">Remember key in this browser</Label>
                <p className="text-xs text-overlay-0">
                  Off by default: clears when this tab closes.
                </p>
              </div>
              <Switch
                id="prompt-remember-key"
                checked={remember}
                onCheckedChange={setRemember}
                disabled={loading}
              />
            </div>
          )}

          {error && (
            <div className="flex items-center gap-2 text-sm text-red rounded-md bg-red/10 px-3 py-2">
              <WarningCircle size={16} weight="fill" className="shrink-0" />
              <span>{error}</span>
            </div>
          )}

          <DialogFooter>
            <Button type="button" variant="ghost" onClick={onCancel} disabled={loading}>
              Cancel
            </Button>
            <Button type="submit" disabled={loading || !apiKey.trim()}>
              {loading && <CircleNotch size={14} className="mr-1.5 animate-spin" />}
              Connect
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
