/** A populated spreadsheet row with its original one-based row number. */
export interface SheetRow {
  number: number
  cells: string[]
}
/** The first populated row supplies headers. gid may be unavailable. */
export interface SheetTab {
  name: string
  gid: string | null
  headers: string[]
  rows: SheetRow[]
}
/** Column assignments stored by header so reordering is safe. */
export type ColumnMapping = Partial<
  Record<
    | 'id'
    | 'title'
    | 'tags'
    | 'category'
    | 'stage'
    | 'status'
    | 'owner'
    | 'date'
    | 'draft'
    | 'url'
    | 'audience'
    | 'keyword',
    string
  >
>
/** Saved company-scoped connection metadata. */
export interface ContentSource {
  id: string
  website: string
  sheetId: string
  tab: string
  kind: 'page' | 'post'
  mapping: ColumnMapping
  updated: string
  /** Enables stricter E-E-A-T and legal review checks for YMYL websites. */
  ymyl: boolean
}
/** Read-only snapshot for one connected tracker. */
export interface ContentBook {
  source: ContentSource
  tabs: SheetTab[]
}
/** Severity assigned to a workbook or article SEO SOP check. */
export type SeoSeverity = 'pass' | 'warning' | 'blocker'
/** Canonical 7-step SEO editorial workflow stage index. */
export type EditorialStepCode = 1 | 2 | 3 | 4 | 5 | 6 | 7
/** Decision Ladder Navigation (DLN) OCPRA decision states. */
export type OcpraRole = 'O' | 'C' | 'P' | 'R' | 'A'
/** One actionable SEO SOP audit finding linked to a specific tab or row. */
export interface SeoFinding {
  id: string
  step?: EditorialStepCode
  severity: SeoSeverity
  code: string
  tabName?: string
  rowNumber?: number
  params?: Record<string, string | number>
}
/** Phase 0 and workbook-wide health diagnostics across all visible sheet tabs. */
export interface WorkbookHealth {
  sourceId: string
  website: string
  ymyl: boolean
  blockers: number
  warnings: number
  findings: SeoFinding[]
}
/** Per-entry 7-step SEO readiness score and gate diagnostics. */
export interface EntrySeoAudit {
  score: number
  currentStep: EditorialStepCode
  ocpra?: OcpraRole
  ocpraSource?: 'explicit' | 'inferred'
  blockers: number
  warnings: number
  passed: number
  findings: SeoFinding[]
}
/** Triage buckets used to clean raw backlink opportunity spreadsheets. */
export type BacklinkTriageKind =
  | 'all'
  | 'needs_verification'
  | 'truncated_url'
  | 'off_vertical'
  | 'priority'
  | 'linked_post'
/** Per-row classification summary for the Backlink Checklist tab. */
export interface BacklinkTriageRow {
  row: SheetRow
  needsVerification: boolean
  truncatedUrl: boolean
  offVertical: boolean
  highOrMediumPriority: boolean
  linkedPost: boolean
}
/** Aggregate counts across all rows in a Backlink Checklist tab. */
export interface BacklinkTriageSummary {
  total: number
  needsVerification: number
  truncatedUrl: number
  offVertical: number
  highOrMediumPriority: number
  linkedPost: number
  rows: BacklinkTriageRow[]
}
