/**
 * ReasonDB API Client
 * 
 * Provides typed access to the ReasonDB server API endpoints.
 * Includes request caching to reduce API calls and prevent rate limiting.
 */

import {
  buildServerBaseUrl,
  classifyBrowserFetchError,
  isTauriRuntime,
} from '@/lib/runtime'
import {
  createEventParser,
  readErrorMessage,
  toQueryResult,
  type CrossRefSection,
  type MatchedNodeResponse,
  type QueryResult,
  type ReasoningStepResponse,
  type StatementResponse,
} from '@/lib/query-response'

export type { CrossRefSection, MatchedNodeResponse, QueryResult, ReasoningStepResponse }

export interface ApiConfig {
  host: string
  port: number
  basePath?: string
  apiKey?: string
  useSsl?: boolean
}

// ==================== Request Cache ====================

interface CacheEntry<T> {
  data: T
  timestamp: number
  expiresAt: number
}

interface CacheConfig {
  defaultTTL: number      // Default TTL in milliseconds
  maxEntries: number      // Maximum cache entries
  enabled: boolean        // Whether caching is enabled
}

/** How long a cached GET stays fresh. The first match wins. */
const ENDPOINT_TTL: [pattern: string, ttl: number][] = [
  ['/schema/metadata', 300_000],
  ['/values/', 60_000],
  ['/health', 10_000],
]

/** POST endpoints that only read. `/v1/query` is checked separately, because UPDATE and DELETE go through it. */
const READ_ONLY_POSTS = /^\/v1\/(query|search|config)/

class RequestCache {
  private cache = new Map<string, CacheEntry<unknown>>()
  private config: CacheConfig = {
    defaultTTL: 30000,    // 30 seconds default
    maxEntries: 100,
    enabled: true,
  }
  
  /**
   * Get TTL for a specific endpoint
   */
  private getTTL(endpoint: string): number {
    for (const [pattern, ttl] of ENDPOINT_TTL) {
      if (endpoint.includes(pattern)) return ttl
    }
    return this.config.defaultTTL
  }
  
  /**
   * Generate cache key from request details
   */
  private getCacheKey(baseUrl: string, endpoint: string, options?: RequestInit, keyScope = ''): string {
    const method = options?.method || 'GET'
    const body = options?.body ? JSON.stringify(options.body) : ''
    return `${method}:${baseUrl}:${keyScope}:${endpoint}:${body}`
  }

  /**
   * Check if an endpoint should be cached
   */
  private shouldCache(method: string): boolean {
    // Only cache GET requests
    return this.config.enabled && method === 'GET'
  }

  /**
   * Get cached response if valid
   */
  get<T>(baseUrl: string, endpoint: string, options?: RequestInit, keyScope = ''): T | null {
    if (!this.shouldCache(options?.method || 'GET')) {
      return null
    }

    const key = this.getCacheKey(baseUrl, endpoint, options, keyScope)
    const entry = this.cache.get(key) as CacheEntry<T> | undefined

    if (!entry) {
      return null
    }

    // Check if expired
    if (Date.now() > entry.expiresAt) {
      this.cache.delete(key)
      return null
    }

    return entry.data
  }

  /**
   * Store response in cache
   */
  set<T>(baseUrl: string, endpoint: string, data: T, options?: RequestInit, keyScope = ''): void {
    if (!this.shouldCache(options?.method || 'GET')) {
      return
    }

    // Enforce max entries
    if (this.cache.size >= this.config.maxEntries) {
      // Remove oldest entries
      const entriesToRemove = Math.floor(this.config.maxEntries * 0.2)
      const keys = Array.from(this.cache.keys()).slice(0, entriesToRemove)
      keys.forEach(key => this.cache.delete(key))
    }

    const key = this.getCacheKey(baseUrl, endpoint, options, keyScope)
    const ttl = this.getTTL(endpoint)
    const now = Date.now()
    
    this.cache.set(key, {
      data,
      timestamp: now,
      expiresAt: now + ttl,
    })
  }
  
