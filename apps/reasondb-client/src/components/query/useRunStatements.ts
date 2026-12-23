import { useCallback, useRef } from 'react'
import { createClientFromConnection, type QueryResult } from '@/lib/api'
import { notifyDocumentsChanged } from '@/lib/data-events'
import { describeRqlError } from '@/lib/rql-errors'
import { useConnectionStore } from '@/stores/connectionStore'
import { useQueryStore } from '@/stores/queryStore'
import { describeRqlStatement } from '@reasondb/rql-editor'

function outcomeOf(result: QueryResult): string | undefined {
  if (result.rowsAffected !== undefined) {
    return `${result.rowsAffected.toLocaleString()} ${result.kind === 'delete' ? 'deleted' : 'updated'}`
  }
  if (result.plan) return 'Plan'
  if (result.abstention) return 'No answer'
  return undefined
}

/** Runs statements in order against the active connection and stops at the first error. */
export function useRunStatements(): (statements: string[]) => Promise<void> {
  const connection = useConnectionStore((state) =>
    state.connections.find((candidate) => candidate.id === state.activeConnectionId),
  )
  const isRunning = useRef(false)

  return useCallback(
    async (statements: string[]) => {
      if (statements.length === 0 || isRunning.current || !connection) return
      const { setIsExecuting, setResults, setError, setReasonProgress, addToHistory } = useQueryStore.getState()
      const client = createClientFromConnection(connection)
      const results: QueryResult[] = []

      isRunning.current = true
      setResults([])
      setIsExecuting(true)
      try {
        for (const query of statements) {
          const startedAt = Date.now()
          const entry = { query, connectionId: connection.id, executedAt: new Date(startedAt).toISOString() }
          try {
            setReasonProgress(null)
            const result = describeRqlStatement(query).hasReason
              ? await client.executeQueryStream(query, setReasonProgress)
              : await client.executeQuery(query)
            results.push(result)
            addToHistory({
              ...entry,
              executionTime: result.executionTime,
              rowCount: result.rowCount,
              outcome: outcomeOf(result),
            })
            if (result.rowsAffected && result.table) notifyDocumentsChanged(result.table)
          } catch (reason) {
            const error = describeRqlError(reason instanceof Error ? reason.message : 'The query failed')
            addToHistory({ ...entry, executionTime: Date.now() - startedAt, rowCount: 0, error })
            setError(error, results)
            return
          }
        }
        setResults(results)
      } finally {
        isRunning.current = false
        setIsExecuting(false)
        setReasonProgress(null)
      }
    },
    [connection],
  )
}
