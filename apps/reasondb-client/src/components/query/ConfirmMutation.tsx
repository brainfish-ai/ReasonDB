import { useEffect, useState } from 'react'
import { describeRqlStatement } from '@reasondb/rql-editor'
import { ConfirmDialog } from '@/components/ui/ConfirmDialog'
import { createClientFromConnection } from '@/lib/api'
import { plural } from '@/lib/format'
import { needsConfirmation, toCountQuery } from '@/lib/mutations'
import { RqlText } from './RqlText'
import type { Connection } from '@/stores/connectionStore'

interface ConfirmMutationProps {
  statements: string[]
  connection: Connection
  onClose: () => void
  onConfirm: () => void
}

export function ConfirmMutation({ statements, connection, onClose, onConfirm }: ConfirmMutationProps) {
  const risky = statements.filter(needsConfirmation)
  const [first] = risky
  const { kind, table, hasWhere } = describeRqlStatement(first)
  const [count, setCount] = useState<number | null>(null)
  const isDelete = kind === 'delete'

  useEffect(() => {
    const query = toCountQuery(first)
    if (!query || risky.length > 1) return
    let cancelled = false
    createClientFromConnection(connection)
      .executeQuery(query)
      .then((result) => {
        const value = Object.values(result.rows[0] ?? {})[0]
        if (!cancelled && typeof value === 'number') setCount(value)
      })
      .catch(() => {
        // The count is a courtesy. A statement that is wrong reports its own error when it runs.
      })
    return () => {
      cancelled = true
    }
  }, [first, risky.length, connection])

  if (risky.length > 1) {
    return (
      <ConfirmDialog
        open
        onClose={onClose}
        title={`Run ${risky.length} statements that change data?`}
        confirmLabel={`Run ${plural(statements.length, 'statement')}`}
        onConfirm={onConfirm}
      >
        <StatementText text={risky.join('\n')} />
        <p>They run in order. This cannot be undone.</p>
      </ConfirmDialog>
    )
  }

  const verb = isDelete ? 'Delete' : 'Update'
  return (
    <ConfirmDialog
      open
      onClose={onClose}
      title={hasWhere ? `${verb} matching documents from ${table}?` : `${verb} every document in ${table}?`}
      confirmLabel={count === null ? `${verb} documents` : `${verb} ${plural(count, 'document')}`}
      onConfirm={onConfirm}
    >
      <StatementText text={first} />
      <p>
        {!hasWhere && 'This statement has no WHERE. '}
        {count === 0 ? 'No documents match right now.' : 'This cannot be undone.'}
      </p>
    </ConfirmDialog>
  )
}

function StatementText({ text }: { text: string }) {
  return (
    <pre className="mb-2 max-h-32 overflow-auto whitespace-pre-wrap break-words rounded bg-surface-0 px-2.5 py-2 font-mono text-xs leading-5 text-text">
      <RqlText query={text} />
    </pre>
  )
}
