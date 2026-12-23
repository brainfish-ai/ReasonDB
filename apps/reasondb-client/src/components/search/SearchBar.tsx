import { Fragment, useEffect, useMemo, useRef, useState } from 'react'
import { MagnifyingGlass, X } from '@phosphor-icons/react'
import { IconButton } from '@/components/ui/IconButton'
import { Input } from '@/components/ui/Input'
import { cn } from '@/lib/utils'
import { useFilterStore } from '@/stores/filterStore'
import { completeFilters, filterGroupToString, parseSimpleQuery } from '@/lib/filter-utils'
import type { ColumnInfo } from '@/lib/filter-types'
import { detectSearchContext, getSuggestions, validateQuery } from './search-context'

export type ValueFetcher = (column: string) => Promise<string[]>

interface SearchBarProps {
  columns: ColumnInfo[]
  valueFetcher?: ValueFetcher
  placeholder?: string
  className?: string
}

interface Option {
  group?: string
  label: string
  detail?: string
  onSelect: () => void
}

const LISTBOX_ID = 'document-search-options'
const VALUE_FETCH_DELAY = 300
const MAX_RECENT = 5

export function SearchBar({ columns, valueFetcher, placeholder = 'Search', className }: SearchBarProps) {
  const containerRef = useRef<HTMLDivElement>(null)
  const inputRef = useRef<HTMLInputElement>(null)
  const [inputValue, setInputValue] = useState('')
  const [isOpen, setIsOpen] = useState(false)
  const [activeIndex, setActiveIndex] = useState(-1)
  const [columnValues, setColumnValues] = useState<Record<string, string[]>>({})

  const {
    quickSearchText,
    setQuickSearchText,
    activeFilter,
    setActiveFilter,
    recentSearches,
    addRecentSearch,
    clearRecentSearches,
    savedFilters,
    loadFilter,
    clearFilter,
  } = useFilterStore()

  const context = useMemo(() => detectSearchContext(inputValue, columns), [inputValue, columns])
  const error = useMemo(() => validateQuery(inputValue, columns), [inputValue, columns])

  useEffect(() => {
    setInputValue(quickSearchText)
  }, [quickSearchText])

  const valueColumn =
    context.kind === 'value' && context.columnType !== 'number' && context.columnType !== 'date'
      ? context.column
      : null

  useEffect(() => {
    if (!valueFetcher || !valueColumn || columnValues[valueColumn]) return
    let cancelled = false
    const timer = setTimeout(async () => {
      const values = await valueFetcher(valueColumn).catch(() => [])
      if (!cancelled) setColumnValues((current) => ({ ...current, [valueColumn]: values }))
    }, VALUE_FETCH_DELAY)
    return () => {
      cancelled = true
      clearTimeout(timer)
    }
  }, [valueFetcher, valueColumn, columnValues])

  const close = () => {
    setIsOpen(false)
    setActiveIndex(-1)
  }

  const runSearch = (text: string) => {
    const query = text.trim()
    setInputValue(query)
    setActiveFilter(query ? parseSimpleQuery(query, columns.map((column) => column.path)) : null)
    if (query) addRecentSearch(query)
    setQuickSearchText(query)
    close()
  }

  const clear = () => {
    setInputValue('')
    clearFilter()
    inputRef.current?.focus()
  }

  const options: Option[] = getSuggestions(
    inputValue,
    context,
    columns,
    valueColumn ? columnValues[valueColumn] : undefined,
  ).map((suggestion) => ({
    group: inputValue ? undefined : 'Fields',
    label: suggestion.label,
    detail: suggestion.detail,
    onSelect: () => {
      if (suggestion.complete) {
        runSearch(suggestion.text)
        return
      }
      setInputValue(suggestion.text)
      setActiveIndex(-1)
      inputRef.current?.focus()
    },
  }))

  if (!inputValue) {
    options.unshift(
      ...recentSearches.slice(0, MAX_RECENT).map((search) => ({
        group: 'Recent',
        label: search,
        onSelect: () => runSearch(search),
      })),
      ...savedFilters.map((saved) => ({
        group: 'Saved filters',
        label: saved.name,
        detail: filterGroupToString(saved.filter),
        onSelect: () => {
          loadFilter(saved.id)
          close()
        },
      })),
    )
  }

  const handleKeyDown = (event: React.KeyboardEvent) => {
    if (event.key === 'ArrowDown') {
      event.preventDefault()
      setIsOpen(true)
      setActiveIndex((index) => Math.min(index + 1, options.length - 1))
    } else if (event.key === 'ArrowUp') {
      event.preventDefault()
      setActiveIndex((index) => Math.max(index - 1, -1))
    } else if (event.key === 'Enter') {
      event.preventDefault()
      const option = isOpen ? options[activeIndex] : undefined
      if (option) option.onSelect()
      else if (!error) runSearch(inputValue)
    } else if (event.key === 'Escape' && isOpen) {
      event.preventDefault()
      close()
    }
  }

  const hint = error ?? (inputValue && context.kind === 'text' ? 'Press Enter to search every field.' : null)
  const appliedFilter = activeFilter && completeFilters(activeFilter)
  const showDropdown = isOpen && (options.length > 0 || hint !== null)

  return (
    <div
      ref={containerRef}
      role="search"
      className={cn('relative min-w-40 max-w-2xl flex-1', className)}
      onBlur={(event) => {
        if (!containerRef.current?.contains(event.relatedTarget)) close()
      }}
    >
      <MagnifyingGlass
        size={14}
        className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-overlay-0"
        aria-hidden="true"
      />
      <Input
        ref={inputRef}
        type="text"
        role="combobox"
        aria-label="Search documents"
        aria-expanded={showDropdown}
        aria-controls={LISTBOX_ID}
        aria-activedescendant={activeIndex >= 0 ? `${LISTBOX_ID}-${activeIndex}` : undefined}
        aria-autocomplete="list"
        autoComplete="off"
        spellCheck={false}
        value={inputValue}
        onChange={(event) => {
          setInputValue(event.target.value)
          setIsOpen(true)
          setActiveIndex(-1)
        }}
        onKeyDown={handleKeyDown}
        onFocus={() => setIsOpen(true)}
        onClick={() => setIsOpen(true)}
        placeholder={appliedFilter ? filterGroupToString(appliedFilter) : placeholder}
        className={cn('h-7 text-ellipsis pl-8 pr-8 text-[13px]', appliedFilter && !inputValue && 'placeholder:text-text')}
      />
      {(inputValue || activeFilter) && (
        <IconButton
          label="Clear search"
          size="sm"
          onClick={clear}
          className="absolute right-0.5 top-1/2 -translate-y-1/2"
        >
          <X size={12} aria-hidden="true" />
        </IconButton>
      )}

      {showDropdown && (
        <div className="absolute inset-x-0 top-full z-50 mt-1 overflow-hidden rounded-md border border-border bg-popover shadow-lg">
          {options.length > 0 && (
            <div id={LISTBOX_ID} role="listbox" aria-label="Suggestions" className="max-h-80 overflow-y-auto p-1">
              {options.map((option, index) => (
                <Fragment key={`${option.group ?? ''}-${option.label}`}>
                  {option.group && option.group !== options[index - 1]?.group && (
                    <div className="flex items-center justify-between px-2 pb-1 pt-2 text-xs text-overlay-0">
                      <span>{option.group}</span>
                      {option.group === 'Recent' && (
                        <button
                          type="button"
                          onClick={() => {
                            clearRecentSearches()
                            inputRef.current?.focus()
                          }}
                          className="rounded-sm hover:text-text"
                        >
                          Clear
                        </button>
                      )}
                    </div>
                  )}
                  <div
                    id={`${LISTBOX_ID}-${index}`}
                    role="option"
                    aria-selected={index === activeIndex}
                    onMouseDown={(event) => event.preventDefault()}
                    onMouseMove={() => setActiveIndex(index)}
                    onClick={option.onSelect}
                    className={cn(
                      'flex h-7 cursor-default items-center gap-3 rounded px-2 text-[13px]',
                      index === activeIndex && 'bg-surface-1',
                    )}
                  >
                    <span className="truncate text-text">{option.label}</span>
                    {option.detail && (
                      <span className="ml-auto truncate pl-4 text-xs text-overlay-0">{option.detail}</span>
                    )}
                  </div>
                </Fragment>
              ))}
            </div>
          )}
          {hint && (
            <p
              role="status"
              className={cn('px-3 py-2 text-xs', options.length > 0 && 'border-t border-border', error ? 'text-decision' : 'text-overlay-0')}
            >
              {hint}
            </p>
          )}
        </div>
      )}
    </div>
  )
}
