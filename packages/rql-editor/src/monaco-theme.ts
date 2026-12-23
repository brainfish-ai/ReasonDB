import type { Monaco } from '@monaco-editor/react'

/**
 * Centralized Monaco editor palette matching the ReasonDB dark theme.
 * All Monaco instances should reference this instead of defining their own.
 */
export const palette = {
  base: '#0b0f14',
  mantle: '#0f1620',
  crust: '#070a0e',
  surface0: '#151e29',
  surface1: '#1f2a38',
  surface2: '#334155',
  overlay0: '#94a3b8',
  overlay1: '#cbd5e1',
  text: '#f1f5f9',
  mauve: '#60a5fa',
  red: '#f87171',
  peach: '#fbbf24',
  yellow: '#f59e0b',
  green: '#34d399',
  teal: '#2dd4bf',
  sky: '#38bdf8',
  sapphire: '#60a5fa',
  blue: '#3b82f6',
  lavender: '#93c5fd',
  pink: '#fbbf24',
} as const

export const THEME_NAME = 'reasondb-dark'

const jsonTokenRules = [
  { token: 'string.key.json', foreground: palette.blue.slice(1) },
  { token: 'string.value.json', foreground: palette.green.slice(1) },
  { token: 'number', foreground: palette.peach.slice(1) },
  { token: 'keyword', foreground: palette.mauve.slice(1) },
  { token: 'keyword.json', foreground: palette.peach.slice(1) },
  { token: 'delimiter', foreground: palette.overlay1.slice(1) },
  { token: 'delimiter.bracket', foreground: palette.overlay1.slice(1) },
  { token: 'comment', foreground: palette.overlay0.slice(1), fontStyle: 'italic' as const },
  { token: 'string', foreground: palette.green.slice(1) },
  { token: 'variable', foreground: palette.text.slice(1) },
  { token: 'type', foreground: palette.yellow.slice(1) },
]

export const editorColors: Record<string, string> = {
  'editor.background': palette.base,
  'editor.foreground': palette.text,
  'editor.lineHighlightBackground': palette.surface0 + '40',
  'editor.selectionBackground': palette.surface2 + '80',
  'editor.inactiveSelectionBackground': palette.surface1 + '60',
  'editor.selectionHighlightBackground': palette.surface1 + '80',
  'editorLineNumber.foreground': palette.surface2,
  'editorLineNumber.activeForeground': palette.lavender,
  'editorCursor.foreground': palette.text,
  'editorWhitespace.foreground': palette.surface2,
  'editorIndentGuide.background1': palette.surface1,
  'editorIndentGuide.activeBackground1': palette.surface2,
  'editorBracketMatch.background': palette.surface2 + '40',
  'editorBracketMatch.border': palette.green,
  'editor.foldBackground': palette.surface0 + '40',
  'scrollbar.shadow': palette.crust,
  'scrollbarSlider.background': palette.surface2 + '80',
  'scrollbarSlider.hoverBackground': palette.overlay0,
  'scrollbarSlider.activeBackground': palette.overlay1,
  'editorGutter.background': palette.base,
  'editorWidget.background': palette.surface0,
  'editorWidget.border': palette.surface1,
  'editorBracketHighlight.foreground1': palette.red,
  'editorBracketHighlight.foreground2': palette.peach,
  'editorBracketHighlight.foreground3': palette.yellow,
  'editorBracketHighlight.foreground4': palette.green,
  'editorBracketHighlight.foreground5': palette.sapphire,
  'editorBracketHighlight.foreground6': palette.mauve,
}

export const lightEditorColors: Record<string, string> = {
  'editor.background': '#ffffff',
  'editor.foreground': '#0f172a',
  'editor.lineHighlightBackground': '#f7f9fb',
  'editor.selectionBackground': '#cfe0fc',
  'editor.inactiveSelectionBackground': '#e2e8f0',
  'editor.selectionHighlightBackground': '#e2e8f0',
  'editorLineNumber.foreground': '#526071',
  'editorLineNumber.activeForeground': '#0f172a',
  'editorCursor.foreground': '#0f172a',
  'editorIndentGuide.background1': '#e2e8f0',
  'editorIndentGuide.activeBackground1': '#526071',
  'editorBracketMatch.background': '#e2e8f0',
  'editorBracketMatch.border': '#526071',
  'editorGutter.background': '#ffffff',
  'editorWidget.background': '#ffffff',
  'editorWidget.foreground': '#0f172a',
  'editorWidget.border': '#e2e8f0',
  'scrollbar.shadow': '#00000000',
}

let themeInitialized = false

/**
 * Registers the `reasondb-dark` theme with Monaco.
 * Safe to call multiple times. It only registers once per page load.
 */
export function ensureTheme(monaco: Monaco): void {
  if (themeInitialized) return
  monaco.editor.defineTheme(THEME_NAME, {
    base: 'vs-dark',
    inherit: false,
    rules: jsonTokenRules,
    colors: editorColors,
  })
  themeInitialized = true
}
