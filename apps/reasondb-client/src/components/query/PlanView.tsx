import type { QueryResult } from '@/lib/api'
import { cn } from '@/lib/utils'

const STEP_NAMES: Record<string, string> = {
  TableScan: 'Table scan',
  BM25Search: 'Text search',
  LLMReason: 'LLM reasoning',
  Filter: 'Filter',
  GroupBy: 'Group',
  Aggregate: 'Aggregate',
  Sort: 'Sort',
  Limit: 'Limit',
}

const splitWords = (name: string) => name.replace(/([a-z0-9])([A-Z])/g, '$1 $2')

/** EXPLAIN: the steps in the order the server runs them, with the weight it gives each one. */
export function PlanView({ result }: { result: QueryResult }) {
  const { steps, indexes_used: indexes } = result.plan!
  const total = steps.reduce((sum, step) => sum + step.estimated_cost, 0)
  const highest = Math.max(1, ...steps.map((step) => step.estimated_cost))

  return (
    <div className="h-full overflow-auto">
      <table className="w-full border-separate border-spacing-0 text-left text-[13px]">
        <thead>
          <tr className="text-xs text-overlay-0 [&>th]:sticky [&>th]:top-0 [&>th]:h-8 [&>th]:border-b [&>th]:border-border [&>th]:bg-mantle [&>th]:font-medium">
            <th scope="col" className="w-10 pl-4">
              <span className="sr-only">Order</span>
            </th>
            <th scope="col" className="w-32 pr-3 sm:w-44">
              Step
            </th>
            <th scope="col" className="pr-3">
              What it does
            </th>
            <th scope="col" colSpan={2} className="w-px whitespace-nowrap pr-4 text-right">
              Relative cost
            </th>
          </tr>
        </thead>
        <tbody>
          {steps.map((step, index) => {
            const usesLlm = step.step_type === 'LLMReason'
            return (
              <tr key={index} className="align-top [&>td]:border-b [&>td]:border-border/70 [&>td]:py-2 [&>td]:leading-5">
                <td className="pl-4 tabular-nums text-overlay-0">{index + 1}</td>
                <td className={cn('pr-3 font-medium', usesLlm ? 'text-decision' : 'text-text')}>
                  {STEP_NAMES[step.step_type] ?? splitWords(step.step_type)}
                </td>
                <td className="pr-3 text-subtext-0 [overflow-wrap:anywhere]">
                  {step.step_type === 'TableScan' && result.table
                    ? `Read the documents in ${result.table}`
                    : step.description}
                </td>
                <td className="w-28 max-sm:hidden">
                  <span className="mt-2 block h-1 w-28 overflow-hidden rounded-sm bg-surface-1" aria-hidden="true">
                    <span
                      className={cn('block h-full', usesLlm ? 'bg-decision' : 'bg-query')}
                      style={{ width: `${(step.estimated_cost / highest) * 100}%` }}
                    />
                  </span>
                </td>
                <td className="w-14 pr-4 text-right tabular-nums text-text">{step.estimated_cost}</td>
              </tr>
            )
          })}
        </tbody>
        <tfoot>
          <tr className="text-overlay-0 [&>td]:py-2 [&>td]:leading-5">
            <td />
            <td className="pr-3">{indexes.length === 1 ? 'Index' : 'Indexes'}</td>
            <td className="pr-3 font-mono text-xs leading-5 [overflow-wrap:anywhere]">{indexes.join(', ') || 'None'}</td>
            <td className="text-right max-sm:hidden">Total</td>
            <td className="pr-4 text-right tabular-nums text-text">{total}</td>
          </tr>
        </tfoot>
      </table>
    </div>
  )
}
