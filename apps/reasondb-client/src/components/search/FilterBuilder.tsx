import { useState } from 'react'
import { CaretDown, X } from '@phosphor-icons/react'
import { useFilterStore } from '@/stores/filterStore'
import {
  type ColumnInfo,
  type FilterGroup,
  type FilterOperator,
  type SearchFilter,
  getOperatorsForType,
  operatorLabels,
  operatorNeedsTwoValues,
  operatorNeedsValue,
} from '@/lib/filter-types'
import { cn } from '@/lib/utils'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { Input } from '@/components/ui/Input'
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '@/components/ui/Dialog'

interface PickerProps<T extends string> {
  label: string
  value: T
  options: { value: T; label: string }[]
  onChange: (value: T) => void
  className?: string
}

function Picker<T extends string>({ label, value, options, onChange, className }: PickerProps<T>) {
  return (
    <span className={cn('relative shrink-0', className)}>
      <select
        aria-label={label}
        value={value}
        onChange={(event) => onChange(event.target.value as T)}
        className="h-7 w-full appearance-none truncate rounded-md border border-input bg-base pl-2 pr-6 text-xs text-text"
      >
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <CaretDown
        size={12}
        className="pointer-events-none absolute right-2 top-1/2 -translate-y-1/2 text-overlay-0"
        aria-hidden="true"
      />
    </span>
  )
}

function FilterRow({
  filter,
  columns,
  onUpdate,
}: {
  filter: SearchFilter
  columns: ColumnInfo[]
  onUpdate: (filter: SearchFilter) => void
}) {
  const type = columns.find((column) => column.path === filter.column || column.name === filter.column)?.type ?? 'text'
  const inputType = type === 'number' || type === 'date' ? type : 'text'
  const parse = (text: string) => (type === 'number' && text !== '' ? Number(text) : text)

  const handleColumnChange = (path: string) => {
    const nextType = columns.find((column) => column.path === path)?.type ?? 'text'
    const operators = getOperatorsForType(nextType)
    onUpdate({
      ...filter,
      column: path,
      operator: operators.includes(filter.operator) ? filter.operator : operators[0],
      ...(nextType !== type && { value: '', valueEnd: undefined }),
    })
  }

  return (
    <>
      <Picker
        label="Field"
        className="w-40"
        value={filter.column}
        options={columns.map((column) => ({ value: column.path, label: column.name }))}
        onChange={handleColumnChange}
      />
      <Picker<FilterOperator>
        label="Condition"
        className="w-32"
        value={filter.operator}
        options={getOperatorsForType(type).map((operator) => ({ value: operator, label: operatorLabels[operator] }))}
        onChange={(operator) => onUpdate({ ...filter, operator })}
      />
      {operatorNeedsValue(filter.operator) && (
        <Input
          type={inputType}
          value={filter.value?.toString() ?? ''}
          onChange={(event) => onUpdate({ ...filter, value: parse(event.target.value) })}
          placeholder="Value"
          aria-label="Value"
          className="h-7 min-w-24 max-w-64 flex-1 px-2 text-xs"
        />
      )}
      {operatorNeedsTwoValues(filter.operator) && (
        <>
          <span className="text-xs text-overlay-0">and</span>
          <Input
            type={inputType}
            value={filter.valueEnd?.toString() ?? ''}
            onChange={(event) => onUpdate({ ...filter, valueEnd: parse(event.target.value) })}
            placeholder="Value"
            aria-label="Upper value"
            className="h-7 min-w-24 max-w-64 flex-1 px-2 text-xs"
          />
        </>
      )}
    </>
  )
}

const LOGIC_OPTIONS: { value: FilterGroup['logic']; label: string }[] = [
  { value: 'AND', label: 'and' },
  { value: 'OR', label: 'or' },
]

