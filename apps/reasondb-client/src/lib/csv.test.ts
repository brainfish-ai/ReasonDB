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
})
