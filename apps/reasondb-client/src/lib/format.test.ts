import { describe, expect, it } from 'vitest'
import { formatDuration, withoutTitleHeading } from './format'

describe('formatDuration', () => {
  it.each([
    [19, '19 ms'],
    [1504, '1.5 s'],
    [59_999, '60.0 s'],
    [119_700, '2 min 0 s'],
    [125_000, '2 min 5 s'],
  ])('formats %i', (ms, expected) => {
    expect(formatDuration(ms)).toBe(expected)
  })
})

describe('withoutTitleHeading', () => {
  it('drops a heading that repeats the title and keeps any other', () => {
    expect(withoutTitleHeading('## Termination\n\nEither party', 'Termination')).toBe('Either party')
    expect(withoutTitleHeading('## Notice\n\nEither party', 'Termination')).toBe('## Notice\n\nEither party')
  })
})
