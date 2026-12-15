import { useMemo, useState } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  ContentBook,
  EditorialStepCode,
  EntrySeoAudit,
  OcpraRole,
  SeoFinding,
  SheetTab,
  WorkbookHealth,
} from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import { norm, sheetLink, type Entry } from './model.ts'
import {
  buildDlnLinkTsv,
  buildSafeTsvRow,
  DLN_LINK_HEADERS,
  FORMULA_RULES,
  OCPRA_ROLES,
} from './seoSop.ts'
import { External, Panel } from './Panels.tsx'

const FINDING_KEYS: Record<string, MessageKey> = {
  missing_authors: 'content.finding.missing_authors',
  tab_whitespace: 'content.finding.tab_whitespace',
  date_format_mismatch: 'content.finding.date_format_mismatch',
  missing_gsc_columns: 'content.finding.missing_gsc_columns',
  keyword_cannibalization: 'content.finding.keyword_cannibalization',
  backlink_truncated_urls: 'content.finding.backlink_truncated_urls',
  missing_primary_keyword: 'content.finding.missing_primary_keyword',
  serp_not_checked: 'content.finding.serp_not_checked',
  serp_checked: 'content.finding.serp_checked',
  incomplete_taxonomy: 'content.finding.incomplete_taxonomy',
  tags_count: 'content.finding.tags_count',
  taxonomy_ok: 'content.finding.taxonomy_ok',
  missing_seo_row: 'content.finding.missing_seo_row',
  missing_title_tag: 'content.finding.missing_title_tag',
  title_tag_length: 'content.finding.title_tag_length',
  title_intent_mismatch: 'content.finding.title_intent_mismatch',
  missing_meta_description: 'content.finding.missing_meta_description',
  meta_description_length: 'content.finding.meta_description_length',
  missing_slug: 'content.finding.missing_slug',
  slug_format: 'content.finding.slug_format',
  missing_keyword_metrics: 'content.finding.missing_keyword_metrics',
  missing_internal_links: 'content.finding.missing_internal_links',
  onpage_ok: 'content.finding.onpage_ok',
  missing_content_brief: 'content.finding.missing_content_brief',
  incomplete_brief: 'content.finding.incomplete_brief',
  cta_ocpra_mismatch: 'content.finding.cta_ocpra_mismatch',
  brief_unapproved: 'content.finding.brief_unapproved',
  brief_ok: 'content.finding.brief_ok',
  missing_review_row: 'content.finding.missing_review_row',
  ymyl_missing_author: 'content.finding.ymyl_missing_author',
  ymyl_missing_legal_approval: 'content.finding.ymyl_missing_legal_approval',
  review_ok: 'content.finding.review_ok',
  missing_published_url: 'content.finding.missing_published_url',
  missing_distribution_row: 'content.finding.missing_distribution_row',
  missing_utm: 'content.finding.missing_utm',
  publish_ok: 'content.finding.publish_ok',
  missing_performance_row: 'content.finding.missing_performance_row',
  performance_ok: 'content.finding.performance_ok',
}

const SEVERITY_KEYS: Record<SeoFinding['severity'], MessageKey> = {
  blocker: 'content.severity.blocker',
  warning: 'content.severity.warning',
  pass: 'content.severity.pass',
}

const OCPRA_LABEL_KEYS: Record<OcpraRole, MessageKey> = {
  O: 'content.ocpra.O',
  C: 'content.ocpra.C',
  P: 'content.ocpra.P',
  R: 'content.ocpra.R',
  A: 'content.ocpra.A',
}

const OCPRA_DESC_KEYS: Record<OcpraRole, MessageKey> = {
  O: 'content.sopOcpra.O',
  C: 'content.sopOcpra.C',
  P: 'content.sopOcpra.P',
  R: 'content.sopOcpra.R',
  A: 'content.sopOcpra.A',
}

const FOUR_Q_KEYS: readonly MessageKey[] = [
  'content.sopQ1',
  'content.sopQ2',
  'content.sopQ3',
  'content.sopQ4',
]