  /** Forgets everything read from one server. Counts, schemas and lists all depend on its documents. */
  clearServer(baseUrl: string): void {
    for (const key of this.cache.keys()) {
      if (key.startsWith(`GET:${baseUrl}:`)) this.cache.delete(key)
    }
  }

  /**
   * Clear all cache entries
   */
  clear(): void {
    this.cache.clear()
  }
  
  /**
   * Get cache statistics
   */
  getStats(): { size: number; enabled: boolean } {
    return {
      size: this.cache.size,
      enabled: this.config.enabled,
    }
  }
  
  /**
   * Enable or disable caching
   */
  setEnabled(enabled: boolean): void {
    this.config.enabled = enabled
    if (!enabled) {
      this.clear()
    }
  }
}

// Global cache instance
const requestCache = new RequestCache()

// Export for debugging/testing
export { requestCache }

// ==================== Response Types ====================

export interface HealthResponse {
  status: string
  version: string
}

// Tables
/** One entry of the table list. Descriptions only come with a single table. */
export interface TableSummary {
  id: string
  name: string
  document_count: number
  total_nodes: number
}

export interface TableResponse {
  id: string
  name: string
  description?: string
  metadata: Record<string, unknown>
  document_count: number
  total_nodes: number
  created_at: string
  updated_at: string
  domain_vocab?: string[]
  context?: unknown
  instructions?: string
  tags?: string[]
}

export interface ListTablesResponse {
  tables: TableSummary[]
  total: number
}

// Documents
export interface DocumentSummary {
  id: string
  title: string
  total_nodes: number
  max_depth: number
  source_path: string
  mime_type?: string
  file_size?: number
  table_id?: string
  tags: string[]
  created_at: string
}

export interface DocumentDetail {
  id: string
  title: string
  root_node_id: string
  total_nodes: number
  max_depth: number
  source_path: string
  mime_type?: string
  file_size?: number
  created_at: string
  updated_at: string
}

export interface TableDocumentSummary {
  id: string
  title: string
  total_nodes: number
  tags: string[]
  metadata: Record<string, unknown>
  created_at: string
}

export interface TableDocumentsResponse {
  table_id: string
  documents: TableDocumentSummary[]
  total: number
}

// Metadata Schema (for autocompletion)
export interface MetadataField {
  path: string
  field_type: string
  occurrence_count: number
}

export interface MetadataSchemaResponse {
  table_id: string
  fields: MetadataField[]
  documents_sampled: number
  total_documents: number
}

// Column Values (for autocompletion)
export interface ColumnValue {
  value: string
  count: number
}

export interface ColumnValuesResponse {
  table_id: string
  column: string
  values: ColumnValue[]
  documents_sampled: number
}

// Nodes
export interface NodeSummary {
  id: string
  title: string
  summary: string
  depth: number
  is_leaf: boolean
  children_count: number
}

export interface TreeNode {
  id: string
  title: string
  summary: string
  content?: string  // Original content (only present for leaf nodes)
  depth: number
  is_leaf: boolean
  /** Left out by the server when empty, as are `children`. */
  cross_ref_node_ids?: string[]
  children?: TreeNode[]
}

// Search
export interface SearchRequest {
  query: string
  document_id?: string
  table_id?: string
  tags?: string[]
  metadata?: Record<string, unknown>
  max_depth?: number
  beam_width?: number
  min_confidence?: number
  limit?: number
}

export interface PathNode {
  node_id: string
  title: string
  reasoning: string
}

export interface SearchResult {
  node_id: string
  title: string
  document_id: string
  path: PathNode[]
  content: string
  confidence: number
  cross_ref_sections?: CrossRefSection[]
}

export interface SearchStats {
  nodes_visited: number
  nodes_pruned: number
  llm_calls: number
  total_time_ms: number
}

export interface SearchResponse {
  results: SearchResult[]
  stats: SearchStats
}

// Query (RQL)
export interface QueryValidationResult {
  index: number
  valid: boolean
  error?: string
  line?: number
  column?: number
}

// SSE progress events from REASON query execution
export interface ReasonProgressEvent {
  phase: 'candidates' | 'filtering' | 'ranking' | 'reasoning'
  status: 'started' | 'progress' | 'completed'
  message: string
  detail?: {
    count?: number
    total?: number
    current?: number
    doc_title?: string
    matches?: number
    trace_id?: string
    abstained?: boolean
  }
}

