import { useState, useEffect, useCallback, useId, type ReactNode } from 'react'
import { CheckCircle, CircleNotch, WarningCircle } from '@phosphor-icons/react'
import { formatDuration } from '@/lib/format'
import { useConnectionStore } from '@/stores/connectionStore'
import { getClient, createClientFromConnection, setClient, type LlmModelConfig, type LlmSettings as LlmSettingsType, type LlmTestStatus, type ChunkStrategy } from '@/lib/api'
import { useLlmHealthStore } from '@/stores/llmHealthStore'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/Select'
import { Button } from '@/components/ui/Button'
import { EmptyState } from '@/components/ui/EmptyState'
import { Input } from '@/components/ui/Input'
import { Label } from '@/components/ui/Label'
import { Notice } from '@/components/ui/Notice'

const CHUNK_STRATEGIES: { value: ChunkStrategy; label: string; description: string }[] = [
  {
    value: 'agentic',
    label: 'Agentic (default)',
    description: 'The ingestion LLM decides which lines belong together. Falls back to Markdown structure when no LLM is configured.',
  },
  {
    value: 'markdown_aware',
    label: 'Markdown structure',
    description: 'Splits at headings, paragraphs, and code blocks. Gives the same result every time and needs no LLM.',
  },
]

export const CHUNK_STRATEGY_KEY = 'reasondb:chunk_strategy'

const PROVIDERS = [
  { value: 'openai', label: 'OpenAI' },
  { value: 'anthropic', label: 'Anthropic' },
  { value: 'gemini', label: 'Google Gemini' },
  { value: 'glm', label: 'GLM (Zhipu AI)' },
  { value: 'kimi', label: 'Kimi (Moonshot)' },
  { value: 'ollama', label: 'Ollama (Local)' },
  { value: 'vertex', label: 'Google Vertex AI' },
  { value: 'bedrock', label: 'AWS Bedrock' },
]

