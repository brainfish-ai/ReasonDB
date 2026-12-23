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
