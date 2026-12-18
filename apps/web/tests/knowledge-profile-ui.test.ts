import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { createElement } from 'react'
import { renderToString } from 'react-dom/server'
import { describe, expect, it, vi } from 'vitest'
import { API_ROUTES } from '@marketing-agent/shared'
import { KnowledgeProfileScreen } from '../src/screens/KnowledgeProfileScreen.tsx'
import { ROUTES } from '../src/Shell.tsx'
import { api } from '../src/lib/api.ts'

vi.mock('../src/lib/i18n.tsx', () => ({
  useI18n: () => ({
    t: (key: string) => key,
    locale: 'vi',
    formatNumber: (value: number) => String(value),
    formatDateTime: (value: unknown) => String(value),
  }),
}))

const read = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('Knowledge Profile screen and API contracts', () => {
  const screen = read('../src/screens/KnowledgeProfileScreen.tsx')
  const kbScreen = read('../src/screens/KnowledgeBaseScreen.tsx')
  const css = read('../src/styles.css')

  it('registers ho-so-kien-thuc in the Brain sidebar group with a unique icon', () => {
    const route = ROUTES.find((r) => r.id === 'ho-so-kien-thuc')
    expect(route).toBeDefined()
    expect(route?.group).toBe('nav.group.brain')
    expect(route?.label).toBe('nav.knowledgeProfile')
    const icons = ROUTES.map((r) => r.icon)
    expect(new Set(icons).size).toBe(ROUTES.length)
  })

  it('defines URL-encoded API_ROUTES helpers for profile, digest, search, and inline content edit', () => {
    expect(API_ROUTES.knowledgeProfile('co 1')).toBe('/api/companies/co%201/knowledge/profile')
    expect(API_ROUTES.knowledgeProfileDigest('c1')).toBe('/api/companies/c1/knowledge/profile/digest')
    expect(API_ROUTES.knowledgeSearch('c1')).toBe('/api/companies/c1/knowledge/search')
    expect(API_ROUTES.knowledgeDocContent('c1', 'doc/1')).toBe('/api/companies/c1/knowledge/doc%2F1/content')
    expect(API_ROUTES.knowledgeDocSupersession('c1', 'doc/1')).toBe('/api/companies/c1/knowledge/doc%2F1/supersession')
  })

  it('renders loading state safely during SSR and across company switches without invoking network calls', () => {
    const spy = vi.spyOn(api, 'knowledgeProfile')
    for (const companyId of ['company-a', 'company-b']) {
      const html = renderToString(createElement(KnowledgeProfileScreen, { companyId }))
      expect(html).toContain('knowledgeProfile.title')
      expect(html).toContain('knowledgeProfile.loading')
    }
    expect(spy).not.toHaveBeenCalled()
    spy.mockRestore()
  })

  it('provides 6-pillar map, Explorer, AI Digest, Retrieval Simulator, and inline upload editing', () => {
    expect(screen).toContain('kp__pillars-grid')
    expect(screen).toContain("tab === 'explorer'")
    expect(screen).toContain("tab === 'digest'")
    expect(screen).toContain("tab === 'simulator'")
    expect(screen).toMatch(/api\s*\.\s*knowledgeProfile\(companyId\)/)
    expect(screen).toMatch(/api\s*\.\s*generateKnowledgeDigest\(companyId\)/)
    expect(screen).toMatch(/api\s*\.\s*searchKnowledge\(companyId/)
    expect(screen).toMatch(/api\s*\.\s*updateKnowledgeContent\(companyId/)
    expect(screen).toContain('knowledgeProfile.edit.uploadBanner')
    expect(screen).toContain('knowledgeProfile.edit.reclassifyLabel')
    expect(screen).toContain('<ConfirmDialog')
    expect(screen).not.toContain('window.confirm')
    // Guards against rendering stale data from a previously selected company.
    expect(screen).toContain('profile?.companyId === companyId ? profile : null')
    // Quick cross-link exists on KnowledgeBaseScreen.
    expect(kbScreen).toContain('knowledgeProfile.linkFromKnowledge')
    expect(kbScreen).toContain("navigateTo('/ho-so-kien-thuc')")
    // Dedicated responsive theme-safe styles exist.
    expect(css).toContain('.kp__pillars-grid')
    expect(css).toContain('.kp__item-card')
    expect(css).toContain('.kp__item-card--superseded')
    expect(css).toContain('.kp__supersede-picker')
    expect(css).toContain('.knowledge-similar-hint')
    expect(css).toContain('.kp__sim-form')
    // Freshness & supersession controls on both KnowledgeProfileScreen and KnowledgeBaseScreen.
    expect(screen).toContain('knowledgeProfile.newestBadge')
    expect(screen).toContain('knowledgeProfile.markSuperseded')
    expect(screen).toContain('knowledgeProfile.restoreActive')
    expect(screen).toContain('knowledgeProfile.supersedesFieldLabel')
    expect(screen).toContain('knowledgeProfile.sim.newestBadge')
    expect(screen).toMatch(/api\s*\.\s*setKnowledgeSupersession/)
    expect(kbScreen).toContain('knowledge.similarUploadPrompt')
    expect(kbScreen).toContain('knowledge.supersededBadge')
    expect(kbScreen).toMatch(/api\s*\.\s*setKnowledgeSupersession/)
  })

  it('provides matching Vietnamese and English i18n keys for nav and knowledgeProfile namespace', () => {
    const requiredKeys = [
      'title',
      'subtitle',
      'loading',
      'generateDigest',
      'refreshDigest',
      'pillarsTitle',
      'tab.explorer',
      'tab.digest',
      'tab.simulator',
      'digest.staleWarning',
      'digest.conflictsTitle',
      'digest.gapsTitle',
      'sim.title',
      'sim.runButton',
      'edit.uploadBanner',
      'edit.reclassifyLabel',
      'create.title',
      'delete.title',
      'newestBadge',
      'supersededByBadge',
      'markSuperseded',
      'restoreActive',
      'supersedesFieldLabel',
      'sim.newestBadge',
    ]
    for (const locale of ['vi', 'en']) {
      const rootCatalog = read(`../../../packages/i18n/src/catalogs/${locale}.ts`)
      expect(rootCatalog).toContain("'nav.knowledgeProfile'")
      const catalog = read(`../../../packages/i18n/src/catalogs/${locale}/knowledge-profile.ts`)
      for (const key of requiredKeys) {
        expect(catalog, `${locale} missing knowledgeProfile.${key}`).toContain(`'knowledgeProfile.${key}'`)
      }
      const kbCatalog = read(`../../../packages/i18n/src/catalogs/${locale}/knowledge.ts`)
      for (const key of ['supersededBadge', 'similarUploadPrompt', 'replaceOldDoc', 'keepBothDocs', 'restoreDoc']) {
        expect(kbCatalog, `${locale} missing knowledge.${key}`).toContain(`'knowledge.${key}'`)
      }
    }
  })
})
