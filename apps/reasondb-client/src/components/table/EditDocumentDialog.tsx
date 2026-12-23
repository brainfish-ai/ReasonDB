import { useState, useEffect } from 'react'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from '@/components/ui/Dialog'
import { Button } from '@/components/ui/Button'
import { Input } from '@/components/ui/Input'
import { Label } from '@/components/ui/Label'
import { Notice } from '@/components/ui/Notice'
import { useTableStore, type Document } from '@/stores/tableStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { createClientFromConnection } from '@/lib/api'
import { metadataPatch, metadataToEntries, type MetadataEntry } from '@/lib/metadata-entries'
import { MetadataFields } from './MetadataFields'

interface EditDocumentDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  document: Document | null
}

export function EditDocumentDialog({ open, onOpenChange, document }: EditDocumentDialogProps) {
  const { updateDocument } = useTableStore()
  const { activeConnectionId, connections } = useConnectionStore()

  const [title, setTitle] = useState('')
  const [tagsInput, setTagsInput] = useState('')
  const [metadataEntries, setMetadataEntries] = useState<MetadataEntry[]>([])
  const [isSaving, setIsSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const activeConnection = connections.find((c) => c.id === activeConnectionId)

  const originalMetadata = (document?.data.metadata ?? {}) as Record<string, unknown>

  useEffect(() => {
    if (!open || !document) return

    const data = document.data as Record<string, unknown>
    setTitle(typeof data.title === 'string' ? data.title : '')
    const tags = Array.isArray(data.tags) ? (data.tags as string[]).join(', ') : ''
    setTagsInput(tags)
    const meta = data.metadata && typeof data.metadata === 'object'
      ? (data.metadata as Record<string, unknown>)
      : {}
    setMetadataEntries(metadataToEntries(meta))
    setError(null)
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, document?.id])

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (isSaving) return
    if (!title.trim() || !activeConnection || !document) return

    setIsSaving(true)
    setError(null)

    try {
      const client = createClientFromConnection(activeConnection)

      const tags = tagsInput
        .split(',')
        .map((t) => t.trim())
        .filter(Boolean)

      const metadata = metadataPatch(originalMetadata, metadataEntries)

      await client.updateDocument(document.id, {
        title: title.trim(),
        tags,
        metadata,
      })

      // Reflect changes immediately in the local store
      updateDocument(document.id, {
        ...document.data,
        title: title.trim(),
        tags,
        metadata,
      })

      onOpenChange(false)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to update document')
    } finally {
      setIsSaving(false)
    }
  }

  const handleOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) setError(null)
    onOpenChange(nextOpen)
  }

  const isValid = title.trim().length > 0

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>Edit document</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="grid gap-4">
          <div className="grid gap-1.5">
            <Label htmlFor="editDocTitle">Title</Label>
            <Input id="editDocTitle" value={title} onChange={(e) => setTitle(e.target.value)} autoFocus />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="editDocTags">
              Tags <span className="font-normal text-overlay-0">(optional, separated by commas)</span>
            </Label>
            <Input
              id="editDocTags"
              placeholder="legal, confidential"
              value={tagsInput}
              onChange={(e) => setTagsInput(e.target.value)}
            />
          </div>

          <MetadataFields entries={metadataEntries} onChange={setMetadataEntries} original={originalMetadata} />

          {error && <Notice kind="error" title={error} />}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => handleOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={!isValid} loading={isSaving}>
              Save changes
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
