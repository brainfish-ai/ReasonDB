import { Sidebar as SidebarIcon, Sun, Moon, Monitor } from '@phosphor-icons/react'
import { useUiStore, type Theme } from '@/stores/uiStore'
import type { Connection } from '@/stores/connectionStore'
import { IconButton } from '@/components/ui/IconButton'
import logoUrl from '@/assets/logo.svg'

interface TitleBarProps {
  connection?: Connection
}

const THEME_CYCLE: Theme[] = ['dark', 'light', 'system']
const THEME_META: Record<Theme, { Icon: typeof Moon; label: string }> = {
  dark: { Icon: Moon, label: 'dark' },
  light: { Icon: Sun, label: 'light' },
  system: { Icon: Monitor, label: 'match system' },
}

export function TitleBar({ connection }: TitleBarProps) {
  const { theme, setTheme, toggleSidebar, sidebarOpen } = useUiStore()

  const nextTheme = THEME_CYCLE[(THEME_CYCLE.indexOf(theme) + 1) % THEME_CYCLE.length]
  const { Icon: ThemeIcon, label: themeLabel } = THEME_META[theme]

  return (
    <header className="flex h-10 shrink-0 select-none items-center border-b border-border bg-mantle px-2">
      <div className="flex min-w-0 items-center gap-2">
        <IconButton
          label={sidebarOpen ? 'Hide sidebar' : 'Show sidebar'}
          aria-expanded={sidebarOpen}
          onClick={toggleSidebar}
        >
          <SidebarIcon size={16} aria-hidden="true" />
        </IconButton>
        <img src={logoUrl} alt="" className="h-5 w-5" />
        <span className="text-[13px] font-semibold text-text">ReasonDB</span>
        {connection && (
          <>
            <span className="text-surface-2" aria-hidden="true">/</span>
            <span className="truncate text-[13px] text-subtext-0">{connection.name}</span>
          </>
        )}
      </div>

      <IconButton
        label={`Theme: ${themeLabel}. Switch to ${THEME_META[nextTheme].label}.`}
        onClick={() => setTheme(nextTheme)}
        className="ml-auto"
      >
        <ThemeIcon size={16} aria-hidden="true" />
      </IconButton>
    </header>
  )
}
