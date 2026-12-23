import type { ReactNode } from 'react'
import { Disclosure } from '@/components/ui/Disclosure'
import { formatDuration } from '@/lib/format'
import { cn } from '@/lib/utils'
import type { BeamDocumentTrace, LeafVerificationTrace, QueryTrace } from '@/lib/api'

const percent = (value: number) => `${Math.round(value * 100)}%`
const plural = (count: number, noun: string) => `${count.toLocaleString()} ${count === 1 ? noun : `${noun}s`}`

function Value({ children }: { children: ReactNode }) {
  return <span className="shrink-0 tabular-nums text-overlay-0">{children}</span>
}

function Phase({
  label,
  value,
  share,
  barClass,
  children,
}: {
  label: string
  value: string
  /** Fraction of the starting candidates that reached this phase. */
  share?: number
  barClass?: string
  children?: ReactNode
}) {
  return (
    <li>
      <Disclosure
        className="min-h-9"
        label={<span className="font-medium">{label}</span>}
        trailing={
          <>
            {share !== undefined && (
              <span className="h-1 w-24 shrink-0 overflow-hidden rounded-sm bg-surface-1" aria-hidden="true">
                <span
                  className={cn('block h-full', barClass)}
                  style={{ width: `${Math.min(100, Math.max(share * 100, share > 0 ? 3 : 0))}%` }}
                />
              </span>
            )}
            <span className="w-44 shrink-0 text-right text-xs tabular-nums text-subtext-0">{value}</span>
          </>
        }
      >
        {children && <ul className="pb-2 text-xs">{children}</ul>}
      </Disclosure>
    </li>
  )
}

function Detail({ label, value, note }: { label: ReactNode; value?: ReactNode; note?: ReactNode }) {
  return (
    <li className="py-1 pl-9 pr-4 leading-5">
      <div className="flex gap-3">
        <span className="min-w-0 flex-1 truncate text-text">{label}</span>
        {value && <Value>{value}</Value>}
      </div>
      {note && <p className="max-w-prose text-overlay-0">{note}</p>}
    </li>
  )
}

function Leaf({ leaf }: { leaf: LeafVerificationTrace }) {
  const path = leaf.path.join(' / ')
  return (
    <li>
      <Disclosure
        className="min-h-7 py-1 pl-14 text-xs"
        label={
          <span className={cn('block truncate', !leaf.is_relevant && 'text-overlay-0')} title={path || undefined}>
            {leaf.node_title}
          </span>
        }
        trailing={
          <>
            <Value>{leaf.is_relevant ? 'relevant' : 'not relevant'}</Value>
            <span className="w-9 shrink-0 text-right tabular-nums text-subtext-0">{percent(leaf.confidence)}</span>
          </>
        }
      >
        {leaf.reasoning_steps.length > 0 && (
          <ol className="pb-2 pl-[4.75rem] pr-4">
            {leaf.reasoning_steps.map((step, index) => (
              <li key={index} className="py-1 leading-5">
                <div className="flex gap-3">
                  <span className="min-w-0 flex-1 truncate text-subtext-0">
                    <span className="tabular-nums text-overlay-0">{index + 1}</span> {step.node_title}
                  </span>
                  <Value>{percent(step.confidence)}</Value>
                </div>
                {step.decision && <p className="max-w-prose text-overlay-0">{step.decision}</p>}
              </li>
            ))}
          </ol>
        )}
      </Disclosure>
    </li>
  )
}

function BeamDocument({ doc }: { doc: BeamDocumentTrace }) {
  const matches = doc.relevant_leaves.filter((leaf) => leaf.is_relevant).length
  return (
    <li>
      <Disclosure
        className="min-h-7 py-1 pl-9 text-xs"
        label={<span className="block truncate">{doc.document_title}</span>}
        trailing={
          <Value>
            {matches} matched, {doc.nodes_visited} visited, {doc.nodes_pruned} pruned, {plural(doc.llm_calls, 'LLM call')}
          </Value>
        }
      >
        {doc.relevant_leaves.length > 0 && (
          <ul>
            {doc.relevant_leaves.map((leaf, index) => (
              <Leaf key={leaf.node_id || index} leaf={leaf} />
            ))}
          </ul>
        )}
      </Disclosure>
    </li>
  )
}

/** Where candidates were dropped on the way to the final results, one row per phase. */
export function TraceViewer({ trace }: { trace: QueryTrace }) {
  const { bm25_selection: selection, structural_filter: structure, llm_ranking: ranking, beam_reasoning: beam } = trace
  const subQueries = trace.decomposition?.sub_queries ?? []
  const llmCalls = beam.total_llm_calls + (ranking.skipped_llm ? 0 : 1)
  const share = (count: number) => (selection.total_candidates > 0 ? count / selection.total_candidates : 0)

  return (
    <div className="h-full overflow-auto bg-base">
      <p className="flex h-9 items-center gap-3 border-b border-border px-4 text-xs tabular-nums text-overlay-0">
        <span className="text-subtext-0">{formatDuration(trace.duration_ms)}</span>
        <span>{plural(llmCalls, 'LLM call')}</span>
        <span>{plural(trace.final_results.length, 'result')}</span>
      </p>

      <ol className="divide-y divide-border">
        <Phase label="Split question" value={subQueries.length === 0 ? 'Skipped' : plural(subQueries.length, 'part')}>
          {subQueries.length > 0 &&
            subQueries.map((query, index) => (
              <Detail key={index} label={query.text} value={plural(query.bm25_hits, 'hit')} note={query.rationale} />
            ))}
        </Phase>
        <Phase
          label="Text search"
          value={plural(selection.total_candidates, 'candidate')}
          share={share(selection.total_candidates)}
          barClass="bg-ingest"
        >
          {selection.hits.length > 0 &&
            selection.hits.map((hit, index) => (
              <Detail
                key={index}
                label={hit.document_title}
                value={`${plural(hit.matched_node_count, 'node')}, score ${hit.score.toFixed(3)}`}
              />
            ))}
        </Phase>
        <Phase
          label="Structure filter"
          value={`${structure.filtered_count.toLocaleString()} kept`}
          share={share(structure.filtered_count)}
          barClass="bg-ingest"
        >
          {structure.scores.length > 0 &&
            structure.scores.map((score, index) => (
              <Detail
                key={index}
                label={score.document_title}
                value={`score ${score.combined_score.toFixed(3)}`}
                note={score.matched_sections.length > 0 && score.matched_sections.join(', ')}
              />
            ))}
        </Phase>
        <Phase
          label="LLM ranking"
          value={
            ranking.skipped_llm ? 'Skipped' : `${ranking.selected_count} of ${ranking.input_count} selected`
          }
          share={ranking.skipped_llm ? undefined : share(ranking.selected_count)}
          barClass="bg-decision"
        >
          {!ranking.skipped_llm &&
            ranking.rankings.length > 0 &&
            ranking.rankings.map((document, index) => (
              <Detail
                key={index}
                label={document.document_title}
                value={percent(document.relevance)}
                note={document.reasoning}
              />
            ))}
        </Phase>
        <Phase
          label="Beam reasoning"
          value={`${plural(beam.documents_processed, 'document')}, ${plural(beam.total_llm_calls, 'LLM call')}`}
          share={share(beam.documents_processed)}
          barClass="bg-query"
        >
          {beam.documents.length > 0 &&
            beam.documents.map((document, index) => (
              <BeamDocument key={document.document_id || index} doc={document} />
            ))}
        </Phase>
      </ol>
    </div>
  )
}
