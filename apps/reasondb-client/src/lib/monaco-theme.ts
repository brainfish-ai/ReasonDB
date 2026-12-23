import type * as Monaco from 'monaco-editor'

export type EditorTheme = 'dark' | 'light'

interface EditorPalette {
  background: string
  foreground: string
  muted: string
  punctuation: string
  keyword: string
  func: string
  string: string
  number: string
  key: string
  lineHighlight: string
  selection: string
  selectionInactive: string
  guide: string
  widget: string
  border: string
  error: string
  warning: string
}

/** Monaco cannot read CSS variables, so these mirror the tokens in index.css. */
const PALETTES: Record<EditorTheme, EditorPalette> = {
  dark: {
    background: '#0b0f14',
    foreground: '#f1f5f9',
    muted: '#94a3b8',
    punctuation: '#cbd5e1',
    keyword: '#60a5fa',
    func: '#fbbf24',
    string: '#34d399',
    number: '#fbbf24',
    key: '#60a5fa',
    lineHighlight: '#0f1620',
    selection: '#1e3a5f',
    selectionInactive: '#1f2a38',
    guide: '#1f2a38',
    widget: '#131b26',
    border: '#1f2a38',
    error: '#f87171',
    warning: '#fbbf24',
  },
  light: {
    background: '#ffffff',
    foreground: '#0f172a',
    muted: '#526071',
    punctuation: '#475569',
    keyword: '#2563eb',
    func: '#b45309',
    string: '#047857',
    number: '#b45309',
    key: '#2563eb',
    lineHighlight: '#f7f9fb',
    selection: '#cfe0fc',
    selectionInactive: '#e2e8f0',
    guide: '#e2e8f0',
    widget: '#ffffff',
    border: '#e2e8f0',
    error: '#b91c1c',
    warning: '#b45309',
  },
}

export const EDITOR_THEME: Record<EditorTheme, string> = {
  dark: 'reasondb-app-dark',
  light: 'reasondb-app-light',
}

export function buildEditorTheme(theme: EditorTheme): Monaco.editor.IStandaloneThemeData {
  const c = PALETTES[theme]
  const rule = (token: string, color: string, fontStyle?: string) => ({
    token,
    foreground: color.slice(1),
    ...(fontStyle && { fontStyle }),
  })

  return {
    base: theme === 'dark' ? 'vs-dark' : 'vs',
    inherit: false,
    rules: [
      rule('', c.foreground),
      rule('keyword', c.keyword),
      rule('predefined', c.func),
      rule('identifier', c.foreground),
      rule('string', c.string),
      rule('string.invalid', c.error),
      rule('number', c.number),
      rule('operator', c.punctuation),
      rule('delimiter', c.punctuation),
      rule('comment', c.muted, 'italic'),
      rule('string.key.json', c.key),
      rule('string.value.json', c.string),
      rule('keyword.json', c.number),
    ],
    colors: {
      'editor.background': c.background,
      'editor.foreground': c.foreground,
      'editor.lineHighlightBackground': c.lineHighlight,
      'editor.selectionBackground': c.selection,
      'editor.inactiveSelectionBackground': c.selectionInactive,
      'editor.selectionHighlightBackground': c.selectionInactive,
      'editorLineNumber.foreground': c.muted,
      'editorLineNumber.activeForeground': c.foreground,
      'editorCursor.foreground': c.foreground,
      'editorIndentGuide.background1': c.guide,
      'editorIndentGuide.activeBackground1': c.muted,
      'editorBracketMatch.background': c.selectionInactive,
      'editorBracketMatch.border': c.muted,
      'editorGutter.background': c.background,
      'editorError.foreground': c.error,
      'editorWarning.foreground': c.warning,
      'editorWidget.background': c.widget,
      'editorWidget.foreground': c.foreground,
      'editorWidget.border': c.border,
      'editorSuggestWidget.background': c.widget,
      'editorSuggestWidget.foreground': c.foreground,
      'editorSuggestWidget.border': c.border,
      'editorSuggestWidget.selectedBackground': c.selectionInactive,
      'editorSuggestWidget.selectedForeground': c.foreground,
      'editorSuggestWidget.highlightForeground': c.keyword,
      'editorSuggestWidget.focusHighlightForeground': c.keyword,
      'editorHoverWidget.background': c.widget,
      'editorHoverWidget.foreground': c.foreground,
      'editorHoverWidget.border': c.border,
      'list.hoverBackground': c.selectionInactive,
      'list.hoverForeground': c.foreground,
      'scrollbar.shadow': '#00000000',
      'scrollbarSlider.background': c.muted + '40',
      'scrollbarSlider.hoverBackground': c.muted + '80',
      'scrollbarSlider.activeBackground': c.muted + 'a0',
      focusBorder: '#00000000',
      foreground: c.foreground,
    },
  }
}

export function defineEditorThemes(monaco: typeof Monaco): void {
  monaco.editor.defineTheme(EDITOR_THEME.dark, buildEditorTheme('dark'))
  monaco.editor.defineTheme(EDITOR_THEME.light, buildEditorTheme('light'))
}

export function currentEditorTheme(): string {
  return document.documentElement.dataset.theme === 'light' ? EDITOR_THEME.light : EDITOR_THEME.dark
}
