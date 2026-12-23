import { describe, expect, it } from 'vitest'
import { formatDuration } from './format'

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
