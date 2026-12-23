import { useEffect, useCallback, useRef, lazy, Suspense } from 'react'
import { Panel, Group, Separator } from 'react-resizable-panels'
import {
  Plus,
  X,
  Table as TableIcon,
  GearSix,
  TerminalWindow,
  CircleNotch,
} from '@phosphor-icons/react'
import { cn } from '@/lib/utils'
import { WelcomeScreen } from '@/components/common/WelcomeScreen'
import { QueryResults } from '@/components/query/QueryResults'
import { QueryHistory } from '@/components/query/QueryHistory'
import { SavedQueries } from '@/components/query/SavedQueries'
import { SidePanel } from '@/components/ui/SidePanel'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { IconButton } from '@/components/ui/IconButton'
import { ContextMenu, type MenuAction } from '@/components/ui/Menu'
import { useMonaco } from '@/providers/useMonacoHooks'
import { useQueryStore } from '@/stores/queryStore'
import { useTableStore } from '@/stores/tableStore'
import { useUiStore } from '@/stores/uiStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { useTabsStore, type Tab } from '@/stores/tabsStore'

const QueryEditor = lazy(() => import('@/components/query/QueryEditor'))
const DocumentViewer = lazy(() =>
  import('@/components/table/DocumentViewer').then(m => ({ default: m.DocumentViewer }))
)
const AgentSettings = lazy(() =>
  import('@/components/settings/AgentSettings').then(m => ({ default: m.AgentSettings }))
)

function LazyFallback() {
  return (
    <div className="flex items-center justify-center h-full text-overlay-0">
      <CircleNotch size={18} className="animate-spin" />
    </div>
  )
}

const TAB_ICON: Record<Tab['type'], typeof TableIcon> = {
  table: TableIcon,
  query: TerminalWindow,
  settings: GearSix,
}

function nextQueryTitle(tabs: Tab[]): string {
  const taken = tabs.map((tab) => Number(/^Query (\d+)$/.exec(tab.title)?.[1] ?? 0))
  return `Query ${Math.max(0, ...taken) + 1}`
}

