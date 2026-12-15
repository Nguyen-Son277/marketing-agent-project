import type {
  BacklinkTriageKind,
  BacklinkTriageRow,
  BacklinkTriageSummary,
  ContentBook,
  EditorialStepCode,
  EntrySeoAudit,
  OcpraRole,
  SeoFinding,
  SheetRow,
  SheetTab,
  WorkbookHealth,
} from '@marketing-agent/shared'
import { dateKey, norm, related, tokens, webUrl, type Entry } from './model.ts'

const ISO_DATE_RE = /^\d{4}-\d{1,2}-\d{1,2}(?:[ T]|$)/
const SLASH_DATE_RE = /^\d{1,2}[./-]\d{1,2}[./-]\d{4}(?:\s|$)/
const YEAR_SLUG_RE = /(?:^|[-/])20\d{2}(?:$|[-/])/
const URL_IN_TEXT_RE = /https?:\/\/[^\s)\]]+/
const CLEAN_URL_ENDINGS = ['/', '.html', '.htm', '.php', '.com', '.io', '.net', '.org', '.co', '.ai']
const OCPRA_ALIASES = ['ocpra', 'decision state', 'trang thai quyet dinh', 'vai tro ocpra', 'dln role']
const TITLE_STOPWORDS = new Set([
  'the',
  'and',
  'for',
  'with',
  'your',
  'how',
  'what',
  'why',
  'from',
  'into',
  'that',
  'this',
  'step',
  'guide',
  'cac',
  'cho',
  'cua',
  'voi',
  'nhu',
  'khi',
  'trong',
  'mot',
])

/** All five DLN / OCPRA decision states in reference order. */
export const OCPRA_ROLES: readonly OcpraRole[] = ['O', 'C', 'P', 'R', 'A']

/** Canonical 8-column header row for DLN Internal Link audits. */
export const DLN_LINK_HEADERS: readonly string[] = [
  'Source URL',
  'Source Role (O/C/P/R/A)',
  'Current Intent',
  'Next Intent',
  'Destination URL',
  'Destination Role (O/C/P/R/A)',
  'Anchor Text',
  'Link Context',
]

/** Builds a copy-ready 8-field DLN Internal Link audit TSV block (header + starter row). */
export function buildDlnLinkTsv(sourceUrl = '', sourceRole: OcpraRole | '' = ''): string {
  const header = DLN_LINK_HEADERS.join('\t')
  const starter = [sourceUrl, sourceRole, '', '', '', '', '', '']
    .map((v) => v.replace(/[\t\r\n]+/g, ' '))
    .join('\t')
  return `${header}\n${starter}`
}

function parseOcpraValue(raw: string): OcpraRole | undefined {
  const value = norm(raw)
  if (!value) return undefined
  const first = value.split(/[^a-z0-9]+/)[0] ?? ''
  if (first === 'o' || first === 'orient') return 'O'
  if (first === 'c' || first === 'choose') return 'C'
  if (first === 'p' || first === 'prove') return 'P'
  if (first === 'r' || first === 'rate') return 'R'
  if (first === 'a' || first === 'act') return 'A'
  if (value.includes('dinh huong') || value.includes('orient')) return 'O'
  if (value.includes('lua chon') || value.includes('choose')) return 'C'
  if (value.includes('kiem chung') || value.includes('prove')) return 'P'
  if (value.includes('chi phi') || value.includes('rate')) return 'R'
  if (value.includes('hanh dong') || value.includes('act')) return 'A'
  return undefined
}