const PROVIDER_MODELS: Record<string, { value: string; label: string }[]> = {
  openai: [
    // GPT-5 family (current frontier)
    { value: 'gpt-5.4', label: 'GPT-5.4 (Latest)' },
    { value: 'gpt-5.4-pro', label: 'GPT-5.4 Pro' },
    { value: 'gpt-5', label: 'GPT-5' },
    { value: 'gpt-5-mini', label: 'GPT-5 Mini' },
    { value: 'gpt-5-nano', label: 'GPT-5 Nano' },
    // GPT-4.1 family
    { value: 'gpt-4.1', label: 'GPT-4.1' },
    { value: 'gpt-4.1-mini', label: 'GPT-4.1 Mini' },
    { value: 'gpt-4.1-nano', label: 'GPT-4.1 Nano' },
    // o-series reasoning
    { value: 'o3', label: 'o3' },
    { value: 'o3-pro', label: 'o3 Pro' },
    { value: 'o4-mini', label: 'o4-mini' },
    { value: 'o3-mini', label: 'o3-mini' },
    { value: 'o1', label: 'o1' },
  ],
  anthropic: [
    // Claude 4.6 (latest, Feb 2026)
    { value: 'claude-opus-4-6', label: 'Claude Opus 4.6 (Latest)' },
    { value: 'claude-sonnet-4-6', label: 'Claude Sonnet 4.6 (Latest)' },
    { value: 'claude-haiku-4-5', label: 'Claude Haiku 4.5 (Latest)' },
    // Claude 4.5
    { value: 'claude-opus-4-5', label: 'Claude Opus 4.5' },
    { value: 'claude-sonnet-4-5', label: 'Claude Sonnet 4.5' },
    // Claude 4.1 / 4.0
    { value: 'claude-opus-4-1', label: 'Claude Opus 4.1' },
    { value: 'claude-sonnet-4-0', label: 'Claude Sonnet 4' },
    { value: 'claude-opus-4-0', label: 'Claude Opus 4' },
    // Claude 3 (legacy, Haiku retiring Apr 2026)
    { value: 'claude-3-haiku-20240307', label: 'Claude 3 Haiku (Retiring Apr 2026)' },
  ],
  gemini: [
    // Gemini 3 (preview, Feb 2026)
    { value: 'gemini-3.1-pro-preview', label: 'Gemini 3.1 Pro (Preview)' },
    { value: 'gemini-3-flash-preview', label: 'Gemini 3 Flash (Preview)' },
    { value: 'gemini-3.1-flash-lite-preview', label: 'Gemini 3.1 Flash Lite (Preview)' },
    // Gemini 2.5 (stable)
    { value: 'gemini-2.5-pro', label: 'Gemini 2.5 Pro' },
    { value: 'gemini-2.5-flash', label: 'Gemini 2.5 Flash' },
    { value: 'gemini-2.5-flash-lite', label: 'Gemini 2.5 Flash Lite' },
    // Gemini 2.0
    { value: 'gemini-2.0-flash', label: 'Gemini 2.0 Flash' },
    { value: 'gemini-2.0-flash-lite', label: 'Gemini 2.0 Flash Lite' },
    // Gemini 1.5
    { value: 'gemini-1.5-pro', label: 'Gemini 1.5 Pro' },
    { value: 'gemini-1.5-flash', label: 'Gemini 1.5 Flash' },
  ],
  glm: [
    { value: 'glm-4-plus', label: 'GLM-4 Plus' },
    { value: 'glm-4', label: 'GLM-4' },
    { value: 'glm-4-flash', label: 'GLM-4 Flash' },
    { value: 'glm-4-air', label: 'GLM-4 Air' },
    { value: 'glm-3-turbo', label: 'GLM-3 Turbo' },
  ],
  kimi: [
    { value: 'moonshot-v1-8k', label: 'Moonshot v1 8K' },
    { value: 'moonshot-v1-32k', label: 'Moonshot v1 32K' },
    { value: 'moonshot-v1-128k', label: 'Moonshot v1 128K' },
  ],
  ollama: [
    // Llama 4 (latest Meta, 2025)
    { value: 'llama4:scout', label: 'Llama 4 Scout' },
    { value: 'llama4:maverick', label: 'Llama 4 Maverick' },
    // Llama 3.x
    { value: 'llama3.2', label: 'Llama 3.2' },
    { value: 'llama3.1', label: 'Llama 3.1' },
    // DeepSeek
    { value: 'deepseek-r1', label: 'DeepSeek R1' },
    { value: 'deepseek-v3', label: 'DeepSeek V3' },
    // Qwen
    { value: 'qwen3', label: 'Qwen 3' },
    { value: 'qwen2.5', label: 'Qwen 2.5' },
    // Mistral
    { value: 'mistral-large', label: 'Mistral Large' },
    { value: 'mistral', label: 'Mistral 7B' },
    { value: 'mixtral', label: 'Mixtral' },
    // Google / Microsoft
    { value: 'gemma2', label: 'Gemma 2' },
    { value: 'phi4', label: 'Phi-4' },
    { value: 'phi3', label: 'Phi-3' },
    // Code
    { value: 'codellama', label: 'Code Llama' },
  ],
  vertex: [
    // Gemini 3 (preview)
    { value: 'gemini-3.1-pro-preview', label: 'Gemini 3.1 Pro (Preview)' },
    { value: 'gemini-3-flash-preview', label: 'Gemini 3 Flash (Preview)' },
    // Gemini 2.5
    { value: 'gemini-2.5-pro', label: 'Gemini 2.5 Pro' },
    { value: 'gemini-2.5-flash', label: 'Gemini 2.5 Flash' },
    // Gemini 2.0
    { value: 'gemini-2.0-flash', label: 'Gemini 2.0 Flash' },
    // Claude 4.6 on Vertex
    { value: 'claude-opus-4-6', label: 'Claude Opus 4.6' },
    { value: 'claude-sonnet-4-6', label: 'Claude Sonnet 4.6' },
    { value: 'claude-haiku-4-5@20251001', label: 'Claude Haiku 4.5' },
    // Claude 4.5 on Vertex
    { value: 'claude-opus-4-5@20251101', label: 'Claude Opus 4.5' },
    { value: 'claude-sonnet-4-5@20250929', label: 'Claude Sonnet 4.5' },
  ],
  bedrock: [
    // Claude 4.6 (latest, Feb 2026)
    { value: 'anthropic.claude-opus-4-6-v1', label: 'Claude Opus 4.6 (Latest)' },
    { value: 'anthropic.claude-sonnet-4-6', label: 'Claude Sonnet 4.6 (Latest)' },
    { value: 'anthropic.claude-haiku-4-5-20251001-v1:0', label: 'Claude Haiku 4.5' },
    // Claude 4.5
    { value: 'anthropic.claude-opus-4-5-20251101-v1:0', label: 'Claude Opus 4.5' },
    { value: 'anthropic.claude-sonnet-4-5-20250929-v1:0', label: 'Claude Sonnet 4.5' },
    // Llama 4
    { value: 'meta.llama4-maverick-17b-instruct-v1:0', label: 'Llama 4 Maverick 17B' },
    { value: 'meta.llama4-scout-17b-instruct-v1:0', label: 'Llama 4 Scout 17B' },
    { value: 'meta.llama3-70b-instruct-v1:0', label: 'Llama 3 70B' },
    // Amazon Nova
    { value: 'amazon.nova-pro-v1:0', label: 'Amazon Nova Pro' },
    { value: 'amazon.nova-lite-v1:0', label: 'Amazon Nova Lite' },
    { value: 'amazon.nova-micro-v1:0', label: 'Amazon Nova Micro' },
  ],
}