// ==================== Trace Types ====================

export interface SubQueryTrace {
  text: string
  rationale: string
  bm25_hits: number
}

export interface DomainContextTrace {
  table_name: string
  description: string | null
  vocab_hints: string[]
  context_hints?: Record<string, string>
}

export interface DecompositionTrace {
  domain_context: DomainContextTrace | null
  sub_queries: SubQueryTrace[]
}

export interface Bm25HitTrace {
  document_id: string
  document_title: string
  score: number
  matched_node_count: number
  sub_query_index: number
}

export interface Bm25SelectionTrace {
  total_candidates: number
  hits: Bm25HitTrace[]
}

export interface TreeGrepScoreTrace {
  document_id: string
  document_title: string
  combined_score: number
  matched_sections: string[]
}

export interface StructuralFilterTrace {
  terms: string[]
  filtered_count: number
  scores: TreeGrepScoreTrace[]
}

export interface DocumentRankingTrace {
  document_id: string
  document_title: string
  relevance: number
  reasoning: string
}

export interface LlmRankingTrace {
  input_count: number
  selected_count: number
  skipped_llm: boolean
  rankings: DocumentRankingTrace[]
}

export interface BeamReasoningStep {
  node_title: string
  decision: string
  confidence: number
}

export interface LeafVerificationTrace {
  node_id: string
  node_title: string
  is_relevant: boolean
  confidence: number
  path: string[]
  reasoning_steps: BeamReasoningStep[]
}

export interface BeamDocumentTrace {
  document_id: string
  document_title: string
  nodes_visited: number
  nodes_pruned: number
  llm_calls: number
  relevant_leaves: LeafVerificationTrace[]
}

export interface BeamReasoningTrace {
  documents_processed: number
  total_llm_calls: number
  documents: BeamDocumentTrace[]
}

export interface FinalResultTrace {
  document_id: string
  document_title: string
  node_id: string
  node_title: string
  confidence: number
  path: string[]
}

export interface QueryTrace {
  trace_id: string
  query: string
  table_id: string
  created_at: string
  duration_ms: number
  decomposition: DecompositionTrace | null
  bm25_selection: Bm25SelectionTrace
  structural_filter: StructuralFilterTrace
  llm_ranking: LlmRankingTrace
  beam_reasoning: BeamReasoningTrace
  final_results: FinalResultTrace[]
  llm_usage?: LlmUsageTrace
  rerank_cascade?: RerankCascadeTrace
  sufficiency?: SufficiencyTrace
  expansion?: ExpansionTrace
  stage_timings?: StageTimings
  decisions?: DecisionsTrace
}

/** Measured from the provider's own token counts. */
export interface LlmUsageTrace {
  calls: number
  input_tokens: number
  output_tokens: number
  estimated_cost_usd?: number
}

export interface RerankCascadeTrace {
  enabled: boolean
  candidates: number
  escalated_to_llm: number
  escalation_rate: number
  top_score: number
  confidence_threshold: number
}

export interface SufficiencyTrace {
  checked: boolean
  sufficient: boolean
  best_confidence: number
  retried: boolean
  abstained: boolean
  reason: string
}

export interface ExpansionTrace {
  expanded: boolean
  reason: string
  top_bm25_score: number
  term_coverage: number
  expansion_query_count: number
}

export interface StageTimings {
  bm25_ms: number
  rerank_ms: number
  llm_traversal_ms: number
  decisions_ms: number
  expansion_ms: number
  answer_ms: number
  ranking_ms: number
  structural_ms: number
}

export interface DecisionsTrace {
  provider: string
  model: string
  cache_hits: number
  cache_misses: number
  path_cache_hits: number
  path_cache_misses: number
  calls: number
  input_tokens: number
  estimated_cost_usd: number | null
  fallback_to_llm: boolean
}

