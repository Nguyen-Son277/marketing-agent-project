import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  BacklinkTriageKind,
  ContentBook,
  ContentSource,
  EntrySeoAudit,
  SheetTab,
  SheetRow,
  ColumnMapping,
} from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import { ApiError, request } from '../../lib/api.ts'
import { saveChatPrefill, saveWordpressHandoff } from '../../lib/handoff.ts'
import { handleAppLinkClick, navigateTo } from '../../lib/router.ts'
import {
  detect,
  fields,
  inferKind,
  preferredTab,
  related,
  sheetLink,
  webUrl,
  norm,
  type Entry,
} from './model.ts'
import { analyzeBacklinks, filterBacklinkRows } from './seoSop.ts'
import { CopyTemplateButton, EntrySeoChecklist } from './SopPanels.tsx'

const BL_FILTERS: readonly { id: BacklinkTriageKind; label: MessageKey }[] = [
  { id: 'all', label: 'content.blFilter.all' },
  { id: 'needs_verification', label: 'content.blFilter.needs_verification' },
  { id: 'truncated_url', label: 'content.blFilter.truncated_url' },
  { id: 'off_vertical', label: 'content.blFilter.off_vertical' },
  { id: 'priority', label: 'content.blFilter.priority' },
  { id: 'linked_post', label: 'content.blFilter.linked_post' },
]