/** Detects explicit OCPRA column or softly infers decision state for backward compatibility. */
export function detectOcpraRole(
  item: Entry,
  seoTab?: SheetTab,
  seoRow?: SheetRow,
  briefTab?: SheetTab,
  briefRow?: SheetRow,
): { role?: OcpraRole; source?: 'explicit' | 'inferred' } {
  const explicitCandidates = [
    seoTab && seoRow ? readCell(seoTab, seoRow, OCPRA_ALIASES) : '',
    readCell(item.tab, item.row, OCPRA_ALIASES),
    briefTab && briefRow ? readCell(briefTab, briefRow, OCPRA_ALIASES) : '',
  ]
  for (const candidate of explicitCandidates) {
    const parsed = parseOcpraValue(candidate)
    if (parsed) return { role: parsed, source: 'explicit' }
  }

  const intent = seoTab && seoRow ? readCell(seoTab, seoRow, ['search intent', 'intent']) : ''
  const kind = readCell(item.tab, item.row, ['loai bai', 'content type'])
  const signal = norm(`${intent} ${kind} ${item.category} ${item.title}`)
  if (!signal) return {}

  if (
    signal.includes('transactional') ||
    signal.includes('request a quote') ||
    signal.includes('bao gia') ||
    signal.includes('buy now') ||
    signal.includes('dat mua')
  ) {
    return { role: 'A', source: 'inferred' }
  }
  if (
    signal.includes('pricing') ||
    signal.includes('cost') ||
    signal.includes('chi phi') ||
    signal.includes('bang gia')
  ) {
    return { role: 'R', source: 'inferred' }
  }
  if (
    signal.includes('case study') ||
    signal.includes('benchmark') ||
    signal.includes('thong so') ||
    signal.includes('specification') ||
    signal.includes('kiem chung')
  ) {
    return { role: 'P', source: 'inferred' }
  }
  if (
    signal.includes('commercial') ||
    signal.includes('compare') ||
    signal.includes('comparison') ||
    signal.includes('so sanh') ||
    signal.includes(' vs ') ||
    signal.includes('alternatives')
  ) {
    return { role: 'C', source: 'inferred' }
  }
  if (
    signal.includes('informational') ||
    signal.includes('huong dan') ||
    signal.includes('guide') ||
    signal.includes('how to') ||
    signal.includes('faq') ||
    signal.includes('explainer') ||
    signal.includes('before you act') ||
    signal.includes('inside')
  ) {
    return { role: 'O', source: 'inferred' }
  }
  return {}
}

function ctaMismatchesOcpra(role: OcpraRole, cta: string): boolean {
  const text = norm(cta)
  if (role === 'O') {
    if (!text) return false
    const hardSell = ['buy now', 'request a quote', 'get a quote', 'mua ngay', 'dat mua ngay', 'bao gia ngay'].some(
      (p) => text.includes(p),
    )
    const softBridge = ['compare', 'guide', 'checklist', 'learn', 'so sanh', 'tim hieu', 'start with', 'xem them', 'read'].some(
      (p) => text.includes(p),
    )
    return hardSell && !softBridge
  }
  if (role === 'A') return !text
  return false
}

function contentTokens(text: string): Set<string> {
  return new Set(
    norm(text)
      .split(/[^a-z0-9]+/)
      .filter((tok) => tok.length >= 3 && !TITLE_STOPWORDS.has(tok)),
  )
}

function titlesDiverge(workingTitle: string, titleTag: string): boolean {
  const a = contentTokens(workingTitle)
  const b = contentTokens(titleTag)
  if (a.size < 3 || b.size < 3) return false
  for (const token of a) {
    if (b.has(token)) return false
  }
  return true
}

/** Formula-managed columns that editors must never overwrite in Google Sheets. */
export interface FormulaRule {
  tabKey: string
  tabLabel: string
  columns: string[]
  sourceTab: string
}

export const FORMULA_RULES: readonly FormulaRule[] = [
  {
    tabKey: 'blog master',
    tabLabel: 'Blog Master',
    columns: ['Từ khóa chính'],
    sourceTab: 'SEO & Keywords (A2:B)',
  },
  {
    tabKey: 'content briefs',
    tabLabel: 'Content Briefs',
    columns: ['Tiêu đề (từ Blog Master)', 'Category', 'Tags'],
    sourceTab: 'Blog Master (A2:Z)',
  },
  {
    tabKey: 'seo & keywords',
    tabLabel: 'SEO & Keywords',
    columns: ['Tiêu đề (từ Blog Master)', 'Category', 'Tags'],
    sourceTab: 'Blog Master (A2:Z)',
  },
]

function findTab(tabs: SheetTab[], name: string): SheetTab | undefined {
  const needle = norm(name)
  return tabs.find((tab) => norm(tab.name) === needle)
}

function findHeader(tab: SheetTab, aliases: string[]): number {
  for (const alias of aliases) {
    const needle = norm(alias)
    const idx = tab.headers.findIndex((h) => norm(h) === needle)
    if (idx >= 0) return idx
  }
  return -1
}

function readCell(tab: SheetTab, row: SheetRow, aliases: string[]): string {
  const idx = findHeader(tab, aliases)
  return idx >= 0 ? (row.cells[idx]?.trim() ?? '') : ''
}

function populatedRows(tab: SheetTab | undefined): SheetRow[] {
  if (!tab) return []
  return tab.rows.filter((row) => row.cells.some((c) => c.trim().length > 0))
}

