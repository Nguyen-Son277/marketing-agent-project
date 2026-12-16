/**
 * Shared TypeScript contracts for Google Search Console (GSC) multi-project
 * connections, two-period performance snapshots, deterministic SEO content
 * opportunity diagnostics, and URL indexing inspection.
 */

export const GSC_RANGE_DAYS = [7, 28, 90] as const
export type GscRangeDays = (typeof GSC_RANGE_DAYS)[number]

export const GSC_OPPORTUNITY_KINDS = [
  'striking_distance',
  'low_ctr',
  'content_decay',
  'content_gap',
  'cannibalization',
] as const
export type GscOpportunityKind = (typeof GSC_OPPORTUNITY_KINDS)[number]

export type GscRecommendedAction =
  | 'update_content'
  | 'optimize_snippet'
  | 'create_new_content'
  | 'consolidate_pages'

export interface GscConnectionSummary {
  readonly connected: boolean
  readonly authMode: 'none' | 'oauth' | 'service_account'
  readonly accountLabel: string | null
  readonly integrationId: string | null
  readonly status: string | null
}

export interface GscPropertyView {
  readonly id: string
  readonly companyId: string
  readonly siteUrl: string
  readonly label: string
  readonly permissionLevel: string
  readonly wordpressSiteId: string | null
  readonly contentWebsite: string | null
  readonly isDefault: boolean
  readonly lastSyncedAt: string | null
  readonly lastSyncError: string | null
  readonly createdAt: string
  readonly updatedAt: string
}

export interface GscLinkedWordpressSite {
  readonly id: string
  readonly name: string
  readonly url: string
  readonly environment: string
  readonly host: string | null
}

export interface GscStatusResponse {
  readonly connection: GscConnectionSummary
  readonly oauthConfigured: boolean
  readonly properties: readonly GscPropertyView[]
  readonly wordpressSites: readonly GscLinkedWordpressSite[]
  readonly contentWebsites: readonly string[]
}

export interface GscDiscoveredSite {
  readonly siteUrl: string
  readonly permissionLevel: string
  readonly host: string | null
  readonly alreadyAdded: boolean
}

export interface GscMetricSummary {
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
  readonly prevClicks: number
  readonly prevImpressions: number
  readonly prevCtr: number
  readonly prevPosition: number
  readonly clicksDeltaPct: number | null
  readonly impressionsDeltaPct: number | null
  readonly ctrDeltaPp: number | null
  readonly positionDelta: number | null
}

export interface GscDailyPoint {
  readonly date: string
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
}

export interface GscDeviceRow {
  readonly device: string
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
}

export interface GscQueryRow {
  readonly query: string
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
  readonly prevClicks: number
  readonly prevImpressions: number
  readonly prevPosition: number | null
  readonly clicksDeltaPct: number | null
  readonly positionDelta: number | null
  readonly topPage: string | null
  readonly pageCount: number
}

export interface GscPageTopQuery {
  readonly query: string
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
}

export interface GscPageRow {
  readonly page: string
  readonly path: string
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
  readonly prevClicks: number
  readonly prevImpressions: number
  readonly prevPosition: number | null
  readonly clicksDeltaPct: number | null
  readonly positionDelta: number | null
  readonly topQueries: readonly GscPageTopQuery[]
  readonly inContentPlan: boolean
  readonly contentPlanTitle: string | null
  readonly contentPlanStatus: string | null
}

export interface GscOpportunity {
  readonly id: string
  readonly kind: GscOpportunityKind
  readonly priority: 'high' | 'medium' | 'low'
  readonly recommendedAction: GscRecommendedAction
  readonly title: string
  readonly reason: string
  readonly query: string | null
  readonly page: string | null
  readonly competingPages: readonly string[]
  readonly clicks: number
  readonly impressions: number
  readonly ctr: number
  readonly position: number
  readonly prevClicks: number | null
  readonly prevPosition: number | null
  readonly estimatedUpsideClicks: number
}

export interface GscAnalyticsPayload {
  readonly propertyId: string
  readonly siteUrl: string
  readonly label: string
  readonly rangeDays: GscRangeDays
  readonly startDate: string
  readonly endDate: string
  readonly prevStartDate: string
  readonly prevEndDate: string
  readonly syncedAt: string
  readonly summary: GscMetricSummary
  readonly daily: readonly GscDailyPoint[]
  readonly devices: readonly GscDeviceRow[]
  readonly queries: readonly GscQueryRow[]
  readonly pages: readonly GscPageRow[]
  readonly opportunities: readonly GscOpportunity[]
  readonly opportunityCounts: Readonly<Record<string, number>>
}

export interface GscAnalyticsResponse {
  readonly property: GscPropertyView
  readonly rangeDays: GscRangeDays
  readonly snapshot: GscAnalyticsPayload | null
}

export interface GscUrlInspectionResult {
  readonly inspectedUrl: string
  readonly siteUrl: string
  readonly verdict: string
  readonly coverageState: string | null
  readonly indexingState: string | null
  readonly robotsTxtState: string | null
  readonly pageFetchState: string | null
  readonly googleCanonical: string | null
  readonly userCanonical: string | null
  readonly lastCrawlTime: string | null
  readonly crawledAs: string | null
  readonly mobileVerdict: string | null
  readonly inspectionResultLink: string | null
}

export interface GscExportKbResponse {
  readonly document: {
    readonly id: string
    readonly path: string
    readonly title: string
    readonly category: string
    readonly chunks: number
    readonly embedded: number
  }
}