export function Panel({
  title,
  close,
  children,
  drawer = false,
}: {
  title: string
  close: () => void
  children: ReactNode
  drawer?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  const { t } = useI18n()
  useEffect(() => {
    const dialog = ref.current!
    dialog.showModal()
    return () => dialog.close()
  }, [])
  return (
    <dialog
      ref={ref}
      aria-label={title}
      className={drawer ? 'ct-panel ct-drawer' : 'ct-panel'}
      onCancel={(e) => {
        e.preventDefault()
        close()
      }}
    >
      <header className="ct-split">
        <h2>{title}</h2>
        <button aria-label={t('content.close')} onClick={close}>
          ×
        </button>
      </header>
      {children}
    </dialog>
  )
}

export function AddSheet({
  root,
  website,
  sites,
  oauthConnected = false,
  close,
  saved,
}: {
  root: string
  website: string
  sites: string[]
  oauthConnected?: boolean
  close: () => void
  saved: (book: ContentBook) => void
}) {
  const { t, translateError } = useI18n()
  const [name, setName] = useState(website)
  const [url, setUrl] = useState('')
  const [tabs, setTabs] = useState<SheetTab[]>([])
  const [tab, setTab] = useState<SheetTab>()
  const [kind, setKind] = useState<ContentSource['kind']>('post')
  const [ymyl, setYmyl] = useState(false)
  const [mapping, setMapping] = useState<ColumnMapping>({})
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  function choose(selected: SheetTab) {
    setTab(selected)
    setKind(inferKind(selected))
    setMapping(detect(selected))
    setError('')
  }
  async function submit() {
    setBusy(true)
    setError('')
    try {
      if (!tab) {
        const result = await request<SheetTab[]>(root + '/preview', {
          method: 'POST',
          body: { url },
        })
        setTabs(result)
        const main = preferredTab(result, url)
        choose(main)
        if (!name.trim()) setName(main.name.trim())
      } else {
        saved(
          await request<ContentBook>(root, {
            method: 'POST',
            body: { website: name.trim(), url, tab: tab.name, kind, mapping, ymyl },
          }),
        )
      }
    } catch (err) {
      setError(
        err instanceof ApiError && err.status === 409
          ? t('content.duplicate')
          : translateError(err),
      )
    } finally {
      setBusy(false)
    }
  }
  return (
    <Panel
      title={t('content.add')}
      close={() => {
        if (!busy) close()
      }}
    >
      <form
        onSubmit={(e) => {
          e.preventDefault()
          void submit()
        }}
      >
        <p>
          {oauthConnected ? (
            <strong>✓ {t('content.oauthConnected')}</strong>
          ) : (
            <>
              {t('content.oauthHint')}{' '}
              <a href="/cai-dat?tab=integrations" onClick={handleAppLinkClick('/cai-dat?tab=integrations')}>{t('content.connectOauth')}</a>
            </>
          )}
        </p>
        <label>
          {t('content.urlLabel')}
          <input
            autoFocus
            type="url"
            required
            value={url}
            placeholder="https://docs.google.com/spreadsheets/d/…"
            disabled={busy}
            onChange={(e) => {
              setUrl(e.target.value)
              setTab(undefined)
              setError('')
            }}
          />
        </label>
        <label>
          {t('content.website')}
          <input
            list="ct-sites"
            maxLength={120}
            required={!!tab}
            disabled={busy}
            value={name}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <datalist id="ct-sites">
          {sites.map((s) => (
            <option key={s}>{s}</option>
          ))}
        </datalist>
        {tab && (
          <>
            <div className="ct-pair">
              <label>
                {t('content.source')} · {t('content.tabs', { count: tabs.length })}
                <select
                  disabled={busy}
                  value={tab.name}
                  onChange={(e) => choose(tabs.find((v) => v.name === e.target.value)!)}
                >
                  {tabs.map((v) => (
                    <option key={v.name} value={v.name}>
                      {v.name}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                {t('content.kind')}
                <select
                  disabled={busy}
                  value={kind}
                  onChange={(e) => setKind(e.target.value === 'page' ? 'page' : 'post')}
                >
                  <option value="post">{t('content.post')}</option>
                  <option value="page">{t('content.page')}</option>
                </select>
              </label>
            </div>
            <label className="ct-check">
              <input
                type="checkbox"
                checked={ymyl}
                disabled={busy}
                onChange={(e) => setYmyl(e.target.checked)}
              />
              <span>
                <strong>{t('content.ymyl')}</strong>
                <small>{t('content.ymylHint')}</small>
              </span>
            </label>
            <details key={tab.name} open={!mapping.title}>
              <summary>
                {t('content.columns')} · {Object.keys(mapping).length}/{fields.length}
              </summary>
              <div className="ct-pair">
                {fields.map((field) => (
                  <label key={field}>
                    {t(`content.${field}`)}
                    {field === 'title' ? ' *' : ''}
                    <select
                      disabled={busy}
                      value={mapping[field] ?? ''}
                      onChange={(e) => {
                        const next = { ...mapping }
                        if (e.target.value) next[field] = e.target.value
                        else delete next[field]
                        setMapping(next)
                      }}
                    >
                      <option value="">— {t('content.skip')}</option>
                      {tab.headers.map(
                        (h, i) =>
                          h.trim() && (
                            <option key={i} value={h}>
                              {h}
                            </option>
                          ),
                      )}
                    </select>
                  </label>
                ))}
              </div>
            </details>
            <strong>
              {t('content.preview')} · {t('content.rows', { count: tab.rows.length })}
            </strong>
            <div className="ct-scroll">
              <table>
                <thead>
                  <tr>
                    {tab.headers.map((h, i) => (
                      <th key={i}>{h}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {tab.rows.slice(0, 3).map((row) => (
                    <tr key={row.number}>
                      {tab.headers.map((_, i) => (
                        <td key={i}>{row.cells[i]?.slice(0, 90)}</td>
                      ))}
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
            {!tab.gid && <p className="ct-warning">{t('content.fallback')}</p>}
            <p>{t('content.visibility')}</p>
          </>
        )}
        {error && <p role="alert">{error}</p>}
        <footer className="ct-row">
          <button type="button" disabled={busy} onClick={close}>
            {t('content.cancel')}
          </button>
          <button
            type="submit"
            className="ct-primary"
            disabled={busy || !url.trim() || (!!tab && (!mapping.title || !name.trim()))}
          >
            {busy ? t('content.loading') : tab ? t('content.save') : t('content.preview')}
          </button>
        </footer>
      </form>
    </Panel>
  )
}

export function External({ url, children }: { url: string; children: ReactNode }) {
  const href = webUrl(url)
  return href ? (
    <a href={href} target="_blank" rel="noopener noreferrer">
      {children} ↗
    </a>
  ) : null
}
export function Actions({ item }: { item: Entry }) {
  const { t } = useI18n()
  const { book, tab, row } = item
  const seo = book.tabs.find((v) => norm(v.name) === 'seo & keywords')
  const match = seo && related(item, seo)[0]
  return (
    <div className="ct-row ct-actions">
      <External url={sheetLink(book.source.sheetId, tab, row)}>
        {tab.gid ? t('content.edit') : t('content.open')}
      </External>
      <External url={item.draft}>{t('content.draft')}</External>
      <External url={item.url}>{t('content.url')}</External>
      {match && seo?.gid && (
        <External url={sheetLink(book.source.sheetId, seo, match)}>{t('content.seo')}</External>
      )}
    </div>
  )
}
function Value({ value }: { value: string }) {
  return webUrl(value) ? <External url={value}>{value}</External> : <>{value}</>
}
function RecordView({ tab, row }: { tab: SheetTab; row: SheetRow }) {
  return (
    <dl>
      {tab.headers.map(
        (h, i) =>
          h &&
          row.cells[i] && (
            <div key={i}>
              <dt>{h}</dt>
              <dd>
                <Value value={row.cells[i]!} />
              </dd>
            </div>
          ),
      )}
    </dl>
  )
}
function readJoinedCell(tab: SheetTab | undefined, row: SheetRow | undefined, candidates: readonly string[]): string {
  if (!tab || !row) return ''
  for (let i = 0; i < tab.headers.length; i += 1) {
    const header = norm(tab.headers[i] ?? '')
    if (candidates.some((c) => header === c || header.includes(c))) {
      const val = (row.cells[i] ?? '').trim()
      if (val) return val
    }
  }
  return ''
}

export function Detail({
  companyId,
  item,
  audit,
  close,
}: {
  companyId: string
  item: Entry
  audit?: EntrySeoAudit
  close: () => void
}) {
  const { t } = useI18n()
  const id = item.book.source.sheetId

  function handleHandoffToAi(): void {
    const issues = (audit?.findings ?? [])
      .filter((f) => f.severity === 'blocker' || f.severity === 'warning')
      .map((f) => `- [${f.severity.toUpperCase()}] ${t(`content.finding.${f.code}` as MessageKey, f.params)}`)
    const lines = [
      `Website: ${item.book.source.website} (${item.book.source.kind})`,
      item.id ? `Post ID: ${item.id}` : null,
      item.title ? `Tiêu đề / Title: ${item.title}` : null,
      item.keyword ? `Từ khóa chính / Focus keyword: ${item.keyword}` : null,
      item.audience ? `Đối tượng / Audience: ${item.audience}` : null,
      item.stage || item.status ? `Trạng thái / Status: ${[item.stage, item.status].filter(Boolean).join(' · ')}` : null,
      item.draft ? `Bản nháp / Draft: ${item.draft}` : null,
      issues.length > 0 ? `\nCác lỗi SEO SOP cần xử lý:\n${issues.join('\n')}` : null,
      `\nHãy viết hoặc chỉnh sửa nội dung chuẩn SEO cho bài này dựa trên Kho kiến thức công ty và giải quyết toàn bộ lỗi ở trên.`,
    ].filter(Boolean)
    saveChatPrefill(companyId, lines.join('\n'))
    close()
    navigateTo('/trao-doi')
  }

  function handleHandoffToWordpress(): void {
    const seoTab = item.book.tabs.find((v) => norm(v.name) === 'seo & keywords')
    const seoRow = seoTab ? related(item, seoTab)[0] : undefined
    const seoTitle = readJoinedCell(seoTab, seoRow, ['title tag', 'seo title']) || item.title
    const metaDesc = readJoinedCell(seoTab, seoRow, ['meta description', 'mo ta'])
    const slug = readJoinedCell(seoTab, seoRow, ['slug'])
    const starterLines = [
      `<h1>${item.title || item.id}</h1>`,
      item.keyword ? `<!-- Focus keyword: ${item.keyword} -->` : '',
      slug ? `<!-- Target slug: ${slug} -->` : '',
      item.draft ? `<p>Draft reference: ${item.draft}</p>` : '',
    ].filter(Boolean)
    saveWordpressHandoff(companyId, {
      resource: item.book.source.kind === 'page' ? 'pages' : 'posts',
      title: seoTitle || item.title || item.id,
      content: starterLines.join('\n'),
      ...(metaDesc ? { seoDescription: metaDesc } : {}),
      ...(item.url ? { canonical: item.url } : {}),
      sourceLabel: [item.book.source.website, item.id || item.title].filter(Boolean).join(' · '),
    })
    close()
    navigateTo('/wordpress')
  }

  return (
    <Panel drawer title={item.title || item.id} close={close}>
      <Actions item={item} />
      <div className="ct-row" style={{ marginTop: 8, marginBottom: 8, flexWrap: 'wrap', gap: 8 }}>
        <button type="button" className="ct-primary" onClick={handleHandoffToAi}>
          {t('content.handoffAi')}
        </button>
        <button type="button" onClick={handleHandoffToWordpress}>
          {t('content.handoffWordpress')}
        </button>
      </div>
      {audit && <EntrySeoChecklist item={item} audit={audit} />}
      <p>{t('content.editHint')}</p>
      <RecordView tab={item.tab} row={item.row} />
      {item.book.tabs
        .filter((tab) => tab !== item.tab)
        .map((tab) => {
          const matches = related(item, tab)
          return (
            <details key={tab.name}>
              <summary>
                {tab.name} · {matches.length}
              </summary>
              {!tab.gid && <p>{t('content.fallback')}</p>}
              {!matches.length && <p>{t('content.empty')}</p>}
              {matches.map((row) => (
                <section key={row.number}>
                  <External url={sheetLink(id, tab, row)}>
                    {t('content.edit')} · {row.number}
                  </External>
                  <RecordView tab={tab} row={row} />
                </section>
              ))}
              <div className="ct-row">
                <External url={sheetLink(id, tab)}>{t('content.open')}</External>
                {item.id && <CopyTemplateButton tab={tab} postId={item.id} />}
              </div>
            </details>
          )
        })}
    </Panel>
  )
}
/** Paginated access to all tabs, including independent reference lists and backlink tasks. */
export function TabBrowser({
  book,
  initial,
  close,
}: {
  book: ContentBook
  initial: SheetTab
  close: () => void
}) {
  const { t } = useI18n()
  const [name, setName] = useState(initial.name)
  const [q, setQ] = useState('')
  const [page, setPage] = useState(0)
  const [blFilter, setBlFilter] = useState<BacklinkTriageKind>('all')
  const tab = book.tabs.find((v) => v.name === name) ?? book.tabs[0]!
  const isBacklinkTab = norm(tab.name) === 'backlink checklist'
  const blSummary = useMemo(() => (isBacklinkTab ? analyzeBacklinks(tab) : undefined), [isBacklinkTab, tab])
  const blRowMap = useMemo(
    () => new Map(blSummary?.rows.map((r) => [r.row.number, r]) ?? []),
    [blSummary],
  )
  const baseRows =
    isBacklinkTab && blSummary ? filterBacklinkRows(blSummary, blFilter).map((r) => r.row) : tab.rows
  const rows = q ? baseRows.filter((r) => norm(r.cells.join(' ')).includes(norm(q))) : baseRows
  const id = book.source.sheetId
  const start = Math.min(page, Math.max(0, Math.ceil(rows.length / 25) - 1)) * 25
  const blCount = (kind: BacklinkTriageKind) => {
    if (!blSummary) return 0
    switch (kind) {
      case 'all':
        return blSummary.total
      case 'needs_verification':
        return blSummary.needsVerification
      case 'truncated_url':
        return blSummary.truncatedUrl
      case 'off_vertical':
        return blSummary.offVertical
      case 'priority':
        return blSummary.highOrMediumPriority
      case 'linked_post':
        return blSummary.linkedPost
    }
  }
  return (
    <Panel title={t('content.browse')} close={close}>
      <div className="ct-row">
        <select
          aria-label={t('content.source')}
          value={tab.name}
          onChange={(e) => {
            setName(e.target.value)
            setQ('')
            setPage(0)
            setBlFilter('all')
          }}
        >
          {book.tabs.map((v) => (
            <option key={v.name} value={v.name}>
              {v.name}
            </option>
          ))}
        </select>
        <input
          type="search"
          placeholder={t('content.searchRows')}
          value={q}
          onChange={(e) => {
            setQ(e.target.value)
            setPage(0)
          }}
        />
        <External url={sheetLink(id, tab)}>{t('content.open')}</External>
      </div>
      {isBacklinkTab && blSummary && (
        <div className="ct-row ct-chips">
          {BL_FILTERS.map((f) => (
            <button
              key={f.id}
              type="button"
              aria-pressed={blFilter === f.id}
              onClick={() => {
                setBlFilter(f.id)
                setPage(0)
              }}
            >
              {t(f.label)} · {blCount(f.id)}
            </button>
          ))}
        </div>
      )}
      {!tab.gid && <p>{t('content.fallback')}</p>}
      {!rows.length ? (
        <p>{t('content.empty')}</p>
      ) : (
        <div className="ct-scroll">
          <table>
            <thead>
              <tr>
                <th>#</th>
                {tab.headers.map((h, i) => (
                  <th key={i}>{h}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.slice(start, start + 25).map((r) => {
                const triage = blRowMap.get(r.number)
                return (
                  <tr key={r.number}>
                    <td>
                      <External url={sheetLink(id, tab, r)}>{r.number}</External>
                      {triage?.truncatedUrl && (
                        <small className="ct-seo-pill ct-seo-blocker">
                          {t('content.blTruncatedBadge')}
                        </small>
                      )}
                      {triage?.offVertical && (
                        <small className="ct-seo-pill ct-seo-warning">
                          {t('content.blOffVerticalBadge')}
                        </small>
                      )}
                    </td>
                    {tab.headers.map((_, i) => (
                      <td key={i}>
                        <Value value={r.cells[i] ?? ''} />
                      </td>
                    ))}
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
      <footer className="ct-split">
        <span>{t('content.rows', { count: rows.length })}</span>
        <div className="ct-row">
          <button disabled={!start} onClick={() => setPage(start / 25 - 1)}>
            {t('content.prev')}
          </button>
          <button disabled={start + 25 >= rows.length} onClick={() => setPage(start / 25 + 1)}>
            {t('content.next')}
          </button>
        </div>
      </footer>
    </Panel>
  )
}
