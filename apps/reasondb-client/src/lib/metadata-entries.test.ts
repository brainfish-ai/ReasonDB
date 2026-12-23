import { describe, expect, it } from 'vitest'
import { entriesToMetadata, metadataPatch, metadataToEntries, removedFields } from './metadata-entries'

describe('metadata entries', () => {
  it('round-trips every type, including text that looks like JSON', () => {
    const metadata = { region: 'emea', year: 2026, code: '2026', signed: true, flag: 'true', tags: ['a'], note: '' }
    expect(entriesToMetadata(metadataToEntries(metadata))).toEqual(metadata)
  })

  it('drops rows without a key', () => {
    expect(entriesToMetadata([{ key: ' ', value: 'x' }, { key: ' year ', value: '2026' }])).toEqual({ year: 2026 })
  })

  it('sends removed fields as null, because the server merges metadata', () => {
    const original = { region: 'emea', year: 2026, old: null }
    const entries = [{ key: 'region', value: 'apac' }]
    expect(removedFields(original, entries)).toEqual(['year'])
    expect(metadataPatch(original, entries)).toEqual({ region: 'apac', year: null })
  })
})