const CUSTOM_MODEL_VALUE = '__custom__'

/** Matches the sentinel values produced by the server's mask_key(): "xxxx...xxxx" or "****" */
function isMaskedKey(key: string): boolean {
  return key === '****' || /^.{4}\.\.\..{4}$/.test(key)
}

function Field({ id, label, hint, children }: { id: string; label: string; hint?: ReactNode; children: ReactNode }) {
  return (
    <div className="grid gap-1.5">
      <Label htmlFor={id}>{label}</Label>
      {children}
      {hint && <p className="text-xs leading-4 text-overlay-0">{hint}</p>}
    </div>
  )
}

function ModelSelect({
  id,
  provider,
  value,
  onChange,
}: {
  id: string
  provider: string
  value?: string
  onChange: (model: string | undefined) => void
}) {
  const models = PROVIDER_MODELS[provider] ?? []
  const isKnown = !!value && models.some((m) => m.value === value)
  const [isCustom, setIsCustom] = useState(!isKnown && !!value)

  const handleSelect = (selected: string) => {
    const custom = selected === CUSTOM_MODEL_VALUE
    setIsCustom(custom)
    if (!custom) onChange(selected || undefined)
  }

  return (
    <>
      <Select value={isCustom ? CUSTOM_MODEL_VALUE : (value ?? '')} onValueChange={handleSelect}>
        <SelectTrigger id={id}>
          <SelectValue placeholder="Select a model" />
        </SelectTrigger>
        <SelectContent>
          {models.map((m) => (
            <SelectItem key={m.value} value={m.value}>
              {m.label}
            </SelectItem>
          ))}
          <SelectItem value={CUSTOM_MODEL_VALUE}>Custom</SelectItem>
        </SelectContent>
      </Select>
      {isCustom && (
        <Input
          aria-label="Custom model name"
          value={value ?? ''}
          onChange={(e) => onChange(e.target.value || undefined)}
          placeholder="Model name"
          className="font-mono text-[13px]"
          autoFocus
        />
      )}
    </>
  )
}

function ApiKeyField({
  id,
  label,
  placeholder,
  value,
  onChange,
}: {
  id: string
  label: string
  placeholder: string
  value?: string
  onChange: (key: string | undefined) => void
}) {
  const isSaved = !!value && isMaskedKey(value)
  // The server only returns a masked key. Keep it, so clearing the field goes back to "unchanged".
  const [savedKey, setSavedKey] = useState<string>()

  const handleChange = (text: string) => {
    if (isSaved) setSavedKey(value)
    onChange(text || (isSaved ? value : savedKey))
  }

  const handleRemove = () => {
    setSavedKey(undefined)
    onChange(undefined)
  }

  return (
    <Field
      id={id}
      label={label}
      hint={
        isSaved && (
          <>
            A key is saved. Type to replace it, or{' '}
            <button type="button" onClick={handleRemove} className="rounded-sm text-subtext-0 underline underline-offset-2">
              remove it
            </button>
            .
          </>
        )
      }
    >
      <Input
        id={id}
        type="password"
        autoComplete="off"
        value={isSaved ? '' : (value ?? '')}
        onChange={(e) => handleChange(e.target.value)}
        placeholder={isSaved ? value : placeholder}
        className="font-mono text-[13px]"
      />
    </Field>
  )
}