export interface QueryTraceSummary {
  trace_id: string
  query: string
  table_id: string
  created_at: string
  duration_ms: number
  result_count: number
  sub_query_count: number
  total_llm_calls: number
  candidate_count: number
  input_tokens: number
  output_tokens: number
  estimated_cost_usd?: number
  escalation_rate?: number
}

// Ingestion
export type ChunkStrategy = 'agentic' | 'markdown_aware'

export interface IngestTextRequest {
  title: string
  content: string
  generate_summaries?: boolean
  tags?: string[]
  metadata?: Record<string, unknown>
  chunk_strategy?: ChunkStrategy
}

export interface IngestUrlRequest {
  url: string
  generate_summaries?: boolean
  chunk_strategy?: ChunkStrategy
}

export interface IngestStats {
  chars_extracted: number
  chunks_created: number
  nodes_created: number
  summaries_generated: number
  total_time_ms: number
}

export interface IngestResponse {
  document_id: string
  title: string
  total_nodes: number
  max_depth: number
  stats: IngestStats
}

// Jobs
export interface JobStatusResponse {
  job_id: string
  status: 'queued' | 'processing' | 'completed' | 'failed'
  progress?: string
  result?: IngestResponse
  error?: string
  created_at: string
  updated_at: string
}

// LLM Configuration
export interface LlmOptions {
  temperature?: number
  max_tokens?: number
  system_prompt?: string
  top_p?: number
  frequency_penalty?: number
  presence_penalty?: number
  disable_thinking?: boolean
}

export interface LlmModelConfig {
  provider: string
  api_key?: string
  model?: string
  base_url?: string
  region?: string
  options?: LlmOptions
}

export interface LlmSettings {
  ingestion: LlmModelConfig
  retrieval: LlmModelConfig
}

export interface PatchLlmSettings {
  ingestion?: LlmModelConfig
  retrieval?: LlmModelConfig
}

// LLM Health Test
export interface LlmTestStatus {
  ok: boolean
  error?: string
  latency_ms?: number
}

export interface LlmTestResult {
  ingestion: LlmTestStatus
  retrieval: LlmTestStatus
}

/** A request the server answered with an error status. */
export class ApiError extends Error {
  readonly status: number
  constructor(message: string, status: number) {
    super(message)
    this.name = 'ApiError'
    this.status = status
  }
}

async function toApiError(response: Response): Promise<ApiError> {
  const body = await response.text().catch(() => '')
  const fallback = response.statusText || `The server answered with status ${response.status}`
  return new ApiError(readErrorMessage(body, fallback), response.status)
}

// ==================== API Client ====================

/**
 * Returns true when a GET response should not be cached:
 * - null / undefined
 * - empty array []
 * - object whose primary collection field (tables, documents, results, etc.) is an empty array
 */
function isEmptyResponse(data: unknown): boolean {
  if (data === null || data === undefined) return true
  if (Array.isArray(data)) return data.length === 0
  if (typeof data === 'object') {
    const collectionKeys = ['tables', 'documents', 'results', 'nodes', 'rows', 'jobs', 'traces']
    for (const key of collectionKeys) {
      const val = (data as Record<string, unknown>)[key]
      if (Array.isArray(val) && val.length === 0) return true
    }
  }
  return false
}

/** The server's lexer has no `;`. */
const cleanStatement = (query: string) => query.trim().replace(/[;\s]+$/, '')

class ReasonDBClient {
  private baseUrl: string
  private apiKey?: string
  private config: ApiConfig

  constructor(config: ApiConfig) {
    this.config = config
    this.baseUrl = buildServerBaseUrl(config)
    this.apiKey = config.apiKey
  }

