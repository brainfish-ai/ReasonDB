/**
 * Runtime detection and URL helpers shared between the browser web app
 * and the Tauri desktop app.
 */

export interface ParsedServerUrl {
  host: string
  port: number
  ssl: boolean
  basePath?: string
  baseUrl: string
}

export interface ServerEndpointLike {
  host: string
  port: number
  ssl?: boolean
  useSsl?: boolean
  basePath?: string
}

/**
 * Returns true when running inside the Tauri desktop webview.
 */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
}

/**
 * Open an external link via Tauri shell on desktop or a safe new tab in browsers.
 * Only permits http: and https: URLs.
 */
export async function openExternalUrl(url: string): Promise<void> {
  let parsed: URL
  try {
    parsed = new URL(url)
  } catch {
    throw new Error('Invalid external URL')
  }
  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new Error(`Blocked external URL with disallowed scheme: ${parsed.protocol}`)
  }
  const safeUrl = parsed.toString()

  if (isTauriRuntime()) {
    try {
      const { open } = await import('@tauri-apps/plugin-shell')
      await open(safeUrl)
      return
    } catch {
      // Fall through to window.open if shell plugin is unavailable.
    }
  }
  if (typeof window !== 'undefined') {
    window.open(safeUrl, '_blank', 'noopener,noreferrer')
  }
}

/**
 * Returns true for loopback hosts where browsers usually exempt mixed-content blocking.
 */
export function isLoopbackHost(host: string): boolean {
  const normalized = host.trim().toLowerCase().replace(/^\[|\]$/g, '')
  if (
    normalized === 'localhost' ||
    normalized === '::1' ||
    normalized.endsWith('.localhost')
  ) {
    return true
  }
  const ipv4Match = normalized.match(/^127\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})$/)
  if (!ipv4Match) return false
  return ipv4Match.slice(1).every((octet) => Number(octet) <= 255)
}

/** Addresses that only resolve on the local network. */
export function isPrivateHost(host: string): boolean {
  const normalized = host.trim().toLowerCase().replace(/^\[|\]$/g, '')
  if (normalized.endsWith('.local')) return true
  if (normalized.includes(':')) return /^(f[cd]|fe[89ab])/.test(normalized)
  return /^(10|192\.168|169\.254|172\.(1[6-9]|2\d|3[01]))(\.\d{1,3}){2,3}$/.test(normalized)
}

export function getCurrentPageProtocol(): string | null {
  if (typeof window === 'undefined' || !window.location?.protocol) return null
  return window.location.protocol
}

export function getCurrentPageOrigin(): string | null {
  if (typeof window === 'undefined' || !window.location?.origin) return null
  const origin = window.location.origin
  return origin && origin !== 'null' ? origin : null
}

/**
 * Returns true when an HTTPS web page tries to connect to a non-loopback HTTP server.
 * Modern browsers block these requests under mixed-content rules.
 */
export function isMixedContentRisk(
  targetSsl: boolean,
  host: string,
  pageProtocol: string | null = getCurrentPageProtocol(),
): boolean {
  if (isTauriRuntime()) return false
  if (pageProtocol !== 'https:') return false
  if (targetSsl) return false
  return !isLoopbackHost(host)
}

/**
 * Normalize an optional URL path prefix so it starts with `/` and has no trailing `/`.
 */
export function normalizeBasePath(basePath?: string): string | undefined {
  if (!basePath) return undefined
  const trimmed = basePath.trim().replace(/\/+$/, '')
  if (!trimmed || trimmed === '/') return undefined
  return trimmed.startsWith('/') ? trimmed : `/${trimmed}`
}

/**
 * Build the base HTTP URL for API calls, omitting default ports (80 / 443).
 */
export function buildServerBaseUrl(config: ServerEndpointLike): string {
  const ssl = config.useSsl ?? config.ssl ?? false
  const protocol = ssl ? 'https' : 'http'
  const rawHost = config.host.trim()
  const formattedHost =
    rawHost.includes(':') && !rawHost.startsWith('[') ? `[${rawHost}]` : rawHost
  const isDefaultPort = (ssl && config.port === 443) || (!ssl && config.port === 80)
  const portPart = isDefaultPort ? '' : `:${config.port}`
  const pathPart = normalizeBasePath(config.basePath) ?? ''
  return `${protocol}://${formattedHost}${portPart}${pathPart}`
}

/**
 * Format a connection endpoint concisely for UI display.
 */
export function formatServerUrl(config: ServerEndpointLike): string {
  return buildServerBaseUrl(config)
}

/**
 * Parse a full endpoint URL (or bare `host:port`) into connection fields.
 * Throws an Error with a plain message if the input is invalid.
 */
export function parseServerUrl(rawInput: string): ParsedServerUrl {
  const input = rawInput.trim()
  if (!input) {
    throw new Error('Server URL is required')
  }

  let withScheme = input
  const hasScheme = /^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//.test(input)
  if (!hasScheme) {
    // Infer http only for loopback hosts; default all remote hosts to https.
    const hostToken = input.split(/[/?#]/, 1)[0]
    const hostOnly = hostToken.startsWith('[')
      ? hostToken.replace(/\]:\d+$/, ']').replace(/^\[|\]$/g, '')
      : hostToken.split(':', 1)[0]
    const useHttp = isLoopbackHost(hostOnly)
    withScheme = useHttp ? `http://${input}` : `https://${input}`
  }

  let parsed: URL
  try {
    parsed = new URL(withScheme)
  } catch {
    throw new Error('Enter a valid URL such as http://localhost:4444 or https://db.example.com')
  }

  if (parsed.protocol !== 'http:' && parsed.protocol !== 'https:') {
    throw new Error('Only http:// and https:// URLs are supported')
  }

  if (!parsed.hostname) {
    throw new Error('Server URL must include a hostname')
  }

  if (parsed.username || parsed.password) {
    throw new Error('Do not embed credentials in the URL. Use the API Key field instead.')
  }

  if (parsed.search || parsed.hash) {
    throw new Error('Server URL must not include a query string or fragment.')
  }

  const ssl = parsed.protocol === 'https:'
  const port = parsed.port ? parseInt(parsed.port, 10) : ssl ? 443 : 80
  if (Number.isNaN(port) || port < 1 || port > 65535) {
    throw new Error('Port must be between 1 and 65535')
  }

  const basePath = normalizeBasePath(parsed.pathname)
  const host = parsed.hostname

  return {
    host,
    port,
    ssl,
    basePath,
    baseUrl: buildServerBaseUrl({ host, port, ssl, basePath }),
  }
}

/**
 * Produce a plain-English error message for failed browser fetch calls.
 */
export function classifyBrowserFetchError(
  error: unknown,
  config: ServerEndpointLike,
): string {
  if (error instanceof DOMException && error.name === 'AbortError') {
    return 'Connection timed out after 5 seconds. Check that the server is reachable.'
  }

  const ssl = config.useSsl ?? config.ssl ?? false
  if (isMixedContentRisk(ssl, config.host)) {
    return (
      `Blocked by browser mixed-content rules. An HTTPS page cannot call an HTTP server ` +
      `at ${config.host}. Put TLS/HTTPS in front of ReasonDB, or run this client locally.`
    )
  }

  const message = error instanceof Error ? error.message : 'Connection failed'
  const isGenericFetchFailure =
    error instanceof TypeError ||
    /failed to fetch|networkerror|load failed/i.test(message)

  if (isGenericFetchFailure && !isTauriRuntime()) {
    return (
      `Could not reach ${buildServerBaseUrl(config)}. ` +
      `Check that the server is running and accepts requests from this browser origin.`
    )
  }

  return message
}
