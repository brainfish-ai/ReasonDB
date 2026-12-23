import { useEffect, useLayoutEffect, useRef, useState } from 'react'
import { TitleBar } from '@/components/layout/TitleBar'
import { Sidebar } from '@/components/layout/Sidebar'
import { MainPanel } from '@/components/layout/MainPanel'
import { StatusBar } from '@/components/layout/StatusBar'
import { useUiStore } from '@/stores/uiStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { useSidebarOverlay } from '@/hooks/useSidebarOverlay'
import { useMemoryDiagnostics } from '@/hooks/useMemoryDiagnostics'
import { MonacoProvider } from '@/providers/MonacoProvider'
import { createClientFromConnection, setClient } from '@/lib/api'
import { getApiKey } from '@/lib/keychain'
import { cn } from '@/lib/utils'

function App() {
  useMemoryDiagnostics()
  const { theme, sidebarOpen, toggleSidebar } = useUiStore()
  useSidebarOverlay()
  const {
    activeConnectionId,
    connections,
    setActiveConnection,
    setConnectionError,
    setPendingAuth,
    updateConnection,
  } = useConnectionStore()

  const activeConnection = connections.find((c) => c.id === activeConnectionId)

  // Rehydrate API keys from Tauri store or browser session/local storage into memory.
  // Keys are stripped from the main connection list blob (see connectionStore).
  const [keysHydrated, setKeysHydrated] = useState(false)
  useEffect(() => {
    let cancelled = false
    const hydrate = async () => {
      await Promise.all(
        connections.map(async (conn) => {
          if (conn.apiKey) return
          try {
            const key = await getApiKey(conn.id)
            if (key && !cancelled) updateConnection(conn.id, { apiKey: key })
          } catch {
            // Storage unavailable or entry missing.
          }
        }),
      )
      if (!cancelled) setKeysHydrated(true)
    }
    hydrate()
    return () => {
      cancelled = true
    }
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []) // intentionally run once on mount only

  // On startup (or whenever activeConnectionId changes), verify the connection
  // is reachable once stored API keys have finished loading.
  const lastCheckedId = useRef<string | null>(null)
  useEffect(() => {
    if (!keysHydrated) return
    if (!activeConnectionId || !activeConnection) return
    if (lastCheckedId.current === activeConnectionId) return

    lastCheckedId.current = activeConnectionId

    const client = createClientFromConnection(activeConnection)

    client.testConnection().then(async (result) => {
      if (!result.success) {
        setActiveConnection(null)
        setConnectionError(result.error ?? 'Connection failed')
        return
      }

      // Session-only keys are gone after the tab closes, so ask for the key again.
      if (!activeConnection.apiKey) {
        const { authRequired } = await client.checkAuth()
        if (authRequired) {
          setActiveConnection(null)
          setPendingAuth(activeConnection.id)
          return
        }
      }

      setClient(activeConnectionId, client)
    }).catch((error) => {
      setActiveConnection(null)
      setConnectionError(error instanceof Error ? error.message : 'Connection failed')
    })
  }, [keysHydrated, activeConnectionId, activeConnection, setActiveConnection, setConnectionError, setPendingAuth])

  // Layout effect, so the saved theme is in place before the first paint.
  useLayoutEffect(() => {
    const root = document.documentElement
    const applyTheme = () => {
      if (theme === 'system') {
        const systemTheme = window.matchMedia('(prefers-color-scheme: dark)')
          .matches
          ? 'dark'
          : 'light'
        root.setAttribute('data-theme', systemTheme)
      } else {
        root.setAttribute('data-theme', theme)
      }
    }

    applyTheme()

    if (theme === 'system') {
      const mq = window.matchMedia('(prefers-color-scheme: dark)')
      const handler = () => applyTheme()
      mq.addEventListener('change', handler)
      return () => mq.removeEventListener('change', handler)
    }
  }, [theme])

  return (
    <MonacoProvider>
      <a href="#main-content" className="skip-nav">
        Skip to main content
      </a>

      <div className="flex flex-col h-screen bg-background text-foreground">
        <TitleBar connection={activeConnection} />

        <div className="relative flex flex-1 overflow-hidden">
          {sidebarOpen && (
            <div
              className="absolute inset-0 z-40 bg-black/40 md:hidden"
              onClick={toggleSidebar}
              aria-hidden="true"
            />
          )}
          <div
            inert={!sidebarOpen}
            className={cn(
              'shrink-0 overflow-hidden transition-[width] duration-150 ease-out',
              'max-md:absolute max-md:inset-y-0 max-md:left-0 max-md:z-50',
              sidebarOpen ? 'w-60 max-md:shadow-lg' : 'w-0',
            )}
          >
            <div className="h-full w-60">
              <Sidebar />
            </div>
          </div>
          <main
            id="main-content"
            className="min-w-0 flex-1 overflow-hidden"
          >
            <MainPanel />
          </main>
        </div>

        <StatusBar connection={activeConnection} />
      </div>
    </MonacoProvider>
  )
}

export default App
