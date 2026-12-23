/**
 * API key storage adapter for both Tauri desktop and browser web builds.
 *
 * - Tauri desktop: writes keys to `api-keys.json` in the app data directory via
 *   `tauri-plugin-store`.
 * - Browser web app: keeps keys in `sessionStorage` by default (cleared when the
 *   tab closes). Keys are only written to `localStorage` when the user explicitly
 *   enables "Remember key in this browser". Keys are never sent to any third-party
 *   backend and are always stripped from the main `reasondb-connections` store.
 */

import { isTauriRuntime } from '@/lib/runtime'

const STORE_FILE = 'api-keys.json'
const SESSION_KEY_PREFIX = 'reasondb:session-key:'
const REMEMBERED_KEY_PREFIX = 'reasondb:remembered-key:'

export interface StoreApiKeyOptions {
  /** Browser only: persist across browser restarts in localStorage (default: false). */
  remember?: boolean
}

function getStorage(kind: 'session' | 'local'): Storage | null {
  if (typeof window === 'undefined') return null
  try {
    return kind === 'session' ? window.sessionStorage : window.localStorage
  } catch {
    return null
  }
}

function safeGet(storage: Storage | null, key: string): string | null {
  if (!storage) return null
  try {
    return storage.getItem(key)
  } catch {
    return null
  }
}

function safeSet(storage: Storage | null, key: string, value: string): void {
  if (!storage) return
  try {
    storage.setItem(key, value)
  } catch {
    // Ignore storage quota or private-mode errors.
  }
}

function safeRemove(storage: Storage | null, key: string): void {
  if (!storage) return
  try {
    storage.removeItem(key)
  } catch {
    // Ignore storage errors.
  }
}

async function getTauriStore() {
  const { load } = await import('@tauri-apps/plugin-store')
  return load(STORE_FILE, { autoSave: true, defaults: {} })
}

export async function storeApiKey(
  connectionId: string,
  apiKey: string,
  options?: StoreApiKeyOptions,
): Promise<void> {
  if (isTauriRuntime()) {
    const store = await getTauriStore()
    await store.set(connectionId, apiKey)
    return
  }

  const session = getStorage('session')
  const local = getStorage('local')
  if (options?.remember) {
    safeSet(local, `${REMEMBERED_KEY_PREFIX}${connectionId}`, apiKey)
    safeRemove(session, `${SESSION_KEY_PREFIX}${connectionId}`)
  } else {
    safeSet(session, `${SESSION_KEY_PREFIX}${connectionId}`, apiKey)
    safeRemove(local, `${REMEMBERED_KEY_PREFIX}${connectionId}`)
  }
}

export async function getApiKey(connectionId: string): Promise<string | null> {
  if (isTauriRuntime()) {
    const store = await getTauriStore()
    const val = await store.get<string>(connectionId)
    return val ?? null
  }

  const sessionVal = safeGet(getStorage('session'), `${SESSION_KEY_PREFIX}${connectionId}`)
  if (sessionVal) return sessionVal
  return safeGet(getStorage('local'), `${REMEMBERED_KEY_PREFIX}${connectionId}`)
}

export async function deleteApiKey(connectionId: string): Promise<void> {
  if (isTauriRuntime()) {
    const store = await getTauriStore()
    await store.delete(connectionId)
    return
  }

  safeRemove(getStorage('session'), `${SESSION_KEY_PREFIX}${connectionId}`)
  safeRemove(getStorage('local'), `${REMEMBERED_KEY_PREFIX}${connectionId}`)
}

/**
 * Returns true when an API key is explicitly remembered in browser localStorage.
 */
export function hasRememberedApiKey(connectionId: string): boolean {
  if (isTauriRuntime()) return false
  return Boolean(safeGet(getStorage('local'), `${REMEMBERED_KEY_PREFIX}${connectionId}`))
}

/**
 * Remove all session-scoped API keys from sessionStorage.
 */
export function clearSessionApiKeys(): void {
  const session = getStorage('session')
  if (!session) return
  try {
    const keysToRemove: string[] = []
    for (let i = 0; i < session.length; i += 1) {
      const key = session.key(i)
      if (key && key.startsWith(SESSION_KEY_PREFIX)) {
        keysToRemove.push(key)
      }
    }
    keysToRemove.forEach((key) => session.removeItem(key))
  } catch {
    // Ignore storage errors.
  }
}
