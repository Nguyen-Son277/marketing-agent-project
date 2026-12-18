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

/** Operation type for an AI-proposed Google Sheets edit. */
export type SheetProposalOperation = 'update_cells' | 'append_row'

/** Lifecycle status for an AI-proposed Google Sheets edit. */
export type SheetProposalStatus =
  | 'pending'
  | 'applying'
  | 'applied'
  | 'rejected'
  | 'failed'
  | 'rolled_back'

/** Single cell diff inside an `update_cells` proposal. */
export interface SheetCellChangeView {
  readonly rowNumber: number
  readonly postId?: string | null
  readonly column: string
  readonly colIndex: number
  readonly a1Cell: string
  readonly beforeValue: string
  readonly afterValue: string
}

/** Single row payload inside an `append_row` proposal. */
export interface SheetAppendRowView {
  readonly valuesByColumn: Readonly<Record<string, string>>
  readonly orderedValues: readonly string[]
}

/** External modification conflict reported on HTTP 409 during approval. */
export interface SheetProposalConflict {
  readonly a1Cell: string
  readonly rowNumber: number
  readonly column: string
  readonly expectedBefore: string
  readonly liveValue: string
  readonly proposedAfter: string
}

/** Persisted Google Sheets edit proposal returned by `/content-proposals`. */
export interface SheetProposalView {
  readonly id: string
  readonly companyId: string
  readonly sourceId: string
  readonly website: string | null
  readonly sheetId: string | null
  readonly conversationId: string | null
  readonly taskId: string | null
  readonly proposedByRole: string
  readonly proposedByUserId: string | null
  readonly operation: SheetProposalOperation
  readonly tabName: string
  readonly summary: string
  readonly reason: string
  readonly changes: readonly SheetCellChangeView[] | readonly SheetAppendRowView[]
  readonly status: SheetProposalStatus
  readonly approvedBy: string | null
  readonly approvedAt: string | null
  readonly appliedAt: string | null
  readonly rejectedBy: string | null
  readonly rejectedAt: string | null
  readonly rejectionNote: string | null
  readonly errorMessage: string | null
  readonly result: Record<string, unknown> | null
  readonly createdAt: string
  readonly updatedAt: string
}

/** Response from `GET /api/companies/:companyId/content-proposals`. */
export interface SheetProposalsListResponse {
  readonly items: readonly SheetProposalView[]
  readonly pendingCount: number
}

/** Response from `POST .../content-proposals/:proposalId/approve` or `/rollback`. */
export interface SheetProposalMutationResponse {
  readonly proposal: SheetProposalView
  readonly workbook?: ContentBook | null
  readonly refreshWarning?: string | null
}
