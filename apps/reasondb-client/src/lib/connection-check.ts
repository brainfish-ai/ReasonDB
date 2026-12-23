import { createClient, type ReasonDBClient } from '@/lib/api'
import { buildServerBaseUrl, getCurrentPageOrigin, isLoopbackHost, isPrivateHost } from '@/lib/runtime'

export interface ConnectionTarget {
  host: string
  port: number
  ssl: boolean
  basePath?: string
  apiKey?: string
}

export interface ConnectionStatus {
  kind: 'success' | 'warning' | 'error'
  title: string
  detail?: string
  /** Environment line the server needs before this page may call it. */
  corsSnippet?: string
}

export type ConnectionCheck =
  | { ok: true; client: ReasonDBClient; version?: string }
  | { ok: false; needsApiKey: boolean; status: ConnectionStatus }

export function getCorsSnippet(origin: string | null = getCurrentPageOrigin()): string {
  return `REASONDB_CORS_ORIGINS="${origin ?? 'https://your-web-client.example'}"`
}

/**
 * Split a connection error into a short headline and the next step.
 * Browsers report blocked origins and stopped servers identically, so the copy covers both.
 */
export function describeConnectionError(message: string): ConnectionStatus {
  if (/accepts requests from this browser origin/i.test(message)) {
    return {
      kind: 'error',
      title: message.split('. ', 1)[0],
      detail: 'If the server is running, it does not allow this page yet. Add this line to its environment and restart it.',
      corsSnippet: getCorsSnippet(),
    }
  }

  const sentenceEnd = message.search(/\.\s/)
  if (sentenceEnd === -1) return { kind: 'error', title: message.replace(/\.$/, '') }
  return {
    kind: 'error',
    title: message.slice(0, sentenceEnd),
    detail: message.slice(sentenceEnd + 1).trim(),
  }
}

/**
 * Chrome asks before a public page may reach this computer or the local network, and a refusal
 * looks like a server that is down. Browsers without this permission reject the query.
 */
async function isLocalNetworkDenied(targetHost: string, pageHost = window.location.hostname): Promise<boolean> {
  const isLocal = (host: string) => isLoopbackHost(host) || isPrivateHost(host)
  if (!isLocal(targetHost) || isLocal(pageHost)) return false
  const states = await Promise.all(
    [isLoopbackHost(targetHost) ? 'loopback-network' : 'local-network', 'local-network-access'].map(async (name) => {
      try {
        return (await navigator.permissions.query({ name: name as PermissionName })).state
      } catch {
        return null
      }
    }),
  )
  return states.find((state) => state !== null) === 'denied'
}

/** Reach the server, then confirm that the key (or its absence) is accepted. */
export async function checkConnection(target: ConnectionTarget): Promise<ConnectionCheck> {
  const apiKey = target.apiKey?.trim() || undefined
  const client = createClient({
    host: target.host,
    port: target.port,
    basePath: target.basePath,
    useSsl: target.ssl,
    apiKey,
  })

  const health = await client.testConnection()
  if (!health.success) {
    if (await isLocalNetworkDenied(target.host)) {
      return {
        ok: false,
        needsApiKey: false,
        status: {
          kind: 'error',
          title: `The browser blocked ${buildServerBaseUrl(target)}`,
          detail: 'Local network access is turned off for this page. Allow it in the site settings, then try again.',
        },
      }
    }
    return {
      ok: false,
      needsApiKey: false,
      status: describeConnectionError(health.error ?? 'Connection failed'),
    }
  }

  if (!apiKey) {
    const { authRequired } = await client.checkAuth()
    if (authRequired) {
      return {
        ok: false,
        needsApiKey: true,
        status: {
          kind: 'warning',
          title: 'API key required',
          detail: `${buildServerBaseUrl(target)} is running with authentication on.`,
        },
      }
    }
    return { ok: true, client, version: health.version }
  }

  try {
    // Skip the cache so a revoked key is never reported as valid.
    await client.listTables(true)
  } catch (error) {
    return {
      ok: false,
      needsApiKey: true,
      status: describeConnectionError(error instanceof Error ? error.message : 'API key rejected'),
    }
  }
  return { ok: true, client, version: health.version }
}

export function describeSuccess(check: { version?: string }, usedApiKey: boolean): ConnectionStatus {
  return {
    kind: 'success',
    title: usedApiKey ? 'Server reachable, API key accepted' : 'Server reachable',
    detail: check.version ? `Version ${check.version}` : undefined,
  }
}
