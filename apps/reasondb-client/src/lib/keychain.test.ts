import { describe, it, expect, beforeEach } from 'vitest'
import {
  clearSessionApiKeys,
  deleteApiKey,
  getApiKey,
  hasRememberedApiKey,
  storeApiKey,
} from './keychain'

describe('keychain browser storage adapter', () => {
  beforeEach(() => {
    window.sessionStorage.clear()
    window.localStorage.clear()
  })

  it('stores API keys in sessionStorage by default', async () => {
    await storeApiKey('conn-1', 'secret-session')

    expect(window.sessionStorage.getItem('reasondb:session-key:conn-1')).toBe('secret-session')
    expect(window.localStorage.getItem('reasondb:remembered-key:conn-1')).toBeNull()
    expect(hasRememberedApiKey('conn-1')).toBe(false)
    await expect(getApiKey('conn-1')).resolves.toBe('secret-session')
  })

  it('stores API keys in localStorage only when remember is true', async () => {
    await storeApiKey('conn-2', 'secret-local', { remember: true })

    expect(window.localStorage.getItem('reasondb:remembered-key:conn-2')).toBe('secret-local')
    expect(window.sessionStorage.getItem('reasondb:session-key:conn-2')).toBeNull()
    expect(hasRememberedApiKey('conn-2')).toBe(true)
    await expect(getApiKey('conn-2')).resolves.toBe('secret-local')
  })

  it('moves keys between localStorage and sessionStorage when remember changes', async () => {
    await storeApiKey('conn-3', 'key-v1', { remember: true })
    expect(hasRememberedApiKey('conn-3')).toBe(true)

    await storeApiKey('conn-3', 'key-v1', { remember: false })
    expect(hasRememberedApiKey('conn-3')).toBe(false)
    expect(window.localStorage.getItem('reasondb:remembered-key:conn-3')).toBeNull()
    expect(window.sessionStorage.getItem('reasondb:session-key:conn-3')).toBe('key-v1')
  })

  it('deletes keys from both sessionStorage and localStorage', async () => {
    await storeApiKey('conn-4', 'temp-key', { remember: false })
    window.localStorage.setItem('reasondb:remembered-key:conn-4', 'stale-key')

    await deleteApiKey('conn-4')

    expect(window.sessionStorage.getItem('reasondb:session-key:conn-4')).toBeNull()
    expect(window.localStorage.getItem('reasondb:remembered-key:conn-4')).toBeNull()
    await expect(getApiKey('conn-4')).resolves.toBeNull()
  })

  it('clears only session-scoped ReasonDB keys', async () => {
    window.sessionStorage.setItem('unrelated-key', 'keep-me')
    await storeApiKey('conn-a', 'a')
    await storeApiKey('conn-b', 'b', { remember: true })

    clearSessionApiKeys()

    expect(window.sessionStorage.getItem('unrelated-key')).toBe('keep-me')
    await expect(getApiKey('conn-a')).resolves.toBeNull()
    await expect(getApiKey('conn-b')).resolves.toBe('b')
  })
})
