import { useCallback, useEffect, useRef } from 'react'
import { useTableStore, type Document } from '@/stores/tableStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { createClientFromConnection, type TableDocumentSummary } from '@/lib/api'
import { onDocumentsChanged } from '@/lib/data-events'

/**
 * Convert API response to document store format
 */
function apiDocumentToStoreDocument(apiDoc: TableDocumentSummary): Document {
  return {
    id: apiDoc.id,
    data: {
      id: apiDoc.id,
      title: apiDoc.title,
      total_nodes: apiDoc.total_nodes,
      tags: apiDoc.tags,
      metadata: apiDoc.metadata || {},
      created_at: apiDoc.created_at,
    },
    metadata: {
      createdAt: apiDoc.created_at,
      updatedAt: apiDoc.created_at,
      version: 1,
    },
  }
}

/** Newest first. The server lists documents in no fixed order, so without this every refresh would shuffle them. */
function compareDocuments(a: TableDocumentSummary, b: TableDocumentSummary): number {
  return b.created_at.localeCompare(a.created_at) || a.title.localeCompare(b.title)
}

/**
 * Hook for fetching and managing documents
 */
export function useDocuments(tableId: string) {
  const { activeConnectionId, connections } = useConnectionStore()
  const {
    documents,
    selectedDocumentId,
    isLoadingDocuments,
    totalDocuments,
    pageSize,
    documentsError,
    setDocuments,
    selectDocument,
    setLoadingDocuments,
    setDocumentsError,
  } = useTableStore()

  const activeConnection = connections.find(c => c.id === activeConnectionId)

  const latestRequest = useRef(0)

  const fetchDocuments = useCallback(async (forceRefresh: boolean = false) => {
    if (!activeConnection || !tableId) return

    const request = ++latestRequest.current
    setLoadingDocuments(true)
    setDocumentsError(null)
    // A refresh keeps the current rows on screen until the new ones arrive.
    if (!forceRefresh) setDocuments([], 0)

    try {
      const client = createClientFromConnection(activeConnection)

      const response = await client.getTableDocuments(tableId, forceRefresh)
      if (request !== latestRequest.current) return
      const storeDocs = [...response.documents].sort(compareDocuments).map(apiDocumentToStoreDocument)
      setDocuments(storeDocs, response.total)

      // Sync sidebar document_count without subscribing to `tables` (avoids
      // infinite loop: updateTable → tables ref changes → useCallback rebuilds
      // → useEffect re-fires → fetchDocuments again).
      useTableStore.getState().updateTable(tableId, { document_count: response.total })
    } catch (error) {
      if (request !== latestRequest.current) return
      console.error('Failed to fetch documents:', error)
      setDocumentsError(error instanceof Error ? error.message : 'Failed to fetch documents')
      setDocuments([], 0)
    } finally {
      if (request === latestRequest.current) setLoadingDocuments(false)
    }
  }, [activeConnection, tableId, setLoadingDocuments, setDocuments, setDocumentsError])

  // Load documents when table is selected
  useEffect(() => {
    if (tableId && activeConnection) {
      fetchDocuments()
    }
  }, [tableId, activeConnection, fetchDocuments])

  // Ingestion and queries change documents from outside this view.
  useEffect(() => onDocumentsChanged(tableId, () => fetchDocuments(true)), [tableId, fetchDocuments])

  return {
    documents,
    selectedDocumentId,
    isLoadingDocuments,
    totalDocuments,
    pageSize,
    documentsError,
    selectDocument,
    fetchDocuments,
    activeConnection,
  }
}
