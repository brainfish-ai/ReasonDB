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
})
