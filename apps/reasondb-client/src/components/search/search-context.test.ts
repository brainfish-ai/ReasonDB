import { describe, expect, it } from 'vitest'
import type { ColumnInfo } from '@/lib/filter-types'
import { detectSearchContext, getSuggestions, validateQuery } from './search-context'

const columns: ColumnInfo[] = [
  { name: 'title', type: 'text', path: 'data.title' },
  { name: 'total_nodes', type: 'number', path: 'data.total_nodes' },
  { name: 'metadata.region', type: 'text', path: 'data.metadata.region' },
]

const suggest = (input: string, values?: string[]) =>
  getSuggestions(input, detectSearchContext(input, columns), columns, values)

describe('search context', () => {
  it('moves from field to operator to value as the user types', () => {
    expect(detectSearchContext('tit', columns).kind).toBe('column')
    expect(detectSearchContext('title ', columns).kind).toBe('operator')
    expect(detectSearchContext('title con', columns).kind).toBe('operator')
    expect(detectSearchContext('title contains ', columns).kind).toBe('value')
    expect(detectSearchContext('total_nodes>=1', columns)).toMatchObject({ kind: 'value', prefix: '1' })
  })

  it('treats a phrase as plain text even when it starts with a word', () => {
    expect(detectSearchContext('renewal contract', columns).kind).toBe('text')
  })

  it('only offers operators the field supports', () => {
    expect(suggest('total_nodes ').map((item) => item.label)).not.toContain('contains')
    expect(suggest('title ').map((item) => item.label)).not.toContain('>')
  })

  it('completes values without doubling an opening quote', () => {
    expect(suggest('metadata.region = "New', ['New York'])[0]).toMatchObject({
      text: 'metadata.region = "New York"',
      complete: true,
    })
    expect(suggest('metadata.region = "New York"', ['New York'])[0].text).toBe('metadata.region = "New York"')
    expect(suggest('metadata.region = e', ['emea'])[0].text).toBe('metadata.region = emea')
  })

  it('explains filters that cannot run', () => {
    expect(validateQuery('title contains', columns)).toBe('Add a value after the operator.')
    expect(validateQuery('titel = "a"', columns)).toBe('No field named "titel".')
    expect(validateQuery('title contains "policy"', columns)).toBeNull()
    expect(validateQuery('renewal contract', columns)).toBeNull()
  })
})
