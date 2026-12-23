import { useEffect, useState } from 'react'
import { IngestionStatus } from '@/components/ingestion/IngestionStatus'
import { TextLink } from '@/components/ui/TextLink'
import type { Connection } from '@/stores/connectionStore'
import { useTableStore } from '@/stores/tableStore'
import { createClientFromConnection } from '@/lib/api'
import { DOCS, GITHUB_URL } from '@/lib/links'
import { formatServerUrl } from '@/lib/runtime'

interface StatusBarProps {
  connection?: Connection
}

function plural(count: number, noun: string) {
  return `${count.toLocaleString()} ${count === 1 ? noun : `${noun}s`}`
}

export function StatusBar({ connection }: StatusBarProps) {
  const tables = useTableStore((state) => state.tables)
  const version = useServerVersion(connection)

  if (!connection) {
    return (
      <Bar>
        <span>Source-available under ReasonDB License v1.0</span>
        <span className="ml-auto flex items-center gap-4">
          <IngestionStatus />
          <TextLink href={DOCS.home} quiet>Docs</TextLink>
          <TextLink href={GITHUB_URL} quiet>GitHub</TextLink>
        </span>
      </Bar>
    )
  }

  const documentCount = tables.reduce((sum, table) => sum + (table.document_count ?? 0), 0)

  return (
    <Bar>
      <span className="truncate font-mono" role="status">
        <span className="sr-only">Connected to </span>
        {formatServerUrl(connection)}
      </span>
      <span className="ml-auto flex shrink-0 items-center gap-4 tabular-nums">
        <IngestionStatus />
        {tables.length > 0 && (
          <>
            <span>{plural(tables.length, 'table')}</span>
            <span>{plural(documentCount, 'document')}</span>
          </>
        )}
        {version && <span>v{version}</span>}
      </span>
    </Bar>
  )
}

function Bar({ children }: { children: React.ReactNode }) {
  return (
    <footer className="flex h-6 shrink-0 items-center gap-4 border-t border-border bg-mantle px-4 text-[11px] text-overlay-0">
      {children}
    </footer>
  )
}

function useServerVersion(connection?: Connection): string | null {
  const [result, setResult] = useState<{ id: string; version: string } | null>(null)
  const connectionId = connection?.id

  useEffect(() => {
    if (!connection) return
    let cancelled = false
    createClientFromConnection(connection)
      .health()
      .then((health) => {
        if (!cancelled && health.version) setResult({ id: connection.id, version: health.version })
      })
      .catch(() => {
        // The version is informational. Connection failures surface elsewhere.
      })
    return () => {
      cancelled = true
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [connectionId])

  return result && result.id === connectionId ? result.version : null
}
