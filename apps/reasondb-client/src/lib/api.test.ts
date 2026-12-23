import { describe, it, expect, vi, afterEach } from 'vitest'
import { createClientFromConnection } from './api'

describe('ReasonDBClient browser transport', () => {
  const originalFetch = globalThis.fetch

  afterEach(() => {
    globalThis.fetch = originalFetch
    vi.restoreAllMocks()
  })

  it('sends health check via fetch with basePath and X-API-Key header', async () => {
    const fetchMock = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ status: 'ok', version: '0.5.10' }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    )
    globalThis.fetch = fetchMock as typeof fetch

    const client = createClientFromConnection({
      host: 'db.example.com',
      port: 443,
      basePath: '/reasondb',
      apiKey: 'rdb_test_123',
      ssl: true,
    })

    const result = await client.testConnection()

    expect(result).toEqual({ success: true, version: '0.5.10' })
    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0] as [string, RequestInit]
    expect(url).toBe('https://db.example.com/reasondb/health')
    expect((init.headers as Record<string, string>)['X-API-Key']).toBe('rdb_test_123')
  })

  it('surfaces plain network/CORS guidance when browser fetch throws TypeError', async () => {
    globalThis.fetch = vi.fn().mockRejectedValue(new TypeError('Failed to fetch')) as typeof fetch

    const client = createClientFromConnection({
      host: 'localhost',
      port: 4444,
      ssl: false,
    })

    const result = await client.testConnection()

    expect(result.success).toBe(false)
    expect(result.error).toMatch(/browser origin/i)
    expect(result.error).toMatch(/http:\/\/localhost:4444/)
  })

  it('does not reuse cached GET responses after API key changes', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ tables: [], total: 0 }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ error: 'Unauthorized' }), {
          status: 401,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
    globalThis.fetch = fetchMock as typeof fetch

    const client = createClientFromConnection({
      host: 'localhost',
      port: 4444,
      apiKey: 'good-key',
      ssl: false,
    })

    await client.listTables()
    client.updateApiKey('wrong-key')
    await expect(client.listTables()).rejects.toThrow(/Unauthorized/i)
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('reports authRequired true when /v1/tables returns 401', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response('Unauthorized', { status: 401 }),
    ) as typeof fetch

    const client = createClientFromConnection({
      host: 'localhost',
      port: 4444,
      ssl: false,
    })

    await expect(client.checkAuth()).resolves.toEqual({ authRequired: true })
  })

  it('reports non-OK health status clearly', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response('Service Unavailable', { status: 503, statusText: 'Service Unavailable' }),
    ) as typeof fetch

    const client = createClientFromConnection({
      host: 'localhost',
      port: 4444,
      ssl: false,
    })

    const result = await client.testConnection()
    expect(result).toEqual({
      success: false,
      error: 'Server returned 503: Service Unavailable',
    })
  })

  const connect = (port = 4444) => createClientFromConnection({ host: 'localhost', port, ssl: false })
  const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })
  const streamOf = (...chunks: string[]) =>
    new Response(
      new ReadableStream({
        start(controller) {
          for (const chunk of chunks) controller.enqueue(new TextEncoder().encode(chunk))
          controller.close()
        },
      }),
    )

  it('reads the message from the server error envelope and plain text', async () => {
    globalThis.fetch = vi
      .fn()
      .mockResolvedValueOnce(json({ error: { code: 'NOT_FOUND', message: 'Table not found: x' } }, 404))
      .mockResolvedValueOnce(new Response('Failed to parse the request body', { status: 400 })) as typeof fetch
    await expect(connect().getTable('x')).rejects.toMatchObject({ message: 'Table not found: x', status: 404 })
    await expect(connect().getTable('x')).rejects.toThrow('Failed to parse the request body')
  })

  it('sends one statement without the semicolon the server rejects', async () => {
    const fetchMock = vi.fn().mockResolvedValue(json({ documents: [], total_count: 0, execution_time_ms: 1 }))
    globalThis.fetch = fetchMock as typeof fetch
    await connect().executeQuery('SELECT * FROM t ; \n')
    expect(JSON.parse(fetchMock.mock.calls[0][1].body)).toEqual({ query: 'SELECT * FROM t' })
  })

  it('sends a JSON body when testing the saved LLM settings', async () => {
    const fetchMock = vi.fn().mockResolvedValue(json({}))
    globalThis.fetch = fetchMock as typeof fetch
    await connect().testLlmConfig()
    expect(fetchMock.mock.calls[0][1].body).toBe('{}')
  })

  it('forgets cached reads after a write, but not after a read or on another server', async () => {
    const tables = { tables: [{ id: 't', name: 't', document_count: 1, total_nodes: 1 }], total: 1 }
    const select = { documents: [], total_count: 0, execution_time_ms: 1 }
    const fetchMock = vi.fn(async (url: string, init?: RequestInit) => {
      if (!url.includes('/query')) return json(init?.method === 'DELETE' ? { deleted: true } : tables)
      return json(String(init?.body).includes('DELETE') ? { rows_affected: 1, execution_time_ms: 1 } : select)
    })
    globalThis.fetch = fetchMock as unknown as typeof fetch
    const tableReads = (port: number) =>
      fetchMock.mock.calls.filter(([url, init]) => url === `http://localhost:${port}/v1/tables` && !init?.method).length

    const [one, other] = [connect(5001), connect(5002)]
    await one.listTables()
    await other.listTables()
    await one.executeQuery('SELECT * FROM t')
    await one.listTables()
    expect(tableReads(5001)).toBe(1)

    await one.executeQuery('DELETE FROM t')
    await one.listTables()
    expect(tableReads(5001)).toBe(2)

    await one.deleteDocument('d')
    await one.listTables()
    expect(tableReads(5001)).toBe(3)

    await other.listTables()
    expect(tableReads(5002)).toBe(1)
  })

  it('reads a streamed answer whose events are cut across chunks', async () => {
    globalThis.fetch = vi.fn().mockResolvedValue(
      streamOf(
        'event: progress\nda',
        'ta: {"phase":"filtering","status":"completed","message":"Filtered"}\n\n: heartbeat\n\nevent: comp',
        'lete\ndata: {"documents":[],"total_count":0,"execution_time_ms":7,"abstained":true}\n\n',
      ),
    ) as typeof fetch
    const phases: string[] = []
    const result = await connect().executeQueryStream("SELECT * FROM t REASON 'q'", (event) => phases.push(event.phase))
    expect(phases).toEqual(['filtering'])
    expect(result).toMatchObject({ executionTime: 7, abstention: { reason: null } })
  })

  it('reports streamed errors and streams that stop early', async () => {
    globalThis.fetch = vi
      .fn()
      .mockResolvedValueOnce(streamOf('event: error\ndata: {"error":"LLM unavailable"}\n\n'))
      .mockResolvedValueOnce(streamOf(': heartbeat\n\n')) as typeof fetch
    const run = () => connect().executeQueryStream("SELECT * FROM t REASON 'q'", () => {})
    await expect(run()).rejects.toThrow('LLM unavailable')
    await expect(run()).rejects.toThrow(/closed before/)
  })

  it('does not embed raw API key strings in RequestCache map keys', async () => {
    const { requestCache } = await import('./api')
    requestCache.clear()
    const secret = 'rdb_live_super_secret_cache_key_check_999'
    globalThis.fetch = vi.fn().mockResolvedValue(
      new Response(JSON.stringify({ tables: [{ id: 't1', name: 't1', document_count: 1, total_nodes: 1 }], total: 1 }), {
        status: 200,
        headers: { 'Content-Type': 'application/json' },
      }),
    ) as typeof fetch
    const client = createClientFromConnection({
      host: 'localhost',
      port: 4444,
      apiKey: secret,
      ssl: false,
    })
    await client.listTables()
    const internalKeys = Array.from((requestCache as unknown as { cache: Map<string, unknown> }).cache.keys())
    expect(internalKeys.length).toBeGreaterThan(0)
    for (const k of internalKeys) {
      expect(k).not.toContain(secret)
    }
  })
})
