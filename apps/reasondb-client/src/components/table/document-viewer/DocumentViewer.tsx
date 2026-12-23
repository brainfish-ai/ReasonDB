import { useState, useMemo, useCallback } from 'react'
import {
  useReactTable,
  getCoreRowModel,
  getSortedRowModel,
  getPaginationRowModel,
  type SortingState,
} from '@tanstack/react-table'
import { Panel, Group, Separator } from 'react-resizable-panels'
import { FilterBuilder } from '@/components/search'
import { JsonDetailSidebar } from '../JsonDetailSidebar'
import { AddDocumentDialog } from '../AddDocumentDialog'
import { EditDocumentDialog } from '../EditDocumentDialog'
import type { Document } from '@/stores/tableStore'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
  DialogFooter,
} from '@/components/ui/Dialog'
import { Button } from '@/components/ui/Button'
import type { MenuAction } from '@/components/ui/Menu'
import { Notice } from '@/components/ui/Notice'
import { useFilterStore } from '@/stores/filterStore'
import { useTableStore } from '@/stores/tableStore'
import { createClientFromConnection } from '@/lib/api'
import { downloadCsv } from '@/lib/csv'

import { useDocuments, useColumnDetection, useDocumentFilter } from './hooks'

import {
  Toolbar,
  TableView,
  JsonView,
  Footer,
  LoadingState,
  EmptyState,
  ErrorState,
  NoMatchesState,
  NoTableState,
  RecordSidebar,
} from './components'

import { createColumns } from './columns'

import type { ViewMode, SelectedCellData, DocumentViewerProps } from './types'

const EXPORT_COLUMNS = ['id', 'title', 'total_nodes', 'tags', 'metadata', 'created_at']