/** Detects URLs likely clipped around 38-47 characters during raw CSV/tool import. */
export function isSuspiciouslyTruncatedUrl(raw: string): boolean {
  const match = raw.match(URL_IN_TEXT_RE)
  if (!match) return false
  const url = match[0]
  if (url.length < 38 || url.length > 47) return false
  return !CLEAN_URL_ENDINGS.some((suffix) => url.endsWith(suffix))
}

/** Classifies rows in a Backlink Checklist tab into actionable triage buckets. */
export function analyzeBacklinks(tab: SheetTab): BacklinkTriageSummary {
  const prioCol = findHeader(tab, ['uu tien', 'priority'])
  const typeCol = findHeader(tab, ['loai co hoi', 'opportunity type', 'category'])
  const urlCol = findHeader(tab, ['huong dan chinh thuc', 'official guide', 'url'])
  const postCol = findHeader(tab, ['post id (neu co)', 'post id'])
  const statusCol = findHeader(tab, ['trang thai', 'status'])

  const rows: BacklinkTriageRow[] = []
  let needsVerification = 0
  let truncatedUrl = 0
  let offVertical = 0
  let highOrMediumPriority = 0
  let linkedPost = 0

  for (const row of populatedRows(tab)) {
    const prio = norm(prioCol >= 0 ? (row.cells[prioCol] ?? '') : '')
    const kind = norm(typeCol >= 0 ? (row.cells[typeCol] ?? '') : '')
    const guide = (urlCol >= 0 ? (row.cells[urlCol] ?? '') : '').trim()
    const post = (postCol >= 0 ? (row.cells[postCol] ?? '') : '').trim()
    const status = norm(statusCol >= 0 ? (row.cells[statusCol] ?? '') : '')

    const item: BacklinkTriageRow = {
      row,
      needsVerification: status.includes('can xac minh') || prio.includes('chua xep hang'),
      truncatedUrl: isSuspiciouslyTruncatedUrl(guide),
      offVertical: kind === 'design' || kind === 'developer tools' || kind === 'jobs',
      highOrMediumPriority: prio === 'cao' || prio === 'vua' || prio === 'high' || prio === 'medium',
      linkedPost: post.length > 0,
    }
    if (item.needsVerification) needsVerification++
    if (item.truncatedUrl) truncatedUrl++
    if (item.offVertical) offVertical++
    if (item.highOrMediumPriority) highOrMediumPriority++
    if (item.linkedPost) linkedPost++
    rows.push(item)
  }

  return {
    total: rows.length,
    needsVerification,
    truncatedUrl,
    offVertical,
    highOrMediumPriority,
    linkedPost,
    rows,
  }
}

/** Filters triaged Backlink Checklist rows by bucket. */
export function filterBacklinkRows(
  summary: BacklinkTriageSummary,
  bucket: BacklinkTriageKind,
): BacklinkTriageRow[] {
  switch (bucket) {
    case 'all':
      return summary.rows
    case 'needs_verification':
      return summary.rows.filter((r) => r.needsVerification)
    case 'truncated_url':
      return summary.rows.filter((r) => r.truncatedUrl)
    case 'off_vertical':
      return summary.rows.filter((r) => r.offVertical)
    case 'priority':
      return summary.rows.filter((r) => r.highOrMediumPriority)
    case 'linked_post':
      return summary.rows.filter((r) => r.linkedPost)
  }
}

function buildKeywordFrequency(book: ContentBook): Map<string, Set<string>> {
  const map = new Map<string, Set<string>>()
  const seoTab =
    findTab(book.tabs, 'seo & keywords') ?? book.tabs.find((t) => t.name === book.source.tab)
  if (!seoTab) return map
  const idCol = findHeader(seoTab, ['post id', 'page id', 'id'])
  const kwCol = findHeader(seoTab, ['tu khoa chinh', 'primary keyword', 'focus keyword'])
  if (kwCol < 0) return map

  for (const row of populatedRows(seoTab)) {
    const kw = norm(row.cells[kwCol] ?? '')
    if (!kw) continue
    const id = (idCol >= 0 ? row.cells[idCol]?.trim() : '') || `row#${row.number}`
    const set = map.get(kw) ?? new Set<string>()
    set.add(id)
    map.set(kw, set)
  }
  return map
}

