import { afterEach, describe, expect, it, vi } from 'vitest'
import { checkConnection, describeConnectionError, getCorsSnippet } from './connection-check'

const target = { host: '127.0.0.1', port: 4999, ssl: false }
const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status })

function serveTables(tables: () => Response) {
  const fetchMock = vi.fn(async (url: string | URL | Request) =>
    String(url).endsWith('/health') ? json({ status: 'ok', version: '0.5.10' }) : tables(),
  )
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

const unauthorized = () => json({ error: { code: 'UNAUTHORIZED', message: 'Invalid or missing API key' } }, 401)

afterEach(() => vi.unstubAllGlobals())

describe('checkConnection', () => {
  it('turns a blocked or stopped server into one line to copy', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    const check = await checkConnection(target)
    expect(check).toMatchObject({ ok: false, needsApiKey: false, status: { corsSnippet: getCorsSnippet() } })
  })

  it('names the browser when it refuses local network access', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('Failed to fetch')))
    vi.stubGlobal('navigator', { ...navigator, permissions: { query: async () => ({ state: 'denied' }) } })
    const fromPage = (hostname: string) => vi.stubGlobal('window', { location: { hostname, origin: `https://${hostname}` } })

    fromPage('app.example.com')
    expect(await checkConnection(target)).toMatchObject({
      status: { title: 'The browser blocked http://127.0.0.1:4999' },
    })
    expect(await checkConnection({ ...target, host: 'db.example.com' })).toHaveProperty('status.corsSnippet')
    fromPage('localhost')
    expect(await checkConnection(target)).toHaveProperty('status.corsSnippet')
  })

  it('asks for a key when the server requires one', async () => {
    serveTables(unauthorized)
    expect(await checkConnection(target)).toMatchObject({
      ok: false,
      needsApiKey: true,
      status: { title: 'API key required' },
    })
  })

  it('checks the key against the server every time', async () => {
    let revoked = false
    serveTables(() => (revoked ? unauthorized() : json({ tables: [], total: 0 })))
    const keyed = { ...target, apiKey: 'rdb_live_test' }
    expect(await checkConnection(keyed)).toMatchObject({ ok: true, version: '0.5.10' })
    revoked = true
    expect(await checkConnection(keyed)).toMatchObject({ ok: false, needsApiKey: true })
  })
})

describe('describeConnectionError', () => {
  it('splits other messages into a headline and the next step', () => {
    expect(describeConnectionError('Server closed the connection. Check the port.')).toEqual({
      kind: 'error',
      title: 'Server closed the connection',
      detail: 'Check the port.',
    })
  })
})