export function DocumentViewer({ tableId }: DocumentViewerProps) {
  const [viewMode, setViewMode] = useState<ViewMode>('table')
  const [sorting, setSorting] = useState<SortingState>([])
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const [selectedCell, setSelectedCell] = useState<SelectedCellData | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<Document | null>(null)
  const [isDeleting, setIsDeleting] = useState(false)
  const [deleteError, setDeleteError] = useState<string | null>(null)
  const [showAddDocument, setShowAddDocument] = useState(false)
  const [editTarget, setEditTarget] = useState<Document | null>(null)

  const {
    documents,
    selectedDocumentId,
    isLoadingDocuments,
    totalDocuments,
    pageSize,
    documentsError,
    selectDocument,
    fetchDocuments,
    activeConnection,
  } = useDocuments(tableId)

  const detectedColumns = useColumnDetection(documents)
  const { filteredDocuments, isFiltered } = useDocumentFilter(documents)

  const selectedDocument = useMemo(
    () => filteredDocuments.find((d) => d.id === selectedDocumentId) ?? null,
    [filteredDocuments, selectedDocumentId]
  )

  // Close the record sidebar by deselecting the document
  const handleCloseRecordSidebar = useCallback(() => {
    selectDocument(null)
  }, [selectDocument])

  // Row click: toggle selection (click again to deselect)
  const handleRowClick = useCallback(
    (id: string) => {
      selectDocument(selectedDocumentId === id ? null : id)
    },
    [selectDocument, selectedDocumentId]
  )

  const columns = useMemo(() => createColumns({ onSelectCell: setSelectedCell }), [])

  const table = useReactTable({
    data: filteredDocuments,
    columns,
    state: { sorting },
    onSortingChange: setSorting,
    getCoreRowModel: getCoreRowModel(),
    getSortedRowModel: getSortedRowModel(),
    getPaginationRowModel: getPaginationRowModel(),
    initialState: { pagination: { pageSize } },
  })

  const valueFetcher = useCallback(
    async (column: string): Promise<string[]> => {
      if (!activeConnection || !tableId) return []
      try {
        const client = createClientFromConnection(activeConnection)
        const response = await client.getColumnValues(tableId, column)
        return response.values.map((v) => v.value)
      } catch {
        return []
      }
    },
    [activeConnection, tableId]
  )

  const handleCopyDocument = useCallback(async (doc: Document) => {
    await navigator.clipboard.writeText(JSON.stringify(doc.data, null, 2))
    setCopiedId(doc.id)
    setTimeout(() => setCopiedId(null), 2000)
  }, [])

  const clearFilter = useFilterStore((state) => state.clearFilter)
  const tableName = useTableStore((state) => state.tables.find((t) => t.id === tableId)?.name)

  const handleExport = () => {
    downloadCsv(tableName ?? 'documents', EXPORT_COLUMNS, filteredDocuments.map((doc) => doc.data))
  }

  const closeDeleteDialog = () => {
    setDeleteTarget(null)
    setDeleteError(null)
  }

  const confirmDelete = useCallback(async () => {
    if (!deleteTarget || !activeConnection) return
    setIsDeleting(true)
    setDeleteError(null)
    try {
      const client = createClientFromConnection(activeConnection)
      await client.deleteDocument(deleteTarget.id)
      setDeleteTarget(null)
      fetchDocuments(true)
    } catch (error) {
      setDeleteError(error instanceof Error ? error.message : 'Could not delete the document')
    } finally {
      setIsDeleting(false)
    }
  }, [deleteTarget, activeConnection, fetchDocuments])

  const getDocumentActions = (doc: Document): MenuAction[] => [
    { label: 'Copy as JSON', onSelect: () => void handleCopyDocument(doc) },
    { label: 'Edit', onSelect: () => setEditTarget(doc) },
    { label: 'Delete', onSelect: () => setDeleteTarget(doc), destructive: true, separated: true },
  ]

  if (!tableId) {
    return <NoTableState />
  }

  const showRecordSidebar = selectedDocument !== null && activeConnection !== undefined

  return (
    <div className="flex h-full bg-base">
      <Group orientation="horizontal" className="flex-1">
        <Panel defaultSize={showRecordSidebar ? 55 : 100} minSize={30}>
          <div className="flex flex-col h-full min-w-0">
            <Toolbar
              columns={detectedColumns}
              valueFetcher={valueFetcher}
              viewMode={viewMode}
              isLoading={isLoadingDocuments}
              onViewModeChange={setViewMode}
              onRefresh={() => fetchDocuments(true)}
              onExport={handleExport}
              exportDisabled={filteredDocuments.length === 0}
              onAddDocument={() => setShowAddDocument(true)}
            />

            <FilterBuilder columns={detectedColumns} />

            {documentsError && (
              <ErrorState message={documentsError} onRetry={() => fetchDocuments(true)} />
            )}

            <div className="flex-1 min-h-0 overflow-auto">
              {isLoadingDocuments && documents.length === 0 ? (
                <LoadingState />
              ) : documents.length === 0 ? (
                !documentsError && <EmptyState onAddDocument={() => setShowAddDocument(true)} />
              ) : filteredDocuments.length === 0 ? (
                <NoMatchesState onClear={clearFilter} />
              ) : viewMode === 'table' ? (
                <TableView
                  table={table}
                  selectedDocumentId={selectedDocumentId}
                  copiedId={copiedId}
                  onSelectDocument={handleRowClick}
                  getActions={getDocumentActions}
                />
              ) : (
                <JsonView
                  documents={filteredDocuments}
                  selectedDocumentId={selectedDocumentId}
                  onSelectDocument={handleRowClick}
                />
              )}
            </div>

            {viewMode === 'table' && documents.length > 0 && (
              <Footer
                table={table}
                totalDocuments={totalDocuments}
                filteredCount={filteredDocuments.length}
                isFiltered={isFiltered}
              />
            )}
          </div>
        </Panel>

        {showRecordSidebar && (
          <>
            <Separator className="relative w-px cursor-col-resize bg-border transition-colors duration-100 before:absolute before:-inset-x-1 before:inset-y-0 before:z-10 before:content-[''] hover:bg-primary" />
            <Panel defaultSize={45} minSize={25}>
              <RecordSidebar
                document={selectedDocument}
                connection={activeConnection}
                onClose={handleCloseRecordSidebar}
              />
            </Panel>
          </>
        )}
      </Group>

      <JsonDetailSidebar
        isOpen={selectedCell !== null}
        onClose={() => setSelectedCell(null)}
        title={selectedCell?.title ?? ''}
        path={selectedCell?.path}
        data={selectedCell?.data}
        isLoading={selectedCell?.isLoading}
      />

      <AddDocumentDialog
        open={showAddDocument}
        onOpenChange={setShowAddDocument}
        tableId={tableId}
      />

      <EditDocumentDialog
        open={editTarget !== null}
        onOpenChange={(open) => { if (!open) setEditTarget(null) }}
        document={editTarget}
      />

      <Dialog open={deleteTarget !== null} onOpenChange={(open) => { if (!open) closeDeleteDialog() }}>
        <DialogContent className="max-w-sm">
          <DialogHeader>
            <DialogTitle>Delete document?</DialogTitle>
            <DialogDescription>
              <span className="font-medium text-text">{String(deleteTarget?.data.title || deleteTarget?.id)}</span> will
              be removed. It cannot be undone.
            </DialogDescription>
          </DialogHeader>
          {deleteError && <Notice kind="error" title={deleteError} />}
          <DialogFooter>
            <Button variant="outline" onClick={closeDeleteDialog} disabled={isDeleting}>
              Cancel
            </Button>
            <Button variant="destructive" onClick={confirmDelete} loading={isDeleting}>
              Delete document
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
