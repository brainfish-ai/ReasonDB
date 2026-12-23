import { useEffect, useState } from 'react'
import { CircleNotch } from '@phosphor-icons/react'
import { TraceViewer } from '@/components/shared/TraceViewer'
import { Button } from '@/components/ui/Button'
import { Notice } from '@/components/ui/Notice'
import { createClientFromConnection, type QueryTrace } from '@/lib/api'
import { useConnectionStore } from '@/stores/connectionStore'

/** The table comes from the statement, so a trace loads even when the query returned no rows. */
export function TracePanel({ table, traceId }: { table: string; traceId: string }) {
  const connection = useConnectionStore((state) =>
    state.connections.find((candidate) => candidate.id === state.activeConnectionId),
  )
  const [state, setState] = useState<{ trace?: QueryTrace; error?: string }>({})
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    if (!connection) return
    let cancelled = false
    createClientFromConnection(connection)
      .getTrace(table, traceId)
      .then((trace) => !cancelled && setState({ trace }))
      .catch((error) => {
        if (!cancelled) setState({ error: error instanceof Error ? error.message : 'Unknown error' })
      })
    return () => {
      cancelled = true
    }
  }, [connection, table, traceId, attempt])

  if (state.error) {
    return (
      <div className="p-3">
        <Notice kind="error" title="Could not load the trace" className="max-w-2xl">
          <p className="break-words">{state.error}</p>
          <Button
            size="sm"
            variant="outline"
            onClick={() => {
              setState({})
              setAttempt(attempt + 1)
            }}
            className="mb-1 mt-3"
          >
            Try again
          </Button>
        </Notice>
      </div>
    )
  }
  if (!state.trace) {
    return (
      <div className="flex h-full items-center justify-center text-overlay-0">
        <CircleNotch size={18} className="animate-spin" aria-label="Loading trace" />
      </div>
    )
  }
  return <TraceViewer trace={state.trace} />
}
