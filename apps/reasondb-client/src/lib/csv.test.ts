import { describe, expect, it } from 'vitest'
import { toCsv, toTsv } from './csv'

describe('csv', () => {
  it('quotes commas, quotes, and line breaks', () => {
    expect(toCsv(['title', 'note'], [{ title: 'A, B', note: 'say "hi"\nbye' }])).toBe(
      'title,note\n"A, B","say ""hi""\nbye"',
    )
  })

  it('serializes objects and leaves missing values empty', () => {
    expect(toCsv(['tags', 'metadata', 'gone'], [{ tags: ['a'], metadata: null }])).toBe(
      'tags,metadata,gone\n"[""a""]",,',
    )
  })

  it('keeps one row per line when copying as TSV', () => {
    expect(toTsv(['id', 'note'], [{ id: 1, note: 'one\ttwo\nthree' }])).toBe('id\tnote\n1\tone two three')
  })

  it('neutralizes formula injection prefixes in CSV cells', () => {
    const rows = [
      {
        eq: "=CMD|' /C calc'!A0",
        plus: '+1+1',
        minus: '-1+1',
        at: '@SUM(1+1)',
        tab: '\t=1',
        cr: '\r=1',
        safe: 'hello',
      },
    ]
    const csv = toCsv(['eq', 'plus', 'minus', 'at', 'tab', 'cr', 'safe'], rows)
    expect(csv).toBe(
      `eq,plus,minus,at,tab,cr,safe\n'=CMD|' /C calc'!A0,'+1+1,'-1+1,'@SUM(1+1),'	=1,"'\r=1",hello`,
    )
  })
})
