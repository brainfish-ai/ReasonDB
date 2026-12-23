import type { Monaco } from '@monaco-editor/react'
import { editorColors, lightEditorColors } from './monaco-theme'
import { RQL_AGGREGATES, RQL_KEYWORDS, RQL_OPERATORS } from './rql-syntax'

export const RQL_LANGUAGE_ID = 'rql'
export const RQL_THEME_NAME = 'rql-dark'
export const RQL_LIGHT_THEME_NAME = 'rql-light'

// ─── Language Configuration ────────────────────────────────────────────────

export const rqlLanguageConfig: Monaco['languages']['LanguageConfiguration'] = {
  comments: {
    lineComment: '--',
  },
  brackets: [
    ['[', ']'],
    ['(', ')'],
  ],
  autoClosingPairs: [
    { open: '[', close: ']' },
    { open: '(', close: ')' },
    { open: '"', close: '"', notIn: ['string', 'comment'] },
    { open: "'", close: "'", notIn: ['string', 'comment'] },
  ],
  surroundingPairs: [
    { open: '[', close: ']' },
    { open: '(', close: ')' },
    { open: '"', close: '"' },
    { open: "'", close: "'" },
  ],
}

// ─── Monarch Tokenizer ─────────────────────────────────────────────────────

/** Mirrors the server's lexer. Anything it rejects is `invalid`, and strings may span lines. */
export const rqlTokensProvider = {
  defaultToken: 'invalid',
  tokenPostfix: '.rql',
  ignoreCase: true,
  keywords: [...RQL_KEYWORDS],
  builtinFunctions: [...RQL_AGGREGATES],
  operators: [...RQL_OPERATORS],
  tokenizer: {
    root: [
      [
        /[a-zA-Z_]\w*/,
        {
          cases: {
            '@keywords': 'keyword',
            '@builtinFunctions': 'predefined',
            '@default': 'identifier',
          },
        },
      ],
      [/\s+/, 'white'],
      [/--.*$/, 'comment'],
      [/-?\d+(?:\.\d*)?/, 'number'],
      [/!=|<>|<=|>=|=|<|>/, 'operator'],
      [/[()[\]]/, 'delimiter'],
      [/[;,.*]/, 'delimiter'],
      [/"/, 'string', '@string_double'],
      [/'/, 'string', '@string_single'],
    ],
    string_double: [
      [/[^\\"]+/, 'string'],
      [/\\./, 'string.escape'],
      [/\\$/, 'string.escape'],
      [/"/, 'string', '@pop'],
    ],
    string_single: [
      [/[^\\']+/, 'string'],
      [/\\./, 'string.escape'],
      [/\\$/, 'string.escape'],
      [/'/, 'string', '@pop'],
    ],
  },
}

// ─── RQL Themes ────────────────────────────────────────────────────────────

export interface RqlTokenColors {
  keyword: string
  predefined: string
  identifier: string
  string: string
  escape: string
  number: string
  operator: string
  delimiter: string
  comment: string
  invalid: string
}

/** Every color is at least 4.5:1 on its theme's editor background and current-line highlight. */
export const rqlTokenColors: Record<'dark' | 'light', RqlTokenColors> = {
  dark: {
    keyword: '#60a5fa',
    predefined: '#fbbf24',
    identifier: '#f1f5f9',
    string: '#34d399',
    escape: '#2dd4bf',
    number: '#fbbf24',
    operator: '#cbd5e1',
    delimiter: '#cbd5e1',
    comment: '#94a3b8',
    invalid: '#f87171',
  },
  light: {
    keyword: '#2563eb',
    predefined: '#b45309',
    identifier: '#0f172a',
    string: '#047857',
    escape: '#0f766e',
    number: '#b45309',
    operator: '#475569',
    delimiter: '#475569',
    comment: '#526071',
    invalid: '#b91c1c',
  },
}

export interface RqlTokenRule {
  token: string
  foreground: string
  fontStyle?: string
}

export function rqlTokenRules(mode: 'dark' | 'light'): RqlTokenRule[] {
  const colors = rqlTokenColors[mode]
  const rule = (token: string, color: string, fontStyle?: string): RqlTokenRule => ({
    token,
    foreground: color.slice(1),
    ...(fontStyle && { fontStyle }),
  })
  return [
    rule('keyword', colors.keyword),
    rule('predefined', colors.predefined),
    rule('identifier', colors.identifier),
    rule('string', colors.string),
    rule('string.escape', colors.escape),
    rule('number', colors.number),
    rule('operator', colors.operator),
    rule('delimiter', colors.delimiter),
    rule('comment', colors.comment, 'italic'),
    rule('invalid', colors.invalid),
  ]
}

export const rqlThemeData = {
  base: 'vs-dark' as const,
  inherit: false,
  rules: [{ token: '', foreground: rqlTokenColors.dark.identifier.slice(1) }, ...rqlTokenRules('dark')],
  colors: editorColors,
}

export const rqlLightThemeData = {
  base: 'vs' as const,
  inherit: false,
  rules: [{ token: '', foreground: rqlTokenColors.light.identifier.slice(1) }, ...rqlTokenRules('light')],
  colors: lightEditorColors,
}

// ─── Registration ──────────────────────────────────────────────────────────

let languageRegistered = false

/**
 * Registers the `rql` language and the `rql-dark` and `rql-light` themes with Monaco.
 * Safe to call multiple times. It only registers once per page load.
 */
export function registerRqlLanguage(monaco: Monaco): void {
  if (languageRegistered) return
  languageRegistered = true

  monaco.languages.register({ id: RQL_LANGUAGE_ID })
  monaco.languages.setLanguageConfiguration(RQL_LANGUAGE_ID, rqlLanguageConfig)
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  monaco.languages.setMonarchTokensProvider(RQL_LANGUAGE_ID, rqlTokensProvider as any)
  monaco.editor.defineTheme(RQL_THEME_NAME, rqlThemeData)
  monaco.editor.defineTheme(RQL_LIGHT_THEME_NAME, rqlLightThemeData)
}
