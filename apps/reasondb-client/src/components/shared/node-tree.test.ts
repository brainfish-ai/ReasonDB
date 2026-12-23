import { describe, expect, it } from 'vitest'
import { collectLeaves, collectNodes, findNodeLine, getReferences, splitMatches } from './node-tree'
import type { TreeNode } from '@/lib/api'

const leaf = (id: string, content: string, refs?: string[]): TreeNode => ({
  id,
  title: id,
  summary: '',
  content,
  depth: 1,
  is_leaf: true,
  cross_ref_node_ids: refs,
  children: [],
})

const tree: TreeNode = {
  id: 'root',
  title: 'Policy',
  summary: '',
  depth: 0,
  is_leaf: false,
  children: [
    leaf('a', 'Water damage is covered up to the limit.', ['b', 'c', 'missing']),
    leaf('b', 'The limit is set in the schedule of cover.'),
    leaf('c', 'N/A N/A n/a'),
  ],
}

describe('node tree', () => {
  it('keeps references that exist and say something', () => {
    const [first] = collectLeaves(tree)
    expect(getReferences(first, collectNodes(tree)).map((node) => node.id)).toEqual(['b'])
  })

  it('finds a node in the printed JSON', () => {
    const json = JSON.stringify(tree, null, 2)
    const line = findNodeLine(json, 'b')
    expect(json.split('\n')[line! - 1]).toContain('"id": "b"')
    expect(findNodeLine(json, 'nope')).toBeNull()
  })

  it('splits text around case-insensitive matches and escapes patterns', () => {
    expect(splitMatches('Limit (max) limit', 'limit').filter((part) => part.isMatch)).toHaveLength(2)
    expect(splitMatches('Limit (max)', '(max)').find((part) => part.isMatch)?.text).toBe('(max)')
  })
})
