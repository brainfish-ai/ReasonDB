import { useState, useRef, useMemo } from 'react'
import {
  PlugsConnected,
  BookOpen,
  GithubLogo,
  CircleNotch,
  CheckCircle,
  WarningCircle,
  Lightning,
  Copy,
  Check,
  ShieldCheck,
  TreeStructure,
  Code,
  Scales,
} from '@phosphor-icons/react'
import { cn } from '@/lib/utils'
import { useConnectionStore, type Connection } from '@/stores/connectionStore'
import { createClient, createClientFromConnection, setClient } from '@/lib/api'
import {
  formatServerUrl,
  getCurrentPageOrigin,
  isMixedContentRisk,
  isTauriRuntime,
  openExternalUrl,
  parseServerUrl,
} from '@/lib/runtime'
import { Switch } from '@/components/ui/Switch'
import logoUrl from '@/assets/logo.svg'

interface WelcomeScreenProps {
  onNewConnection: () => void
}

export function WelcomeScreen({ onNewConnection }: WelcomeScreenProps) {
  const {
    connections,
    addConnection,
    setActiveConnection,
    setConnecting,
    setConnectionError,
  } = useConnectionStore()

  const isBrowser = !isTauriRuntime()
  const pageOrigin = getCurrentPageOrigin()
  const apiKeyInputRef = useRef<HTMLInputElement>(null)

  const [serverUrl, setServerUrl] = useState('http://localhost:4444')
  const [name, setName] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [rememberKey, setRememberKey] = useState(false)
  const [isTesting, setIsTesting] = useState(false)
  const [isSubmitting, setIsSubmitting] = useState(false)
  const [statusMessage, setStatusMessage] = useState<{
    kind: 'success' | 'error' | 'warning'
    text: string
    detail?: string
    corsSnippet?: string
  } | null>(null)
  const [copiedCors, setCopiedCors] = useState(false)
  const [connectingSavedId, setConnectingSavedId] = useState<string | null>(null)

  const parsedPreview = useMemo(() => {
    try {
      return parseServerUrl(serverUrl)
    } catch {
      return null
    }
  }, [serverUrl])

  const mixedContentWarning = useMemo(() => {
    if (!parsedPreview) return false
    return isMixedContentRisk(parsedPreview.ssl, parsedPreview.host)
  }, [parsedPreview])

  const corsEnvSnippet = pageOrigin
    ? `REASONDB_CORS_ORIGINS="${pageOrigin}"`
    : 'REASONDB_CORS_ORIGINS="https://your-web-client.example"'

  const handleCopyCors = async () => {
    try {
      await navigator.clipboard.writeText(corsEnvSnippet)
      setCopiedCors(true)
      setTimeout(() => setCopiedCors(false), 1500)
    } catch {
      // Clipboard may be unavailable in restricted contexts.
    }
  }

  const handleTest = async () => {
    setStatusMessage(null)
    let parsed
    try {
      parsed = parseServerUrl(serverUrl)
    } catch (err) {
      setStatusMessage({
        kind: 'error',
        text: err instanceof Error ? err.message : 'Invalid server URL',
      })
      return
    }

    setIsTesting(true)
    try {
      const client = createClient({
        host: parsed.host,
        port: parsed.port,
        basePath: parsed.basePath,
        apiKey: apiKey.trim() || undefined,
        useSsl: parsed.ssl,
      })
      const result = await client.testConnection()
      if (result.success) {
        if (apiKey.trim()) {
          try {
            await client.listTables(true)
          } catch (err) {
            setStatusMessage({
              kind: 'error',
              text: err instanceof Error ? err.message : 'API key rejected by server',
            })
            return
          }
        }
        setStatusMessage({
          kind: 'success',
          text: apiKey.trim() ? 'Connection and API key verified' : 'Connection succeeded',
          detail: result.version ? `Server version ${result.version}` : parsed.baseUrl,
        })
      } else {
        const isCorsLike = /accepts requests from this browser origin/i.test(result.error ?? '')
        setStatusMessage({
          kind: 'error',
          text: result.error || 'Connection failed',
          corsSnippet: isCorsLike ? corsEnvSnippet : undefined,
        })
      }
    } finally {
      setIsTesting(false)
    }
  }

  const handleQuickConnect = async (e: React.FormEvent) => {
    e.preventDefault()
    setStatusMessage(null)
    setConnectionError(null)

    let parsed
    try {
      parsed = parseServerUrl(serverUrl)
    } catch (err) {
      setStatusMessage({
        kind: 'error',
        text: err instanceof Error ? err.message : 'Invalid server URL',
      })
      return
    }

    const trimmedKey = apiKey.trim()
    setIsSubmitting(true)
    setConnecting(true)

    try {
      const client = createClient({
        host: parsed.host,
        port: parsed.port,
        basePath: parsed.basePath,
        apiKey: trimmedKey || undefined,
        useSsl: parsed.ssl,
      })

      const health = await client.testConnection()
      if (!health.success) {
        const isCorsLike = /accepts requests from this browser origin/i.test(health.error ?? '')
        setStatusMessage({
          kind: 'error',
          text: health.error || 'Connection failed',
          corsSnippet: isCorsLike ? corsEnvSnippet : undefined,
        })
        return
      }

      if (!trimmedKey) {
        const { authRequired } = await client.checkAuth()
        if (authRequired) {
          setStatusMessage({
            kind: 'warning',
            text: 'API key required',
            detail: 'This server has authentication enabled. Enter your API key above and connect again.',
          })
          apiKeyInputRef.current?.focus()
          return
        }
      } else {
        try {
          await client.listTables(true)
        } catch (err) {
          setStatusMessage({
            kind: 'error',
            text: err instanceof Error ? err.message : 'Authentication failed. Check your API key.',
          })
          return
        }
      }

      const connectionName = name.trim() || parsed.host
      const existing = connections.find(
        (c) =>
          c.host === parsed.host &&
          c.port === parsed.port &&
          (c.basePath ?? '') === (parsed.basePath ?? '') &&
          c.ssl === parsed.ssl,
      )

      let targetId: string
      if (existing) {
        useConnectionStore.getState().updateConnection(existing.id, {
          name: name.trim() || existing.name,
          apiKey: trimmedKey || existing.apiKey,
          rememberApiKey: trimmedKey ? rememberKey : existing.rememberApiKey,
        })
        targetId = existing.id
      } else {
        const created = addConnection({
          name: connectionName,
          host: parsed.host,
          port: parsed.port,
          basePath: parsed.basePath,
          apiKey: trimmedKey || undefined,
          rememberApiKey: trimmedKey ? rememberKey : false,
          ssl: parsed.ssl,
          color: '#10b981',
        })
        targetId = created.id
      }

      setClient(targetId, client)
      setActiveConnection(targetId)
    } catch (err) {
      setStatusMessage({
        kind: 'error',
        text: err instanceof Error ? err.message : 'Connection failed',
      })
    } finally {
      setIsSubmitting(false)
      setConnecting(false)
    }
  }

  const handleConnectSaved = async (conn: Connection) => {
    setConnectingSavedId(conn.id)
    setStatusMessage(null)
    setConnecting(true)
    setConnectionError(null)
    try {
      const client = createClientFromConnection(conn)
      const health = await client.testConnection()
      if (!health.success) {
        const isCorsLike = /accepts requests from this browser origin/i.test(health.error ?? '')
        setStatusMessage({
          kind: 'error',
          text: health.error || 'Connection failed',
          corsSnippet: isCorsLike ? corsEnvSnippet : undefined,
        })
        return
      }
      if (!conn.apiKey) {
        const { authRequired } = await client.checkAuth()
        if (authRequired) {
          setServerUrl(formatServerUrl(conn))
          setName(conn.name)
          setStatusMessage({
            kind: 'warning',
            text: `API key required for ${conn.name}`,
            detail: 'Enter your API key in the connection form and click Connect.',
          })
          apiKeyInputRef.current?.focus()
          return
        }
      }
      setClient(conn.id, client)
      setActiveConnection(conn.id)
    } finally {
      setConnectingSavedId(null)
      setConnecting(false)
    }
  }

  return (
    <div className="h-full overflow-auto bg-base">
      <div className="min-h-full max-w-5xl mx-auto px-6 py-10 flex flex-col justify-between gap-10">
        <div className="space-y-8">
          {/* Header */}
          <header className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-4 pb-6 border-b border-border">
            <div className="flex items-center gap-3.5">
              <div className="h-11 w-11 rounded-lg bg-surface-0 border border-border flex items-center justify-center shrink-0">
                <img src={logoUrl} alt="ReasonDB" className="h-7 w-7 object-contain" />
              </div>
              <div>
                <h1 className="text-xl font-semibold tracking-tight text-text">
                  {isBrowser ? 'ReasonDB Web' : 'ReasonDB'}
                </h1>
                <p className="text-sm text-overlay-0">
                  Connect directly to your own ReasonDB server. Browse trees, run RQL, and inspect traces.
                </p>
              </div>
            </div>
            <button
              type="button"
              onClick={onNewConnection}
              className="self-start sm:self-auto px-3 py-1.5 rounded-md text-xs font-medium bg-surface-0 hover:bg-surface-1 border border-border text-subtext-0 hover:text-text transition-colors"
            >
              More options
            </button>
          </header>

          {/* Main two-column workspace */}
          <div className="grid grid-cols-1 lg:grid-cols-12 gap-6 items-start">
            {/* Quick Connect form */}
            <section
              aria-label="Connect to a ReasonDB server"
              className="lg:col-span-7 bg-mantle border border-border rounded-lg p-6 space-y-5"
            >
              <div className="space-y-1">
                <h2 className="text-base font-semibold text-text">Connect to a cluster</h2>
                <p className="text-xs text-overlay-0">
                  Point this client at a self-hosted or cloud-deployed ReasonDB server.
                </p>
              </div>

              <form onSubmit={handleQuickConnect} className="space-y-4">
                <div className="space-y-1.5">
                  <label htmlFor="quick-server-url" className="block text-xs font-medium text-subtext-0">
                    Server URL
                  </label>
                  <input
                    id="quick-server-url"
                    type="text"
                    value={serverUrl}
                    onChange={(e) => {
                      setServerUrl(e.target.value)
                      setStatusMessage(null)
                    }}
                    placeholder="https://db.example.com or http://localhost:4444"
                    autoComplete="url"
                    className="w-full h-10 rounded-md border border-border bg-base px-3 text-sm font-mono text-text placeholder:text-overlay-0/60"
                  />
                  <p className="text-[11px] text-overlay-0">
                    Supports full URLs, custom ports, and reverse-proxy path prefixes.
                  </p>
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-2 gap-4">
                  <div className="space-y-1.5">
                    <label htmlFor="quick-conn-name" className="block text-xs font-medium text-subtext-0">
                      Label (optional)
                    </label>
                    <input
                      id="quick-conn-name"
                      type="text"
                      value={name}
                      onChange={(e) => setName(e.target.value)}
                      placeholder="Production cluster"
                      className="w-full h-9 rounded-md border border-border bg-base px-3 text-sm text-text placeholder:text-overlay-0/60"
                    />
                  </div>
                  <div className="space-y-1.5">
                    <label htmlFor="quick-api-key" className="block text-xs font-medium text-subtext-0">
                      API Key (optional)
                    </label>
                    <input
                      ref={apiKeyInputRef}
                      id="quick-api-key"
                      type="password"
                      value={apiKey}
                      onChange={(e) => {
                        setApiKey(e.target.value)
                        setStatusMessage(null)
                      }}
                      placeholder="rdb_live_..."
                      autoComplete="off"
                      className="w-full h-9 rounded-md border border-border bg-base px-3 text-sm font-mono text-text placeholder:text-overlay-0/60"
                    />
                  </div>
                </div>

                {isBrowser && (
                  <div className="flex items-center justify-between gap-4 rounded-md border border-border bg-surface-0/50 px-3.5 py-2.5">
                    <div className="space-y-0.5">
                      <label htmlFor="quick-remember-key" className="text-xs font-medium text-subtext-1 cursor-pointer">
                        Remember key in this browser
                      </label>
                      <p className="text-[11px] text-overlay-0">
                        Off by default. Your key is forgotten when you close this tab.
                      </p>
                    </div>
                    <Switch
                      id="quick-remember-key"
                      checked={rememberKey}
                      onCheckedChange={setRememberKey}
                    />
                  </div>
                )}

                {mixedContentWarning && (
                  <div
                    role="alert"
                    className="rounded-md border border-decision/40 bg-decision/10 px-3.5 py-2.5 text-xs text-subtext-1 flex items-start gap-2.5"
                  >
                    <WarningCircle size={16} weight="fill" className="text-decision shrink-0 mt-0.5" aria-hidden="true" />
                    <div className="space-y-1">
                      <p className="font-medium text-text">Mixed-content blocked on HTTPS</p>
                      <p className="text-overlay-1">
                        This page is served over HTTPS, so browsers block plain HTTP calls to non-localhost hosts. Use HTTPS for remote clusters, or connect to localhost during local development.
                      </p>
                    </div>
                  </div>
                )}

                {statusMessage && (
                  <div
                    role={statusMessage.kind === 'error' ? 'alert' : 'status'}
                    className={cn(
                      'rounded-md border px-3.5 py-2.5 text-xs space-y-2',
                      statusMessage.kind === 'success' && 'border-query/40 bg-query/10 text-subtext-1',
                      statusMessage.kind === 'warning' && 'border-decision/40 bg-decision/10 text-subtext-1',
                      statusMessage.kind === 'error' && 'border-red/40 bg-red/10 text-subtext-1',
                    )}
                  >
                    <div className="flex items-start gap-2">
                      {statusMessage.kind === 'success' ? (
                        <CheckCircle size={16} weight="fill" className="text-query shrink-0 mt-0.5" aria-hidden="true" />
                      ) : (
                        <WarningCircle
                          size={16}
                          weight="fill"
                          className={cn(
                            'shrink-0 mt-0.5',
                            statusMessage.kind === 'warning' ? 'text-decision' : 'text-red',
                          )}
                          aria-hidden="true"
                        />
                      )}
                      <div className="space-y-0.5 min-w-0">
                        <p className="font-medium text-text break-words">{statusMessage.text}</p>
                        {statusMessage.detail && (
                          <p className="text-overlay-1">{statusMessage.detail}</p>
                        )}
                      </div>
                    </div>

                    {statusMessage.corsSnippet && (
                      <div className="flex items-center justify-between gap-2 rounded bg-base border border-border px-2.5 py-1.5 font-mono text-[11px] text-subtext-0">
                        <span className="truncate">{statusMessage.corsSnippet}</span>
                        <button
                          type="button"
                          onClick={handleCopyCors}
                          className="shrink-0 inline-flex items-center gap-1 text-overlay-0 hover:text-text"
                          aria-label="Copy CORS environment variable"
                        >
                          {copiedCors ? <Check size={13} className="text-query" /> : <Copy size={13} />}
                          <span>{copiedCors ? 'Copied' : 'Copy'}</span>
                        </button>
                      </div>
                    )}
                  </div>
                )}

                <div className="flex items-center gap-2.5 pt-1">
                  <button
                    type="submit"
                    disabled={isSubmitting || isTesting}
                    className={cn(
                      'inline-flex items-center justify-center gap-2 px-4 h-9 rounded-md text-sm font-medium',
                      'bg-emerald-700 text-white hover:bg-emerald-800 dark:bg-emerald-600 dark:hover:bg-emerald-500 disabled:opacity-50 disabled:cursor-not-allowed transition-colors',
                    )}
                  >
                    {isSubmitting ? (
                      <CircleNotch size={15} className="animate-spin" aria-hidden="true" />
                    ) : (
                      <PlugsConnected size={15} weight="bold" aria-hidden="true" />
                    )}
                    <span>Connect</span>
                  </button>
                  <button
                    type="button"
                    onClick={handleTest}
                    disabled={isTesting || isSubmitting}
                    className={cn(
                      'inline-flex items-center justify-center gap-1.5 px-3.5 h-9 rounded-md text-sm font-medium',
                      'bg-surface-0 hover:bg-surface-1 border border-border text-subtext-1 disabled:opacity-50 disabled:cursor-not-allowed transition-colors',
                    )}
                  >
                    {isTesting ? (
                      <CircleNotch size={14} className="animate-spin" aria-hidden="true" />
                    ) : (
                      <Lightning size={14} weight="fill" className="text-decision" aria-hidden="true" />
                    )}
                    <span>Test</span>
                  </button>
                </div>
              </form>
            </section>

            {/* Right column: saved connections + privacy / capability summary */}
            <aside className="lg:col-span-5 space-y-5">
              {connections.length > 0 && (
                <section aria-label="Saved connections" className="bg-mantle border border-border rounded-lg p-5 space-y-3">
                  <h2 className="text-xs font-semibold text-overlay-0 uppercase tracking-wider">
                    Saved connections
                  </h2>
                  <ul className="space-y-2 max-h-64 overflow-y-auto" role="list">
                    {connections.map((conn) => (
                      <li key={conn.id}>
                        <button
                          type="button"
                          onClick={() => handleConnectSaved(conn)}
                          disabled={connectingSavedId !== null}
                          className={cn(
                            'w-full flex items-center gap-3 p-2.5 rounded-md',
                            'bg-surface-0/60 hover:bg-surface-0 border border-border',
                            'transition-colors text-left disabled:opacity-60',
                          )}
                        >
                          <div
                            className="w-2 h-2 rounded-full shrink-0"
                            style={{ backgroundColor: conn.color || '#10b981' }}
                            aria-hidden="true"
                          />
                          <div className="flex-1 min-w-0">
                            <div className="text-sm font-medium text-text truncate">
                              {conn.name}
                            </div>
                            <div className="text-xs font-mono text-overlay-0 truncate">
                              {formatServerUrl(conn)}
                            </div>
                          </div>
                          {connectingSavedId === conn.id ? (
                            <CircleNotch size={14} className="animate-spin text-overlay-0 shrink-0" />
                          ) : conn.lastUsedAt ? (
                            <time
                              dateTime={new Date(conn.lastUsedAt).toISOString()}
                              className="text-[11px] text-overlay-0 shrink-0"
                            >
                              {new Date(conn.lastUsedAt).toLocaleDateString()}
                            </time>
                          ) : null}
                        </button>
                      </li>
                    ))}
                  </ul>
                </section>
              )}

              <section aria-label="Connection privacy" className="bg-mantle border border-border rounded-lg p-5 space-y-3">
                <div className="flex items-center gap-2">
                  <ShieldCheck size={16} weight="duotone" className="text-query" aria-hidden="true" />
                  <h2 className="text-xs font-semibold text-subtext-1 uppercase tracking-wider">
                    Browser-only security
                  </h2>
                </div>
                <ul className="space-y-2 text-xs text-overlay-1">
                  <li>Requests go straight from this browser to your server. There is no proxy or account layer.</li>
                  <li>API keys default to tab session storage. Enable the toggle only on a trusted device.</li>
                  <li>Remote servers must allow this origin with <code className="font-mono text-subtext-1">REASONDB_CORS_ORIGINS</code>.</li>
                </ul>
              </section>

              {connections.length === 0 && (
              <section aria-label="Capabilities" className="grid grid-cols-1 gap-2.5">
                <div className="flex items-start gap-3 p-3.5 rounded-lg bg-mantle border border-border border-l-2 border-l-ingest">
                  <TreeStructure size={18} weight="duotone" className="text-ingest shrink-0 mt-0.5" aria-hidden="true" />
                  <div>
                    <div className="text-xs font-semibold text-text">Ingest and browse</div>
                    <div className="text-xs text-overlay-0">Inspect tables, documents, metadata, and hierarchical node trees.</div>
                  </div>
                </div>
                <div className="flex items-start gap-3 p-3.5 rounded-lg bg-mantle border border-border border-l-2 border-l-query">
                  <Code size={18} weight="duotone" className="text-query shrink-0 mt-0.5" aria-hidden="true" />
                  <div>
                    <div className="text-xs font-semibold text-text">Query with RQL</div>
                    <div className="text-xs text-overlay-0">Run keyword and reasoning queries with live progress updates.</div>
                  </div>
                </div>
                <div className="flex items-start gap-3 p-3.5 rounded-lg bg-mantle border border-border border-l-2 border-l-decision">
                  <Scales size={18} weight="duotone" className="text-decision shrink-0 mt-0.5" aria-hidden="true" />
                  <div>
                    <div className="text-xs font-semibold text-text">Decision traces</div>
                    <div className="text-xs text-overlay-0">Review every Decision model and LLM step with scores and timings.</div>
                  </div>
                </div>
              </section>
              )}
            </aside>
          </div>
        </div>

        {/* Footer */}
        <footer className="pt-5 border-t border-border flex flex-wrap items-center justify-between gap-3 text-xs text-overlay-0">
          <span>Source-available under ReasonDB License v1.0</span>
          <div className="flex items-center gap-4">
            <button
              type="button"
              onClick={() => openExternalUrl('https://reason-db.devdoc.sh')}
              className="inline-flex items-center gap-1.5 hover:text-text transition-colors"
            >
              <BookOpen size={14} aria-hidden="true" />
              <span>Docs</span>
            </button>
            <button
              type="button"
              onClick={() => openExternalUrl('https://github.com/brainfish-ai/ReasonDB')}
              className="inline-flex items-center gap-1.5 hover:text-text transition-colors"
            >
              <GithubLogo size={14} aria-hidden="true" />
              <span>GitHub</span>
            </button>
          </div>
        </footer>
      </div>
    </div>
  )
}