/**
 * Extract a human-readable message from a server error string.
 * Server errors often embed a JSON payload like:
 *   "... ProviderError: {"type":"error","error":{"type":"...","message":"..."},...}"
 * This pulls out the innermost `message` field, or falls back to the
 * text that precedes the JSON if no message field is found.
 */
function extractErrorMessage(raw: string): string {
  // Try to parse any embedded JSON object in the string
  const jsonStart = raw.indexOf('{')
  if (jsonStart !== -1) {
    try {
      const json = JSON.parse(raw.slice(jsonStart))
      // Anthropic / OpenAI shape: { error: { message: "..." } }
      if (json?.error?.message) return json.error.message
      // Generic shape: { message: "..." }
      if (json?.message) return json.message
    } catch {
      // Not valid JSON. Use the text instead.
    }
  }
  // Strip well-known prefixes to shorten the text
  return raw
    .replace(/^Reasoning error:\s*/i, '')
    .replace(/^.*?ProviderError:\s*/i, '')
    .replace(/^.*?CompletionError:\s*/i, '')
    .trim()
}

function TestStatus({ status, testing }: { status?: LlmTestStatus; testing: boolean }) {
  if (!testing && !status) return null
  return (
    <span className="flex items-center gap-1.5 text-xs tabular-nums text-overlay-0" role="status">
      {testing ? (
        <>
          <CircleNotch size={14} className="animate-spin" aria-hidden="true" />
          Testing
        </>
      ) : status?.ok ? (
        <>
          <CheckCircle size={14} className="text-query" aria-hidden="true" />
          Connected{status.latency_ms != null && `, ${formatDuration(status.latency_ms)}`}
        </>
      ) : (
        <>
          <WarningCircle size={14} className="text-red" aria-hidden="true" />
          Test failed
        </>
      )}
    </span>
  )
}

