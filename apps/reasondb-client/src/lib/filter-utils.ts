import { operatorNeedsTwoValues, operatorNeedsValue, type FilterGroup, type FilterOperator, type SearchFilter } from './filter-types'

// Get nested value from object using dot notation path
export function getNestedValue(obj: Record<string, unknown>, path: string): unknown {
  const keys = path.split('.')
  let value: unknown = obj
  
  for (const key of keys) {
    if (value === null || value === undefined) return undefined
    if (typeof value !== 'object') return undefined
    value = (value as Record<string, unknown>)[key]
  }
  
  return value
}

// Evaluate a single filter against a value
export function evaluateFilter(value: unknown, filter: SearchFilter): boolean {
  const { operator, value: filterValue, valueEnd } = filter
  
  // Handle null checks first
  if (operator === 'is_null') {
    return value === null || value === undefined
  }
  if (operator === 'is_not_null') {
    return value !== null && value !== undefined
  }
  if (operator === 'is_empty') {
    if (Array.isArray(value)) return value.length === 0
    if (typeof value === 'object' && value !== null) return Object.keys(value).length === 0
    if (typeof value === 'string') return value.length === 0
    return false
  }
  
  // If value is null/undefined and we're not checking for null, filter doesn't match
  if (value === null || value === undefined) return false
  
  const strValue = String(value).toLowerCase()
  const strFilterValue = String(filterValue).toLowerCase()
  
  switch (operator) {
    case 'equals':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value === filterValue
      }
      if (typeof value === 'boolean') {
        return value === (filterValue === 'true' || filterValue === true)
      }
      return strValue === strFilterValue
      
    case 'not_equals':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value !== filterValue
      }
      return strValue !== strFilterValue
      
    case 'contains':
      if (Array.isArray(value)) {
        return value.some((item) => 
          String(item).toLowerCase().includes(strFilterValue)
        )
      }
      if (typeof value === 'object') {
        return JSON.stringify(value).toLowerCase().includes(strFilterValue)
      }
      return strValue.includes(strFilterValue)
      
    case 'not_contains':
      return !evaluateFilter(value, { ...filter, operator: 'contains' })
      
    case 'starts_with':
      return strValue.startsWith(strFilterValue)
      
    case 'ends_with':
      return strValue.endsWith(strFilterValue)
      
    case 'greater_than':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value > filterValue
      }
      // Date comparison
      if (typeof value === 'string' && typeof filterValue === 'string') {
        return new Date(value) > new Date(filterValue)
      }
      return strValue > strFilterValue
      
    case 'greater_equal':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value >= filterValue
      }
      if (typeof value === 'string' && typeof filterValue === 'string') {
        return new Date(value) >= new Date(filterValue)
      }
      return strValue >= strFilterValue
      
    case 'less_than':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value < filterValue
      }
      if (typeof value === 'string' && typeof filterValue === 'string') {
        return new Date(value) < new Date(filterValue)
      }
      return strValue < strFilterValue
      
    case 'less_equal':
      if (typeof value === 'number' && typeof filterValue === 'number') {
        return value <= filterValue
      }
      if (typeof value === 'string' && typeof filterValue === 'string') {
        return new Date(value) <= new Date(filterValue)
      }
      return strValue <= strFilterValue
      
    case 'between':
      if (typeof value === 'number' && typeof filterValue === 'number' && typeof valueEnd === 'number') {
        return value >= filterValue && value <= valueEnd
      }
      if (typeof value === 'string' && typeof filterValue === 'string' && typeof valueEnd === 'string') {
        const dateValue = new Date(value)
        return dateValue >= new Date(filterValue) && dateValue <= new Date(valueEnd)
      }
      return false
      
    case 'has_key':
      if (typeof value === 'object' && value !== null && !Array.isArray(value)) {
        return Object.keys(value).some((key) => key.toLowerCase() === strFilterValue)
      }
      return false
      
    default:
      return true
  }
}

// Evaluate a filter group against a document
export function evaluateFilterGroup(
  doc: Record<string, unknown>,
  group: FilterGroup
): boolean {
  const results = group.filters.map((filter) => {
    if ('logic' in filter) {
      // It's a nested FilterGroup
      return evaluateFilterGroup(doc, filter as FilterGroup)
    } else {
      // It's a SearchFilter
      const searchFilter = filter as SearchFilter
      const value = getNestedValue(doc, searchFilter.column)
      return evaluateFilter(value, searchFilter)
    }
  })
  
  if (group.logic === 'AND') {
    return results.every(Boolean)
  } else {
    return results.some(Boolean)
  }
}

function isComplete(filter: SearchFilter): boolean {
  if (!operatorNeedsValue(filter.operator)) return true
  const values = operatorNeedsTwoValues(filter.operator) ? [filter.value, filter.valueEnd] : [filter.value]
  return values.every((value) => value !== '' && value !== null && value !== undefined)
}

