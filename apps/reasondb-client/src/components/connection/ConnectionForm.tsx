import { useState, useCallback, useEffect, useMemo } from 'react'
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
import { useConnectionStore, type Connection } from '@/stores/connectionStore'
import { CircleNotch, FloppyDisk, Lightning, CheckCircle, WarningCircle } from '@phosphor-icons/react'
import { createClient } from '@/lib/api'
import { hasRememberedApiKey } from '@/lib/keychain'
import {
  formatServerUrl,
  isMixedContentRisk,
  isTauriRuntime,
  parseServerUrl,
} from '@/lib/runtime'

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
  color: string
  group: string
}

interface FormErrors {
  name?: string
  serverUrl?: string
}

export function ConnectionForm({ open, onOpenChange, editConnection }: ConnectionFormProps) {
  const { addConnection, updateConnection } = useConnectionStore()
  const isBrowser = !isTauriRuntime()

  const [formData, setFormData] = useState<FormData>({
    name: '',
    serverUrl: 'http://localhost:4444',
    apiKey: '',
    rememberApiKey: false,
    color: '#10b981',
    group: '',
  })

  const [errors, setErrors] = useState<FormErrors>({})
  const [isTesting, setIsTesting] = useState(false)
  const [testResult, setTestResult] = useState<'success' | 'error' | null>(null)
  const [testMessage, setTestMessage] = useState<string>('')
  const [serverVersion, setServerVersion] = useState<string>('')

  useEffect(() => {
    if (open) {
      setFormData({
        name: editConnection?.name ?? '',
        serverUrl: editConnection ? formatServerUrl(editConnection) : 'http://localhost:4444',
        apiKey: editConnection?.apiKey ?? '',
        rememberApiKey: editConnection
          ? Boolean(editConnection.rememberApiKey || hasRememberedApiKey(editConnection.id))
          : false,
        color: editConnection?.color ?? '#10b981',
        group: editConnection?.group ?? '',
      })
      setErrors({})
      setTestResult(null)
      setTestMessage('')
      setServerVersion('')
    }
  }, [open, editConnection])

  const parsedPreview = useMemo(() => {
    try {
      return parseServerUrl(formData.serverUrl)
    } catch {
      return null
    }
  }, [formData.serverUrl])

  const mixedContentWarning = useMemo(() => {
    if (!parsedPreview) return false
    return isMixedContentRisk(parsedPreview.ssl, parsedPreview.host)
  }, [parsedPreview])

  const validateForm = useCallback(() => {
    const newErrors: FormErrors = {}

    if (!formData.name.trim()) {
      newErrors.name = 'Connection name is required'
    }

    let parsed = null
    try {
      parsed = parseServerUrl(formData.serverUrl)
    } catch (err) {
      newErrors.serverUrl = err instanceof Error ? err.message : 'Invalid server URL'
    }

    setErrors(newErrors)
    return Object.keys(newErrors).length === 0 ? parsed : null
  }, [formData])

  const handleTestConnection = async () => {
    let parsed
    try {
      parsed = parseServerUrl(formData.serverUrl)
      setErrors((prev) => ({ ...prev, serverUrl: undefined }))
    } catch (err) {
      setErrors((prev) => ({
        ...prev,
        serverUrl: err instanceof Error ? err.message : 'Invalid server URL',
      }))
      return
    }

    setIsTesting(true)
    setTestResult(null)
    setTestMessage('')
    setServerVersion('')

    try {
      const client = createClient({
        host: parsed.host,
        port: parsed.port,
        basePath: parsed.basePath,
        apiKey: formData.apiKey.trim() || undefined,
        useSsl: parsed.ssl,
      })

      const result = await client.testConnection()

      if (result.success) {
        if (formData.apiKey.trim()) {
          try {
            await client.listTables(true)
          } catch (err) {
            setTestResult('error')
            setTestMessage(err instanceof Error ? err.message : 'API key rejected by server')
            return
          }
        }
        setTestResult('success')
        setTestMessage(formData.apiKey.trim() ? 'Connection and API key verified' : 'Connection succeeded')
        if (result.version) {
          setServerVersion(result.version)
        }
      } else {
        setTestResult('error')
        setTestMessage(result.error || 'Connection failed')
      }
    } catch (error) {
      setTestResult('error')
      setTestMessage(error instanceof Error ? error.message : 'Connection failed')
    } finally {
      setIsTesting(false)
    }
  }

  const handleSave = () => {
    const parsed = validateForm()
    if (!parsed) return

    const trimmedKey = formData.apiKey.trim()
    const connectionData = {
      name: formData.name.trim(),
      host: parsed.host,
      port: parsed.port,
      basePath: parsed.basePath,
      apiKey: trimmedKey || undefined,
      rememberApiKey: trimmedKey ? formData.rememberApiKey : false,
      ssl: parsed.ssl,
      color: formData.color,
      group: formData.group.trim() || undefined,
    }

    if (editConnection) {
      updateConnection(editConnection.id, connectionData)
    } else {
      addConnection(connectionData)
    }

    onOpenChange(false)
  }

  const updateField = <K extends keyof FormData>(field: K, value: FormData[K]) => {
    setFormData((prev) => ({ ...prev, [field]: value }))
    if (errors[field as keyof FormErrors]) {
      setErrors((prev) => ({ ...prev, [field]: undefined }))
    }
    setTestResult(null)
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="sm:max-w-[480px]">
        <DialogHeader>
          <DialogTitle>
            {editConnection ? 'Edit Connection' : 'New Connection'}
          </DialogTitle>
          <DialogDescription>
            Connection details stay local to this browser. No data passes through a proxy.
          </DialogDescription>
        </DialogHeader>

        <div className="grid gap-4 py-4">
          <div className="grid gap-2">
            <Label htmlFor="name">Connection Name</Label>
            <Input
              id="name"
              placeholder="My ReasonDB Server"
              value={formData.name}
              onChange={(e) => updateField('name', e.target.value)}
              error={errors.name}
            />
          </div>

          <div className="grid gap-2">
            <Label htmlFor="serverUrl">Server URL</Label>
            <Input
              id="serverUrl"
              placeholder="https://db.example.com or http://localhost:4444"
              value={formData.serverUrl}
              onChange={(e) => updateField('serverUrl', e.target.value)}
              className="font-mono"
              error={errors.serverUrl}
            />
            <p className="text-xs text-overlay-0">
              Include scheme and optional port or path prefix.
            </p>
          </div>

          <div className="grid gap-2">
            <Label htmlFor="group">Group (Optional)</Label>
            <Input
              id="group"
              placeholder="Production, Staging, Local"
              value={formData.group}
              onChange={(e) => updateField('group', e.target.value)}
            />
          </div>

          <div className="grid gap-2">
            <Label htmlFor="apiKey">API Key (Optional)</Label>
            <Input
              id="apiKey"
              type="password"
              placeholder="Enter API key for authentication"
              value={formData.apiKey}
              onChange={(e) => updateField('apiKey', e.target.value)}
              className="font-mono"
              autoComplete="off"
            />
          </div>

          {isBrowser && (
            <div className="flex items-center justify-between gap-4 rounded-md border border-border bg-surface-0/50 px-3 py-2.5">
              <div className="space-y-0.5">
                <Label htmlFor="rememberApiKey">Remember key in this browser</Label>
                <p className="text-xs text-overlay-0">
                  Off by default: saved for this tab session only.
                </p>
              </div>
              <Switch
                id="rememberApiKey"
                checked={formData.rememberApiKey}
                onCheckedChange={(checked) => updateField('rememberApiKey', checked)}
              />
            </div>
          )}

          {mixedContentWarning && (
            <div className="p-3 rounded-md text-xs flex items-start gap-2 bg-decision/10 text-subtext-1 border border-decision/30">
              <WarningCircle size={16} weight="fill" className="text-decision shrink-0 mt-0.5" />
              <p>
                HTTPS pages cannot send plain HTTP requests to non-localhost hosts. Use HTTPS for remote clusters.
              </p>
            </div>
          )}

          {testResult && (
            <div
              className={`p-3 rounded-md text-sm flex items-start gap-2 ${
                testResult === 'success'
                  ? 'bg-query/10 text-query border border-query/30'
                  : 'bg-red/10 text-red border border-red/30'
              }`}
            >
              {testResult === 'success' ? (
                <CheckCircle size={18} weight="fill" className="shrink-0 mt-0.5" />
              ) : (
                <WarningCircle size={18} weight="fill" className="shrink-0 mt-0.5" />
              )}
              <div>
                <p className="font-medium break-words">{testMessage}</p>
                {serverVersion && (
                  <p className="text-xs opacity-80 mt-0.5">Server version: {serverVersion}</p>
                )}
              </div>
            </div>
          )}
        </div>

        <DialogFooter>
          <Button
            variant="outline"
            onClick={handleTestConnection}
            disabled={isTesting}
          >
            {isTesting ? (
              <CircleNotch size={16} className="mr-2 animate-spin" />
            ) : (
              <Lightning size={16} className="mr-2" weight="fill" />
            )}
            Test
          </Button>
          <Button onClick={handleSave}>
            <FloppyDisk size={16} className="mr-2" />
            {editConnection ? 'Update' : 'Save'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