function ModelConfigForm({
  label,
  description,
  config,
  onChange,
  status,
  testing,
}: {
  label: string
  description: string
  config: LlmModelConfig
  onChange: (config: LlmModelConfig) => void
  status?: LlmTestStatus
  testing: boolean
}) {
  const id = useId()
  const isOllama = config.provider === 'ollama'
  const isVertex = config.provider === 'vertex'
  const isBedrock = config.provider === 'bedrock'

  const update = (patch: Partial<LlmModelConfig>) => {
    // Clear model when provider changes so the dropdown resets cleanly
    if ('provider' in patch && patch.provider !== config.provider) {
      onChange({ ...config, ...patch, model: undefined })
    } else {
      onChange({ ...config, ...patch })
    }
  }

  const updateOptions = (patch: Record<string, unknown>) => {
    onChange({
      ...config,
      options: { ...config.options, ...patch },
    })
  }

  return (
    <section>
      <div className="flex items-baseline justify-between gap-4">
        <h3 className="text-sm font-semibold text-text">{label}</h3>
        <TestStatus status={status} testing={testing} />
      </div>
      <p className="mt-0.5 text-[13px] leading-5 text-overlay-0">{description}</p>

      <div className="mt-4 space-y-4">
        <Field id={`${id}-provider`} label="Provider">
          <Select value={config.provider} onValueChange={(v) => update({ provider: v })}>
            <SelectTrigger id={`${id}-provider`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {PROVIDERS.map((p) => (
                <SelectItem key={p.value} value={p.value}>
                  {p.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </Field>

        <Field id={`${id}-model`} label="Model">
          <ModelSelect
            key={config.provider}
            id={`${id}-model`}
            provider={config.provider}
            value={config.model}
            onChange={(model) => update({ model })}
          />
        </Field>

        {!isOllama && !isBedrock && (
          <ApiKeyField
            id={`${id}-key`}
            label={isVertex ? 'Google Cloud access token' : 'API key'}
            placeholder={isVertex ? 'Bearer token from gcloud auth' : 'sk-...'}
            value={config.api_key}
            onChange={(api_key) => update({ api_key })}
          />
        )}

        {(isOllama || isVertex) && (
          <Field
            id={`${id}-url`}
            label="Base URL"
            hint={isVertex && 'The OpenAI-compatible endpoint of your Vertex project.'}
          >
            <Input
              id={`${id}-url`}
              value={config.base_url || ''}
              onChange={(e) => update({ base_url: e.target.value || undefined })}
              placeholder={
                isVertex
                  ? 'https://LOCATION-aiplatform.googleapis.com/v1/projects/PROJECT/locations/LOCATION/endpoints/openapi'
                  : 'http://localhost:11434/v1'
              }
              className="font-mono text-[13px]"
            />
          </Field>
        )}

        {isBedrock && (
          <Field id={`${id}-region`} label="Region">
            <Input
              id={`${id}-region`}
              value={config.region || ''}
              onChange={(e) => update({ region: e.target.value || undefined })}
              placeholder="us-east-1"
              className="font-mono text-[13px]"
            />
          </Field>
        )}

        <div className="grid grid-cols-2 gap-3">
          <Field id={`${id}-temperature`} label="Temperature">
            <Input
              id={`${id}-temperature`}
              type="number"
              min="0"
              max="2"
              step="0.1"
              value={config.options?.temperature ?? ''}
              onChange={(e) => updateOptions({ temperature: e.target.value ? parseFloat(e.target.value) : undefined })}
              placeholder="Default"
              className="tabular-nums"
            />
          </Field>
          <Field id={`${id}-tokens`} label="Max tokens">
            <Input
              id={`${id}-tokens`}
              type="number"
              min="1"
              step="1"
              value={config.options?.max_tokens ?? ''}
              onChange={(e) => updateOptions({ max_tokens: e.target.value ? parseInt(e.target.value, 10) : undefined })}
              placeholder="Default"
              className="tabular-nums"
            />
          </Field>
        </div>

        <label className="flex items-center gap-2 text-[13px] text-subtext-0">
          <input
            type="checkbox"
            checked={config.options?.disable_thinking ?? false}
            onChange={(e) => updateOptions({ disable_thinking: e.target.checked })}
            className="accent-action"
          />
          Turn off extended thinking
        </label>

        {status && !status.ok && !testing && (
          <Notice kind="error" title={extractErrorMessage(status.error ?? 'Connection test failed')} />
        )}
      </div>
    </section>
  )
}

export function AgentSettings() {
  const { activeConnectionId, connections } = useConnectionStore()
  const [settings, setSettings] = useState<LlmSettingsType | null>(null)
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [success, setSuccess] = useState<string | null>(null)
  const [chunkStrategy, setChunkStrategy] = useState<ChunkStrategy>(
    () => (localStorage.getItem(CHUNK_STRATEGY_KEY) as ChunkStrategy | null) ?? 'agentic'
  )

  const { testResult, testing, setTestResult, setTesting } = useLlmHealthStore()

  const getOrCreateClient = useCallback(() => {
    if (!activeConnectionId) return null
    let client = getClient(activeConnectionId)
    if (!client) {
      const conn = connections.find((c) => c.id === activeConnectionId)
      if (!conn) return null
      client = createClientFromConnection(conn)
      setClient(activeConnectionId, client)
    }
    return client
  }, [activeConnectionId, connections])

  const runTest = useCallback(async (currentSettings?: LlmSettingsType) => {
    const client = getOrCreateClient()
    if (!client) return
    setTesting(true)
    try {
      const result = await client.testLlmConfig(
        currentSettings
          ? { ingestion: currentSettings.ingestion, retrieval: currentSettings.retrieval }
          : undefined
      )
      setTestResult(result)
    } catch {
      setTestResult({
        ingestion: { ok: false, error: 'Test request failed' },
        retrieval: { ok: false, error: 'Test request failed' },
      })
    } finally {
      setTesting(false)
    }
  }, [getOrCreateClient, setTestResult, setTesting])

  const loadSettings = useCallback(async () => {
    if (!activeConnectionId) {
      setLoading(false)
      return
    }
    const client = getOrCreateClient()
    if (!client) {
      setLoading(false)
      setError('Not connected to the server')
      return
    }

    setLoading(true)
    setError(null)
    try {
      const s = await client.getLlmConfig()
      setSettings(s)
    } catch (err) {
      const msg = err instanceof Error ? err.message : 'Failed to load settings'
      if (msg.toLowerCase().includes('not found') || msg.includes('404')) {
        setSettings({
          ingestion: { provider: 'openai', options: {} },
          retrieval: { provider: 'openai', options: {} },
        })
      } else {
        setError(msg)
      }
    } finally {
      setLoading(false)
    }
  }, [activeConnectionId, getOrCreateClient])

  useEffect(() => {
    loadSettings().then(() => {
      // runTest will use stored settings on initial load (settings state not yet populated here)
      runTest()
    })
  }, [loadSettings, runTest])

  const handleSave = async () => {
    if (!activeConnectionId || !settings) return
    const client = getOrCreateClient()
    if (!client) return

    setSaving(true)
    setError(null)
    setSuccess(null)
    try {
      const result = await client.updateLlmConfig(settings)
      setSettings(result)
      localStorage.setItem(CHUNK_STRATEGY_KEY, chunkStrategy)
      setSuccess('Saved')
      setTimeout(() => setSuccess(null), 3000)
      runTest(result)
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Failed to save settings')
    } finally {
      setSaving(false)
    }
  }

  if (!activeConnectionId) {
    return <EmptyState title="Not connected">Connect to a server to change its agent settings.</EmptyState>
  }

  if (loading) {
    return (
      <div className="flex h-full items-center justify-center text-overlay-0">
        <CircleNotch size={18} className="animate-spin" aria-label="Loading settings" />
      </div>
    )
  }

  if (!settings) {
    return (
      <EmptyState
        title="Could not load settings"
        action={
          <Button variant="outline" onClick={loadSettings}>
            Try again
          </Button>
        }
      >
        {error}
      </EmptyState>
    )
  }

  return (
    <div className="flex h-full flex-col">
      <header className="flex h-11 shrink-0 items-center gap-1 border-b border-border pl-4 pr-3">
        <h2 className="mr-auto text-[13px] font-semibold text-text">Agent settings</h2>
        <span className="mr-2 text-xs text-overlay-0" role="status">
          {success}
        </span>
        <Button size="sm" variant="ghost" onClick={loadSettings}>
          Reload
        </Button>
        <Button size="sm" variant="ghost" onClick={() => runTest(settings)} loading={testing}>
          Test connection
        </Button>
        <Button size="sm" onClick={handleSave} loading={saving} className="ml-1">
          Save
        </Button>
      </header>

      <div className="min-h-0 flex-1 overflow-auto">
        <div className="mx-auto max-w-3xl px-6 py-8">
          {error && <Notice kind="error" title={error} className="mb-6" />}

          <div className="grid gap-x-10 gap-y-8 md:grid-cols-2">
            <ModelConfigForm
              label="Ingestion"
              description="Splits and summarizes new documents."
              config={settings.ingestion}
              onChange={(ingestion) => setSettings({ ...settings, ingestion })}
              status={testResult?.ingestion}
              testing={testing}
            />
            <ModelConfigForm
              label="Retrieval"
              description="Reads the tree to answer REASON queries."
              config={settings.retrieval}
              onChange={(retrieval) => setSettings({ ...settings, retrieval })}
              status={testResult?.retrieval}
              testing={testing}
            />
          </div>

          <fieldset className="mt-8 border-t border-border pt-6">
            <legend className="sr-only">Chunking</legend>
            <h3 className="text-sm font-semibold text-text" aria-hidden="true">
              Chunking
            </h3>
            <p className="mt-0.5 text-[13px] leading-5 text-overlay-0">
              How documents added from this browser are split before they are summarized.
            </p>
            <div className="mt-4 space-y-3">
              {CHUNK_STRATEGIES.map((strategy) => (
                <label key={strategy.value} className="flex items-start gap-2.5">
                  <input
                    type="radio"
                    name="chunk_strategy"
                    value={strategy.value}
                    checked={chunkStrategy === strategy.value}
                    onChange={() => setChunkStrategy(strategy.value)}
                    className="mt-1 shrink-0 accent-action"
                  />
                  <span>
                    <span className="block text-[13px] font-medium leading-5 text-text">{strategy.label}</span>
                    <span className="block max-w-prose text-[13px] leading-5 text-overlay-0">{strategy.description}</span>
                  </span>
                </label>
              ))}
            </div>
          </fieldset>
        </div>
      </div>
    </div>
  )
}
