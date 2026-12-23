import { useEffect, useRef, useState } from 'react'
import { Check, Copy } from '@phosphor-icons/react'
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
    <div className="mt-2 flex h-8 items-center overflow-hidden rounded border border-border bg-base">
      <code
        tabIndex={0}
        aria-label="Server setting"
        className="focus-inset scrollbar-none flex h-full min-w-0 flex-1 select-all items-center overflow-x-auto whitespace-nowrap px-2.5 font-mono text-xs text-text"
      >
        {text}
      </code>
      <button
        type="button"
        onClick={copy}
        className="focus-inset flex h-full w-20 shrink-0 items-center justify-center gap-1.5 border-l border-border text-xs font-medium text-subtext-0 transition-colors duration-100 hover:bg-surface-0 hover:text-text"
      >
        {copied ? (
          <Check size={12} className="text-query" aria-hidden="true" />
        ) : (
          <Copy size={12} aria-hidden="true" />
        )}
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
