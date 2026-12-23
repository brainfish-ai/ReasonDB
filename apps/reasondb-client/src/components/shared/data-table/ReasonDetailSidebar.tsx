import { useState } from 'react'
import { Code } from '@phosphor-icons/react'
import { Disclosure } from '@/components/ui/Disclosure'
import { Drawer } from '@/components/ui/Drawer'
import { IconButton } from '@/components/ui/IconButton'
import { Markdown } from '@/components/shared/Markdown'
import type { MatchedNodeResponse, ReasoningStepResponse } from '@/lib/api'

interface ReasonDetailSidebarProps {
  isOpen: boolean
  onClose: () => void
  documentTitle: string
  documentId: string
  confidence?: number
  matchedNodes: MatchedNodeResponse[]
}

const percent = (value: number) => `${Math.round(value * 100)}%`

function NodeText({ content, showSource }: { content: string; showSource: boolean }) {
  if (!showSource) return <Markdown>{content}</Markdown>
  return <pre className="whitespace-pre-wrap break-words font-mono text-xs leading-5 text-subtext-0">{content}</pre>
}

function ReasoningSteps({ steps }: { steps: ReasoningStepResponse[] }) {
  if (steps.length === 0) {
    return <p className="text-[13px] leading-5 text-overlay-0">Found by text match, so there are no reasoning steps.</p>
  }

  return (
    <ol className="space-y-3">
      {steps.map((step, index) => (
        <li key={index} className="flex gap-3 text-[13px] leading-5">
          <span className="w-3 shrink-0 text-right tabular-nums text-overlay-0">{index + 1}</span>
          <div className="min-w-0 flex-1">
            <div className="flex gap-3">
              <span className="min-w-0 flex-1 break-words text-text">{step.node_title}</span>
              <span className="shrink-0 tabular-nums text-overlay-0">{percent(step.confidence)}</span>
            </div>
            {step.decision && <p className="mt-0.5 text-overlay-0">{step.decision}</p>}
          </div>
        </li>
      ))}
    </ol>
  )
}

function MatchedNode({
  node,
  defaultOpen,
  showSource,
}: {
  node: MatchedNodeResponse
  defaultOpen: boolean
  showSource: boolean
}) {
  const references = node.cross_ref_sections ?? []

  return (
    <li>
      <Disclosure
        defaultOpen={defaultOpen}
        className="min-h-10"
        label={<span className="font-medium">{node.title}</span>}
        trailing={<span className="shrink-0 tabular-nums text-subtext-0">{percent(node.confidence)}</span>}
      >
        <div className="space-y-5 pb-5 pl-9 pr-4 pt-1">
          <div className="space-y-2">
            {node.path.length > 1 && (
              <p className="break-words text-xs leading-4 text-overlay-0">{node.path.join(' / ')}</p>
            )}
            <NodeText content={node.content} showSource={showSource} />
          </div>

          <section>
            <h4 className="mb-2 text-xs font-medium text-overlay-0">How it was found</h4>
            <ReasoningSteps steps={node.reasoning_trace ?? []} />
          </section>

          {references.length > 0 && (
            <section>
              <h4 className="mb-1 text-xs font-medium text-overlay-0">Cross references</h4>
              <ul className="-ml-4">
                {references.map((section, index) => (
                  <li key={section.node_id || index}>
                    <Disclosure label={section.title}>
                      <div className="pb-3 pl-9 pr-4">
                        <NodeText content={section.content} showSource={showSource} />
                      </div>
                    </Disclosure>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </Disclosure>
    </li>
  )
}

export function ReasonDetailSidebar({
  isOpen,
  onClose,
  documentTitle,
  documentId,
  confidence,
  matchedNodes,
}: ReasonDetailSidebarProps) {
  const [showSource, setShowSource] = useState(false)
  const count = matchedNodes.length

  return (
    <Drawer
      open={isOpen}
      onClose={onClose}
      title={documentTitle}
      defaultWidth={600}
      subtitle={
        <span className="tabular-nums">
          {count} matched {count === 1 ? 'section' : 'sections'}
          {confidence != null && `, ${percent(confidence)} confidence`}
        </span>
      }
      actions={
        <IconButton
          label="Show Markdown source"
          active={showSource}
          aria-pressed={showSource}
          onClick={() => setShowSource(!showSource)}
        >
          <Code size={14} aria-hidden="true" />
        </IconButton>
      }
    >
      <ul key={documentId} className="divide-y divide-border">
        {matchedNodes.map((node, index) => (
          <MatchedNode
            key={node.node_id || index}
            node={node}
            defaultOpen={index === 0}
            showSource={showSource}
          />
        ))}
      </ul>
    </Drawer>
  )
}
