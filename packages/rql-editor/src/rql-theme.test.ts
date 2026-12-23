import { describe, expect, it } from 'vitest'
import { editorColors, lightEditorColors } from './monaco-theme'
import { rqlLightThemeData, rqlThemeData } from './rql-language'

function luminance(hex: string): number {
  const channels = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
  const [r, g, b] = channels.map((c) => (c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4))
  return 0.2126 * r + 0.7152 * g + 0.0722 * b
}

function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return (light + 0.05) / (dark + 0.05)
}

describe.each([
  ['dark', rqlThemeData, [editorColors['editor.background'], '#0f1620']],
  ['light', rqlLightThemeData, [lightEditorColors['editor.background'], '#f7f9fb']],
] as const)('%s RQL theme', (_name, theme, backgrounds) => {
  it.each(theme.rules.map((rule) => [rule.token || 'default', rule.foreground]))(
    '%s text meets WCAG AA',
    (_token, foreground) => {
      for (const background of backgrounds) {
        expect(contrast(`#${foreground}`, background)).toBeGreaterThanOrEqual(4.5)
      }
    },
  )
})
