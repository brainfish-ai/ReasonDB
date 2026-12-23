import type { TreeNode } from '@/lib/api'

export function collectLeaves(node: TreeNode): TreeNode[] {
  return node.is_leaf ? [node] : (node.children ?? []).flatMap(collectLeaves)
}

export function collectNodes(node: TreeNode, nodes = new Map<string, TreeNode>()): Map<string, TreeNode> {
  nodes.set(node.id, node)
  for (const child of node.children ?? []) collectNodes(child, nodes)
  return nodes
}

/** Referenced sections worth reading. Form fields filled with "N/A" are skipped. */
export function getReferences(node: TreeNode, nodes: Map<string, TreeNode>): TreeNode[] {
  return (node.cross_ref_node_ids ?? []).flatMap((id) => {
    const reference = nodes.get(id)
    if (!reference) return []
    const text = reference.content ?? reference.summary ?? ''
    const meaningful = text.split(/\s+/).filter((word) => word.toLowerCase() !== 'n/a').join('')
    return meaningful.length >= 20 ? [reference] : []
  })
}

/** 1-based line where the node starts in the pretty-printed tree. */
export function findNodeLine(json: string, id: string): number | null {
  const index = json.split('\n').findIndex((line) => line.includes(`"id": ${JSON.stringify(id)}`))
  return index === -1 ? null : index + 1
}

export function splitMatches(text: string, query: string): { text: string; isMatch: boolean }[] {
  if (!query) return [{ text, isMatch: false }]
  const pattern = new RegExp(`(${query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')})`, 'gi')
  // split() with one capture group alternates plain text and matches.
  return text.split(pattern).map((part, index) => ({ text: part, isMatch: index % 2 === 1 }))
}
