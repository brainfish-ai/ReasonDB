import { useEffect, useRef, useState } from 'react'
import { Notice } from '@/components/ui/Notice'
import { isMixedContentRisk } from '@/lib/runtime'
import type { ConnectionStatus } from '@/lib/connection-check'

export function ConnectionNotice({ status }: { status: ConnectionStatus }) {
  return (
    <Notice kind={status.kind} title={status.title}>
      {(status.detail || status.corsSnippet) && (
        <>
          {status.detail && <p>{status.detail}</p>}
          {status.corsSnippet && <CopyableSnippet text={status.corsSnippet} />}
        </>
      )}
    </Notice>
  )
}

function CopyableSnippet({ text }: { text: string }) {
  const [name, value] = text.split(/(?<==)(.*)/s)
  const [copied, setCopied] = useState(false)
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => () => {
    if (timer.current) clearTimeout(timer.current)
  }, [])

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text)
    } catch {
      return
    }
    setCopied(true)
    if (timer.current) clearTimeout(timer.current)
    timer.current = setTimeout(() => setCopied(false), 2000)
  }

  return (
    <div className="mt-2 flex items-start gap-1 rounded bg-base py-1 pl-2.5 pr-1">
      <code className="min-w-0 flex-1 select-all [overflow-wrap:anywhere] py-0.5 font-mono text-xs leading-5 text-text">
        {name}
        <wbr />
        {value}
      </code>
      <button
        type="button"
        onClick={copy}
        className="h-6 w-14 shrink-0 rounded text-xs font-medium text-subtext-0 transition-colors duration-100 hover:bg-surface-1 hover:text-text"
      >
        <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
      </button>
    </div>
  )
}

export function MixedContentNotice({ target }: { target: { ssl: boolean; host: string } | null }) {
  if (!target || !isMixedContentRisk(target.ssl, target.host)) return null
  return (
    <Notice kind="warning" title="This page cannot call an http:// server">
      Browsers block plain HTTP from an HTTPS page, except to localhost. Put TLS in front of the server and use https://.
    </Notice>
  )
}
