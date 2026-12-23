import type * as Monaco from 'monaco-editor'
import type { MonacoApi } from './monaco'
import { RQL_LANGUAGE_ID, rqlLanguageConfig, rqlTokensProvider } from '@reasondb/rql-editor'
import { createClientFromConnection } from '@/lib/api'
import { completeRql, type CompletionItem, type CompletionSource } from '@/lib/rql-completion'
import { useConnectionStore } from '@/stores/connectionStore'
import { useTableStore } from '@/stores/tableStore'

export { RQL_LANGUAGE_ID }

/** Tables come from the sidebar. Fields and values are read when a query needs them and cached by the client. */
function completionSource(): CompletionSource {
  const { activeConnectionId, connections } = useConnectionStore.getState()
  const connection = connections.find((entry) => entry.id === activeConnectionId)
  const client = connection ? createClientFromConnection(connection) : null
  return {
    tables: useTableStore.getState().tables,
    getFields: async (table) => {
      const schema = await client?.getTableMetadataSchema(table.id)
      return (schema?.fields ?? []).map((field) => ({ name: `metadata.${field.path}`, type: field.field_type }))
    },
    getValues: async (table, column) => {
      const response = await client?.getColumnValues(table.id, column)
      return (response?.values ?? []).map((entry) => entry.value)
    },
  }
}

export function toMonacoCompletion(
  monaco: MonacoApi,
  item: CompletionItem,
  range: Monaco.IRange,
  index: number,
): Monaco.languages.CompletionItem {
  const { CompletionItemKind: Kind, CompletionItemInsertTextRule: Rule } = monaco.languages
  const kinds: Record<CompletionItem['kind'], Monaco.languages.CompletionItemKind> = {
    keyword: Kind.Keyword,
    table: Kind.Struct,
    field: Kind.Field,
    function: Kind.Function,
    operator: Kind.Operator,
    value: Kind.Value,
    snippet: Kind.Snippet,
  }
  return {
    label: item.detail ? { label: item.label, description: item.detail } : item.label,
    kind: kinds[item.kind],
    insertText: item.insertText,
    insertTextRules: item.isSnippet ? Rule.InsertAsSnippet : undefined,
    filterText: item.label,
    sortText: index.toString().padStart(4, '0'),
    range,
    command: item.continues ? { id: 'editor.action.triggerSuggest', title: 'Suggest' } : undefined,
  }
}

let isRegistered = false

export function registerRqlLanguage(monaco: MonacoApi) {
  if (isRegistered) return
  isRegistered = true

  monaco.languages.register({ id: RQL_LANGUAGE_ID })
  monaco.languages.setLanguageConfiguration(RQL_LANGUAGE_ID, rqlLanguageConfig)
  monaco.languages.setMonarchTokensProvider(RQL_LANGUAGE_ID, rqlTokensProvider as Monaco.languages.IMonarchLanguage)

  monaco.languages.registerCompletionItemProvider(RQL_LANGUAGE_ID, {
    triggerCharacters: [' ', '.', ',', '(', "'", '"'],
    provideCompletionItems: async (model, position) => {
      const result = await completeRql(model.getValue(), model.getOffsetAt(position), completionSource())
      const start = model.getPositionAt(result.start)
      const end = model.getPositionAt(result.end)
      // Monaco only accepts ranges on the cursor's line.
      if (start.lineNumber !== end.lineNumber) return { suggestions: [] }
      const range = monaco.Range.fromPositions(start, end)
      return { suggestions: result.items.map((item, i) => toMonacoCompletion(monaco, item, range, i)) }
    },
  })
}