/** Runs Phase 0 and workbook-wide SEO hygiene checks across all visible sheet tabs. */
export function auditWorkbook(book: ContentBook): WorkbookHealth {
  const findings: SeoFinding[] = []

  // 1. Authors tab check (Blocker in YMYL mode, Warning in standard mode).
  const authors = findTab(book.tabs, 'authors')
  if (authors && populatedRows(authors).length === 0) {
    findings.push({
      id: `${book.source.id}:missing_authors`,
      severity: book.source.ymyl ? 'blocker' : 'warning',
      code: 'missing_authors',
      tabName: authors.name,
    })
  }

  // 2. Leading or trailing whitespace in tab names.
  const messyTabs = book.tabs.filter((t) => t.name !== t.name.trim()).map((t) => `"${t.name}"`)
  if (messyTabs.length > 0) {
    findings.push({
      id: `${book.source.id}:tab_whitespace`,
      severity: 'warning',
      code: 'tab_whitespace',
      params: { tabs: messyTabs.join(', ') },
    })
  }

  // 3. Date format consistency across tabs.
  let hasIso = false
  let hasSlash = false
  for (const tab of book.tabs) {
    tab.headers.forEach((header, idx) => {
      const h = norm(header)
      if (!h.includes('ngay') && !h.includes('date')) return
      for (const row of tab.rows) {
        const val = row.cells[idx]?.trim() ?? ''
        if (ISO_DATE_RE.test(val)) hasIso = true
        else if (SLASH_DATE_RE.test(val)) hasSlash = true
      }
    })
  }
  if (hasIso && hasSlash) {
    findings.push({
      id: `${book.source.id}:date_format_mismatch`,
      severity: 'warning',
      code: 'date_format_mismatch',
    })
  }

  // 4. Missing GSC columns on Performance tab.
  const perf = findTab(book.tabs, 'performance')
  if (perf) {
    const headers = perf.headers.map(norm)
    const missing: string[] = []
    if (!headers.some((h) => h.includes('impression'))) missing.push('Impressions')
    if (!headers.some((h) => h.includes('position') || h.includes('vi tri'))) {
      missing.push('Avg. Position')
    }
    if (!headers.some((h) => h.includes('index'))) missing.push('Indexed?')
    if (missing.length > 0) {
      findings.push({
        id: `${book.source.id}:missing_gsc_columns`,
        step: 7,
        severity: 'warning',
        code: 'missing_gsc_columns',
        tabName: perf.name,
        params: { columns: missing.join(', ') },
      })
    }
  }

  // 5. Keyword cannibalization across distinct Post IDs.
  const kwFreq = buildKeywordFrequency(book)
  const seoTab = findTab(book.tabs, 'seo & keywords')
  for (const [kw, ids] of kwFreq.entries()) {
    if (ids.size > 1) {
      findings.push({
        id: `${book.source.id}:cannibal:${kw}`,
        step: 1,
        severity: 'blocker',
        code: 'keyword_cannibalization',
        tabName: seoTab?.name ?? book.source.tab,
        params: { keyword: kw, posts: [...ids].join(', ') },
      })
    }
  }

  // 6. Backlink Checklist raw backlog and truncated URLs.
  const backlinkTab = findTab(book.tabs, 'backlink checklist')
  if (backlinkTab) {
    const summary = analyzeBacklinks(backlinkTab)
    if (summary.truncatedUrl > 0) {
      findings.push({
        id: `${book.source.id}:backlink_truncated`,
        severity: 'warning',
        code: 'backlink_truncated_urls',
        tabName: backlinkTab.name,
        params: { truncated: summary.truncatedUrl, unverified: summary.needsVerification },
      })
    }
  }

  return {
    sourceId: book.source.id,
    website: book.source.website,
    ymyl: book.source.ymyl,
    blockers: findings.filter((f) => f.severity === 'blocker').length,
    warnings: findings.filter((f) => f.severity === 'warning').length,
    findings,
  }
}

function inferCurrentStep(
  item: Entry,
  hasBrief: boolean,
  hasReviews: boolean,
  hasPub: boolean,
  hasPerf: boolean,
): EditorialStepCode {
  if (hasPerf) return 7
  if (item.group === 'published' || hasPub) return 6
  const state = norm(`${item.stage} ${item.status}`)
  if (state.includes('san sang') || state.includes('ready')) return 6
  if (state.includes('duyet') || state.includes('review') || hasReviews) {
    if (state.includes('brief')) return 4
    return 5
  }
  if (item.group === 'writing') return 5
  if (state.includes('brief') || hasBrief) return 4
  if (item.keyword) return 3
  return 1
}

