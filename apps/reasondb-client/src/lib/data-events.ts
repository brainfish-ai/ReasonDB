import { useTableStore } from '@/stores/tableStore'

const TABLES_CHANGED = 'reasondb:tables-changed'
const DOCUMENTS_CHANGED = 'reasondb:documents-changed'

/** Reloads the table list, and the open table if its documents changed. Takes the table's id or name. */
export function notifyDocumentsChanged(table: string): void {
  const id = useTableStore.getState().tables.find((entry) => entry.id === table || entry.name === table)?.id ?? table
  window.dispatchEvent(new CustomEvent(DOCUMENTS_CHANGED, { detail: id }))
  window.dispatchEvent(new CustomEvent(TABLES_CHANGED))
}

export function onTablesChanged(listener: () => void): () => void {
  window.addEventListener(TABLES_CHANGED, listener)
  return () => window.removeEventListener(TABLES_CHANGED, listener)
}

export function onDocumentsChanged(tableId: string, listener: () => void): () => void {
  const handle = (event: Event) => {
    if ((event as CustomEvent<string>).detail === tableId) listener()
  }
  window.addEventListener(DOCUMENTS_CHANGED, handle)
  return () => window.removeEventListener(DOCUMENTS_CHANGED, handle)
}