  /**
   * Make an API request with optional caching
   * @param endpoint - API endpoint
   * @param options - Fetch options
   * @param skipCache - Force bypass cache for this request
   */
  private async request<T>(
    endpoint: string,
    options: RequestInit = {},
    skipCache: boolean = false,
  ): Promise<T> {
    const method = options.method || 'GET'
    
    const keyScope = this.apiKey ?? ''
    if (method === 'GET' && !skipCache) {
      const cached = requestCache.get<T>(this.baseUrl, endpoint, options, keyScope)
      if (cached !== null) {
        return cached
      }
    }
    
    const headers: Record<string, string> = {
      'Content-Type': 'application/json',
      ...((options.headers as Record<string, string>) || {}),
    }

    if (this.apiKey) {
      headers['X-API-Key'] = this.apiKey
    }

    const url = `${this.baseUrl}${endpoint}`

    const response = await fetch(url, {
      ...options,
      headers,
    })

    if (!response.ok) {
      throw await toApiError(response)
    }

    const data = await response.json() as T
    
    if (method === 'GET') {
      if (!isEmptyResponse(data)) {
        requestCache.set(this.baseUrl, endpoint, data, options, keyScope)
      }
    } else {
      if (!READ_ONLY_POSTS.test(endpoint)) this.clearCache()
    }

    return data
  }

  /** Forget cached reads from this server, after something changed its documents. */
  clearCache(): void {
    requestCache.clearServer(this.baseUrl)
  }

  // ==================== Auth ====================

  /**
   * Update the API key on this client instance (in-memory only).
   * Called after a successful auth prompt so the client can make authenticated requests.
   */
  updateApiKey(apiKey: string): void {
    if (this.apiKey !== apiKey) {
      this.apiKey = apiKey
      requestCache.clear()
    }
  }

  /**
   * Detect whether the server requires an API key by probing /v1/tables
   * without any auth header.
   *
   * Returns `{ authRequired: true }` on 401/403, `{ authRequired: false }` on
   * any successful response, and `{ authRequired: false, error }` on network
   * errors so callers don't block the connect flow for transient failures.
   */
  async checkAuth(): Promise<{ authRequired: boolean; error?: string }> {
    const url = `${this.baseUrl}/v1/tables`
    try {
      const response = await fetch(url, { method: 'GET' })
      if (response.status === 401 || response.status === 403) {
        return { authRequired: true }
      }
      return { authRequired: false }
    } catch {
      // Network error: treat as no auth required so we do not block the flow
      return { authRequired: false }
    }
  }

  // ==================== Health ====================

  /**
   * Test connection to the server
   */
  async testConnection(): Promise<{ success: boolean; version?: string; error?: string }> {
    const url = `${this.baseUrl}/health`

    if (isTauriRuntime()) {
      try {
        const { Command } = await import('@tauri-apps/plugin-shell')
        const args = ['-s', '-m', '5', url]
        if (this.apiKey) {
          args.push('-H', `X-API-Key: ${this.apiKey}`)
        }
        const output = await Command.create('curl', args).execute()

        if (output.code !== 0) {
          return { success: false, error: output.stderr.trim() || 'curl failed' }
        }

        return this.parseHealthBody(output.stdout.trim())
      } catch {
        // Fallback to fetch if shell plugin fails
      }
    }

    const controller = new AbortController()
    const timeoutId = setTimeout(() => controller.abort(), 5000)
    try {
      const response = await fetch(url, {
        headers: this.apiKey ? { 'X-API-Key': this.apiKey } : {},
        signal: controller.signal,
      })

      if (!response.ok) {
        return {
          success: false,
          error: `Server returned ${response.status}: ${response.statusText}`,
        }
      }

      const text = await response.text()
      return this.parseHealthBody(text)
    } catch (error) {
      return {
        success: false,
        error: classifyBrowserFetchError(error, this.config),
      }
    } finally {
      clearTimeout(timeoutId)
    }
  }

  private parseHealthBody(body: string): { success: boolean; version?: string; error?: string } {
    const health = JSON.parse(body) as HealthResponse
    return { success: health.status === 'ok', version: health.version }
  }

  /**
   * Get server health
   */
  async health(): Promise<HealthResponse> {
    return this.request<HealthResponse>('/health')
  }

  // ==================== Tables ====================

  /**
   * List all tables
   * @param forceRefresh - Bypass cache and fetch fresh data
   */
  async listTables(forceRefresh?: boolean): Promise<ListTablesResponse> {
    return this.request<ListTablesResponse>('/v1/tables', {}, forceRefresh)
  }

  /**
   * Get table details
   */
  async getTable(tableId: string): Promise<TableResponse> {
    return this.request<TableResponse>(`/v1/tables/${encodeURIComponent(tableId)}`)
  }