/** Runs the 7-step SEO SOP readiness audit for a single content entry. */
export function auditEntry(item: Entry, allEntries: Entry[]): EntrySeoAudit {
  const findings: SeoFinding[] = []
  const { book } = item
  const ymyl = book.source.ymyl
  const state = norm(`${item.stage} ${item.status}`)
  const isPublished = item.group === 'published'
  const isWriting = item.group === 'writing'
  const isReady = state.includes('san sang') || state.includes('ready')
  const pastResearch =
    state.includes('brief') || isWriting || item.group === 'review' || isReady || isPublished

  const seoTab = findTab(book.tabs, 'seo & keywords')
  const seoRow = seoTab ? related(item, seoTab)[0] : undefined
  const briefTab = findTab(book.tabs, 'content briefs')
  const briefRow = briefTab ? related(item, briefTab)[0] : undefined
  const reviewTab = findTab(book.tabs, 'review & approvals')
  const reviewRows = reviewTab ? related(item, reviewTab) : []
  const pubTab = findTab(book.tabs, 'publishing & distribution')
  const pubRows = pubTab ? related(item, pubTab) : []
  const perfTab = findTab(book.tabs, 'performance')
  const perfRows = perfTab ? related(item, perfTab) : []
  const authorsTab = findTab(book.tabs, 'authors')
  const ocpraInfo = detectOcpraRole(item, seoTab, seoRow, briefTab, briefRow)

  // Step 1: Primary keyword, cannibalization, and SERP verification gate.
  const primaryKw =
    (seoTab && seoRow
      ? readCell(seoTab, seoRow, ['tu khoa chinh', 'primary keyword', 'focus keyword'])
      : '') || item.keyword
  let step1Failed = false

  if (!primaryKw) {
    step1Failed = true
    findings.push({
      id: `${item.key}:missing_kw`,
      step: 1,
      severity: 'blocker',
      code: 'missing_primary_keyword',
      tabName: seoTab?.name ?? item.tab.name,
      rowNumber: seoRow?.number ?? item.row.number,
    })
  } else {
    const normalizedKw = norm(primaryKw)
    const peers = allEntries.filter(
      (other) =>
        other.book.source.id === book.source.id &&
        other.key !== item.key &&
        norm(other.keyword) === normalizedKw,
    )
    if (peers.length > 0) {
      step1Failed = true
      findings.push({
        id: `${item.key}:cannibal`,
        step: 1,
        severity: 'blocker',
        code: 'keyword_cannibalization',
        tabName: seoTab?.name ?? item.tab.name,
        rowNumber: seoRow?.number ?? item.row.number,
        params: {
          keyword: primaryKw,
          posts: [item.id || `#${item.row.number}`, ...peers.map((p) => p.id || `#${p.row.number}`)].join(', '),
        },
      })
    }
  }

  if (seoTab && seoRow) {
    const serp = norm(
      readCell(seoTab, seoRow, ['serp da kiem tra?', 'serp da kiem tra', 'serp checked']),
    )
    const serpVerified = ['da kiem', 'da kiem tra', 'yes', 'true', 'co', 'ok', 'done'].includes(serp)
    if (!serpVerified) {
      step1Failed = true
      findings.push({
        id: `${item.key}:serp`,
        step: 1,
        severity: pastResearch ? 'blocker' : 'warning',
        code: 'serp_not_checked',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    }
  }
  if (!step1Failed && primaryKw) {
    findings.push({
      id: `${item.key}:serp_ok`,
      step: 1,
      severity: 'pass',
      code: 'serp_checked',
      tabName: seoTab?.name,
      rowNumber: seoRow?.number,
    })
  }

  // Step 2: Blog Master taxonomy hygiene.
  const missingTax: string[] = []
  if (!item.id) missingTax.push('Post ID')
  if (!item.category) missingTax.push('Category')
  if (!item.audience) missingTax.push('Persona')
  const tagList = tokens(item.tags)
  if (tagList.length === 0) missingTax.push('Tags')

  if (missingTax.length > 0) {
    findings.push({
      id: `${item.key}:tax`,
      step: 2,
      severity: 'warning',
      code: 'incomplete_taxonomy',
      tabName: item.tab.name,
      rowNumber: item.row.number,
      params: { fields: missingTax.join(', ') },
    })
  } else if (tagList.length > 4) {
    findings.push({
      id: `${item.key}:tags_count`,
      step: 2,
      severity: 'warning',
      code: 'tags_count',
      tabName: item.tab.name,
      rowNumber: item.row.number,
      params: { count: tagList.length },
    })
  } else {
    findings.push({
      id: `${item.key}:tax_ok`,
      step: 2,
      severity: 'pass',
      code: 'taxonomy_ok',
      tabName: item.tab.name,
      rowNumber: item.row.number,
    })
  }

  // Step 3: SEO & Keywords On-page blueprint.
  if (seoTab && !seoRow) {
    findings.push({
      id: `${item.key}:missing_seo`,
      step: 3,
      severity: 'blocker',
      code: 'missing_seo_row',
      tabName: seoTab.name,
      params: { postId: item.id || item.title },
    })
  } else if (seoTab && seoRow) {
    const titleTag = readCell(seoTab, seoRow, ['title tag', 'seo title'])
    const metaDesc = readCell(seoTab, seoRow, ['meta description'])
    const slug = readCell(seoTab, seoRow, ['slug', 'url slug'])
    const internalLinks = readCell(seoTab, seoRow, ['internal links', 'lien ket noi bo'])
    const metricsNote = readCell(seoTab, seoRow, ['nguon/ghi chu so lieu', 'nguon so lieu', 'metrics'])
    let step3Issues = 0

    if (!titleTag) {
      step3Issues++
      findings.push({
        id: `${item.key}:missing_title`,
        step: 3,
        severity: 'warning',
        code: 'missing_title_tag',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    } else {
      if (titleTag.length < 35 || titleTag.length > 65) {
        step3Issues++
        findings.push({
          id: `${item.key}:title_len`,
          step: 3,
          severity: 'warning',
          code: 'title_tag_length',
          tabName: seoTab.name,
          rowNumber: seoRow.number,
          params: { length: titleTag.length },
        })
      }
      if (titlesDiverge(item.title, titleTag)) {
        step3Issues++
        findings.push({
          id: `${item.key}:title_intent`,
          step: 3,
          severity: 'warning',
          code: 'title_intent_mismatch',
          tabName: seoTab.name,
          rowNumber: seoRow.number,
        })
      }
    }

    if (!metaDesc) {
      step3Issues++
      findings.push({
        id: `${item.key}:missing_meta`,
        step: 3,
        severity: 'warning',
        code: 'missing_meta_description',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    } else if (metaDesc.length < 110 || metaDesc.length > 165) {
      step3Issues++
      findings.push({
        id: `${item.key}:meta_len`,
        step: 3,
        severity: 'warning',
        code: 'meta_description_length',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
        params: { length: metaDesc.length },
      })
    }

    if (!slug) {
      step3Issues++
      findings.push({
        id: `${item.key}:missing_slug`,
        step: 3,
        severity: 'warning',
        code: 'missing_slug',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    } else if (YEAR_SLUG_RE.test(slug) || /\s|[A-Z]/.test(slug)) {
      step3Issues++
      findings.push({
        id: `${item.key}:slug_fmt`,
        step: 3,
        severity: 'warning',
        code: 'slug_format',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
        params: { slug },
      })
    }

    if (!internalLinks) {
      step3Issues++
      findings.push({
        id: `${item.key}:links`,
        step: 3,
        severity: 'warning',
        code: 'missing_internal_links',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    }

    if (!metricsNote || norm(metricsNote).includes('chua co so lieu')) {
      step3Issues++
      findings.push({
        id: `${item.key}:metrics`,
        step: 3,
        severity: 'warning',
        code: 'missing_keyword_metrics',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
      })
    }

    if (step3Issues === 0) {
      findings.push({
        id: `${item.key}:onpage_ok`,
        step: 3,
        severity: 'pass',
        code: 'onpage_ok',
        tabName: seoTab.name,
        rowNumber: seoRow.number,
        params: { titleLen: titleTag.length, metaLen: metaDesc.length },
      })
    }
  }

  // Step 4: Content Briefs completeness & approval gate.
  if (briefTab) {
    if (!briefRow) {
      if (pastResearch) {
        findings.push({
          id: `${item.key}:missing_brief`,
          step: 4,
          severity: 'warning',
          code: 'missing_content_brief',
          tabName: briefTab.name,
          params: { postId: item.id || item.title },
        })
      }
    } else {
      const missingBrief: string[] = []
      if (!readCell(briefTab, briefRow, ['muc tieu bai', 'goal'])) missingBrief.push('Mục tiêu')
      if (!readCell(briefTab, briefRow, ['cau hoi nguoi doc can duoc giai dap', 'reader questions'])) {
        missingBrief.push('Câu hỏi PAA')
      }
      if (!readCell(briefTab, briefRow, ['pham vi noi dung', 'scope'])) missingBrief.push('Phạm vi')
      if (!readCell(briefTab, briefRow, ['diem can tranh', 'guardrails'])) missingBrief.push('Điểm cần tránh')
      if (!readCell(briefTab, briefRow, ['cta'])) missingBrief.push('CTA')

      const approvedBy = readCell(briefTab, briefRow, ['brief duoc duyet boi', 'brief approved by'])
      const cta = readCell(briefTab, briefRow, ['cta'])
      const ctaMismatch = ocpraInfo.role ? ctaMismatchesOcpra(ocpraInfo.role, cta) : false
      if (missingBrief.length > 0) {
        findings.push({
          id: `${item.key}:brief_incomplete`,
          step: 4,
          severity: 'warning',
          code: 'incomplete_brief',
          tabName: briefTab.name,
          rowNumber: briefRow.number,
          params: { fields: missingBrief.join(', ') },
        })
      }
      if (ctaMismatch && ocpraInfo.role) {
        findings.push({
          id: `${item.key}:cta_ocpra`,
          step: 4,
          severity: 'warning',
          code: 'cta_ocpra_mismatch',
          tabName: briefTab.name,
          rowNumber: briefRow.number,
          params: { role: ocpraInfo.role },
        })
      }
      if (isWriting && !approvedBy) {
        findings.push({
          id: `${item.key}:brief_unapproved`,
          step: 4,
          severity: 'blocker',
          code: 'brief_unapproved',
          tabName: briefTab.name,
          rowNumber: briefRow.number,
        })
      }
      if (missingBrief.length === 0 && !ctaMismatch && (!isWriting || approvedBy)) {
        findings.push({
          id: `${item.key}:brief_ok`,
          step: 4,
          severity: 'pass',
          code: 'brief_ok',
          tabName: briefTab.name,
          rowNumber: briefRow.number,
        })
      }
    }
  }

  // Step 5: Review & Approvals + optional YMYL E-E-A-T / Legal Review gate.
  const notes = readCell(item.tab, item.row, ['ghi chu', 'notes', 'note'])
  let step5Issues = 0
  if (ymyl) {
    const authorsCount = populatedRows(authorsTab).length
    const bylinePending =
      norm(notes).includes('byline chua chot') || !item.owner || authorsCount === 0
    if (bylinePending) {
      step5Issues++
      findings.push({
        id: `${item.key}:ymyl_author`,
        step: 5,
        severity: 'blocker',
        code: 'ymyl_missing_author',
        tabName: authorsTab?.name ?? item.tab.name,
        rowNumber: item.row.number,
      })
    }
  }

  if (reviewTab) {
    if (reviewRows.length === 0 && (isWriting || item.group === 'review' || isReady || isPublished)) {
      step5Issues++
      findings.push({
        id: `${item.key}:no_review`,
        step: 5,
        severity: 'warning',
        code: 'missing_review_row',
        tabName: reviewTab.name,
      })
    }
    if (ymyl && (isReady || isPublished)) {
      const legalApproved = reviewRows.some((r) => {
        const kind = norm(readCell(reviewTab, r, ['loai duyet', 'review type']))
        const result = norm(readCell(reviewTab, r, ['ket qua', 'result']))
        return (
          (kind.includes('phap ly') || kind.includes('legal')) &&
          (result.includes('da duyet') || result.includes('approved'))
        )
      })
      if (!legalApproved) {
        step5Issues++
        findings.push({
          id: `${item.key}:ymyl_legal`,
          step: 5,
          severity: 'blocker',
          code: 'ymyl_missing_legal_approval',
          tabName: reviewTab.name,
        })
      }
    }
    if (step5Issues === 0 && reviewRows.length > 0) {
      findings.push({
        id: `${item.key}:review_ok`,
        step: 5,
        severity: 'pass',
        code: 'review_ok',
        tabName: reviewTab.name,
        rowNumber: reviewRows[0]?.number,
      })
    }
  }

  // Step 6: Publishing & Distribution.
  if (isPublished) {
    let step6Issues = 0
    if (!webUrl(item.url)) {
      step6Issues++
      findings.push({
        id: `${item.key}:no_url`,
        step: 6,
        severity: 'blocker',
        code: 'missing_published_url',
        tabName: item.tab.name,
        rowNumber: item.row.number,
      })
    }
    if (pubTab && pubRows.length === 0) {
      step6Issues++
      findings.push({
        id: `${item.key}:no_pub`,
        step: 6,
        severity: 'warning',
        code: 'missing_distribution_row',
        tabName: pubTab.name,
      })
    } else if (pubTab && pubRows.length > 0) {
      const missingUtm = pubRows.some((r) => {
        const social = readCell(pubTab, r, ['url bai social', 'social url'])
        return webUrl(social) !== undefined && !social.includes('utm_')
      })
      if (missingUtm) {
        step6Issues++
        findings.push({
          id: `${item.key}:utm`,
          step: 6,
          severity: 'warning',
          code: 'missing_utm',
          tabName: pubTab.name,
          rowNumber: pubRows[0]?.number,
        })
      }
    }
    if (step6Issues === 0) {
      findings.push({
        id: `${item.key}:pub_ok`,
        step: 6,
        severity: 'pass',
        code: 'publish_ok',
        tabName: pubTab?.name ?? item.tab.name,
      })
    }
  }

  // Step 7: Performance 14/30/90-day tracking loop.
  if (isPublished && perfTab) {
    if (perfRows.length === 0) {
      const pubDay = dateKey(item.date)
      const ageDays = pubDay
        ? Math.floor((Date.now() - Date.parse(`${pubDay}T12:00:00Z`)) / 86_400_000)
        : 0
      if (!pubDay || ageDays >= 14) {
        findings.push({
          id: `${item.key}:no_perf`,
          step: 7,
          severity: 'warning',
          code: 'missing_performance_row',
          tabName: perfTab.name,
        })
      }
    } else {
      findings.push({
        id: `${item.key}:perf_ok`,
        step: 7,
        severity: 'pass',
        code: 'performance_ok',
        tabName: perfTab.name,
        rowNumber: perfRows[0]?.number,
        params: { count: perfRows.length },
      })
    }
  }

  const blockers = findings.filter((f) => f.severity === 'blocker').length
  const warnings = findings.filter((f) => f.severity === 'warning').length
  const passed = findings.filter((f) => f.severity === 'pass').length
  const score = Math.max(0, Math.min(100, 100 - blockers * 22 - warnings * 8))

  return {
    score,
    currentStep: inferCurrentStep(
      item,
      Boolean(briefRow),
      reviewRows.length > 0,
      pubRows.length > 0,
      perfRows.length > 0,
    ),
    ocpra: ocpraInfo.role,
    ocpraSource: ocpraInfo.source,
    blockers,
    warnings,
    passed,
    findings,
  }
}

/** Identifies header indices managed by ARRAYFORMULA so copy-paste templates skip them. */
export function formulaColumnIndices(tabName: string, headers: string[]): Set<number> {
  const key = norm(tabName)
  const rule = FORMULA_RULES.find((r) => r.tabKey === key)
  const set = new Set<number>()
  if (!rule) return set
  const targetNames = new Set(rule.columns.map(norm))
  headers.forEach((h, idx) => {
    if (targetNames.has(norm(h))) set.add(idx)
  })
  return set
}

/** Builds a formula-safe TSV row aligned to `tab.headers` for direct paste into Google Sheets. */
export function buildSafeTsvRow(
  tab: SheetTab,
  postId: string,
  todayIso = new Date().toISOString().slice(0, 10),
): { tsv: string; preview: { header: string; value: string; formula: boolean }[] } {
  const locked = formulaColumnIndices(tab.name, tab.headers)
  const tabKey = norm(tab.name)
  const cells: string[] = []
  const preview: { header: string; value: string; formula: boolean }[] = []

  tab.headers.forEach((header, idx) => {
    if (locked.has(idx)) {
      cells.push('')
      preview.push({ header, value: '', formula: true })
      return
    }
    const h = norm(header)
    let value = ''
    if (h === 'post id' || h === 'page id' || h.startsWith('post id ')) {
      value = postId
    } else if (h.includes('ngay') || h.includes('date')) {
      value = todayIso
    } else if (h === 'serp da kiem tra?' || h === 'serp da kiem tra') {
      value = 'Đã kiểm'
    } else if (h === 'giai doan') {
      value = '1. Nghiên cứu SEO'
    } else if (h === 'trang thai' && tabKey === 'blog master') {
      value = 'Đang kiểm SERP'
    } else if (h === 'ket qua') {
      value = 'Chờ duyệt'
    } else if (h === 'loai duyet') {
      value = 'Duyệt brief'
    } else if (h === 'khoang thoi gian do') {
      value = '30 ngày'
    } else if (h === 'nguon du lieu') {
      value = 'GA4 + GSC'
    }
    cells.push(value.replace(/[\t\r\n]+/g, ' '))
    preview.push({ header, value, formula: false })
  })

  return { tsv: cells.join('\t'), preview }
}