export function MainPanel() {
  const { selectedTableId, tables, selectTable } = useTableStore()
  const { showQueryHistory, showSavedQueries, setShowQueryHistory, setShowSavedQueries } = useUiStore()
  const { activeConnectionId, connections, setActiveConnection } = useConnectionStore()
  const { tabs: allTabs, activeTabId, addTab, closeTab: closeTabStore, closeOtherTabs, closeTabsToRight, closeTabsToLeft, setActiveTab } = useTabsStore()
  const { setCurrentQuery } = useQueryStore()
  const tabListRef = useRef<HTMLDivElement>(null)

  // Only show tabs belonging to the active connection
  const tabs = allTabs.filter((t) => t.connectionId === activeConnectionId)

  const addNewTab = () => {
    addTab({
      title: nextQueryTitle(tabs),
      type: 'query',
      query: '',
      connectionId: activeConnectionId ?? undefined,
    })
  }

  const addTableTab = (tableId: string) => {
    const table = tables.find((t) => t.id === tableId)
    if (!table) return

    const existingTab = tabs.find((t) => t.type === 'table' && t.tableId === tableId)
    if (existingTab) {
      setActiveTab(existingTab.id)
      return
    }

    addTab({
      title: table.name,
      type: 'table',
      tableId,
      connectionId: activeConnectionId ?? undefined,
    })
  }

  const tabActions = (tab: Tab, index: number): MenuAction[] => [
    { label: 'Close', onSelect: () => closeTabStore(tab.id) },
    { label: 'Close others', onSelect: () => closeOtherTabs(tab.id), disabled: tabs.length <= 1 },
    {
      label: 'Close to the right',
      onSelect: () => closeTabsToRight(tab.id),
      disabled: index >= tabs.length - 1,
      separated: true,
    },
    { label: 'Close to the left', onSelect: () => closeTabsToLeft(tab.id), disabled: index <= 0 },
  ]

  useEffect(() => {
    if (selectedTableId) {
      addTableTab(selectedTableId)
      selectTable(null)
    }
  }, [selectedTableId])

  const { updateTabQuery } = useTabsStore()
  const { updateModelContent } = useMonaco()
  
  const handleQueryChange = useCallback((query: string) => {
    if (activeTabId) {
      updateTabQuery(activeTabId, query)
    }
  }, [activeTabId, updateTabQuery])

  /** Open a saved or recent query in the current query tab, or a new one. */
  const handleOpenQuery = useCallback((query: string) => {
    setShowQueryHistory(false)
    setShowSavedQueries(false)

    const queryTabs = tabs.filter((t) => t.type === 'query')
    const target = queryTabs.find((t) => t.id === activeTabId) ?? queryTabs[0]
    if (!target) {
      addTab({
        title: nextQueryTitle(tabs),
        type: 'query',
        query,
        connectionId: activeConnectionId ?? undefined,
      })
      return
    }

    updateTabQuery(target.id, query)
    updateModelContent(`query-${target.id}`, query)
    setCurrentQuery(query)
    setActiveTab(target.id)
  }, [tabs, activeTabId, activeConnectionId, addTab, setActiveTab, setCurrentQuery, updateTabQuery, updateModelContent, setShowQueryHistory, setShowSavedQueries])

  const handleTabKeyDown = (e: React.KeyboardEvent) => {
    const currentIndex = tabs.findIndex((t) => t.id === activeTabId)
    let nextIndex: number | null = null

    if (e.key === 'ArrowRight') {
      nextIndex = currentIndex < tabs.length - 1 ? currentIndex + 1 : 0
    } else if (e.key === 'ArrowLeft') {
      nextIndex = currentIndex > 0 ? currentIndex - 1 : tabs.length - 1
    } else if (e.key === 'Home') {
      nextIndex = 0
    } else if (e.key === 'End') {
      nextIndex = tabs.length - 1
    }

    if (nextIndex !== null) {
      e.preventDefault()
      setActiveTab(tabs[nextIndex].id)
      const buttons = tabListRef.current?.querySelectorAll<HTMLButtonElement>('[role="tab"]')
      buttons?.[nextIndex]?.focus()
    }
  }

  const activeTab = tabs.find((t) => t.id === activeTabId)

  const activeConnection = connections.find((c) => c.id === activeConnectionId)

  useEffect(() => {
    if (activeConnectionId && !activeConnection) {
      setActiveConnection(null)
    }
  }, [activeConnectionId, activeConnection, setActiveConnection])

  // The stored active tab can belong to another connection. Fall back to this one's last tab.
  const lastTabId = tabs[tabs.length - 1]?.id
  const needsFallbackTab = !activeTab && lastTabId !== undefined
  useEffect(() => {
    if (needsFallbackTab) setActiveTab(lastTabId)
  }, [needsFallbackTab, lastTabId, setActiveTab])

  if (!activeConnectionId || !activeConnection) {
    return <WelcomeScreen />
  }

  return (
    <div className="relative h-full flex flex-col bg-base">
      {/* Tab bar */}
      <div className="flex h-9 shrink-0 items-stretch border-b border-border bg-mantle">
        <div
          ref={tabListRef}
          role="tablist"
          aria-label="Open tabs"
          className="scrollbar-none flex min-w-0 items-stretch overflow-x-auto"
          onKeyDown={handleTabKeyDown}
        >
          {tabs.map((tab, index) => {
            const isActive = activeTabId === tab.id
            const TabIcon = TAB_ICON[tab.type]
            return (
              <ContextMenu key={tab.id} actions={tabActions(tab, index)}>
                <div
                  role="presentation"
                  className={cn(
                    'group relative -mb-px flex shrink-0 items-center border-b border-r border-border',
                    isActive ? 'border-b-base bg-base' : 'hover:bg-surface-0',
                  )}
                >
                  <button
                    type="button"
                    role="tab"
                    id={`tab-${tab.id}`}
                    aria-selected={isActive}
                    aria-controls={`tabpanel-${tab.id}`}
                    tabIndex={isActive ? 0 : -1}
                    title={tab.title}
                    onClick={() => setActiveTab(tab.id)}
                    onAuxClick={(e) => {
                      if (e.button === 1) closeTabStore(tab.id)
                    }}
                    className={cn(
                      'focus-inset flex h-full items-center gap-2 pl-3 pr-8 text-[13px] transition-colors duration-100',
                      isActive ? 'text-text' : 'text-overlay-0 group-hover:text-subtext-0',
                    )}
                  >
                    <TabIcon size={14} className="shrink-0 text-overlay-0" aria-hidden="true" />
                    <span className="max-w-[200px] truncate">{tab.title}</span>
                  </button>
                  <IconButton
                    label={`Close ${tab.title}`}
                    size="sm"
                    tabIndex={isActive ? 0 : -1}
                    onClick={() => closeTabStore(tab.id)}
                    className={cn(
                      'absolute right-1.5 top-1/2 h-5 w-5 -translate-y-1/2',
                      !isActive && 'opacity-0 focus-visible:opacity-100 group-hover:opacity-100',
                    )}
                  >
                    <X size={12} aria-hidden="true" />
                  </IconButton>
                </div>
              </ContextMenu>
            )
          })}
        </div>

        <IconButton label="New query" onClick={addNewTab} className="mx-1 self-center">
          <Plus size={14} aria-hidden="true" />
        </IconButton>
      </div>

      {/* Tab panel content */}
      {tabs.length === 0 ? (
        <EmptyState
          title="No tabs open"
          action={
            <Button variant="outline" onClick={addNewTab}>
              New query
            </Button>
          }
        >
          Pick a table to browse its documents, or write a query.
        </EmptyState>
      ) : activeTab?.type === 'settings' ? (
        <div
          role="tabpanel"
          id={`tabpanel-${activeTab.id}`}
          aria-labelledby={`tab-${activeTab.id}`}
          className="flex-1 overflow-hidden"
        >
          <Suspense fallback={<LazyFallback />}>
            <AgentSettings />
          </Suspense>
        </div>
      ) : activeTab?.type === 'table' && activeTab.tableId ? (
        <div
          role="tabpanel"
          id={`tabpanel-${activeTab.id}`}
          aria-labelledby={`tab-${activeTab.id}`}
          className="flex-1 overflow-hidden"
        >
          <Suspense fallback={<LazyFallback />}>
            <DocumentViewer tableId={activeTab.tableId} />
          </Suspense>
        </div>
      ) : (
        <div
          role="tabpanel"
          id={`tabpanel-${activeTab?.id}`}
          aria-labelledby={`tab-${activeTab?.id}`}
          className="flex-1 min-h-0"
        >
          <Group orientation="vertical" className="h-full">
            <Panel defaultSize={55} minSize={20}>
              <Suspense fallback={<LazyFallback />}>
                <QueryEditor 
                  tabId={activeTabId || 'default'}
                  initialQuery={activeTab?.query || ''}
                  onQueryChange={handleQueryChange}
                />
              </Suspense>
            </Panel>

            <Separator className="relative h-px cursor-row-resize bg-border transition-colors duration-100 before:absolute before:inset-x-0 before:-inset-y-1 before:z-10 before:content-[''] hover:bg-primary" />

            <Panel defaultSize={45} minSize={15}>
              <QueryResults />
            </Panel>
          </Group>
        </div>
      )}

      {/* Side panels for history and saved queries */}
      <SidePanel
        open={showQueryHistory}
        onClose={() => setShowQueryHistory(false)}
        title="Recent queries"
      >
        <QueryHistory onSelectQuery={handleOpenQuery} />
      </SidePanel>
      <SidePanel
        open={showSavedQueries}
        onClose={() => setShowSavedQueries(false)}
        title="Saved queries"
      >
        <SavedQueries onSelectQuery={handleOpenQuery} />
      </SidePanel>
    </div>
  )
}
