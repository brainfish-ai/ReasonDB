import { useState, useEffect, useCallback, useRef } from 'react'
import { CircleNotch, X } from '@phosphor-icons/react'
import { CopyButton } from '@/components/ui/CopyButton'
import { IconButton } from '@/components/ui/IconButton'
import { Notice } from '@/components/ui/Notice'
import { TabStrip } from '@/components/ui/TabStrip'
import { JsonViewer } from '@/components/shared/JsonViewer'
import { NodeViewer } from '@/components/shared/NodeViewer'
import { createClientFromConnection, type TreeNode } from '@/lib/api'
import type { Document } from '@/stores/tableStore'
import type { Connection } from '@/stores/connectionStore'

type Tab = 'record' | 'nodes'

interface RecordSidebarProps {
  document: Document
  connection: Connection
  onClose: () => void
}

export function RecordSidebar({ document, connection, onClose }: RecordSidebarProps) {
  const [activeTab, setActiveTab] = useState<Tab>('record')

  // Fetched only when the Nodes tab is first opened
  const [treeData, setTreeData] = useState<TreeNode | null>(null)
  const [treeLoading, setTreeLoading] = useState(false)
  const [treeError, setTreeError] = useState<string | null>(null)
  const fetchedDocIdRef = useRef<string | null>(null)

  // Reset tree cache when the selected document changes
  useEffect(() => {
    if (document.id !== fetchedDocIdRef.current) {
      setTreeData(null)
      setTreeError(null)
      setTreeLoading(false)
      fetchedDocIdRef.current = null
    }
  }, [document.id])

  // Reset to record tab when document changes
  useEffect(() => {
    setActiveTab('record')
  }, [document.id])

  const fetchTree = useCallback(async () => {
    if (fetchedDocIdRef.current === document.id) return
    const docId = document.data.id as string
    if (!docId) return

    setTreeLoading(true)
    setTreeError(null)
    try {
      const client = createClientFromConnection(connection)
      const tree = await client.getDocumentTree(docId)
      setTreeData(tree)
      fetchedDocIdRef.current = document.id
    } catch (err) {
      setTreeError(err instanceof Error ? err.message : 'Failed to load document tree')
    } finally {
      setTreeLoading(false)
    }
  }, [document.id, document.data.id, connection])

  const handleTabChange = (tab: Tab) => {
    setActiveTab(tab)
    if (tab === 'nodes' && fetchedDocIdRef.current !== document.id) {
      fetchTree()
    }
  }

  // Escape to close
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.defaultPrevented) onClose()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [onClose])

  const title = String(document.data.title || document.id)
  const totalNodes = document.data.total_nodes as number | undefined

  return (
    <div className="flex h-full flex-col bg-base">
      <div className="flex shrink-0 items-start gap-1 pb-1 pl-4 pr-2 pt-2">
        <h2 className="mr-2 min-w-0 flex-1 py-1 text-[13px] font-semibold leading-5 text-text">
          <span className="line-clamp-2 break-words">{title}</span>
        </h2>
        <CopyButton text={JSON.stringify(document.data, null, 2)} label="Copy record as JSON" />
        <IconButton label="Close record" onClick={onClose}>
          <X size={14} aria-hidden="true" />
        </IconButton>
      </div>

      <TabStrip
        label="Record views"
        idPrefix="record"
        active={activeTab}
        onChange={handleTabChange}
        tabs={[
          { id: 'record', label: 'Record' },
          {
            id: 'nodes',
            label: (
              <>
                Nodes
                {totalNodes != null && <span className="tabular-nums text-overlay-0">{totalNodes}</span>}
              </>
            ),
          },
        ]}
      />

      <div
        role="tabpanel"
        id={`record-panel-${activeTab}`}
        aria-labelledby={`record-tab-${activeTab}`}
        className="min-h-0 flex-1"
      >
        {activeTab === 'record' ? (
          <JsonViewer data={document.data} lineNumbers={false} />
        ) : treeLoading ? (
          <div className="flex h-full items-center justify-center text-overlay-0">
            <CircleNotch size={18} className="animate-spin" aria-label="Loading nodes" />
          </div>
        ) : treeError ? (
          <div className="p-3">
            <Notice kind="error" title="Could not load nodes">
              <p className="break-words">{treeError}</p>
              <button
                type="button"
                onClick={fetchTree}
                className="mt-1 rounded-sm text-text underline underline-offset-2"
              >
                Try again
              </button>
            </Notice>
          </div>
        ) : (
          treeData && <NodeViewer tree={treeData} />
        )}
      </div>
    </div>
  )
}