function FilterGroupRows({
  group,
  columns,
  onUpdate,
  isNested = false,
}: {
  group: FilterGroup
  columns: ColumnInfo[]
  onUpdate: (group: FilterGroup) => void
  isNested?: boolean
}) {
  const append = (entry: SearchFilter | FilterGroup) => onUpdate({ ...group, filters: [...group.filters, entry] })

  const addFilter = () => {
    const column = columns.find((candidate) => candidate.name === 'title') ?? columns[0]
    append({
      id: crypto.randomUUID(),
      column: column?.path ?? 'data.content',
      operator: !column || column.type === 'text' ? 'contains' : getOperatorsForType(column.type)[0],
      value: '',
    })
  }

  const addGroup = () =>
    append({ id: crypto.randomUUID(), logic: group.logic === 'AND' ? 'OR' : 'AND', filters: [] })

  const update = (index: number, entry: SearchFilter | FilterGroup) =>
    onUpdate({ ...group, filters: group.filters.map((current, i) => (i === index ? entry : current)) })

  const remove = (index: number) => onUpdate({ ...group, filters: group.filters.filter((_, i) => i !== index) })

  return (
    <div className={cn('space-y-1.5', isNested && 'min-w-0 flex-1 border-l border-border pl-3')}>
      {group.filters.map((entry, index) => (
        <div key={entry.id} className="flex items-start gap-2">
          <div className="flex h-7 w-16 shrink-0 items-center text-xs text-overlay-0">
            {index === 0 ? (
              'Where'
            ) : index === 1 ? (
              <Picker
                label="Combine conditions with"
                className="w-full"
                value={group.logic}
                options={LOGIC_OPTIONS}
                onChange={(logic) => onUpdate({ ...group, logic })}
              />
            ) : (
              <span className="pl-2">{group.logic.toLowerCase()}</span>
            )}
          </div>
          {'logic' in entry ? (
            <FilterGroupRows
              group={entry}
              columns={columns}
              onUpdate={(updated) => update(index, updated)}
              isNested
            />
          ) : (
            <FilterRow filter={entry} columns={columns} onUpdate={(updated) => update(index, updated)} />
          )}
          <IconButton label={'logic' in entry ? 'Remove group' : 'Remove condition'} onClick={() => remove(index)}>
            <X size={12} aria-hidden="true" />
          </IconButton>
        </div>
      ))}
      <div className="-ml-2 flex items-center gap-1">
        <Button size="sm" variant="ghost" onClick={addFilter}>
          Add condition
        </Button>
        {!isNested && (
          <Button size="sm" variant="ghost" onClick={addGroup}>
            Add group
          </Button>
        )}
      </div>
    </div>
  )
}

const newGroup = (): FilterGroup => ({ id: crypto.randomUUID(), logic: 'AND', filters: [] })

/** Structured filters above the table. Every edit applies immediately. */
export function FilterBuilder({ columns }: { columns: ColumnInfo[] }) {
  const { filterBuilderOpen, activeFilter, setActiveFilter, clearFilter, saveFilter } = useFilterStore()
  const [isNaming, setIsNaming] = useState(false)
  const [name, setName] = useState('')

  if (!filterBuilderOpen) return null

  const group = activeFilter ?? newGroup()
  const isEmpty = group.filters.length === 0

  const handleSave = (event: React.FormEvent) => {
    event.preventDefault()
    if (!name.trim() || isEmpty) return
    saveFilter(name.trim(), group)
    setName('')
    setIsNaming(false)
  }

  return (
    <section aria-label="Filter builder" className="flex shrink-0 items-start gap-4 border-b border-border px-3 py-2">
      <div className="min-w-0 flex-1">
        <FilterGroupRows
          group={group}
          columns={columns}
          onUpdate={(next) => setActiveFilter(next.filters.length > 0 ? next : null)}
        />
      </div>
      {!isEmpty && (
        <div className="flex shrink-0 items-center gap-1">
          <Button size="sm" variant="ghost" onClick={clearFilter}>
            Clear
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setIsNaming(true)}>
            Save filter
          </Button>
        </div>
      )}

      <Dialog open={isNaming} onOpenChange={setIsNaming}>
        <DialogContent className="max-w-sm" aria-describedby={undefined}>
          <DialogHeader>
            <DialogTitle>Save filter</DialogTitle>
          </DialogHeader>
          <form onSubmit={handleSave} className="space-y-4">
            <Input
              value={name}
              onChange={(event) => setName(event.target.value)}
              placeholder="Name"
              aria-label="Filter name"
              autoFocus
            />
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setIsNaming(false)}>
                Cancel
              </Button>
              <Button type="submit" disabled={!name.trim()}>
                Save
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>
    </section>
  )
}