/** Drops rows still being filled in, and the groups left empty, so they neither hide nor match anything. */
export function completeFilters(group: FilterGroup): FilterGroup | null {
  const filters = group.filters.flatMap((entry): (SearchFilter | FilterGroup)[] => {
    if (!('logic' in entry)) return isComplete(entry) ? [entry] : []
    const nested = completeFilters(entry)
    return nested ? [nested] : []
  })
  return filters.length > 0 ? { ...group, filters } : null
}

// Filter documents using a filter group
export function filterDocuments<T extends Record<string, unknown>>(
  documents: T[],
  filterGroup: FilterGroup | null
): T[] {
  const complete = filterGroup && completeFilters(filterGroup)
  if (!complete) return documents
  return documents.filter((doc) => evaluateFilterGroup(doc, complete))
}

// Create a simple text search filter (searches all text fields)
export function createTextSearchFilter(
  searchText: string,
  columns: string[]
): FilterGroup | null {
  if (!searchText.trim()) return null
  
  const filters: SearchFilter[] = columns.map((column) => ({
    id: crypto.randomUUID(),
    column,
    operator: 'contains' as FilterOperator,
    value: searchText.trim(),
  }))
  
  return {
    id: crypto.randomUUID(),
    logic: 'OR',
    filters,
  }
}

const QUERY_OPERATORS: [source: string, operator: FilterOperator][] = [
  ['\\s+is\\s+not\\s+null', 'is_not_null'],
  ['\\s+is\\s+null', 'is_null'],
  ['\\s+not\\s+contains\\s+', 'not_contains'],
  ['\\s+contains\\s+', 'contains'],
  ['\\s+like\\s+', 'contains'],
  ['\\s+starts\\s+with\\s+', 'starts_with'],
  ['\\s+ends\\s+with\\s+', 'ends_with'],
  ['\\s*(?:!=|<>)\\s*', 'not_equals'],
  ['\\s*>=\\s*', 'greater_equal'],
  ['\\s*<=\\s*', 'less_equal'],
  ['\\s*=\\s*', 'equals'],
  ['\\s*>\\s*', 'greater_than'],
  ['\\s*<\\s*', 'less_than'],
]

function parseQueryValue(raw: string, operator: FilterOperator): string | number | boolean {
  const quoted = raw.match(/^(["'])(.*)\1$/)
  const text = quoted ? quoted[2] : raw
  if (quoted) return text
  if (/^-?\d+(\.\d+)?$/.test(text)) return parseFloat(text)
  if (/^(true|false)$/i.test(text)) return text.toLowerCase() === 'true'
  return operator === 'contains' ? text.replace(/^%|%$/g, '') : text
}

/** Parses one `field operator value` filter. Anything else searches every column. */
export function parseSimpleQuery(query: string, availableColumns: string[]): FilterGroup | null {
  const text = query.trim()
  if (!text) return null

  for (const [source, operator] of QUERY_OPERATORS) {
    const takesValue = operator !== 'is_null' && operator !== 'is_not_null'
    const match = text.match(new RegExp(`^([\\w.]+)${source}${takesValue ? '(.+)' : ''}$`, 'i'))
    if (!match) continue

    const column =
      availableColumns.find((c) => c === match[1] || c.endsWith(`.${match[1]}`)) ?? `data.${match[1]}`
    return {
      id: crypto.randomUUID(),
      logic: 'AND',
      filters: [
        {
          id: crypto.randomUUID(),
          column,
          operator,
          value: takesValue ? parseQueryValue(match[2], operator) : null,
        },
      ],
    }
  }

  return createTextSearchFilter(text, availableColumns)
}

// Serialize filter group to display string
export function filterGroupToString(group: FilterGroup): string {
  const parts = group.filters.map((filter) => {
    if ('logic' in filter) {
      return `(${filterGroupToString(filter as FilterGroup)})`
    }
    const f = filter as SearchFilter
    const colName = f.column.replace(/^data\./, '')
    if (f.operator === 'is_null') return `${colName} is null`
    if (f.operator === 'is_not_null') return `${colName} is not null`
    if (f.operator === 'between') return `${colName} between ${f.value} and ${f.valueEnd}`
    
    const opSymbols: Record<string, string> = {
      equals: '=',
      not_equals: '!=',
      contains: 'contains',
      not_contains: 'not contains',
      starts_with: 'starts with',
      ends_with: 'ends with',
      greater_than: '>',
      greater_equal: '>=',
      less_than: '<',
      less_equal: '<=',
    }
    
    return `${colName} ${opSymbols[f.operator] || f.operator} "${f.value}"`
  })
  
  return parts.join(` ${group.logic.toLowerCase()} `)
}
