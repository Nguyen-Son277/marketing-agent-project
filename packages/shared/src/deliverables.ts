/**
 * Shared deliverable type taxonomy and parser matching `crates/ma-orchestrator/src/deliverables.rs`.
 *
 * Every planned task stores a compact JSON [`DeliverableSpec`] inside `tasks.deliverable_spec`
 * so the UI can display distinct deliverable badges, tailored result summaries, and
 * context-aware next-step actions (publish/schedule vs. export report vs. save idea).
 */

export const DELIVERABLE_TYPES = [
  'content_post',
  'performance_report',
  'seo_audit',
  'market_research',
  'email_campaign',
  'campaign_plan',
] as const

export type DeliverableType = (typeof DELIVERABLE_TYPES)[number]

export type DeliverableActionId =
  | 'wordpress_draft'
  | 'content_schedule'
  | 'social_publish'
  | 'open_wordpress'
  | 'open_campaign_loop'
  | 'save_idea'
  | 'export_report'
  | 'print_pdf'
  | 'save_kb'

export interface DeliverableSpec {
  readonly type: DeliverableType
  readonly expectedOutput: string
  readonly suggestedActions: readonly DeliverableActionId[]
}

const DEFAULT_ACTIONS_BY_TYPE: Readonly<Record<DeliverableType, readonly DeliverableActionId[]>> = {
  content_post: ['wordpress_draft', 'content_schedule', 'social_publish', 'export_report', 'save_kb'],
  performance_report: ['export_report', 'print_pdf', 'save_kb'],
  seo_audit: ['export_report', 'print_pdf', 'open_wordpress', 'save_kb'],
  market_research: ['save_idea', 'export_report', 'save_kb'],
  email_campaign: ['open_campaign_loop', 'export_report', 'save_kb'],
  campaign_plan: ['export_report', 'print_pdf', 'save_idea', 'save_kb'],
}

function stripDiacriticsLower(text: string): string {
  return text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[đĐ]/g, 'd')
    .toLowerCase()
}

function isDeliverableType(value: unknown): value is DeliverableType {
  return typeof value === 'string' && (DELIVERABLE_TYPES as readonly string[]).includes(value)
}

/** Infer a canonical deliverable type for legacy tasks without structured JSON `deliverableSpec`. */
export function inferDeliverableType(
  title: string,
  assigneeRole?: string | null,
  deliverableText?: string | null,
): DeliverableType {
  const combined = stripDiacriticsLower(`${title} ${deliverableText ?? ''}`)
  if (
    ['hieu suat', 'bao cao', 'performance', 'kpi', 'search console', 'gsc', 'traffic', 'ctr', 'chuyen doi', 'analytics', 'roas'].some((k) =>
      combined.includes(k),
    )
  ) {
    return 'performance_report'
  }
  if (
    ['audit', 'kiem tra seo', 'toc do trang', 'lighthouse', 'pagespeed', 'technical seo', 'schema', 'core web vitals'].some((k) =>
      combined.includes(k),
    )
  ) {
    return 'seo_audit'
  }
  if (['email', 'newsletter', 'drip', 'crm', 'campaignloop', 'nurture'].some((k) => combined.includes(k))) {
    return 'email_campaign'
  }
  if (
    [
      'dang bai',
      'viet bai',
      'bai viet',
      'bai dang',
      'lich dang',
      'caption',
      'blog',
      'facebook',
      'tiktok',
      'linkedin',
      'instagram',
      'social',
      'landing page',
      'post',
      'noi dung',
      'content',
    ].some((k) => combined.includes(k))
  ) {
    return 'content_post'
  }
  if (
    ['nghien cuu', 'doi thu', 'thi truong', 'chan dung', 'persona', 'insight', 'competitor', 'research'].some((k) =>
      combined.includes(k),
    )
  ) {
    return 'market_research'
  }
  switch (assigneeRole) {
    case 'content-writer':
    case 'social-media':
    case 'design-video':
      return 'content_post'
    case 'analytics':
      return 'performance_report'
    case 'seo-technical':
    case 'web-technical':
      return 'seo_audit'
    case 'market-research':
      return 'market_research'
    case 'email-crm':
      return 'email_campaign'
    default:
      return 'campaign_plan'
  }
}

/** Parse structured JSON or legacy plain-text `TaskView.deliverableSpec`. */
export function parseDeliverableSpec(
  raw: string | null | undefined,
  fallbackTitle: string,
  assigneeRole?: string | null,
): DeliverableSpec {
  const trimmed = raw?.trim()
  if (trimmed) {
    try {
      const parsed = JSON.parse(trimmed) as Partial<DeliverableSpec>
      if (isDeliverableType(parsed.type)) {
        const expectedOutput =
          typeof parsed.expectedOutput === 'string' && parsed.expectedOutput.trim().length > 0
            ? parsed.expectedOutput.trim()
            : fallbackTitle
        const actions =
          Array.isArray(parsed.suggestedActions) && parsed.suggestedActions.length > 0
            ? (parsed.suggestedActions as DeliverableActionId[])
            : DEFAULT_ACTIONS_BY_TYPE[parsed.type]
        return { type: parsed.type, expectedOutput, suggestedActions: actions }
      }
    } catch {
      // Legacy plain-text spec: infer deliverable type below.
    }
    const inferred = inferDeliverableType(fallbackTitle, assigneeRole, trimmed)
    return {
      type: inferred,
      expectedOutput: trimmed,
      suggestedActions: DEFAULT_ACTIONS_BY_TYPE[inferred],
    }
  }
  const inferred = inferDeliverableType(fallbackTitle, assigneeRole, null)
  return {
    type: inferred,
    expectedOutput: fallbackTitle,
    suggestedActions: DEFAULT_ACTIONS_BY_TYPE[inferred],
  }
}
