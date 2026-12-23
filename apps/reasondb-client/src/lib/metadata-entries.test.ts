import { describe, expect, it } from 'vitest'
import { entriesToMetadata, metadataToEntries } from './metadata-entries'

describe('metadata entries', () => {
  it('round-trips every type, including text that looks like JSON', () => {
    const metadata = { region: 'emea', year: 2026, code: '2026', signed: true, flag: 'true', tags: ['a'], note: '' }
    expect(entriesToMetadata(metadataToEntries(metadata))).toEqual(metadata)
  })

  it('drops rows without a key', () => {
    expect(entriesToMetadata([{ key: ' ', value: 'x' }, { key: ' year ', value: '2026' }])).toEqual({ year: 2026 })
  })
})