const CHECKLIST_KEYS: readonly MessageKey[] = [
  'content.sopChk1',
  'content.sopChk2',
  'content.sopChk3',
  'content.sopChk4',
  'content.sopChk5',
  'content.sopChk6',
  'content.sopChk7',
  'content.sopChk8',
  'content.sopChk9',
  'content.sopChk10',
  'content.sopChk11',
  'content.sopChk12',
  'content.sopChk13',
  'content.sopChk14',
  'content.sopChk15',
  'content.sopChk16',
]

const SOP_STEPS: readonly { step: EditorialStepCode; title: MessageKey; desc: MessageKey }[] = [
  { step: 1, title: 'content.sopStep1Title', desc: 'content.sopStep1Desc' },
  { step: 2, title: 'content.sopStep2Title', desc: 'content.sopStep2Desc' },
  { step: 3, title: 'content.sopStep3Title', desc: 'content.sopStep3Desc' },
  { step: 4, title: 'content.sopStep4Title', desc: 'content.sopStep4Desc' },
  { step: 5, title: 'content.sopStep5Title', desc: 'content.sopStep5Desc' },
  { step: 6, title: 'content.sopStep6Title', desc: 'content.sopStep6Desc' },
  { step: 7, title: 'content.sopStep7Title', desc: 'content.sopStep7Desc' },
]

function formatFinding(
  t: (key: MessageKey, params?: Record<string, string | number>) => string,
  finding: SeoFinding,
): string {
  const key = FINDING_KEYS[finding.code]
  return key ? t(key, finding.params) : finding.code
}

/** Compact SEO readiness badge displayed in ListView and Kanban cards. */
export function SeoBadge({ audit }: { audit?: EntrySeoAudit }) {
  const { t } = useI18n()
  if (!audit) return null
  const tone =
    audit.blockers > 0
      ? 'ct-seo-blocker'
      : audit.warnings > 0
        ? 'ct-seo-warning'
        : 'ct-seo-pass'
  return (
    <span className={`ct-seo-pill ${tone}`}>
      {audit.ocpra ? `${audit.ocpra} · ` : ''}
      {t('content.seoScore', { score: audit.score })}
      {audit.blockers > 0
        ? ` · ${t('content.seoBlockers', { count: audit.blockers })}`
        : audit.warnings > 0
          ? ` · ${t('content.seoWarnings', { count: audit.warnings })}`
          : ''}
    </span>
  )
}

/** Phase 0 and structural workbook health bar rendered above stats in the workspace. */
export function WorkbookHealthBar({
  reports,
  books,
  openTab,
}: {
  reports: WorkbookHealth[]
  books: Record<string, ContentBook>
  openTab: (sourceId: string, tabName: string) => void
}) {
  const { t } = useI18n()
  if (!reports.length) return null
  const totalBlockers = reports.reduce((sum, r) => sum + r.blockers, 0)
  const totalWarnings = reports.reduce((sum, r) => sum + r.warnings, 0)
  const allFindings = reports.flatMap((r) =>
    r.findings.map((finding) => ({ report: r, finding })),
  )
  return (
    <details className="ct-health" open={totalBlockers > 0}>
      <summary className="ct-split">
        <span>{t('content.healthTitle')}</span>
        <span
          className={`ct-seo-pill ${
            totalBlockers > 0
              ? 'ct-seo-blocker'
              : totalWarnings > 0
                ? 'ct-seo-warning'
                : 'ct-seo-pass'
          }`}
        >
          {allFindings.length
            ? t('content.healthSummary', { blockers: totalBlockers, warnings: totalWarnings })
            : t('content.healthOk')}
        </span>
      </summary>
      {allFindings.length > 0 && (
        <ul className="ct-finding-list">
          {allFindings.map(({ report, finding }) => {
            const book = books[report.sourceId]
            const targetTab = finding.tabName
              ? book?.tabs.find((v) => v.name === finding.tabName)
              : undefined
            return (
              <li key={finding.id} className={`ct-finding ct-finding-${finding.severity}`}>
                <span className={`ct-seo-pill ct-seo-${finding.severity}`}>
                  {t(SEVERITY_KEYS[finding.severity])}
                </span>
                <span className="ct-finding-text">{formatFinding(t, finding)}</span>
                {targetTab && book && (
                  <span className="ct-row">
                    <button
                      type="button"
                      onClick={() => openTab(report.sourceId, targetTab.name)}
                    >
                      {t('content.openTab')}
                    </button>
                    <External url={sheetLink(book.source.sheetId, targetTab)}>
                      {t('content.open')}
                    </External>
                  </span>
                )}
              </li>
            )
          })}
        </ul>
      )}
    </details>
  )
}

