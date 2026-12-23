import { useState, useMemo, useRef, useCallback, useEffect } from 'react'
import { useVirtualizer } from '@tanstack/react-virtual'
import { CaretDown, CaretRight } from '@phosphor-icons/react'
import { cn } from '@/lib/utils'

export interface SyntaxViewerProps {
  content: string
  language?: 'json' | 'text'
  lineNumbers?: boolean
  className?: string
  maxHeight?: string
  onLineClick?: (lineNumber: number) => void
  /** 1-based line to mark and scroll into view. */
  highlightedLine?: number | null
}

interface Token {
  text: string
  className: string
}

const JSON_PATTERNS: [RegExp, string][] = [
  [/^("(?:[^"\\]|\\.)*"\s*:)/, 'text-blue'],
  [/^("(?:[^"\\]|\\.)*")/, 'text-green'],
  [/^(-?\d+(?:\.\d+)?(?:[eE][+-]?\d+)?)/, 'text-peach'],
  [/^(true|false)/, 'text-peach'],
  [/^(null)/, 'text-overlay-0'],
  [/^([{}[\],])/, 'text-overlay-1'],
  [/^(:)/, 'text-overlay-1'],
  [/^(\s+)/, ''],
]

function tokenizeLine(line: string): Token[] {
  const tokens: Token[] = []
  let remaining = line

  while (remaining.length > 0) {
    let matched = false
    for (const [pattern, className] of JSON_PATTERNS) {
      const m = remaining.match(pattern)
      if (m) {
        tokens.push({ text: m[1], className })
        remaining = remaining.slice(m[1].length)
        matched = true
        break
      }
    }
    if (!matched) {
      tokens.push({ text: remaining[0], className: 'text-text' })
      remaining = remaining.slice(1)
    }
  }

  return tokens
}

const LINE_HEIGHT = 20

export function SyntaxViewer({
  content,
  language = 'json',
  lineNumbers = true,
  className,
  maxHeight,
  onLineClick,
  highlightedLine,
}: SyntaxViewerProps) {
  const parentRef = useRef<HTMLDivElement>(null)
  const lines = useMemo(() => content.split('\n'), [content])
  const gutterWidth = useMemo(() => `${String(lines.length).length + 1}ch`, [lines.length])

  const [collapsedRanges, setCollapsedRanges] = useState<Set<number>>(new Set())

  const foldableLines = useMemo(() => {
    const foldable = new Map<number, number>()
    if (language !== 'json') return foldable

    const stack: number[] = []
    for (let i = 0; i < lines.length; i++) {
      const trimmed = lines[i].trimEnd()
      const lastChar = trimmed[trimmed.length - 1]
      if (lastChar === '{' || lastChar === '[') {
        stack.push(i)
      } else if (trimmed.match(/^\s*[}\]],?\s*$/)) {
        const start = stack.pop()
        if (start !== undefined && i - start > 1) {
          foldable.set(start, i)
        }
      }
    }
    return foldable
  }, [lines, language])

  const visibleLineIndices = useMemo(() => {
    const visible: number[] = []
    let skip = -1
    for (let i = 0; i < lines.length; i++) {
      if (i <= skip) continue
      visible.push(i)
      if (collapsedRanges.has(i)) {
        const endLine = foldableLines.get(i)
        if (endLine !== undefined) {
          skip = endLine
        }
      }
    }
    return visible
  }, [lines, collapsedRanges, foldableLines])

  const virtualizer = useVirtualizer({
    count: visibleLineIndices.length,
    getScrollElement: () => parentRef.current,
    estimateSize: () => LINE_HEIGHT,
    overscan: 20,
  })

  useEffect(() => {
    if (!highlightedLine) return
    const index = visibleLineIndices.indexOf(highlightedLine - 1)
    if (index >= 0) virtualizer.scrollToIndex(index, { align: 'auto' })
    // Only a new target should scroll, not folding or a resize.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [highlightedLine])

  const toggleFold = useCallback((lineIndex: number) => {
    setCollapsedRanges((prev) => {
      const next = new Set(prev)
      if (next.has(lineIndex)) {
        next.delete(lineIndex)
      } else {
        next.add(lineIndex)
      }
      return next
    })
  }, [])

  const tokenizedLines = useMemo(() => {
    if (language !== 'json') return null
    const map = new Map<number, Token[]>()
    for (const idx of visibleLineIndices) {
      map.set(idx, tokenizeLine(lines[idx]))
    }
    return map
  }, [lines, visibleLineIndices, language])

  return (
    <div
      ref={parentRef}
      className={cn(
        'overflow-auto bg-base py-2 font-mono text-[12.5px] leading-5 text-text',
        className,
      )}
      style={{
        maxHeight: maxHeight ?? '100%',
        height: '100%',
      }}
    >
      <div
        style={{
          height: `${virtualizer.getTotalSize()}px`,
          width: '100%',
          position: 'relative',
        }}
      >
        {virtualizer.getVirtualItems().map((virtualRow) => {
          const lineIdx = visibleLineIndices[virtualRow.index]
          const line = lines[lineIdx]
          const isFoldable = foldableLines.has(lineIdx)
          const isCollapsed = collapsedRanges.has(lineIdx)
          const tokens = tokenizedLines?.get(lineIdx)

          return (
            <div
              key={virtualRow.index}
              style={{
                position: 'absolute',
                top: 0,
                left: 0,
                width: '100%',
                height: `${virtualRow.size}px`,
                transform: `translateY(${virtualRow.start}px)`,
              }}
              className={cn(
                'flex',
                highlightedLine === lineIdx + 1 ? 'bg-selected' : onLineClick && 'hover:bg-surface-0',
              )}
              onClick={() => onLineClick?.(lineIdx + 1)}
            >
              {lineNumbers && (
                <span
                  className="box-content shrink-0 select-none pl-2 pr-2 text-right text-overlay-0"
                  style={{ width: gutterWidth }}
                >
                  {lineIdx + 1}
                </span>
              )}
              <span className="w-5 shrink-0 select-none">
                {isFoldable && (
                  <button
                    onClick={(e) => { e.stopPropagation(); toggleFold(lineIdx) }}
                    className="focus-inset flex h-full w-full items-center justify-center text-overlay-0 hover:text-text"
                    aria-label={isCollapsed ? 'Expand' : 'Collapse'}
                  >
                    {isCollapsed ? (
                      <CaretRight size={10} weight="bold" aria-hidden="true" />
                    ) : (
                      <CaretDown size={10} weight="bold" aria-hidden="true" />
                    )}
                  </button>
                )}
              </span>
              <span className="flex-1 whitespace-pre overflow-hidden text-ellipsis pr-4">
                {tokens ? (
                  <>
                    {tokens.map((tok, i) => (
                      <span key={i} className={tok.className}>{tok.text}</span>
                    ))}
                    {isCollapsed && (
                      <span className="text-overlay-0"> … </span>
                    )}
                  </>
                ) : (
                  line
                )}
              </span>
            </div>
          )
        })}
      </div>
    </div>
  )
}
