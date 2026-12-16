import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  API_ROUTES,
  GSC_OPPORTUNITY_KINDS,
  GSC_RANGE_DAYS,
  type GscAnalyticsPayload,
  type GscOpportunity,
  type GscPageRow,
  type GscPropertyView,
  type GscQueryRow,
} from '@marketing-agent/shared'
import { vi_gsc } from '../../../packages/i18n/src/catalogs/vi/gsc.ts'
import { en_gsc } from '../../../packages/i18n/src/catalogs/en/gsc.ts'
import {
  buildGscKeywordBrief,
  buildGscOpportunityBrief,
  buildGscPageRefreshBrief,
  buildGscWordpressDraftPayload,
} from '../src/lib/gsc-briefs.ts'

const rootDir = resolve(import.meta.dirname, '../../..')

const sampleProperty: GscPropertyView = {
  id: 'prop-1',
  companyId: 'co-1',
  siteUrl: 'sc-domain:acme.vn',
  label: 'Acme Vietnam',
  permissionLevel: 'siteOwner',
  wordpressSiteId: 'wp-1',
  contentWebsite: 'acme.vn',
  isDefault: true,
  lastSyncedAt: '2026-12-16T08:00:00Z',
  lastSyncError: null,
  createdAt: '2026-12-01T00:00:00Z',
  updatedAt: '2026-12-16T08:00:00Z',
}

const sampleSnapshot: GscAnalyticsPayload = {
  propertyId: 'prop-1',
  siteUrl: 'sc-domain:acme.vn',
  label: 'Acme Vietnam',
  rangeDays: 28,
  startDate: '2026-11-16',
  endDate: '2026-12-13',
  prevStartDate: '2026-10-19',
  prevEndDate: '2026-11-15',
  syncedAt: '2026-12-16T08:00:00Z',
  summary: {
    clicks: 420,
    impressions: 9500,
    ctr: 0.0442,
    position: 8.4,
    prevClicks: 360,
    prevImpressions: 8200,
    prevCtr: 0.0439,
    prevPosition: 9.1,
    clicksDeltaPct: 16.7,
    impressionsDeltaPct: 15.9,
    ctrDeltaPp: 0.03,
    positionDelta: 0.7,
  },
  daily: [],
  devices: [],
  queries: [],
  pages: [],
  opportunities: [],
  opportunityCounts: {},
}