  /**
   * Create a new table
   */
  async createTable(
    name: string,
    options?: { description?: string; metadata?: Record<string, unknown> }
  ): Promise<TableResponse> {
    return this.request<TableResponse>('/v1/tables', {
      method: 'POST',
      body: JSON.stringify({ name, ...options }),
    })
  }

  /**
   * Update a table
   */
  async updateTable(
    tableId: string,
    updates: { name?: string; description?: string; metadata?: Record<string, unknown> }
  ): Promise<TableResponse> {
    return this.request<TableResponse>(`/v1/tables/${encodeURIComponent(tableId)}`, {
      method: 'PATCH',
      body: JSON.stringify(updates),
    })
  }

  /**
   * Delete a table
   */
  async deleteTable(tableId: string, cascade = false): Promise<void> {
    await this.request(`/v1/tables/${encodeURIComponent(tableId)}`, {
      method: 'DELETE',
      body: JSON.stringify({ cascade }),
    })
  }

  /** Every document in a table. The server does not page this endpoint. */
  async getTableDocuments(tableId: string, forceRefresh?: boolean): Promise<TableDocumentsResponse> {
    return this.request<TableDocumentsResponse>(
      `/v1/tables/${encodeURIComponent(tableId)}/documents`,
      {},
      forceRefresh,
    )
  }

  /**
   * Get metadata schema for a table (samples documents to detect field structure)
   * This is more efficient than fetching all documents for large tables
   * @param tableId - Table ID
   * @param forceRefresh - Bypass cache and fetch fresh data
   */
  async getTableMetadataSchema(tableId: string, forceRefresh?: boolean): Promise<MetadataSchemaResponse> {
    return this.request<MetadataSchemaResponse>(
      `/v1/tables/${encodeURIComponent(tableId)}/schema/metadata`,
      {},
      forceRefresh
    )
  }

  /**
   * Get distinct values for a column (for autocompletion)
   * Supports: title, tags, metadata.field_name
   * @param tableId - Table ID
   * @param column - Column name
   * @param forceRefresh - Bypass cache and fetch fresh data
   */
  async getColumnValues(tableId: string, column: string, forceRefresh?: boolean): Promise<ColumnValuesResponse> {
    return this.request<ColumnValuesResponse>(
      `/v1/tables/${encodeURIComponent(tableId)}/values/${encodeURIComponent(column)}`,
      {},
      forceRefresh
    )
  }

  // ==================== Documents ====================

  /**
   * List all documents
   */
  async listDocuments(): Promise<DocumentSummary[]> {
    return this.request<DocumentSummary[]>('/v1/documents')
  }

  /**
   * Get document details
   */
  async getDocument(documentId: string): Promise<DocumentDetail> {
    return this.request<DocumentDetail>(`/v1/documents/${encodeURIComponent(documentId)}`)
  }

  /**
   * Update a document's title, tags, and/or metadata (merge patch).
   * Only the supplied fields are changed; metadata keys are merged, not replaced.
   */
  async updateDocument(
    documentId: string,
    updates: { title?: string; tags?: string[]; metadata?: Record<string, unknown> }
  ): Promise<{ updated: boolean; document_id: string }> {
    return this.request<{ updated: boolean; document_id: string }>(
      `/v1/documents/${encodeURIComponent(documentId)}`,
      {
        method: 'PATCH',
        body: JSON.stringify(updates),
      }
    )
  }

  /**
   * Delete a document
   */
  async deleteDocument(documentId: string): Promise<void> {
    await this.request(`/v1/documents/${encodeURIComponent(documentId)}`, {
      method: 'DELETE',
    })
  }

  /**
   * Get nodes for a document
   */
  async getDocumentNodes(documentId: string): Promise<NodeSummary[]> {
    return this.request<NodeSummary[]>(
      `/v1/documents/${encodeURIComponent(documentId)}/nodes`
    )
  }

  /**
   * Get document tree structure
   */
  async getDocumentTree(documentId: string): Promise<TreeNode> {
    return this.request<TreeNode>(`/v1/documents/${encodeURIComponent(documentId)}/tree`)
  }

