export interface MetadataEntry {
  key: string
  value: string
}

function parsesAsJson(text: string): boolean {
  try {
    JSON.parse(text)
    return true
  } catch {
    return false
  }
}

/** Text such as "2026" keeps its quotes, so saving an untouched row cannot turn it into a number. */
export function metadataToEntries(metadata: Record<string, unknown>): MetadataEntry[] {
  return Object.entries(metadata).map(([key, value]) => ({
    key,
    value: typeof value === 'string' && !parsesAsJson(value) ? value : JSON.stringify(value),
  }))
}

/** Fields that were there before and are no longer listed. */
export function removedFields(original: Record<string, unknown>, entries: MetadataEntry[]): string[] {
  const kept = new Set(entries.map((entry) => entry.key.trim()))
  return Object.keys(original).filter((key) => !kept.has(key) && original[key] !== null)
}

/** The server merges metadata, so a field left out would keep its value. Removed fields are sent as null. */
export function metadataPatch(original: Record<string, unknown>, entries: MetadataEntry[]): Record<string, unknown> {
  const cleared = removedFields(original, entries).map((key): [string, null] => [key, null])
  return { ...Object.fromEntries(cleared), ...entriesToMetadata(entries) }
}

/** Values that parse as JSON keep their type. Everything else is stored as text. */
export function entriesToMetadata(entries: MetadataEntry[]): Record<string, unknown> {
  const result: Record<string, unknown> = {}
  for (const { key, value } of entries) {
    if (!key.trim()) continue
    try {
      result[key.trim()] = JSON.parse(value)
    } catch {
      result[key.trim()] = value
    }
  }
  return result
}
