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
import { Notice } from '@/components/ui/Notice'
import { useTableStore } from '@/stores/tableStore'
import { useConnectionStore } from '@/stores/connectionStore'
import { createClientFromConnection } from '@/lib/api'

interface CreateTableDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

export function CreateTableDialog({ open, onOpenChange }: CreateTableDialogProps) {
  const { addTable } = useTableStore()
  const { activeConnectionId, connections } = useConnectionStore()

  const [tableName, setTableName] = useState('')
  const [description, setDescription] = useState('')
  const [isCreating, setIsCreating] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const activeConnection = connections.find(c => c.id === activeConnectionId)

  const resetForm = () => {
    setTableName('')
    setDescription('')
    setError(null)
  }

  const handleSubmit = async (event: React.FormEvent) => {
    event.preventDefault()
    if (!tableName.trim() || !activeConnection || isCreating) return

    setIsCreating(true)
    setError(null)

    try {
      const client = createClientFromConnection(activeConnection)

      const response = await client.createTable(tableName.trim(), {
        description: description.trim() || undefined,
      })

      addTable({
        id: response.id,
        name: response.name,
        description: response.description,
        metadata: response.metadata,
        document_count: response.document_count,
        total_nodes: response.total_nodes,
      })

      resetForm()
      onOpenChange(false)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to create table')
    } finally {
      setIsCreating(false)
    }
  }

  const handleOpenChange = (nextOpen: boolean) => {
    if (!nextOpen) resetForm()
    onOpenChange(nextOpen)
  }

  const isValid = tableName.trim().length > 0

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>New table</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="grid gap-4">
          <div className="grid gap-1.5">
            <Label htmlFor="tableName">Name</Label>
            <Input
              id="tableName"
              placeholder="contracts"
              value={tableName}
              onChange={(e) => setTableName(e.target.value)}
              aria-describedby="tableNameHint"
              autoComplete="off"
              spellCheck={false}
              autoFocus
            />
            <p id="tableNameHint" className="text-xs leading-4 text-overlay-0">
              Lowercase letters, numbers and underscores, starting with a letter.
            </p>
          </div>

          <div className="grid gap-1.5">
            <Label htmlFor="description">
              Description <span className="font-normal text-overlay-0">(optional)</span>
            </Label>
            <Textarea
              id="description"
              placeholder="What the documents in this table are about"
              value={description}
              onChange={(e) => setDescription(e.target.value)}
              rows={3}
            />
          </div>

          {error && <Notice kind="error" title={error} />}

          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => handleOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={!isValid} loading={isCreating}>
              Create table
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
