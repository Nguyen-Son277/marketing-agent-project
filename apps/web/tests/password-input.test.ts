/** Safety invariants for password reveal controls; interactive input behavior is also verified in Chrome. */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, it, expect } from 'vitest'
const read = (p: string) => readFileSync(fileURLToPath(new URL(p, import.meta.url)), 'utf8')
const ui = read('../src/components/ui.tsx')
const input = ui.slice(ui.indexOf('export function TextInput'), ui.indexOf('export function SelectInput'))
describe('TextInput password visibility toggle', () => {
  it('masks by default and leaves non-password inputs unwrapped without a toggle button', () => {
    expect(input).toContain('useState(false)')
    expect(input).toContain("type === 'password'")
    expect(input).toContain('if (!isPassword) return input')
    expect(input).toContain("type={isPassword && revealed ? 'text' : type}")
  })
  it('keeps the toggle button non-submitting and toggling does not mutate input value', () => {
    const button = input.slice(input.indexOf('<button'))
    expect(button).toContain('type="button"')
    expect(button).toContain('disabled={disabled}')
    expect(button).toContain('aria-controls={inputId}')
    expect(button).toContain('aria-pressed={revealed}')
    expect(button).toContain('onClick={() => setRevealed((previous) => !previous)}')
    expect(button).not.toContain('onChange(')
  })
  it('resets visibility on form reset, empty value, or disabled state without persisting to storage', () => {
    expect(input).toContain('[type, visibilityResetKey]')
    expect(input).toContain('if (value.length === 0 || disabled) setRevealed(false)')
    expect(input).not.toContain('localStorage')
    expect(input).not.toContain('console.')
    expect(read('../src/screens/LoginScreen.tsx')).toContain('visibilityResetKey={mode}')
    expect(read('../src/screens/SettingsScreen.tsx')).toContain('visibilityResetKey={dialogOpen}')
    expect(read('../src/screens/SettingsScreen.tsx')).toContain('visibilityResetKey={addModalOpen}')
  })
  it('provides localized vi/en toggle labels and reserves right padding for the toggle button', () => {
    for (const catalog of ['vi', 'en']) {
      const text = read(`../../../packages/i18n/src/catalogs/${catalog}.ts`)
      for (const key of ['showSecret', 'hideSecret', 'showPassword', 'hidePassword']) expect(text).toContain(`common.${key}`)
    }
    expect(read('../src/styles.css')).toContain('padding-right: 76px')
  })
})
