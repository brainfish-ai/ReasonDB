import { describe, it, expect, afterEach } from 'vitest'
import {
  buildServerBaseUrl,
  classifyBrowserFetchError,
  isLoopbackHost,
  isPrivateHost,
  isMixedContentRisk,
  isTauriRuntime,
  normalizeBasePath,
  parseServerUrl,
} from './runtime'

describe('runtime helpers', () => {
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__
  })

  it('detects browser vs Tauri runtime', () => {
    expect(isTauriRuntime()).toBe(false)
    ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
    expect(isTauriRuntime()).toBe(true)
  })

  describe('isPrivateHost', () => {
    it('identifies local network hosts', () => {
      for (const host of ['10.0.0.5', '192.168.1.20', '172.16.0.1', '172.31.9.9', 'nas.local', '[fd00::1]', 'fe80::1']) {
        expect(isPrivateHost(host), host).toBe(true)
      }
      for (const host of ['8.8.8.8', '172.32.0.1', '10.example.com', 'fd.example.com', 'db.example.com', '[2606:4700::1]']) {
        expect(isPrivateHost(host), host).toBe(false)
      }
    })
  })

  describe('isLoopbackHost', () => {
    it('identifies loopback hosts including IPv6 and *.localhost', () => {
      expect(isLoopbackHost('localhost')).toBe(true)
      expect(isLoopbackHost('127.0.0.1')).toBe(true)
      expect(isLoopbackHost('127.0.0.2')).toBe(true)
      expect(isLoopbackHost('::1')).toBe(true)
      expect(isLoopbackHost('[::1]')).toBe(true)
      expect(isLoopbackHost('api.localhost')).toBe(true)
      expect(isLoopbackHost('localhost.evil.com')).toBe(false)
      expect(isLoopbackHost('db.example.com')).toBe(false)
      expect(isLoopbackHost('10.0.0.1')).toBe(false)
    })
  })

  describe('isMixedContentRisk', () => {
    it('flags HTTPS pages calling remote HTTP hosts', () => {
      expect(isMixedContentRisk(false, 'db.example.com', 'https:')).toBe(true)
      expect(isMixedContentRisk(false, '192.168.1.10', 'https:')).toBe(true)
    })

    it('allows HTTPS targets, HTTP pages, and loopback hosts', () => {
      expect(isMixedContentRisk(true, 'db.example.com', 'https:')).toBe(false)
      expect(isMixedContentRisk(false, 'db.example.com', 'http:')).toBe(false)
      expect(isMixedContentRisk(false, 'localhost', 'https:')).toBe(false)
      expect(isMixedContentRisk(false, '127.0.0.1', 'https:')).toBe(false)
      expect(isMixedContentRisk(false, '[::1]', 'https:')).toBe(false)
    })

    it('disables mixed-content warnings inside Tauri', () => {
      ;(window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {}
      expect(isMixedContentRisk(false, 'db.example.com', 'https:')).toBe(false)
    })
  })

  describe('normalizeBasePath', () => {
    it('normalizes leading and trailing slashes', () => {
      expect(normalizeBasePath(undefined)).toBeUndefined()
      expect(normalizeBasePath('')).toBeUndefined()
      expect(normalizeBasePath('/')).toBeUndefined()
      expect(normalizeBasePath('reasondb/')).toBe('/reasondb')
      expect(normalizeBasePath('/api/reasondb///')).toBe('/api/reasondb')
    })
  })

  describe('buildServerBaseUrl', () => {
    it('omits default ports and preserves basePath', () => {
      expect(buildServerBaseUrl({ host: 'db.example.com', port: 443, ssl: true })).toBe(
        'https://db.example.com',
      )
      expect(buildServerBaseUrl({ host: 'localhost', port: 80, ssl: false })).toBe(
        'http://localhost',
      )
      expect(
        buildServerBaseUrl({
          host: 'db.example.com',
          port: 8443,
          useSsl: true,
          basePath: '/reasondb/',
        }),
      ).toBe('https://db.example.com:8443/reasondb')
    })
  })

  describe('openExternalUrl', () => {
    it('rejects non-http/https schemes', async () => {
      const { openExternalUrl } = await import('./runtime')
      await expect(openExternalUrl('javascript:alert(1)')).rejects.toThrow(/disallowed scheme/i)
      await expect(openExternalUrl('file:///etc/passwd')).rejects.toThrow(/disallowed scheme/i)
    })
  })

  describe('parseServerUrl', () => {
    it('parses full http and https URLs with optional basePath', () => {
      expect(parseServerUrl('http://localhost:4444')).toEqual({
        host: 'localhost',
        port: 4444,
        ssl: false,
        basePath: undefined,
        baseUrl: 'http://localhost:4444',
      })
      expect(parseServerUrl('https://db.example.com/reasondb/')).toEqual({
        host: 'db.example.com',
        port: 443,
        ssl: true,
        basePath: '/reasondb',
        baseUrl: 'https://db.example.com/reasondb',
      })
    })

    it('infers scheme when omitted', () => {
      expect(parseServerUrl('localhost:4444').ssl).toBe(false)
      expect(parseServerUrl('127.0.0.1:4444').ssl).toBe(false)
      expect(parseServerUrl('db.example.com').ssl).toBe(true)
      expect(parseServerUrl('db.example.com').port).toBe(443)
      expect(parseServerUrl('db.example.com:443').ssl).toBe(true)
      expect(parseServerUrl('db.example.com:8443').ssl).toBe(true)
      expect(parseServerUrl('localhost.evil.com').ssl).toBe(true)
    })

    it('rejects empty, non-http, query-bearing, and credential-bearing URLs', () => {
      expect(() => parseServerUrl('   ')).toThrow(/required/i)
      expect(() => parseServerUrl('ftp://db.example.com')).toThrow(/http/i)
      expect(() => parseServerUrl('https://user:pass@db.example.com')).toThrow(/API Key/i)
      expect(() => parseServerUrl('https://db.example.com?token=123')).toThrow(/query string/i)
    })
  })

  describe('classifyBrowserFetchError', () => {
    it('explains timeouts and CORS/network failures plainly', () => {
      const timeoutErr = new DOMException('aborted', 'AbortError')
      expect(
        classifyBrowserFetchError(timeoutErr, { host: 'localhost', port: 4444, ssl: false }),
      ).toMatch(/timed out/i)

      const fetchErr = new TypeError('Failed to fetch')
      expect(
        classifyBrowserFetchError(fetchErr, { host: 'localhost', port: 4444, ssl: false }),
      ).toMatch(/browser origin/i)
    })
  })
})
