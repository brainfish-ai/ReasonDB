import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type * as Monaco from 'monaco-editor'
import { useHotkeys } from 'react-hotkeys-hook'
import { CircleNotch, Warning, X } from '@phosphor-icons/react'
import { splitRqlStatements, statementAt } from '@reasondb/rql-editor'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { createClientFromConnection } from '@/lib/api'
import { needsConfirmation } from '@/lib/mutations'
import { RUN_SHORTCUT } from '@/lib/platform'
import { describeRqlError, locateRqlError } from '@/lib/rql-errors'
import { useMonacoEditor } from '@/providers/useMonacoHooks'
import { useConnectionStore } from '@/stores/connectionStore'
import { useQueryStore } from '@/stores/queryStore'
import { useUiStore } from '@/stores/uiStore'
import { ConfirmMutation } from './ConfirmMutation'
import { SaveQueryDialog } from './SaveQueryDialog'
import { useRunStatements } from './useRunStatements'

const VALIDATION_DELAY_MS = 500
const MARKER_OWNER = 'rql-validation'

interface QueryEditorProps {
  tabId: string
  initialQuery?: string
  onQueryChange?: (query: string) => void
}

/** The statements covered by the selection, or the one at the cursor. */
function selectedStatements(editor: Monaco.editor.ICodeEditor): string[] {
  const model = editor.getModel()
  const selection = editor.getSelection()
  if (!model || !selection) return []
  const statements = splitRqlStatements(model.getValue())
  if (!selection.isEmpty()) {
    const start = model.getOffsetAt(selection.getStartPosition())
    const end = model.getOffsetAt(selection.getEndPosition())
    const covered = statements.filter((statement) => statement.start < end && statement.end > start)
    if (covered.length > 0) return covered.map((statement) => statement.text)
  }
  const statement = statementAt(statements, model.getOffsetAt(selection.getPosition()))
  return statement ? [statement.text] : []
}

function toRange(model: Monaco.editor.ITextModel, start: number, end: number): Monaco.IRange {
  const from = model.getPositionAt(start)
  const to = model.getPositionAt(end)
  return {
    startLineNumber: from.lineNumber,
    startColumn: from.column,
    endLineNumber: to.lineNumber,
    endColumn: to.column,
  }
}

