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
import { Textarea } from '@/components/ui/Textarea'
import { Label } from '@/components/ui/Label'
import { Notice } from '@/components/ui/Notice'
import { useTableStore, type Table } from '@/stores/tableStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { createClientFromConnection } from '@/lib/api'
import { metadataPatch, metadataToEntries, type MetadataEntry } from '@/lib/metadata-entries'
import { MetadataFields } from './MetadataFields'

interface EditTableDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  table: Table | null
}

export function EditTableDialog({ open, onOpenChange, table }: EditTableDialogProps) {
  const { updateTable } = useTableStore()
  const { activeConnectionId, connections } = useConnectionStore()

  const [tableName, setTableName] = useState('')
  const [description, setDescription] = useState('')
  const [metadataEntries, setMetadataEntries] = useState<MetadataEntry[]>([])
  const [originalMetadata, setOriginalMetadata] = useState<Record<string, unknown>>({})
  const [isFetching, setIsFetching] = useState(false)
  const [isLoaded, setIsLoaded] = useState(false)
  const [isSaving, setIsSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const activeConnection = connections.find(c => c.id === activeConnectionId)

  useEffect(() => {
    if (!open || !table || !activeConnection) return

    setTableName(table.name)
    setDescription('')
    setMetadataEntries([])
    setOriginalMetadata({})
    setIsLoaded(false)
    setError(null)

    // The table list has neither the description nor the metadata.
    const fetchDetails = async () => {
      setIsFetching(true)
      try {
        const client = createClientFromConnection(activeConnection)
        const detail = await client.getTable(table.id)
        setDescription(detail.description ?? '')
        setMetadataEntries(metadataToEntries(detail.metadata))
        setOriginalMetadata(detail.metadata)
        setIsLoaded(true)
      } catch (err) {
        // Saving now would erase a description that never loaded.
        setError(`Could not load this table: ${err instanceof Error ? err.message : 'unknown error'}`)
      } finally {
        setIsFetching(false)
      }
    }

    fetchDetails()
  // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, table?.id])

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (isSaving) return
    if (!tableName.trim() || !activeConnection || !table) return

    setIsSaving(true)
    setError(null)

    try {
      const client = createClientFromConnection(activeConnection)

      const response = await client.updateTable(table.id, {
        name: tableName.trim(),
        description: description.trim(),
        metadata: metadataPatch(originalMetadata, metadataEntries),
      })

      updateTable(table.id, {
        name: response.name,
        description: response.description,
        metadata: response.metadata,
      })

      onOpenChange(false)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to update table')
    } finally {
      setIsSaving(false)
    }
  }

  const handleOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) setError(null)
    onOpenChange(nextOpen)
  }

  const isValid = tableName.trim().length > 0

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>Edit table</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="grid gap-4">
          <div className="grid gap-1.5">
            <Label htmlFor="editTableName">Name</Label>
            <Input id="editTableName" value={tableName} onChange={(e) => setTableName(e.target.value)} autoFocus />
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="editDescription">
              Description <span className="font-normal text-overlay-0">(optional)</span>
            </Label>
            <Textarea
              id="editDescription"
              placeholder="What the documents in this table are about"
              value={description}
              disabled={!isLoaded}
              onChange={(e) => setDescription(e.target.value)}
              rows={3}
            />
          </div>

          <MetadataFields entries={metadataEntries} onChange={setMetadataEntries} isLoading={isFetching} original={originalMetadata} />

          {error && <Notice kind="error" title={error} />}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => handleOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={!isValid || !isLoaded} loading={isSaving}>
              Save changes
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
