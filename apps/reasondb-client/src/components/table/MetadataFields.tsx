import { CircleNotch, X } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { Input } from '@/components/ui/Input'
import { removedFields, type MetadataEntry } from '@/lib/metadata-entries'

interface MetadataFieldsProps {
  entries: MetadataEntry[]
  onChange: (entries: MetadataEntry[]) => void
  isLoading?: boolean
  /** Values on the server, to explain what removing one does. */
  original: Record<string, unknown>
}

export function MetadataFields({ entries, onChange, isLoading = false, original }: MetadataFieldsProps) {
  const update = (index: number, patch: Partial<MetadataEntry>) =>
    onChange(entries.map((entry, i) => (i === index ? { ...entry, ...patch } : entry)))

  const removed = removedFields(original, entries)

  return (
    <fieldset className="min-w-0">
      <div className="mb-1.5 flex h-5 items-center justify-between">
        <legend className="float-left text-[13px] font-medium leading-none text-subtext-1">
          Metadata <span className="font-normal text-overlay-0">(optional)</span>
        </legend>
        {isLoading && <CircleNotch size={14} className="animate-spin text-overlay-0" aria-label="Loading metadata" />}
      </div>
      <div className="space-y-1.5">
        {entries.map((entry, index) => (
          <div key={index} className="flex items-center gap-1.5">
            <Input
              aria-label={`Field ${index + 1} name`}
              placeholder="Name"
              value={entry.key}
              onChange={(event) => update(index, { key: event.target.value })}
              className="h-8 w-2/5 px-2.5 font-mono text-xs"
            />
            <Input
              aria-label={`Field ${index + 1} value`}
              placeholder="Value"
              value={entry.value}
              onChange={(event) => update(index, { value: event.target.value })}
              className="h-8 flex-1 px-2.5 font-mono text-xs"
            />
            <IconButton
              label={`Remove ${entry.key || 'field'}`}
              onClick={() => onChange(entries.filter((_, i) => i !== index))}
            >
              <X size={12} aria-hidden="true" />
            </IconButton>
          </div>
        ))}
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={isLoading}
          onClick={() => onChange([...entries, { key: '', value: '' }])}
        >
          Add field
        </Button>
        {removed.length > 0 && !isLoading && (
          <p className="break-words text-xs leading-5 text-overlay-0" role="status">
            The server keeps removed fields. Saving sets {removed.join(', ')} to null.
          </p>
        )}
      </div>
    </fieldset>
  )
}