/** 7-step SEO SOP checklist embedded at the top of the Detail drawer. */
export function EntrySeoChecklist({ item, audit }: { item: Entry; audit: EntrySeoAudit }) {
  const { t } = useI18n()
  const { book } = item
  return (
    <section className="ct-checklist">
      <div className="ct-split">
        <strong>{t('content.seoChecklist')}</strong>
        <div className="ct-row">
          {audit.ocpra && (
            <span className="ct-badge ct-ocpra-badge">
              {t(OCPRA_LABEL_KEYS[audit.ocpra])}
              {audit.ocpraSource === 'inferred' ? ` (${t('content.ocpraInferred')})` : ''}
            </span>
          )}
          <span className="ct-badge">{t('content.seoStep', { step: audit.currentStep })}</span>
          <SeoBadge audit={audit} />
        </div>
      </div>
      <p className="ct-muted ct-anti-mech">{t('content.seoAntiMechanicalNote')}</p>
      <ul className="ct-finding-list">
        {audit.findings.map((finding) => {
          const targetTab = finding.tabName
            ? book.tabs.find((v) => v.name === finding.tabName)
            : undefined
          const targetRow =
            targetTab && finding.rowNumber
              ? targetTab.rows.find((r) => r.number === finding.rowNumber)
              : undefined
          return (
            <li key={finding.id} className={`ct-finding ct-finding-${finding.severity}`}>
              <span className={`ct-seo-pill ct-seo-${finding.severity}`}>
                {finding.step ? `B${finding.step} · ` : ''}
                {t(SEVERITY_KEYS[finding.severity])}
              </span>
              <span className="ct-finding-text">{formatFinding(t, finding)}</span>
              {targetTab && (
                <External url={sheetLink(book.source.sheetId, targetTab, targetRow)}>
                  {targetRow ? `${t('content.edit')} #${targetRow.number}` : targetTab.name.trim()}
                </External>
              )}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

/** One-click button to copy a formula-safe TSV row template for a given tab and Post ID. */
export function CopyTemplateButton({ tab, postId }: { tab: SheetTab; postId: string }) {
  const { t } = useI18n()
  const [copied, setCopied] = useState(false)
  async function copy() {
    const { tsv } = buildSafeTsvRow(tab, postId)
    try {
      await navigator.clipboard.writeText(tsv)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 2000)
    } catch {
      setCopied(false)
    }
  }
  return (
    <button type="button" onClick={() => void copy()}>
      {copied ? t('content.sopCopied') : t('content.sopCopyRow')}
    </button>
  )
}

/** Interactive SOP modal with 7-step DLN/OCPRA guide, 16-pt checklist, formula locks, and TSV builder. */
export function SopGuidePanel({
  books,
  close,
}: {
  books: ContentBook[]
  close: () => void
}) {
  const { t } = useI18n()
  const [tab, setTab] = useState<'steps' | 'checklist' | 'formulas' | 'tsv'>('steps')
  const [checked, setChecked] = useState<Record<number, boolean>>({})
  const [copiedDln, setCopiedDln] = useState(false)
  const allTabs = useMemo(() => {
    const seen = new Set<string>()
    const out: SheetTab[] = []
    for (const book of books) {
      for (const sheet of book.tabs) {
        const key = norm(sheet.name)
        if (!seen.has(key)) {
          seen.add(key)
          out.push(sheet)
        }
      }
    }
    return out
  }, [books])
  const [selectedTabName, setSelectedTabName] = useState(allTabs[0]?.name ?? '')
  const [postId, setPostId] = useState('')
  const [copied, setCopied] = useState(false)

  const activeTab = allTabs.find((v) => v.name === selectedTabName) ?? allTabs[0]
  const tsvResult = useMemo(
    () => (activeTab ? buildSafeTsvRow(activeTab, postId.trim() || 'POST-001') : undefined),
    [activeTab, postId],
  )
  const checkedCount = Object.values(checked).filter(Boolean).length

  async function copyTsv() {
    if (!tsvResult) return
    try {
      await navigator.clipboard.writeText(tsvResult.tsv)
      setCopied(true)
      window.setTimeout(() => setCopied(false), 2000)
    } catch {
      setCopied(false)
    }
  }

  async function copyDlnTable() {
    try {
      await navigator.clipboard.writeText(buildDlnLinkTsv())
      setCopiedDln(true)
      window.setTimeout(() => setCopiedDln(false), 2000)
    } catch {
      setCopiedDln(false)
    }
  }

  return (
    <Panel title={t('content.sopTitle')} close={close}>
      <div className="ct-segment ct-sop-tabs">
        {(['steps', 'checklist', 'formulas', 'tsv'] as const).map((id) => (
          <button
            key={id}
            type="button"
            aria-pressed={tab === id}
            onClick={() => setTab(id)}
          >
            {t(
              id === 'steps'
                ? 'content.sopTabSteps'
                : id === 'checklist'
                  ? 'content.sopTabChecklist'
                  : id === 'formulas'
                    ? 'content.sopTabFormulas'
                    : 'content.sopTabTsv',
            )}
          </button>
        ))}
      </div>

      {tab === 'steps' && (
        <div className="ct-sop-body">
          <section className="ct-sop-card">
            <strong>{t('content.sopFourQTitle')}</strong>
            <ul className="ct-sop-list">
              {FOUR_Q_KEYS.map((key) => (
                <li key={key}>{t(key)}</li>
              ))}
            </ul>
          </section>

          <section className="ct-sop-card">
            <strong>{t('content.sopOcpraTitle')}</strong>
            <p className="ct-muted">{t('content.sopOcpraNote')}</p>
            <div className="ct-ocpra-grid">
              {OCPRA_ROLES.map((role) => (
                <div key={role}>
                  <span className="ct-badge ct-ocpra-badge">{t(OCPRA_LABEL_KEYS[role])}</span>
                  <small>{t(OCPRA_DESC_KEYS[role])}</small>
                </div>
              ))}
            </div>
          </section>

          <p>{t('content.sopOrderHint')}</p>
          <ol className="ct-sop-steps">
            {SOP_STEPS.map((s) => (
              <li key={s.step}>
                <strong>{t(s.title)}</strong>
                <p>{t(s.desc)}</p>
              </li>
            ))}
          </ol>

          <section className="ct-sop-card">
            <strong>{t('content.sopKpiTitle')}</strong>
            <p>{t('content.sopKpiLayers')}</p>
            <small>{t('content.sopKpiNote')}</small>
          </section>
        </div>
      )}

      {tab === 'checklist' && (
        <div className="ct-sop-body">
          <div className="ct-split">
            <strong>{t('content.sopChecklistTitle')}</strong>
            <div className="ct-row">
              <span className="ct-badge">
                {t('content.sopChecklistProgress', {
                  done: checkedCount,
                  total: CHECKLIST_KEYS.length,
                })}
              </span>
              {checkedCount > 0 && (
                <button type="button" onClick={() => setChecked({})}>
                  {t('content.sopChecklistReset')}
                </button>
              )}
            </div>
          </div>
          <ul className="ct-chk-list">
            {CHECKLIST_KEYS.map((key, idx) => (
              <li key={key}>
                <label className="ct-check">
                  <input
                    type="checkbox"
                    checked={Boolean(checked[idx])}
                    onChange={(e) =>
                      setChecked((prev) => ({ ...prev, [idx]: e.target.checked }))
                    }
                  />
                  <span>
                    {idx + 1}. {t(key)}
                  </span>
                </label>
              </li>
            ))}
          </ul>

          <section className="ct-sop-card">
            <div className="ct-split">
              <strong>{t('content.sopDlnTitle')}</strong>
              <button type="button" onClick={() => void copyDlnTable()}>
                {copiedDln ? t('content.sopCopied') : t('content.sopCopyDln')}
              </button>
            </div>
            <p>{t('content.sopDlnDesc')}</p>
            <div className="ct-scroll">
              <table>
                <thead>
                  <tr>
                    {DLN_LINK_HEADERS.map((h) => (
                      <th key={h}>{h}</th>
                    ))}
                  </tr>
                </thead>
              </table>
            </div>
          </section>

          <section className="ct-sop-card">
            <strong>{t('content.sopClaimTitle')}</strong>
            <p>{t('content.sopClaimDesc')}</p>
            <small>{t('content.sopClaimTags')}</small>
          </section>
        </div>
      )}

      {tab === 'formulas' && (
        <div className="ct-sop-body">
          <p className="ct-warning ct-box-note">{t('content.sopFormulaWarning')}</p>
          <p>{t('content.sopOrderHint')}</p>
          <div className="ct-scroll">
            <table>
              <thead>
                <tr>
                  <th>{t('content.sopColTab')}</th>
                  <th>{t('content.sopColAuto')}</th>
                  <th>{t('content.sopColSource')}</th>
                </tr>
              </thead>
              <tbody>
                {FORMULA_RULES.map((rule) => (
                  <tr key={rule.tabKey}>
                    <td>
                      <strong>{rule.tabLabel}</strong>
                    </td>
                    <td>{rule.columns.join(', ')}</td>
                    <td>{rule.sourceTab}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <section className="ct-sop-card">
            <strong>{t('content.sopOptionalColsTitle')}</strong>
            <p>{t('content.sopOptionalColsDesc')}</p>
          </section>
        </div>
      )}

      {tab === 'tsv' && (
        <div className="ct-sop-body">
          {!activeTab ? (
            <p>{t('content.empty')}</p>
          ) : (
            <>
              <div className="ct-pair">
                <label>
                  {t('content.sopSelectTab')}
                  <select
                    value={activeTab.name}
                    onChange={(e) => {
                      setSelectedTabName(e.target.value)
                      setCopied(false)
                    }}
                  >
                    {allTabs.map((v) => (
                      <option key={v.name} value={v.name}>
                        {v.name}
                      </option>
                    ))}
                  </select>
                </label>
                <label>
                  {t('content.sopPostId')}
                  <input
                    value={postId}
                    placeholder="LIA-BLOG-005"
                    onChange={(e) => {
                      setPostId(e.target.value)
                      setCopied(false)
                    }}
                  />
                </label>
              </div>
              <p>{t('content.sopCopyHint')}</p>
              {tsvResult && (
                <div className="ct-scroll">
                  <table>
                    <thead>
                      <tr>
                        {tsvResult.preview.map((col, idx) => (
                          <th key={idx}>{col.header || `#${idx + 1}`}</th>
                        ))}
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        {tsvResult.preview.map((col, idx) => (
                          <td key={idx} className={col.formula ? 'ct-formula-cell' : undefined}>
                            {col.formula ? t('content.sopAutoSkip') : col.value || '—'}
                          </td>
                        ))}
                      </tr>
                    </tbody>
                  </table>
                </div>
              )}
              <footer className="ct-row">
                <button type="button" onClick={() => void copyDlnTable()}>
                  {copiedDln ? t('content.sopCopied') : t('content.sopCopyDln')}
                </button>
                <button type="button" className="ct-primary" onClick={() => void copyTsv()}>
                  {copied ? t('content.sopCopied') : t('content.sopCopy')}
                </button>
              </footer>
            </>
          )}
        </div>
      )}
    </Panel>
  )
}
