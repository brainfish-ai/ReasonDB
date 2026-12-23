import { useMemo, useState } from 'react'
import { ArrowsLeftRight, BracketsCurly, MagnifyingGlass } from '@phosphor-icons/react'
import { Disclosure } from '@/components/ui/Disclosure'
import { EmptyState } from '@/components/ui/EmptyState'
import { IconButton } from '@/components/ui/IconButton'
import { Input } from '@/components/ui/Input'
import type { TreeNode } from '@/lib/api'
import { withoutTitleHeading } from '@/lib/format'
import { SyntaxViewer } from './SyntaxViewer'
import { collectLeaves, collectNodes, findNodeLine, getReferences, splitMatches } from './node-tree'

function Highlighted({ text, query }: { text: string; query: string }) {
  return splitMatches(text, query).map((part, index) =>
    part.isMatch ? (
      <mark key={index} className="rounded-sm bg-decision/25 text-text">
        {part.text}
      </mark>
    ) : (
      part.text
    ),
  )
}

function Section({
  node,
  query,
  references,
  onShowSource,
}: {
  node: TreeNode
  query: string
  references: TreeNode[]
  onShowSource: () => void
}) {
  return (
    // content-visibility keeps documents with thousands of sections cheap to scroll.
    <li className="group px-4 py-3 [contain-intrinsic-size:auto_160px] [content-visibility:auto]">
      <div className="flex items-start gap-2">
        <h3 className="min-w-0 flex-1 break-words text-[13px] font-medium leading-6 text-text">
          <Highlighted text={node.title} query={query} />
        </h3>
        <IconButton
          size="sm"
          label="Show in JSON"
          onClick={onShowSource}
          className="opacity-0 focus-visible:opacity-100 group-hover:opacity-100"
        >
          <BracketsCurly size={14} aria-hidden="true" />
        </IconButton>
      </div>
      {node.content ? (
        <p className="whitespace-pre-wrap break-words text-[13px] leading-5 text-subtext-0">
          <Highlighted text={withoutTitleHeading(node.content, node.title)} query={query} />
        </p>
      ) : (
        <p className="text-[13px] leading-5 text-overlay-0">No content</p>
      )}
      {references.length > 0 && (
        <div className="mt-3">
          <h4 className="text-xs font-medium text-overlay-0">References</h4>
          <ul className="-mx-4">
            {references.map((reference) => (
              <li key={reference.id}>
                <Disclosure label={reference.title}>
                  <p className="whitespace-pre-wrap break-words pb-3 pl-9 pr-4 text-[13px] leading-5 text-subtext-0">
                    {reference.content?.trim() || reference.summary}
                  </p>
                </Disclosure>
              </li>
            ))}
          </ul>
        </div>
      )}
    </li>
  )
}

export function NodeViewer({ tree }: { tree: TreeNode }) {
  const [view, setView] = useState<'sections' | 'json'>('sections')
  const [search, setSearch] = useState('')
  const [onlyReferences, setOnlyReferences] = useState(false)
  const [highlightedLine, setHighlightedLine] = useState<number | null>(null)

  const leaves = useMemo(() => collectLeaves(tree), [tree])
  const nodes = useMemo(() => collectNodes(tree), [tree])
  const json = useMemo(() => JSON.stringify(tree, null, 2), [tree])
  const hasReferences = leaves.some((leaf) => getReferences(leaf, nodes).length > 0)

  const query = search.trim()
  const visible = useMemo(() => {
    const needle = query.toLowerCase()
    return leaves.filter(
      (leaf) =>
        (!onlyReferences || getReferences(leaf, nodes).length > 0) &&
        (!needle ||
          [leaf.title, leaf.content, leaf.summary].some((text) => text?.toLowerCase().includes(needle))),
    )
  }, [leaves, nodes, query, onlyReferences])

  const showInJson = (node: TreeNode) => {
    setHighlightedLine(findNodeLine(json, node.id))
    setView('json')
  }

  return (
    <div className="flex h-full flex-col">
      <div className="flex h-11 shrink-0 items-center gap-1 border-b border-border pl-4 pr-2">
        <div className="relative mr-1 min-w-0 flex-1">
          <MagnifyingGlass
            size={14}
            className="pointer-events-none absolute left-2 top-1/2 -translate-y-1/2 text-overlay-0"
            aria-hidden="true"
          />
          <Input
            type="search"
            aria-label="Search sections"
            placeholder="Search sections"
            value={search}
            onChange={(event) => {
              setSearch(event.target.value)
              setView('sections')
            }}
            className="h-7 pl-7 text-xs"
          />
        </div>
        {hasReferences && (
          <IconButton
            label="Only sections with references"
            active={onlyReferences}
            aria-pressed={onlyReferences}
            onClick={() => {
              setOnlyReferences(!onlyReferences)
              setView('sections')
            }}
          >
            <ArrowsLeftRight size={14} aria-hidden="true" />
          </IconButton>
        )}
        <IconButton
          label="View as JSON"
          active={view === 'json'}
          aria-pressed={view === 'json'}
          onClick={() => setView(view === 'json' ? 'sections' : 'json')}
        >
          <BracketsCurly size={14} aria-hidden="true" />
        </IconButton>
      </div>

      {view === 'json' ? (
        <SyntaxViewer content={json} language="json" highlightedLine={highlightedLine} />
      ) : (
        <div className="min-h-0 flex-1 overflow-auto">
          {(query || onlyReferences) && visible.length > 0 && (
            <p className="px-4 pt-3 text-xs tabular-nums text-overlay-0" role="status">
              {visible.length.toLocaleString()} of {leaves.length.toLocaleString()} sections
            </p>
          )}
          {visible.length > 0 ? (
            <ul className="divide-y divide-border">
              {visible.map((node) => (
                <Section
                  key={node.id}
                  node={node}
                  query={query}
                  references={getReferences(node, nodes)}
                  onShowSource={() => showInJson(node)}
                />
              ))}
            </ul>
          ) : (
            <EmptyState title={leaves.length === 0 ? 'No sections' : 'No matching sections'} />
          )}
        </div>
      )}
    </div>
  )
}
