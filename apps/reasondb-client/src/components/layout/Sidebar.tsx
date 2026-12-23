import { useState, type ReactNode } from 'react'
import {
  ArrowLeft,
  ClockCounterClockwise,
  BookmarkSimple,
  GearSix,
  Plus,
  WarningCircle,
} from '@phosphor-icons/react'
import { useConnectionStore, type Connection } from '@/stores/connectionStore'
import { useUiStore } from '@/stores/uiStore'
import { useTabsStore } from '@/stores/tabsStore'
import { useLlmHealthStore } from '@/stores/llmHealthStore'
import { useQueryStore } from '@/stores/queryStore'
import { ConnectionList } from '@/components/connection/ConnectionList'
import { ConnectionForm } from '@/components/connection/ConnectionForm'
import { ApiKeyPromptDialog } from '@/components/connection/ApiKeyPromptDialog'
import { TableBrowser } from '@/components/table/TableBrowser'
import { IconButton } from '@/components/ui/IconButton'
import { createClientFromConnection, setClient, removeClient } from '@/lib/api'
import { storeApiKey } from '@/lib/keychain'

export function Sidebar() {
  const {
    connections,
    activeConnectionId,
    pendingAuthId,
    setActiveConnection,
    setConnecting,
    setConnectionError,
    setPendingAuth,
    updateConnection,
  } = useConnectionStore()
  const { showConnectionForm, setShowConnectionForm, setShowQueryHistory, setShowSavedQueries } = useUiStore()
  const { tabs, addTab, setActiveTab } = useTabsStore()
  const { hasError: llmHasError, testResult } = useLlmHealthStore()

  const [editingConnection, setEditingConnection] = useState<Connection | undefined>()
  const [connectingId, setConnectingId] = useState<string | null>(null)

  const pendingAuthConnection = connections.find((c) => c.id === pendingAuthId)

  const handleConnect = async (connection: Connection) => {
    setConnectingId(connection.id)
    setConnecting(true)
    setConnectionError(null)

    try {
      const client = createClientFromConnection(connection)
      const result = await client.testConnection()

      if (!result.success) {
        setConnectionError(result.error || 'Connection failed')
        return
      }

      if (!connection.apiKey) {
        const { authRequired } = await client.checkAuth()
        if (authRequired) {
          setPendingAuth(connection.id)
          return
        }
      }

      setClient(connection.id, client)
      setActiveConnection(connection.id)
    } catch (error) {
      setConnectionError(error instanceof Error ? error.message : 'Connection failed')
    } finally {
      setConnectingId(null)
      setConnecting(false)
    }
  }

  const handleApiKeySubmit = async (apiKey: string, remember: boolean): Promise<boolean> => {
    if (!pendingAuthConnection) return false

    const client = createClientFromConnection({ ...pendingAuthConnection, apiKey })
    try {
      // Validate with an uncached authenticated request.
      await client.listTables(true)
    } catch {
      return false
    }

    await storeApiKey(pendingAuthConnection.id, apiKey, { remember })
    updateConnection(pendingAuthConnection.id, { apiKey, rememberApiKey: remember })
    setClient(pendingAuthConnection.id, client)
    setActiveConnection(pendingAuthConnection.id)
    setPendingAuth(null)
    return true
  }

  const handleDisconnect = () => {
    if (!activeConnectionId) return
    removeClient(activeConnectionId)
    setActiveConnection(null)
    useQueryStore.getState().setResults([])
    useQueryStore.getState().setError(null)
  }

  const openConnectionForm = (connection?: Connection) => {
    setEditingConnection(connection)
    setShowConnectionForm(true)
  }

  const llmProblems = testResult
    ? [
        !testResult.ingestion.ok && `Ingestion: ${testResult.ingestion.error ?? 'failed'}`,
        !testResult.retrieval.ok && `Retrieval: ${testResult.retrieval.error ?? 'failed'}`,
      ].filter(Boolean).join('\n')
    : ''

  const openSettingsTab = () => {
    const existing = tabs.find((t) => t.type === 'settings' && t.connectionId === activeConnectionId)
    if (existing) {
      setActiveTab(existing.id)
      return
    }
    addTab({
      title: 'Agent settings',
      type: 'settings',
      connectionId: activeConnectionId ?? undefined,
    })
  }

  return (
    <nav aria-label="Sidebar" className="flex h-full flex-col border-r border-border bg-mantle">
      {activeConnectionId ? (
        <>
          <div className="px-2 pt-2">
            <button
              type="button"
              onClick={handleDisconnect}
              className="flex h-7 items-center gap-1.5 rounded px-2 text-[13px] text-overlay-0 transition-colors duration-100 hover:bg-surface-1/60 hover:text-text"
              aria-label="Disconnect and return to connections"
            >
              <ArrowLeft size={14} aria-hidden="true" />
              Connections
            </button>
          </div>

          <div className="min-h-0 flex-1">
            <TableBrowser />
          </div>

          <div className="space-y-px border-t border-border p-2">
            <NavButton icon={<ClockCounterClockwise size={16} />} onClick={() => setShowQueryHistory(true)}>
              Recent queries
            </NavButton>
            <NavButton icon={<BookmarkSimple size={16} />} onClick={() => setShowSavedQueries(true)}>
              Saved queries
            </NavButton>
            <NavButton icon={<GearSix size={16} />} onClick={openSettingsTab} title={llmProblems || undefined}>
              Agent settings
              {llmHasError && (
                <WarningCircle size={16} className="ml-auto text-decision" aria-label="LLM configuration error" />
              )}
            </NavButton>
          </div>
        </>
      ) : (
        <>
          <div className="flex h-11 shrink-0 items-center justify-between pl-4 pr-2.5">
            <h2 className="text-[13px] font-semibold text-text">Connections</h2>
            <IconButton label="New connection" size="sm" onClick={() => openConnectionForm()}>
              <Plus size={14} aria-hidden="true" />
            </IconButton>
          </div>

          <div className="flex-1 overflow-auto px-2 pb-3">
            <ConnectionList connectingId={connectingId} onEdit={openConnectionForm} onConnect={handleConnect} />
          </div>
        </>
      )}

      <ConnectionForm
        open={showConnectionForm}
        onOpenChange={setShowConnectionForm}
        editConnection={editingConnection}
      />

      <ApiKeyPromptDialog
        open={pendingAuthConnection !== undefined}
        connectionName={pendingAuthConnection?.name ?? ''}
        onSubmit={handleApiKeySubmit}
        onCancel={() => setPendingAuth(null)}
      />
    </nav>
  )
}

interface NavButtonProps {
  icon: ReactNode
  onClick: () => void
  title?: string
  children: ReactNode
}

function NavButton({ icon, onClick, title, children }: NavButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={title}
      className="flex h-7 w-full items-center gap-2 rounded px-2 text-left text-[13px] text-subtext-0 transition-colors duration-100 hover:bg-surface-1/60 hover:text-text"
    >
      <span className="text-overlay-0" aria-hidden="true">{icon}</span>
      {children}
    </button>
  )
}