  // ==================== Search ====================

  /**
   * Search documents using LLM-guided tree traversal
   */
  async search(request: SearchRequest): Promise<SearchResponse> {
    return this.request<SearchResponse>('/v1/search', {
      method: 'POST',
      body: JSON.stringify(request),
    })
  }

  // ==================== Query (RQL) ====================

  /** Runs one RQL statement of any kind. */
  async executeQuery(query: string): Promise<QueryResult> {
    const statement = cleanStatement(query)
    const response = await this.request<StatementResponse>('/v1/query', {
      method: 'POST',
      body: JSON.stringify({ query: statement }),
    })
    return this.finishQuery(statement, response)
  }

  /**
   * Runs a REASON query and reports its progress.
   *
   * On the desktop, a native Rust command holds the stream, because WKWebView drops requests that
   * run for minutes even while the server sends heartbeats. Browsers read the stream directly.
   */
  async executeQueryStream(
    query: string,
    onProgress: (event: ReasonProgressEvent) => void,
  ): Promise<QueryResult> {
    const statement = cleanStatement(query)
    if (!isTauriRuntime()) return this.finishQuery(statement, await this.readQueryStream(statement, onProgress))

    const { invoke, Channel } = await import('@tauri-apps/api/core')
    const channel = new Channel<ReasonProgressEvent>()
    channel.onmessage = (event) => onProgress(event)
    try {
      const response = await invoke<StatementResponse>('execute_reason_stream', {
        baseUrl: this.baseUrl,
        query: statement,
        apiKey: this.apiKey ?? null,
        onProgress: channel,
      })
      return this.finishQuery(statement, response)
    } catch (error) {
      // The command rejects with the server's raw answer as a string.
      throw typeof error === 'string' ? new Error(readErrorMessage(error)) : error
    }
  }

  private async readQueryStream(
    statement: string,
    onProgress: (event: ReasonProgressEvent) => void,
  ): Promise<StatementResponse> {
    const headers: Record<string, string> = { 'Content-Type': 'application/json' }
    if (this.apiKey) headers['X-API-Key'] = this.apiKey

    const response = await fetch(`${this.baseUrl}/v1/query/stream`, {
      method: 'POST',
      headers,
      body: JSON.stringify({ query: statement }),
    })
    if (!response.ok) throw await toApiError(response)
    if (!response.body) throw new Error('The server sent no answer')

    let answer: StatementResponse | undefined
    const events = createEventParser((type, data) => {
      if (type === 'progress') onProgress(JSON.parse(data) as ReasonProgressEvent)
      else if (type === 'complete') answer = JSON.parse(data) as StatementResponse
      else if (type === 'error') throw new Error(readErrorMessage(data))
    })

    const reader = response.body.getReader()
    const decoder = new TextDecoder()
    try {
      while (!answer) {
        const { done, value } = await reader.read()
        if (done) break
        events.push(decoder.decode(value, { stream: true }))
      }
      if (!answer) {
        events.push(decoder.decode())
        events.end()
      }
    } finally {
      reader.cancel().catch(() => {})
    }
    if (!answer) throw new Error('The connection closed before the server sent an answer')
    return answer
  }

  private finishQuery(statement: string, response: StatementResponse): QueryResult {
    if ('rows_affected' in response) this.clearCache()
    return toQueryResult(statement, response)
  }

  /**
   * Validate RQL queries without executing them.
   * Returns per-query validation results with error positions for editor markers.
   */
  async validateQueries(queries: string[]): Promise<QueryValidationResult[]> {
    const response = await this.request<{ results: QueryValidationResult[] }>('/v1/query/validate', {
      method: 'POST',
      body: JSON.stringify({ queries }),
    })
    return response.results
  }

  // ==================== Traces ====================

  /**
   * List recent query traces for a table (newest first). Takes the table's id or name, like `getTrace`.
   */
  async listTraces(tableId: string, limit = 50): Promise<QueryTraceSummary[]> {
    return this.request<QueryTraceSummary[]>(
      `/v1/tables/${encodeURIComponent(tableId)}/traces?limit=${limit}`,
      {},
      true,
    )
  }

