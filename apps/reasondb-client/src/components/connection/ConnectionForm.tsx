import { useEffect, useMemo, useState, type FormEvent } from 'react'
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
import { ConnectionNotice, MixedContentNotice } from '@/components/connection/ConnectionNotice'
import { RememberKeyField } from '@/components/connection/RememberKeyField'
import { useConnectionStore, type Connection } from '@/stores/connectionStore'
import {
  checkConnection,
  describeConnectionError,
  describeSuccess,
  type ConnectionStatus,
} from '@/lib/connection-check'
import { hasRememberedApiKey } from '@/lib/keychain'
import { formatServerUrl, isTauriRuntime, parseServerUrl } from '@/lib/runtime'

interface ConnectionFormProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  editConnection?: Connection
}

interface FormData {
  name: string
  serverUrl: string
  apiKey: string
  rememberApiKey: boolean
  group: string
}

interface FormErrors {
  name?: string
  serverUrl?: string
}

const EMPTY_FORM: FormData = {
  name: '',
  serverUrl: 'http://localhost:4444',
  apiKey: '',
  rememberApiKey: false,
  group: '',
}

function formDataFrom(connection?: Connection): FormData {
  if (!connection) return EMPTY_FORM
  return {
    name: connection.name,
    serverUrl: formatServerUrl(connection),
    apiKey: connection.apiKey ?? '',
    rememberApiKey: Boolean(connection.rememberApiKey || hasRememberedApiKey(connection.id)),
    group: connection.group ?? '',
  }
}

export function ConnectionForm({ open, onOpenChange, editConnection }: ConnectionFormProps) {
  const { addConnection, updateConnection } = useConnectionStore()

  const [formData, setFormData] = useState<FormData>(EMPTY_FORM)
  const [errors, setErrors] = useState<FormErrors>({})
  const [isTesting, setIsTesting] = useState(false)
  const [status, setStatus] = useState<ConnectionStatus | null>(null)

  useEffect(() => {
    if (!open) return
    setFormData(formDataFrom(editConnection))
    setErrors({})
    setStatus(null)
  }, [open, editConnection])

  const parsedUrl = useMemo(() => {
    try {
      return parseServerUrl(formData.serverUrl)
    } catch {
      return null
    }
  }, [formData.serverUrl])

  const parseUrlOrReport = () => {
    try {
      return parseServerUrl(formData.serverUrl)
    } catch (error) {
      const serverUrl = error instanceof Error ? error.message : 'Enter a valid server URL'
      setErrors((prev) => ({ ...prev, serverUrl }))
      return null
    }
  }

  const handleTest = async () => {
    setStatus(null)
    const target = parseUrlOrReport()
    if (!target) return

    setIsTesting(true)
    try {
      const check = await checkConnection({ ...target, apiKey: formData.apiKey })
      setStatus(check.ok ? describeSuccess(check, Boolean(formData.apiKey.trim())) : check.status)
    } catch (error) {
      setStatus(describeConnectionError(error instanceof Error ? error.message : 'Connection failed'))
    } finally {
      setIsTesting(false)
    }
  }

  const handleSave = (event: FormEvent) => {
    event.preventDefault()
    const target = parseUrlOrReport()
    const name = formData.name.trim()
    if (!name) setErrors((prev) => ({ ...prev, name: 'Name is required' }))
    if (!target || !name) return

    const apiKey = formData.apiKey.trim()
    const connection = {
      name,
      host: target.host,
      port: target.port,
      basePath: target.basePath,
      apiKey: apiKey || undefined,
      rememberApiKey: apiKey ? formData.rememberApiKey : false,
      ssl: target.ssl,
      group: formData.group.trim() || undefined,
    }

    if (editConnection) {
      updateConnection(editConnection.id, connection)
    } else {
      addConnection(connection)
    }
    onOpenChange(false)
  }

  const updateField = <K extends keyof FormData>(field: K, value: FormData[K]) => {
    setFormData((prev) => ({ ...prev, [field]: value }))
    setErrors((prev) => ({ ...prev, [field]: undefined }))
    setStatus(null)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[440px]">
        <DialogHeader>
          <DialogTitle>{editConnection ? 'Edit connection' : 'New connection'}</DialogTitle>
          <DialogDescription>
            {isTauriRuntime() ? 'Saved on this device only.' : 'Saved in this browser only.'}
          </DialogDescription>
        </DialogHeader>

        <form onSubmit={handleSave} className="space-y-4" noValidate>
          <div className="space-y-1.5">
            <Label htmlFor="name">Name</Label>
            <Input
              id="name"
              placeholder="Production"
              value={formData.name}
              onChange={(e) => updateField('name', e.target.value)}
              error={errors.name}
              autoComplete="off"
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="serverUrl">Server URL</Label>
            <Input
              id="serverUrl"
              inputMode="url"
              placeholder="https://db.example.com"
              value={formData.serverUrl}
              onChange={(e) => updateField('serverUrl', e.target.value)}
              className="font-mono text-[13px]"
              error={errors.serverUrl}
              spellCheck={false}
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="group">
              Group <span className="font-normal text-overlay-0">(optional)</span>
            </Label>
            <Input
              id="group"
              placeholder="Staging"
              value={formData.group}
              onChange={(e) => updateField('group', e.target.value)}
              autoComplete="off"
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="apiKey">
              API key <span className="font-normal text-overlay-0">(if the server requires one)</span>
            </Label>
            <Input
              id="apiKey"
              type="password"
              value={formData.apiKey}
              onChange={(e) => updateField('apiKey', e.target.value)}
              className="font-mono text-[13px]"
              autoComplete="off"
            />
          </div>

          <RememberKeyField
            id="rememberApiKey"
            checked={formData.rememberApiKey}
            onChange={(checked) => updateField('rememberApiKey', checked)}
          />

          <MixedContentNotice target={parsedUrl} />
          {status && <ConnectionNotice status={status} />}

          <DialogFooter className="pt-1 sm:justify-between">
            <Button type="button" variant="ghost" onClick={handleTest} loading={isTesting} className="sm:-ml-3">
              Test connection
            </Button>
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
                Cancel
              </Button>
              <Button type="submit">{editConnection ? 'Save changes' : 'Save'}</Button>
            </div>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
