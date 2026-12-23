import { useState } from 'react'
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogFooter,
} from '@/components/ui/Dialog'
import { Button } from '@/components/ui/Button'
import { Input } from '@/components/ui/Input'
import { Textarea } from '@/components/ui/Textarea'
import { Label } from '@/components/ui/Label'
import { useConnectionStore } from '@/stores/connectionStore'
import { useTableStore } from '@/stores/tableStore'
import { useIngestionStore } from '@/stores/ingestionStore'

interface AddDocumentDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  tableId: string
}

export function AddDocumentDialog({ open, onOpenChange, tableId }: AddDocumentDialogProps) {
  const { activeConnectionId, connections } = useConnectionStore()
  const activeConnection = connections.find(c => c.id === activeConnectionId)
  const tables = useTableStore(s => s.tables)
  const queueJob = useIngestionStore(s => s.queueJob)

  const tableName = tables.find(t => t.id === tableId)?.name ?? tableId

  const [title, setTitle] = useState('')
  const [content, setContent] = useState('')
  const [tags, setTags] = useState('')

  const isValid = title.trim().length > 0 && content.trim().length > 0

  const resetForm = () => {
    setTitle('')
    setContent('')
    setTags('')
  }

  const handleOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) resetForm()
    onOpenChange(nextOpen)
  }

  const handleSubmit = (event: React.FormEvent) => {
    event.preventDefault()
    if (!activeConnectionId || !activeConnection || !isValid) return

    const parsedTags = tags.split(',').map(t => t.trim()).filter(Boolean)

    queueJob({
      mode: 'text',
      title: title.trim(),
      tableId,
      tableName,
      connectionId: activeConnectionId,
      payload: {
        title: title.trim(),
        content: content.trim(),
        tags: parsedTags.length > 0 ? parsedTags : undefined,
      },
    })

    resetForm()
    onOpenChange(false)
  }


  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="max-w-xl" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>Add document to {tableName}</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="grid gap-4">
          <div className="grid gap-1.5">
            <Label htmlFor="doc-title">Title</Label>
            <Input
              id="doc-title"
              placeholder="Service agreement"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              autoFocus
            />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="doc-content">Content</Label>
            <Textarea
              id="doc-content"
              placeholder="Paste text or Markdown"
              value={content}
              onChange={(e) => setContent(e.target.value)}
              rows={12}
              className="font-mono text-[13px] leading-5"
            />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="doc-tags">
              Tags <span className="font-normal text-overlay-0">(optional, separated by commas)</span>
            </Label>
            <Input
              id="doc-tags"
              placeholder="legal, confidential"
              value={tags}
              onChange={(e) => setTags(e.target.value)}
            />
          </div>

          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => handleOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={!isValid}>
              Add document
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
