/**
 * Source invariants for the Quick Model Configuration feature.
 *
 * Ensures the trigger button sits on AgentTeamScreen, uses the shared Dialog
 * instead of browser dialogs, delegates model-draft logic to pure lib helpers,
 * and keeps all i18n keys present in both locales.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

const teamScreen = read('../src/screens/AgentTeamScreen.tsx')
const quickDialog = read('../src/components/QuickModelConfigDialog.tsx')
const helper = read('../src/lib/team-quick-model.ts')
const viTeam = read('../../../packages/i18n/src/catalogs/vi/team.ts')
const enTeam = read('../../../packages/i18n/src/catalogs/en/team.ts')

describe('AgentTeamScreen exposes Quick Model Configuration', () => {
  it('wires the trigger button and renders QuickModelConfigDialog', () => {
    expect(teamScreen).toMatch(/from '\.\.\/components\/QuickModelConfigDialog\.tsx'/)
    expect(teamScreen).toMatch(/<QuickModelConfigDialog/)
    expect(teamScreen).toContain("t('team.quickOpen')")
  })

  it('reloads team data after saving so the table reflects actual server state', () => {
    const block = teamScreen.slice(teamScreen.indexOf('<QuickModelConfigDialog'))
    expect(block).toContain('reload()')
  })
})

describe('QuickModelConfigDialog', () => {
  it('uses shared Dialog and never calls native browser dialogs', () => {
    expect(quickDialog).toMatch(/from '\.\/Dialog\.tsx'/)
    expect(quickDialog).toMatch(/<Dialog/)
    expect(quickDialog).not.toContain('window.confirm(')
    expect(quickDialog).not.toContain('window.alert(')
  })

  it('delegates draft transformations to pure lib helpers', () => {
    expect(quickDialog).toMatch(/from '\.\.\/lib\/team-quick-model\.ts'/)
    expect(quickDialog).toContain('buildQuickModelUpdates(')
    expect(quickDialog).toContain('assignPrimaryModelByTier(')
  })

  it('dispatches updates concurrently so one failed agent does not block others', () => {
    expect(quickDialog).toContain('Promise.allSettled')
  })
})

describe('quick update payload only touches model fields', () => {
  it('excludes skills, tools, knowledge ACLs, and enabled flags', () => {
    const block = helper.slice(helper.indexOf('export function buildQuickModelUpdates'))
    expect(block).not.toContain('skills')
    expect(block).not.toContain('tools')
    expect(block).not.toContain('knowledge')
    expect(block).not.toContain('enabled')
  })
})

describe('quick model configuration translation keys', () => {
  it('defines every team.quick* key used by the dialog in both vi and en', () => {
    const keys = [...new Set(quickDialog.match(/team\.quick[A-Za-z]+/g) ?? [])]
    expect(keys.length).toBeGreaterThan(10)
    for (const key of keys) {
      expect(viTeam, `missing in vi: ${key}`).toContain(`'${key}':`)
      expect(enTeam, `missing in en: ${key}`).toContain(`'${key}':`)
    }
  })

  it('defines the quick-open button key in both locales', () => {
    expect(viTeam).toContain("'team.quickOpen':")
    expect(enTeam).toContain("'team.quickOpen':")
  })
})