describe('Google Search Console contracts, i18n, briefs, and UI wiring', () => {
  it('defines canonical GSC range days, opportunity kinds, and API route builders', () => {
    expect(GSC_RANGE_DAYS).toEqual([7, 28, 90])
    expect(GSC_OPPORTUNITY_KINDS).toEqual([
      'striking_distance',
      'low_ctr',
      'content_decay',
      'content_gap',
      'cannibalization',
    ])
    expect(API_ROUTES.gscStatus('co 1')).toBe('/api/companies/co%201/gsc/status')
    expect(API_ROUTES.gscServiceAccount('c1')).toBe('/api/companies/c1/gsc/service-account')
    expect(API_ROUTES.gscSync('c1', 'p1')).toBe('/api/companies/c1/gsc/properties/p1/sync')
    expect(API_ROUTES.gscAnalytics('c1', 'p1', 28)).toBe(
      '/api/companies/c1/gsc/properties/p1/analytics?rangeDays=28',
    )
    expect(API_ROUTES.gscInspectUrl('c1', 'p1')).toBe(
      '/api/companies/c1/gsc/properties/p1/inspect-url',
    )
    expect(API_ROUTES.gscExportKb('c1', 'p1')).toBe('/api/companies/c1/gsc/properties/p1/export-kb')
  })

  it('maintains 100% VI/EN key parity in gsc i18n catalogs', () => {
    const viKeys = Object.keys(vi_gsc).sort()
    const enKeys = Object.keys(en_gsc).sort()
    expect(viKeys.length).toBeGreaterThan(70)
    expect(viKeys).toEqual(enKeys)
    expect(vi_gsc['nav.searchConsole']).toBeTruthy()
    expect(en_gsc['nav.searchConsole']).toBeTruthy()
  })

  it('builds structured Vietnamese and English briefs and WordPress draft handoffs from GSC rows', () => {
    const gapOpp: GscOpportunity = {
      id: 'gap:crm-spa',
      kind: 'content_gap',
      priority: 'high',
      recommendedAction: 'create_new_content',
      title: 'phan mem crm spa',
      reason: 'High impressions landing on homepage.',
      query: 'phan mem crm spa',
      page: 'https://acme.vn/',
      competingPages: [],
      clicks: 5,
      impressions: 520,
      ctr: 0.0096,
      position: 16.2,
      prevClicks: 3,
      prevPosition: 18.0,
      estimatedUpsideClicks: 36,
    }
    const viGap = buildGscOpportunityBrief(sampleProperty, sampleSnapshot, gapOpp, 'vi')
    expect(viGap).toContain('Viết nội dung mới')
    expect(viGap).toContain('phan mem crm spa')
    expect(viGap).toContain('520 impressions')

    const enGap = buildGscOpportunityBrief(sampleProperty, sampleSnapshot, gapOpp, 'en')
    expect(enGap).toContain('Write New Content')
    expect(enGap).toContain('Acme Vietnam')

    const kw: GscQueryRow = {
      query: 'bao gia crm',
      clicks: 30,
      impressions: 700,
      ctr: 0.0428,
      position: 6.4,
      prevClicks: 20,
      prevImpressions: 600,
      prevPosition: 7.5,
      clicksDeltaPct: 50,
      positionDelta: 1.1,
      topPage: 'https://acme.vn/bao-gia',
      pageCount: 1,
    }
    expect(buildGscKeywordBrief(sampleProperty, sampleSnapshot, kw, 'vi')).toContain('bao gia crm')

    const page: GscPageRow = {
      page: 'https://acme.vn/blog/huong-dan-seo',
      path: '/blog/huong-dan-seo',
      clicks: 12,
      impressions: 900,
      ctr: 0.013,
      position: 7.8,
      prevClicks: 32,
      prevImpressions: 1100,
      prevPosition: 5.1,
      clicksDeltaPct: -62.5,
      positionDelta: -2.7,
      topQueries: [{ query: 'huong dan seo', clicks: 8, impressions: 450, ctr: 0.017, position: 7.2 }],
      inContentPlan: true,
      contentPlanTitle: 'Hướng dẫn SEO',
      contentPlanStatus: 'Published',
    }
    const refreshBrief = buildGscPageRefreshBrief(sampleProperty, sampleSnapshot, page, 'vi')
    expect(refreshBrief).toContain('https://acme.vn/blog/huong-dan-seo')
    expect(refreshBrief).toContain('huong dan seo')
    expect(refreshBrief).toContain('-62.5%')

    const wp = buildGscWordpressDraftPayload(sampleProperty, {
      title: 'Phần mềm CRM Spa',
      query: 'phan mem crm spa',
      url: 'https://acme.vn/',
      reason: gapOpp.reason,
    })
    expect(wp.resource).toBe('posts')
    expect(wp.title).toBe('Phần mềm CRM Spa')
    expect(wp.canonical).toBe('https://acme.vn/')
  })

  it('wires SearchConsoleScreen into Shell, ContentScreen, Wordpress, SettingsScreen, and Vite proxy', () => {
    const shell = readFileSync(resolve(rootDir, 'apps/web/src/Shell.tsx'), 'utf8')
    expect(shell).toContain("id: 'search-console'")
    expect(shell).toContain('<SearchConsoleScreen')

    const screen = readFileSync(resolve(rootDir, 'apps/web/src/screens/SearchConsoleScreen.tsx'), 'utf8')
    expect(screen).toContain('api.gscStatus(')
    expect(screen).toContain('api.gscSaveServiceAccount(')
    expect(screen).toContain('api.gscDiscoverProperties(')
    expect(screen).toContain('api.gscSync(')
    expect(screen).toContain('api.gscInspectUrl(')
    expect(screen).toContain('api.gscExportKb(')
    expect(screen).toContain('saveChatPrefill(')
    expect(screen).toContain('saveWordpressHandoff(')
    expect(screen).toContain('<GscTrendChart')
    expect(screen).toContain('<ConfirmDialog')

    const content = readFileSync(resolve(rootDir, 'apps/web/src/screens/content/ContentScreen.tsx'), 'utf8')
    expect(content).toContain('#/search-console')

    const wp = readFileSync(resolve(rootDir, 'apps/web/src/screens/Wordpress.tsx'), 'utf8')
    expect(wp).toContain('#/search-console')

    const vite = readFileSync(resolve(rootDir, 'apps/web/vite.config.ts'), 'utf8')
    expect(vite).toContain("'/oauth'")
  })
})
