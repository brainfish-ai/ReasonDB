import { tableReference, type CompletionTable } from './rql-completion'

export interface StarterQuery {
  label: string
  query: string
}

/** One statement for each way to read a table. They open in the editor and do not run by themselves. */
export function starterQueries(tables: (CompletionTable & { document_count?: number })[]): StarterQuery[] {
  const [table] = tables
    .map((entry) => ({ name: tableReference(entry), documents: entry.document_count ?? 0 }))
    .filter((entry) => entry.name)
    .sort((a, b) => b.documents - a.documents)
  if (!table) return []
  return [
    { label: 'Browse documents', query: `SELECT * FROM ${table.name} LIMIT 20` },
    { label: 'Search the text', query: `SELECT * FROM ${table.name} SEARCH 'renewal terms' LIMIT 10` },
    { label: 'Ask a question', query: `SELECT * FROM ${table.name} REASON 'What are the renewal terms?' LIMIT 5` },
    { label: 'Count by field', query: `SELECT COUNT(*) FROM ${table.name} GROUP BY metadata.region` },
  ]
}
