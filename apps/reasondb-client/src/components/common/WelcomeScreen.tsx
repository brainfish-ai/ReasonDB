import { useMemo, useRef, useState, type FormEvent } from 'react'
import { Button } from '@/components/ui/Button'
import { Input } from '@/components/ui/Input'
import { Label } from '@/components/ui/Label'
import { TextLink } from '@/components/ui/TextLink'
import { ConnectionNotice, MixedContentNotice } from '@/components/connection/ConnectionNotice'
import { RememberKeyField } from '@/components/connection/RememberKeyField'
import { useConnectionStore } from '@/stores/connectionStore'
import { setClient } from '@/lib/api'
import {
  checkConnection,
  describeConnectionError,
  describeSuccess,
  type ConnectionStatus,
} from '@/lib/connection-check'
import { DOCS } from '@/lib/links'
import { isTauriRuntime, parseServerUrl } from '@/lib/runtime'

export function WelcomeScreen() {
  const {
    connections,
    connectionError,
    addConnection,
    updateConnection,
    setActiveConnection,
    setConnecting,
    setConnectionError,
  } = useConnectionStore()

  const isBrowser = !isTauriRuntime()
  const apiKeyInputRef = useRef<HTMLInputElement>(null)

  const [serverUrl, setServerUrl] = useState('http://localhost:4444')
  const [name, setName] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [rememberKey, setRememberKey] = useState(false)
  const [pending, setPending] = useState<'connect' | 'test' | null>(null)
  const [formStatus, setFormStatus] = useState<ConnectionStatus | null>(null)

  const parsedUrl = useMemo(() => {
    try {
      return parseServerUrl(serverUrl)
    } catch {
      return null
    }
  }, [serverUrl])

  // A failed attempt from the connection list lands here too, so every error has one home.
  const status = formStatus ?? (connectionError ? describeConnectionError(connectionError) : null)

  const clearStatus = () => {
    setFormStatus(null)
    setConnectionError(null)
  }

  const run = async (action: 'connect' | 'test') => {
    clearStatus()

    let target
    try {
      target = parseServerUrl(serverUrl)
    } catch (error) {
      setFormStatus({
        kind: 'error',
        title: error instanceof Error ? error.message : 'Enter a valid server URL',
      })
      return
    }

    const trimmedKey = apiKey.trim()
    setPending(action)
    if (action === 'connect') setConnecting(true)

    try {
      const check = await checkConnection({ ...target, apiKey: trimmedKey })

      if (!check.ok) {
        setFormStatus(check.status)
        if (check.needsApiKey) apiKeyInputRef.current?.focus()
        return
      }

      if (action === 'test') {
        setFormStatus(describeSuccess(check, Boolean(trimmedKey)))
        return
      }

      const existing = connections.find(
        (c) =>
          c.host === target.host &&
          c.port === target.port &&
          (c.basePath ?? '') === (target.basePath ?? '') &&
          c.ssl === target.ssl,
      )

      let targetId: string
      if (existing) {
        updateConnection(existing.id, {
          name: name.trim() || existing.name,
          apiKey: trimmedKey || existing.apiKey,
          rememberApiKey: trimmedKey ? rememberKey : existing.rememberApiKey,
        })
        targetId = existing.id
      } else {
        targetId = addConnection({
          name: name.trim() || target.host,
          host: target.host,
          port: target.port,
          basePath: target.basePath,
          apiKey: trimmedKey || undefined,
          rememberApiKey: trimmedKey ? rememberKey : false,
          ssl: target.ssl,
        }).id
      }

      setClient(targetId, check.client)
      setActiveConnection(targetId)
    } catch (error) {
      setFormStatus(describeConnectionError(error instanceof Error ? error.message : 'Connection failed'))
    } finally {
      setPending(null)
      setConnecting(false)
    }
  }

  const handleSubmit = (event: FormEvent) => {
    event.preventDefault()
    void run('connect')
  }

  return (
    <div className="h-full overflow-auto bg-base">
      {/* Anchored from the top so notices below the buttons never move the form */}
      <div className="mx-auto w-full max-w-[424px] px-6 pb-12 pt-[10vh]">
        <h1 className="text-xl font-semibold tracking-[-0.01em] text-text">Connect to a server</h1>
        <p className="mt-1 text-sm leading-5 text-overlay-0">
          {isBrowser
            ? 'Requests go straight from this browser to your ReasonDB server.'
            : 'Enter the address of a running ReasonDB server.'}
        </p>

        <form onSubmit={handleSubmit} className="mt-7 space-y-4" noValidate>
          <div className="space-y-1.5">
            <Label htmlFor="quick-server-url">Server URL</Label>
            <Input
              id="quick-server-url"
              type="text"
              inputMode="url"
              value={serverUrl}
              onChange={(e) => {
                setServerUrl(e.target.value)
                clearStatus()
              }}
              placeholder="https://db.example.com"
              autoComplete="url"
              spellCheck={false}
              className="font-mono text-[13px]"
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="quick-conn-name">
              Name <span className="font-normal text-overlay-0">(optional)</span>
            </Label>
            <Input
              id="quick-conn-name"
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder={parsedUrl?.host ?? 'Production'}
              autoComplete="off"
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="quick-api-key">
              API key <span className="font-normal text-overlay-0">(if the server requires one)</span>
            </Label>
            <Input
              ref={apiKeyInputRef}
              id="quick-api-key"
              type="password"
              value={apiKey}
              onChange={(e) => {
                setApiKey(e.target.value)
                clearStatus()
              }}
              autoComplete="off"
              className="font-mono text-[13px]"
            />
          </div>

          <RememberKeyField id="quick-remember-key" checked={rememberKey} onChange={setRememberKey} />

          <div className="flex items-center gap-2 pt-1.5">
            <Button type="submit" size="lg" loading={pending === 'connect'} disabled={pending !== null}>
              Connect
            </Button>
            <Button
              variant="outline"
              size="lg"
              type="button"
              onClick={() => void run('test')}
              loading={pending === 'test'}
              disabled={pending !== null}
            >
              Test connection
            </Button>
          </div>
        </form>

        <div className="mt-4 space-y-2 empty:hidden">
          <MixedContentNotice target={parsedUrl} />
          {status && <ConnectionNotice status={status} />}
        </div>

        <div className="mt-7 space-y-1.5 text-[13px] leading-5 text-overlay-0">
          {isBrowser && (
            <p>
              Remote servers must allow this page first.{' '}
              <TextLink href={DOCS.webClient}>Setup guide</TextLink>
            </p>
          )}
          <p>
            No server yet? <TextLink href={DOCS.quickstart}>Follow the quickstart</TextLink>
          </p>
        </div>
      </div>
    </div>
  )
}
