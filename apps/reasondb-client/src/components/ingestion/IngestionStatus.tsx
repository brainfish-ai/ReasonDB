import { useEffect, useState } from 'react'
import * as Popover from '@radix-ui/react-popover'
import { ArrowCounterClockwise, CheckCircle, CircleNotch, Clock, WarningCircle, X } from '@phosphor-icons/react'
import { Button } from '@/components/ui/Button'
import { IconButton } from '@/components/ui/IconButton'
import { useIngestionStore, type IngestionJob } from '@/stores/ingestionStore'
import { formatDuration } from '@/lib/format'

const isDone = (job: IngestionJob) => job.status === 'success' || job.status === 'error'

function Elapsed({ since }: { since: number }) {
  const [elapsed, setElapsed] = useState(() => Date.now() - since)

  useEffect(() => {
    const interval = setInterval(() => setElapsed(Date.now() - since), 1000)
    return () => clearInterval(interval)
  }, [since])

  return <span className="tabular-nums">{formatDuration(elapsed)}</span>
}

function StatusIcon({ status }: { status: IngestionJob['status'] }) {
  if (status === 'ingesting') return <CircleNotch size={14} className="animate-spin text-ingest" aria-label="Ingesting" />
  if (status === 'success') return <CheckCircle size={14} className="text-query" aria-label="Done" />
  if (status === 'error') return <WarningCircle size={14} className="text-red" aria-label="Failed" />
  return <Clock size={14} className="text-overlay-0" aria-label="Queued" />
}

function JobDetail({ job }: { job: IngestionJob }) {
  if (job.status === 'ingesting') return job.progress || <Elapsed since={job.queuedAt} />
  if (job.status === 'success' && job.response) {
    return `${job.response.total_nodes} nodes in ${formatDuration(job.response.stats.total_time_ms)}`
  }
  if (job.status === 'error') return <span className="text-red">{job.error}</span>
  return job.status === 'queued' ? 'Queued' : 'Done'
}

function JobRow({ job }: { job: IngestionJob }) {
  const { retryJob, dismissJob } = useIngestionStore()

  return (
    <li className="flex items-start gap-2.5 py-2 pl-3 pr-2">
      <span className="mt-[3px] shrink-0">
        <StatusIcon status={job.status} />
      </span>
      <div className="min-w-0 flex-1">
        <p className="truncate text-[13px] leading-5 text-text" title={job.title}>
          {job.title}
        </p>
        <p className="line-clamp-2 break-words text-xs text-overlay-0">
          {job.tableName}, <JobDetail job={job} />
        </p>
      </div>
      {job.status === 'error' && (
        <IconButton size="sm" label={`Retry ${job.title}`} onClick={() => retryJob(job.id)}>
          <ArrowCounterClockwise size={12} aria-hidden="true" />
        </IconButton>
      )}
      {isDone(job) && (
        <IconButton size="sm" label={`Dismiss ${job.title}`} onClick={() => dismissJob(job.id)}>
          <X size={12} aria-hidden="true" />
        </IconButton>
      )}
    </li>
  )
}

function summarize(jobs: IngestionJob[]): { status: IngestionJob['status']; label: string } {
  const active = jobs.filter((job) => !isDone(job)).length
  const failed = jobs.filter((job) => job.status === 'error').length
  if (active > 0) return { status: 'ingesting', label: `Ingesting ${active}` }
  if (failed > 0) return { status: 'error', label: `${failed} failed` }
  return { status: 'success', label: `${jobs.length} ingested` }
}

/** Status bar entry for background ingestion. Opens the job list. */
export function IngestionStatus() {
  const { jobs, clearCompleted } = useIngestionStore()
  if (jobs.length === 0) return null

  const { status, label } = summarize(jobs)

  return (
    <Popover.Root>
      <Popover.Trigger className="focus-inset -mx-1.5 flex h-[23px] items-center gap-1.5 px-1.5 text-subtext-0 transition-colors duration-100 hover:bg-surface-1 hover:text-text data-[state=open]:bg-surface-1">
        <StatusIcon status={status} />
        <span role="status">{label}</span>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          side="top"
          align="end"
          sideOffset={6}
          collisionPadding={8}
          aria-label="Ingestion queue"
          className="z-50 w-80 rounded-lg border border-border bg-popover text-text shadow-lg"
        >
          <div className="flex h-9 items-center justify-between border-b border-border pl-3 pr-1.5">
            <h2 className="text-[13px] font-medium">Ingestion queue</h2>
            {jobs.some(isDone) && (
              <Button size="sm" variant="ghost" onClick={clearCompleted}>
                Clear finished
              </Button>
            )}
          </div>
          <ul className="max-h-64 divide-y divide-border overflow-auto">
            {jobs.map((job) => (
              <JobRow key={job.id} job={job} />
            ))}
          </ul>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  )
}