export default function QueryEditor({ tabId, initialQuery = '', onQueryChange }: QueryEditorProps) {
  const { currentQuery: query, setCurrentQuery, isExecuting } = useQueryStore()
  const activeConnection = useConnectionStore((state) =>
    state.connections.find((connection) => connection.id === state.activeConnectionId),
  )
  const setShowQueryHistory = useUiStore((state) => state.setShowQueryHistory)
  const runStatements = useRunStatements()

  const [warningDismissedIn, setWarningDismissedIn] = useState<string | null>(null)
  const [showSaveDialog, setShowSaveDialog] = useState(false)
  const [awaitingConfirmation, setAwaitingConfirmation] = useState<string[] | null>(null)

  const handleContentChange = useCallback(
    (value: string) => {
      setCurrentQuery(value)
      onQueryChange?.(value)
    },
    [setCurrentQuery, onQueryChange],
  )

  // The store holds one query. Point it at this tab's text so Save never acts on the previous tab.
  useLayoutEffect(() => {
    setCurrentQuery(initialQuery)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [tabId])

  const { containerRef, editor, monaco, isReady } = useMonacoEditor({
    modelId: `query-${tabId}`,
    initialContent: initialQuery,
    language: 'rql',
    onContentChange: handleContentChange,
  })

  const runsTogether = useMemo(() => splitRqlStatements(query).some((statement) => statement.runsTogether), [query])

  const handleRun = () => {
    if (!editor || isExecuting) return
    const statements = selectedStatements(editor)
    if (statements.some(needsConfirmation)) setAwaitingConfirmation(statements)
    else void runStatements(statements)
  }

  const handleRunRef = useRef(handleRun)
  useEffect(() => {
    handleRunRef.current = handleRun
  })

  useEffect(() => {
    if (!editor || !monaco) return
    const action = editor.addAction({
      id: 'execute-query',
      label: 'Run Statement at Cursor',
      keybindings: [monaco.KeyMod.CtrlCmd | monaco.KeyCode.Enter],
      run: () => handleRunRef.current(),
    })
    return () => action.dispose()
  }, [editor, monaco])

  useHotkeys('mod+enter', () => handleRunRef.current(), { preventDefault: true })

  // Marks the statement that Run would send.
  useEffect(() => {
    if (!editor) return
    // The older deltaDecorations can re-enter its own view event and throw.
    const decorations = editor.createDecorationsCollection([])
    const update = () => {
      const model = editor.getModel()
      const position = editor.getPosition()
      const statement =
        model && position && statementAt(splitRqlStatements(model.getValue()), model.getOffsetAt(position))
      decorations.set(
        model && statement
          ? [
              {
                range: toRange(model, statement.start, statement.end),
                options: { isWholeLine: true, className: 'active-statement-highlight' },
              },
            ]
          : [],
      )
    }
    update()
    const subscriptions = [editor.onDidChangeCursorPosition(update), editor.onDidChangeModel(update)]
    return () => {
      for (const subscription of subscriptions) subscription.dispose()
      decorations.clear()
    }
  }, [editor])

  // The server's own parser checks the text, so the editor can never disagree with it.
  useEffect(() => {
    const model = editor?.getModel()
    if (!activeConnection || !model || !monaco) return
    let cancelled = false

    const statements = splitRqlStatements(model.getValue())
    if (statements.length === 0) {
      monaco.editor.setModelMarkers(model, MARKER_OWNER, [])
      return
    }

    const timer = setTimeout(async () => {
      try {
        const results = await createClientFromConnection(activeConnection).validateQueries(
          statements.map((statement) => statement.text),
        )
        if (cancelled || model.isDisposed()) return
        monaco.editor.setModelMarkers(
          model,
          MARKER_OWNER,
          results.flatMap((result) => {
            const statement = statements[result.index]
            if (result.valid || !statement) return []
            const message = result.error ?? 'Invalid query'
            const { start, end } = locateRqlError(statement.text, message)
            return {
              severity: monaco.MarkerSeverity.Error,
              message: describeRqlError(message),
              ...toRange(model, statement.start + start, statement.start + end),
            }
          }),
        )
      } catch {
        // Offline or rate limited. The markers stay as they were, and Run reports the real error.
      }
    }, VALIDATION_DELAY_MS)

    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [query, tabId, activeConnection, editor, monaco])

  return (
    <div className="flex h-full flex-col bg-base">
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border px-3">
        <Button
          size="sm"
          onClick={handleRun}
          disabled={!activeConnection || !query.trim()}
          loading={isExecuting}
          title="Run the statement at the cursor, or every selected statement"
          className="mr-1"
        >
          Run <kbd className="font-sans text-[11px] font-normal">{RUN_SHORTCUT}</kbd>
        </Button>
        <Button size="sm" variant="ghost" disabled={!query.trim()} onClick={() => setShowSaveDialog(true)}>
          Save
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setShowQueryHistory(true)}>
          History
        </Button>
      </div>

      {runsTogether && warningDismissedIn !== tabId && (
        <div className="flex shrink-0 items-center gap-2 border-b border-border py-1 pl-4 pr-3 text-xs leading-5 text-subtext-0" role="status">
          <Warning size={14} className="shrink-0 text-decision" aria-hidden="true" />
          <span className="flex-1">
            Two statements share a line. Put <code className="font-mono text-text">;</code> between them, or start each on
            its own line.
          </span>
          <IconButton size="sm" label="Dismiss" onClick={() => setWarningDismissedIn(tabId)}>
            <X size={12} aria-hidden="true" />
          </IconButton>
        </div>
      )}

      <div ref={containerRef} className="min-h-0 flex-1">
        {!isReady && (
          <div className="flex h-full items-center justify-center text-overlay-0">
            <CircleNotch size={18} className="animate-spin" aria-label="Loading editor" />
          </div>
        )}
      </div>

      <SaveQueryDialog open={showSaveDialog} onOpenChange={setShowSaveDialog} />
      {awaitingConfirmation && activeConnection && (
        <ConfirmMutation
          statements={awaitingConfirmation}
          connection={activeConnection}
          onClose={() => setAwaitingConfirmation(null)}
          onConfirm={() => void runStatements(awaitingConfirmation)}
        />
      )}
    </div>
  )
}
