import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import {
  consumeChatPrefill,
  consumeWordpressHandoff,
  saveChatPrefill,
  saveWordpressHandoff,
} from '../src/lib/handoff.ts'

const read = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('Phase 3 cross-screen handoff helpers', () => {
  const store = new Map<string, string>()

  beforeEach(() => {
    store.clear()
    Object.defineProperty(globalThis, 'window', {
      configurable: true,
      value: {
        sessionStorage: {
          getItem: (key: string) => store.get(key) ?? null,
          setItem: (key: string, value: string) => store.set(key, value),
          removeItem: (key: string) => store.delete(key),
        },
      },
    })
  })

  afterEach(() => {
    store.clear()
  })

  it('scopes chat prefill to companyId and consumes it once', () => {
    saveChatPrefill('company-a', 'Write SEO article for Post-01')
    expect(consumeChatPrefill('company-b')).toBeNull()
    expect(consumeChatPrefill('company-a')).toBe('Write SEO article for Post-01')
    expect(consumeChatPrefill('company-a')).toBeNull()
  })

  it('scopes WordPress handoff payload to companyId and consumes it once', () => {
    saveWordpressHandoff('company-a', {
      resource: 'posts',
      title: 'SEO Guide',
      content: '<h1>SEO Guide</h1>',
      seoDescription: 'Meta desc',
      canonical: 'https://example.com/seo-guide',
      sourceLabel: 'Blog · P01',
    })
    expect(consumeWordpressHandoff('company-b')).toBeNull()
    const payload = consumeWordpressHandoff('company-a')
    expect(payload).toMatchObject({
      resource: 'posts',
      title: 'SEO Guide',
      seoDescription: 'Meta desc',
    })
    expect(consumeWordpressHandoff('company-a')).toBeNull()
  })
})

describe('Phase 3 content & publishing channel integration', () => {
  it('wires Google Sheets OAuth status and AI/WordPress handoffs across Content and Chat', () => {
    const content = read('../src/screens/content/ContentScreen.tsx')
    const panels = read('../src/screens/content/Panels.tsx')
    const chat = read('../src/screens/ChatScreen.tsx')

    expect(content).toContain("kind === 'google-sheets'")
    expect(content).toContain('oauthConnected={sheetsOauthConnected}')
    expect(panels).toContain('content.oauthConnected')
    expect(panels).toContain('content.connectOauth')
    expect(panels).toContain('content.handoffAi')
    expect(panels).toContain('content.handoffWordpress')
    expect(panels).toContain('saveChatPrefill(companyId')
    expect(panels).toContain('saveWordpressHandoff(companyId')
    expect(chat).toContain('consumeChatPrefill(companyId)')
  })

  it('upgrades WordPress workspace with i18n, action sync, resource picker, handoff, and browser link', () => {
    const wp = read('../src/screens/Wordpress.tsx')
    expect(wp).toContain('consumeWordpressHandoff(companyId)')
    expect(wp).toContain('api.wordpressResources(companyId, siteId, resource)')
    expect(wp).toContain('wordpress.resourcePickerLoad')
    expect(wp).toContain('wordpress.browserMissingHint')
    expect(wp).toContain('#/trinh-duyet-xa-hoi?tab=channels')
    expect(wp).toContain("setAction('audit')")
    expect(wp).not.toContain('Tạo nội dung mới')
    expect(wp).not.toContain('window.confirm(')
  })

  it('upgrades CampaignLoop with multi-item builder, datetime-local picker, CSV upload, and readable metrics', () => {
    const cl = read('../src/screens/CampaignLoop.tsx')
    expect(cl).toContain('addDraftItem')
    expect(cl).toContain('removeDraftItem')
    expect(cl).toContain('type="datetime-local"')
    expect(cl).toContain('accept=".csv,text/csv"')
    expect(cl).toContain('campaign.uploadCsv')
    expect(cl).toContain('campaign.scopeHint')
    expect(cl).toContain('#/trinh-duyet-xa-hoi')
    expect(cl).not.toContain('JSON.stringify(metric.metrics)')
  })

  it('upgrades SocialBrowserScreen with 4-step URL stepper, handover prompt, pending media, ConfirmDialog deletes, and Dialog job details', () => {
    const sb = read('../src/screens/SocialBrowserScreen.tsx')
    expect(sb).toContain('readBrowserTabFromHash')
    expect(sb).toContain('browser.step.${item}')
    expect(sb).toContain('browser.scopeHint')
    expect(sb).toContain('#/campaign-loop')
    expect(sb).toContain('handoverDesktop')
    expect(sb).toContain('browser.handoverNow')
    expect(sb).toContain('pendingFiles')
    expect(sb).toContain('browser.pendingMedia')
    expect(sb).toContain('<ConfirmDialog')
    expect(sb).toContain('browser.deleteDesktopTitle')
    expect(sb).toContain('browser.deleteChannelTitle')
    expect(sb).toContain('browser.deleteContentTitle')
    expect(sb).toContain('<Dialog')
    expect(sb).not.toContain('window.confirm(')
  })
})
