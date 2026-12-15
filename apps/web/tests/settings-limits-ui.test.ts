import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

const settings = read('../src/screens/SettingsScreen.tsx')
const vi = read('../../../packages/i18n/src/catalogs/vi/settings.ts')
const en = read('../../../packages/i18n/src/catalogs/en/settings.ts')

describe('Cost limits UI (LimitsSection) unlimit features', () => {
  it('provides global unlimit and restore-default cost actions', () => {
    expect(settings).toContain('toggleUnlimitCost')
    expect(settings).toContain('settings.limits.unlimitCosts')
    expect(settings).toContain('settings.limits.restoreDefaultCost')
  })

  it('provides per-field quick unlimit toggles for daily and task caps', () => {
    expect(settings).toContain('toggleUnlimitDailyCost')
    expect(settings).toContain('toggleUnlimitTaskCost')
    expect(settings).toContain('settings.limits.unlimit')
    expect(settings).toContain('settings.limits.restoreDefault')
  })

  it('renders unlimited badge and helper hint when cap value is 0', () => {
    expect(settings).toContain('settings.limits.unlimitedBadge')
    expect(settings).toContain('settings.limits.zeroForUnlimitedHint')
    expect(settings).toContain('parseDecimalInput(limits.dailyCostUsd) === 0')
    expect(settings).toContain('parseDecimalInput(limits.taskCostUsd) === 0')
  })

  it('shows unlimited badge in the 24h summary instead of a $0.00 cap when dailyCap = 0', () => {
    expect(settings).toMatch(/dailyCap > 0 \?\s*\(\s*<>\s*\{t\(['"]settings\.limits\.limitPrefix['"]\)\}/)
    expect(settings).toMatch(/t\(['"]settings\.limits\.unlimitedBadge['"]\)/)
  })

  it('defines all cost-unlimit keys in both vi and en i18n catalogs', () => {
    const requiredKeys = [
      'settings.limits.unlimitCosts',
      'settings.limits.restoreDefaultCost',
      'settings.limits.unlimit',
      'settings.limits.restoreDefault',
      'settings.limits.zeroForUnlimitedHint',
      'settings.limits.unlimitedBadge',
    ]

    for (const catalog of [vi, en]) {
      for (const key of requiredKeys) {
        expect(catalog).toContain(`'${key}'`)
      }
    }
  })
})
