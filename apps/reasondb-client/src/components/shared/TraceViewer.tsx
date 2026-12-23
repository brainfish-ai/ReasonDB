import type { ReactNode } from 'react'
import { Disclosure } from '@/components/ui/Disclosure'
import { formatDuration, plural } from '@/lib/format'
import { cn } from '@/lib/utils'
import type { BeamDocumentTrace, FinalResultTrace, LeafVerificationTrace, QueryTrace } from '@/lib/api'

const percent = (value: number) => `${Math.round(value * 100)}%`

function Value({ children }: { children: ReactNode }) {
  return <span className="shrink-0 tabular-nums text-overlay-0">{children}</span>
}

interface PhaseProps {
  label: ReactNode
  value: string
  /** Fraction of the starting candidates that reached this phase. */
  share?: number
  barClass?: string
  time?: number
  defaultOpen?: boolean
  children?: ReactNode
}

function Phase({ label, value, share, barClass, time, defaultOpen, children }: PhaseProps) {
  return (
    <li>
      <Disclosure
        className="min-h-9"
        defaultOpen={defaultOpen}
        label={<span className="font-medium">{label}</span>}
        trailing={
          <>
            {share !== undefined && (
              <span className="h-1 w-24 shrink-0 overflow-hidden rounded-sm bg-surface-1 max-sm:hidden" aria-hidden="true">
                <span
                  className={cn('block h-full', barClass)}
                  style={{ width: `${Math.min(100, Math.max(share * 100, share > 0 ? 3 : 0))}%` }}
                />
              </span>
            )}
            <span className="shrink-0 text-right text-xs tabular-nums text-subtext-0 sm:w-44">{value}</span>
            <span className="w-12 shrink-0 text-right text-xs tabular-nums text-overlay-0 max-sm:hidden">
              {time ? formatDuration(time) : ''}
            </span>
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
            {!leaf.is_relevant && <Value>not relevant</Value>}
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

function BeamDocument({ doc, defaultOpen }: { doc: BeamDocumentTrace; defaultOpen: boolean }) {
  const matches = doc.relevant_leaves.filter((leaf) => leaf.is_relevant).length
  return (
    <li>
      <Disclosure
        className="min-h-7 py-1 pl-9 text-xs"
        defaultOpen={defaultOpen}
        label={<span className="block truncate">{doc.document_title}</span>}
        trailing={
          <Value>
            {matches} matched
            <span className="max-sm:hidden">
              , {doc.nodes_visited} visited, {doc.nodes_pruned} pruned, {plural(doc.llm_calls, 'LLM call')}
            </span>
          </Value>
        }
      >
        {doc.relevant_leaves.length > 0 && (
          <ul className="relative before:absolute before:inset-y-1 before:left-[2.625rem] before:w-px before:bg-border">
            {doc.relevant_leaves.map((leaf, index) => (
              <Leaf key={leaf.node_id || index} leaf={leaf} />
            ))}
          </ul>
        )}
      </Disclosure>
    </li>
  )
}

function Result({ result }: { result: FinalResultTrace }) {
  const parents = result.path[result.path.length - 1] === result.node_title ? result.path.slice(0, -1) : result.path
  const trail = [result.document_title, ...parents].filter((part, index, all) => part !== all[index - 1])
  return (
    <li className="flex gap-3 py-1 pl-9 pr-4 leading-5">
      <span className="min-w-0 flex-1 break-words">
        <span className="text-overlay-0">{trail.map((part) => `${part} / `)}</span>
        <span className="text-text">{result.node_title}</span>
      </span>
      <span className="shrink-0 tabular-nums text-text">{percent(result.confidence)}</span>
    </li>
  )
}

function Summary({ trace }: { trace: QueryTrace }) {
  const { llm_usage: usage, llm_ranking: ranking, beam_reasoning: beam } = trace
  // Without the provider's own count, ranking is one call and the rest is counted per document.
  const calls = usage?.calls ?? beam.total_llm_calls + (ranking.skipped_llm ? 0 : 1)
  const cost = usage?.estimated_cost_usd
  return (
    <div className="border-b border-border px-4 py-2.5">
      <p className="line-clamp-2 break-words text-[13px] font-medium leading-5 text-text">{trace.query}</p>
      <p className="mt-0.5 flex flex-wrap gap-x-4 text-xs leading-5 tabular-nums text-overlay-0">
        <span>{formatDuration(trace.duration_ms)}</span>
        <span>{plural(calls, 'LLM call')}</span>
        {usage && usage.input_tokens + usage.output_tokens > 0 && (
          <span>
            {usage.input_tokens.toLocaleString()} tokens in, {usage.output_tokens.toLocaleString()} out
          </span>
        )}
        {cost !== undefined && cost !== null && <span>${cost.toFixed(cost < 0.01 ? 4 : 2)}</span>}
      </p>
    </div>
  )
}

/** Where candidates were dropped on the way to the final results, one row per phase. */
export function TraceViewer({ trace }: { trace: QueryTrace }) {
  const {
    bm25_selection: selection,
    structural_filter: structure,
    llm_ranking: ranking,
    beam_reasoning: beam,
    rerank_cascade: cascade,
    sufficiency,
    expansion,
    stage_timings: timings,
    final_results: results,
  } = trace
  const subQueries = trace.decomposition?.sub_queries ?? []
  const share = (count: number) => (selection.total_candidates > 0 ? count / selection.total_candidates : 0)

  return (
    <div className="h-full overflow-auto bg-base">
      <Summary trace={trace} />
      <ol className="divide-y divide-border">
        <Phase
          label="Prepare question"
          value={expansion?.expanded ? 'Reworded' : plural(Math.max(1, subQueries.length), 'search', 'searches')}
          time={timings?.expansion_ms}
        >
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
          time={timings?.bm25_ms}
        >
          {selection.hits.length > 0 &&
            selection.hits.map((hit, index) => (
              <Detail
                key={index}
                label={hit.document_title}
                value={`${plural(hit.matched_node_count, 'section')}, score ${hit.score.toFixed(2)}`}
              />
            ))}
        </Phase>
        <Phase
          label="Structure filter"
          value={`${structure.filtered_count.toLocaleString()} kept`}
          share={share(structure.filtered_count)}
          barClass="bg-ingest"
          time={timings?.structural_ms}
        >
          {structure.scores.length > 0 &&
            structure.scores.map((score, index) => (
              <Detail
                key={index}
                label={score.document_title}
                value={`score ${score.combined_score.toFixed(2)}`}
                note={score.matched_sections.length > 0 && score.matched_sections.join(', ')}
              />
            ))}
        </Phase>
        {cascade?.enabled && (
          <Phase
            label="Decision model"
            value={`${cascade.escalated_to_llm} of ${cascade.candidates} sent to LLM`}
            barClass="bg-decision"
            share={share(cascade.candidates)}
            time={timings?.rerank_ms}
          />
        )}
        <Phase
          label="LLM ranking"
          value={ranking.skipped_llm ? 'Skipped' : `${ranking.selected_count} of ${ranking.input_count} selected`}
          share={ranking.skipped_llm ? undefined : share(ranking.selected_count)}
          barClass="bg-decision"
          time={timings?.ranking_ms}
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
          value={plural(beam.documents_processed, 'document read', 'documents read')}
          share={share(beam.documents_processed)}
          barClass="bg-query"
          time={timings?.llm_traversal_ms}
        >
          {beam.documents.length > 0 &&
            beam.documents.map((document, index) => (
              <BeamDocument key={document.document_id || index} doc={document} defaultOpen={index === 0} />
            ))}
        </Phase>
        {sufficiency?.checked && (
          <Phase
            label={sufficiency.abstained ? <span className="text-decision">Evidence check</span> : 'Evidence check'}
            value={`${sufficiency.sufficient ? 'Enough' : 'Not enough'}, best ${percent(sufficiency.best_confidence)}`}
          >
            {sufficiency.retried && <Detail label="Searched again with a reworded question before deciding." />}
          </Phase>
        )}
        <Phase
          label="Results"
          value={sufficiency?.abstained ? 'Withheld' : plural(results.length, 'section')}
          defaultOpen
        >
          {results.length > 0 &&
            results.map((result, index) => <Result key={`${result.node_id}-${index}`} result={result} />)}
        </Phase>
      </ol>
    </div>
  )
}
