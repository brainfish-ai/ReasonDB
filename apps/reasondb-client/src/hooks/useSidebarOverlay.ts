import { useEffect } from 'react'
import { useConnectionStore } from '@/stores/connectionStore'
import { useTabsStore } from '@/stores/tabsStore'
import { useUiStore } from '@/stores/uiStore'
import { NARROW_SCREEN, useMediaQuery } from './useMediaQuery'

/** On narrow screens, gets the sidebar out of the way as soon as something was picked from it. */
export function useSidebarOverlay() {
  const isNarrow = useMediaQuery(NARROW_SCREEN)
  const activeTabId = useTabsStore((state) => state.activeTabId)
  const activeConnectionId = useConnectionStore((state) => state.activeConnectionId)
  const hasPanel = useUiStore((state) => state.showQueryHistory || state.showSavedQueries || state.showConnectionForm)

  useEffect(() => {
    if (isNarrow && useUiStore.getState().sidebarOpen) useUiStore.getState().toggleSidebar()
  }, [isNarrow, activeTabId, activeConnectionId, hasPanel])
}
