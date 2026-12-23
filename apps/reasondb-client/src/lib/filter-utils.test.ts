import { describe, expect, it } from 'vitest'
import type { FilterGroup } from './filter-types'
import { completeFilters, evaluateFilter, filterDocuments, filterGroupToString, parseSimpleQuery } from './filter-utils'

const columns = ['data.title', 'data.total_nodes', 'data.metadata.region']
const docs = [
  { data: { title: "Driver's policy", total_nodes: 12, metadata: { region: 'emea' } } },
  { data: { title: 'Home policy', total_nodes: 5, metadata: {} } },
]

const titles = (query: string) =>
  filterDocuments(docs, parseSimpleQuery(query, columns)).map((doc) => doc.data.title)

describe('parseSimpleQuery', () => {
  it.each([
    ['title starts with "home"', ['Home policy']],
    ['title ends with policy', ["Driver's policy", 'Home policy']],
    ['title contains "driver\'s"', ["Driver's policy"]],
    ['total_nodes >= 12', ["Driver's policy"]],
    ['total_nodes<12', ['Home policy']],
    ['metadata.region = emea', ["Driver's policy"]],
    ['metadata.region is null', ['Home policy']],
    ['home', ['Home policy']],
  ])('runs %s', (query, expected) => {
    expect(titles(query)).toEqual(expected)
  })

  it('describes a filter in the syntax the search field accepts', () => {
    expect(filterGroupToString(parseSimpleQuery('metadata.region = emea', columns)!)).toBe(
      'metadata.region = "emea"',
    )
  })
})

describe('completeFilters', () => {
  const empty = { id: '2', column: 'data.title', operator: 'equals' as const, value: '' }
  const group = (filters: FilterGroup['filters'], logic: FilterGroup['logic'] = 'AND'): FilterGroup => ({
    id: 'group',
    logic,
    filters,
  })

  it('ignores unfinished conditions and empty groups', () => {
    const done = { id: '1', column: 'data.total_nodes', operator: 'equals' as const, value: 5 }
    expect(completeFilters(group([done, empty, group([], 'OR')]))).toEqual(group([done]))
    expect(filterDocuments(docs, group([done, empty, group([], 'OR')]))).toEqual([docs[1]])
    expect(filterDocuments(docs, group([done, empty], 'OR'))).toEqual([docs[1]])
  })

  it('leaves the table alone until something is complete', () => {
    expect(filterDocuments(docs, group([empty]))).toEqual(docs)
  })
})

describe('evaluateFilter', () => {
  it('finds keys whatever their case', () => {
    const filter = { id: '1', column: 'data.metadata', operator: 'has_key' as const, value: 'renewalDate' }
    expect(evaluateFilter({ renewalDate: '2026-01-01' }, filter)).toBe(true)
    expect(evaluateFilter({ region: 'emea' }, filter)).toBe(false)
  })

  it('looks inside objects and arrays for "not contains"', () => {
    const filter = { id: '1', column: 'data.metadata', operator: 'not_contains' as const, value: 'emea' }
    expect(evaluateFilter({ region: 'emea' }, filter)).toBe(false)
    expect(evaluateFilter(['apac'], filter)).toBe(true)
  })
})