  /**
   * Get full trace data for a specific trace ID.
   */
  async getTrace(tableId: string, traceId: string): Promise<QueryTrace> {
    return this.request<QueryTrace>(
      `/v1/tables/${encodeURIComponent(tableId)}/traces/${encodeURIComponent(traceId)}`,
      {},
      true,
    )
  }

  // ==================== Ingestion ====================

  async ingestText(tableName: string, request: IngestTextRequest): Promise<JobStatusResponse> {
    return this.request<JobStatusResponse>(`/v1/tables/${encodeURIComponent(tableName)}/ingest/text`, {
      method: 'POST',
      body: JSON.stringify(request),
    })
  }

  async ingestUrl(tableName: string, request: IngestUrlRequest): Promise<JobStatusResponse> {
    return this.request<JobStatusResponse>(`/v1/tables/${encodeURIComponent(tableName)}/ingest/url`, {
      method: 'POST',
      body: JSON.stringify(request),
    })
  }

  // ==================== LLM Configuration ====================

  /**
   * Get current LLM settings from the server (keys masked)
   */
  async getLlmConfig(): Promise<LlmSettings> {
    return this.request<LlmSettings>('/v1/config/llm', {}, true)
  }

  /**
   * Replace both ingestion and retrieval LLM config
   */
  async updateLlmConfig(settings: LlmSettings): Promise<LlmSettings> {
    return this.request<LlmSettings>('/v1/config/llm', {
      method: 'PUT',
      body: JSON.stringify(settings),
    })
  }

  /**
   * Partially update LLM config (ingestion and/or retrieval)
   */
  async patchLlmConfig(patch: PatchLlmSettings): Promise<LlmSettings> {
    return this.request<LlmSettings>('/v1/config/llm', {
      method: 'PATCH',
      body: JSON.stringify(patch),
    })
  }

  /**
   * Update only the ingestion LLM config
   */
  async updateIngestionConfig(config: LlmModelConfig): Promise<LlmSettings> {
    return this.patchLlmConfig({ ingestion: config })
  }

  /**
   * Update only the retrieval LLM config
   */
  async updateRetrievalConfig(config: LlmModelConfig): Promise<LlmSettings> {
    return this.patchLlmConfig({ retrieval: config })
  }

  /**
   * Test both ingestion and retrieval LLM connectivity.
   * Pass the current (possibly unsaved) settings to test them without persisting.
   */
  async testLlmConfig(settings?: PatchLlmSettings): Promise<LlmTestResult> {
    return this.request<LlmTestResult>('/v1/config/llm/test', {
      method: 'POST',
      // The server rejects an empty body. `{}` tests the saved settings.
      body: JSON.stringify(settings ?? {}),
    })
  }

  // ==================== Jobs ====================

  async getJobStatus(jobId: string): Promise<JobStatusResponse> {
    return this.request<JobStatusResponse>(
      `/v1/jobs/${encodeURIComponent(jobId)}`,
      {},
      true, // always skip cache for job status
    )
  }

  async listJobs(limit = 50): Promise<JobStatusResponse[]> {
    return this.request<JobStatusResponse[]>(
      `/v1/jobs?limit=${limit}`,
      {},
      true,
    )
  }
}

// ==================== Client Management ====================

const clients = new Map<string, ReasonDBClient>()

export function createClient(config: ApiConfig): ReasonDBClient {
  return new ReasonDBClient(config)
}

export function createClientFromConnection(connection: {
  host: string
  port: number
  basePath?: string
  apiKey?: string
  ssl: boolean
}): ReasonDBClient {
  return new ReasonDBClient({
    host: connection.host,
    port: connection.port,
    basePath: connection.basePath,
    apiKey: connection.apiKey,
    useSsl: connection.ssl,
  })
}

export function getClient(connectionId: string): ReasonDBClient | undefined {
  return clients.get(connectionId)
}

export function setClient(connectionId: string, client: ReasonDBClient): void {
  clients.set(connectionId, client)
}

export function removeClient(connectionId: string): void {
  clients.delete(connectionId)
}

export { ReasonDBClient }
