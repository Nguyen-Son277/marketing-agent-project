import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { SETTINGS_TABS } from '../src/lib/settings-tabs.ts'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

const wpSettings = read('../src/components/WordpressSettings.tsx')
const wpScreen = read('../src/screens/Wordpress.tsx')
const settingsScreen = read('../src/screens/SettingsScreen.tsx')
const vi = read('../../../packages/i18n/src/catalogs/vi/settings.ts')
const en = read('../../../packages/i18n/src/catalogs/en/settings.ts')

describe('WordPress settings UI invariants', () => {
  it('registers the WordPress tab in SETTINGS_TABS', () => {
    const tab = SETTINGS_TABS.find((t) => t.id === 'wordpress')
    expect(tab).toBeDefined()
    expect(tab?.label).toBe('settings.tabs.wordpress')
  })

  it('mounts WordpressSettings inside SettingsScreen', () => {
    expect(settingsScreen).toContain("import { WordpressSettings } from '../components/WordpressSettings.tsx'")
    expect(settingsScreen).toMatch(/wordpress:\s*<WordpressSettings\s+companyId=\{companyId\}\s*\/>/)
  })

  it('uses Dialog in WordpressSettings for creating and editing connections', () => {
    expect(wpSettings).toContain("import { ConfirmDialog, Dialog } from './Dialog.tsx'")
    expect(wpSettings).toMatch(/<Dialog\s+open=\{dialogOpen\}/)
    expect(wpSettings).not.toContain('window.confirm(')
    expect(wpSettings).not.toContain('window.alert(')
  })

  it('uses ConfirmDialog in WordpressSettings when revoking a connection', () => {
    expect(wpSettings).toMatch(/<ConfirmDialog\s+open=\{Boolean\(siteToRevoke\)\}/)
  })

  it('links from WordpressSettings to the WordPress workspace', () => {
    expect(wpSettings).toContain('#/wordpress?siteId=')
  })

  it('links from Wordpress screen back to the settings tab', () => {
    expect(wpScreen).toContain('#/cai-dat?tab=wordpress')
    expect(wpScreen).not.toContain('window.confirm(')
  })

  it('defines all WordPress settings keys in both vi and en catalogs', () => {
    for (const catalog of [vi, en]) {
      expect(catalog).toContain("'settings.tabs.wordpress'")
      expect(catalog).toContain("'settings.wordpress.title'")
      expect(catalog).toContain("'settings.wordpress.add'")
      expect(catalog).toContain("'settings.wordpress.test'")
      expect(catalog).toContain("'settings.wordpress.revoke'")
      expect(catalog).toContain("'settings.wordpress.form.siteName'")
      expect(catalog).toContain("'settings.wordpress.form.password'")
    }
  })
})
