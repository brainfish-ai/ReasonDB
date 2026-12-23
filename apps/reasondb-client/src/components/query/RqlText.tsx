import { useMemo } from 'react'
import { tokenizeRql, type RqlTokenType } from '@reasondb/rql-editor'

const TOKEN_CLASS: Partial<Record<RqlTokenType, string>> = {
  keyword: 'text-ingest',
  aggregate: 'text-decision',
  number: 'text-decision',
  string: 'text-query',
  comment: 'italic text-overlay-0',
}

/** A statement outside the editor, in the editor's colors. */
export function RqlText({ query }: { query: string }) {
  const parts = useMemo(() => {
    const result: { text: string; className?: string }[] = []
    let end = 0
    for (const token of tokenizeRql(query)) {
      if (token.start > end) result.push({ text: query.slice(end, token.start) })
      result.push({ text: token.text, className: TOKEN_CLASS[token.type] })
      end = token.end
    }
    return result
  }, [query])

  return parts.map((part, index) => (
    <span key={index} className={part.className}>
      {part.text}
    </span>
  ))
}
