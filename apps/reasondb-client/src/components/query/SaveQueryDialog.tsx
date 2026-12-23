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
import { useQueryStore, type SavedQuery } from '@/stores/queryStore'
import { useConnectionStore } from '@/stores/connectionStore'

interface SaveQueryDialogProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  editingQuery?: SavedQuery
}

function SaveQueryForm({ onClose, editingQuery }: { onClose: () => void; editingQuery?: SavedQuery }) {
  const { currentQuery, saveQuery, updateSavedQuery, savedQueries } = useQueryStore()
  const { activeConnectionId } = useConnectionStore()

  const [name, setName] = useState(editingQuery?.name ?? '')
  const [description, setDescription] = useState(editingQuery?.description ?? '')
  const [nameError, setNameError] = useState('')

  const isEditing = !!editingQuery

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault()

    const trimmedName = name.trim()
    if (!trimmedName) {
      setNameError('Name is required')
      return
    }

    const duplicate = savedQueries.find(
      (q) => q.name.toLowerCase() === trimmedName.toLowerCase() && q.id !== editingQuery?.id
    )
    if (duplicate) {
      setNameError('A saved query with this name already exists')
      return
    }

    if (isEditing && editingQuery) {
      updateSavedQuery(editingQuery.id, {
        name: trimmedName,
        description: description.trim() || undefined,
      })
    } else {
      saveQuery({
        name: trimmedName,
        query: currentQuery,
        description: description.trim() || undefined,
        connectionId: activeConnectionId || undefined,
      })
    }

    onClose()
  }

  return (
    <form onSubmit={handleSubmit} className="space-y-4">
      <div className="grid gap-1.5">
        <Label htmlFor="query-name">Name</Label>
        <Input
          id="query-name"
          value={name}
          onChange={(e) => {
            setName(e.target.value)
            if (nameError) setNameError('')
          }}
          error={nameError}
          autoFocus
        />
      </div>

      <div className="grid gap-1.5">
        <Label htmlFor="query-description">
          Description <span className="font-normal text-overlay-0">(optional)</span>
        </Label>
        <Textarea
          id="query-description"
          value={description}
          onChange={(e) => setDescription(e.target.value)}
          rows={2}
        />
      </div>

      {!isEditing && (
        <pre className="max-h-32 overflow-auto whitespace-pre-wrap break-words rounded-md bg-surface-0 px-3 py-2 font-mono text-xs leading-[18px] text-subtext-0">
          {currentQuery}
        </pre>
      )}

      <DialogFooter>
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={!name.trim()}>
          {isEditing ? 'Save changes' : 'Save query'}
        </Button>
      </DialogFooter>
    </form>
  )
}

export function SaveQueryDialog({ open, onOpenChange, editingQuery }: SaveQueryDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        <DialogHeader>
          <DialogTitle>{editingQuery ? 'Rename query' : 'Save query'}</DialogTitle>
        </DialogHeader>
        <SaveQueryForm onClose={() => onOpenChange(false)} editingQuery={editingQuery} />
      </DialogContent>
    </Dialog>
  )
}
