import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import type { ContentBook, ContentSource, GscPropertyView, SheetProposalView } from '@marketing-agent/shared'
import { api, ApiError, request } from '../../lib/api.ts'
import { useSession } from '../../lib/session.tsx'
import { useI18n } from '../../lib/i18n.tsx'
import { getRouteSearchParams, handleAppLinkClick } from '../../lib/router.ts'
import { entries, norm, sheetLink, type Entry } from './model.ts'
import { auditEntry, auditWorkbook } from './seoSop.ts'
import { AddSheet, Detail, External, TabBrowser } from './Panels.tsx'
import { SheetProposalsPanel } from './SheetProposalsPanel.tsx'
import { SopGuidePanel, WorkbookHealthBar } from './SopPanels.tsx'
import { ListView, Board, Calendar } from './Views.tsx'
import './content.css'

const views = { list: ListView, board: Board, calendar: Calendar }
const filters = ['category', 'owner', 'status'] as const
const blank = { category: '', owner: '', status: '', search: '' }
const groups = ['total', 'planned', 'writing', 'review', 'published'] as const

/** Company-scoped workspace. Remounted by Shell whenever the active company changes. */
export function ContentScreen({ companyId }: { companyId: string }) {
  const { company } = useSession()
  const manage = company?.role === 'owner' || company?.role === 'admin'
  const { t, translateError } = useI18n()
  const root = `/api/companies/${encodeURIComponent(companyId)}/content-sources`
  const [sources, setSources] = useState<ContentSource[]>()
  const [website, setWebsite] = useState('')
  const [error, setError] = useState('')
  const [adding, setAdding] = useState(false)
  const [revision, setRevision] = useState(0)
  const [sheetsOauthConnected, setSheetsOauthConnected] = useState(false)
  const [gscProperties, setGscProperties] = useState<readonly GscPropertyView[]>([])
  const [proposals, setProposals] = useState<readonly SheetProposalView[]>([])
  const [proposalsTick, setProposalsTick] = useState(0)
  const highlightProposalId = getRouteSearchParams().get('proposal')
  const reloadProposals = useCallback(() => setProposalsTick((n) => n + 1), [])

  useEffect(() => {
    let cancelled = false
    api
      .contentProposals(companyId)
      .then((res) => {
        if (!cancelled) setProposals(res.items)
      })
      .catch(() => {
        if (!cancelled) setProposals([])
      })
    return () => {
      cancelled = true
    }
  }, [companyId, proposalsTick])
  useEffect(() => {
    let cancelled = false
    api
      .integrations(companyId)
      .then((res) => {
        if (!cancelled) {
          setSheetsOauthConnected(
            res.integrations.some((i) => i.kind === 'google-sheets' && i.configured),
          )
        }
      })
      .catch(() => {
        if (!cancelled) setSheetsOauthConnected(false)
      })
    api
      .gscStatus(companyId)
      .then((res) => {
        if (!cancelled) setGscProperties(res.properties)
      })
      .catch(() => {
        if (!cancelled) setGscProperties([])
      })
    return () => {
      cancelled = true
    }
  }, [companyId])
  useEffect(() => {
    const controller = new AbortController()
    setError('')
    request<ContentSource[]>(root, { signal: controller.signal })
      .then((list) => {
        if (!controller.signal.aborted) setSources(list)
      })
      .catch((e) => {
        if (!controller.signal.aborted) setError(translateError(e))
      })
    return () => controller.abort()
  }, [root, revision])
  const sites = [...new Set(sources?.map((s) => s.website))]
  const selected = sites.includes(website) ? website : (sites[0] ?? '')
  const current = useMemo(
    () => sources?.filter((s) => s.website === selected) ?? [],
    [sources, selected],
  )
  const matchedGsc = useMemo(() => {
    if (!selected) return gscProperties[0] ?? null
    const lower = selected.toLowerCase()
    return (
      gscProperties.find(
        (p) =>
          p.contentWebsite?.toLowerCase() === lower ||
          p.siteUrl.toLowerCase().includes(lower) ||
          lower.includes(p.label.toLowerCase()),
      ) ?? null
    )
  }, [gscProperties, selected])
  async function remove(s: ContentSource) {
    if (!window.confirm(t('content.confirm', { tab: s.tab, website: s.website }))) return
    try {
      await request(root + '/' + s.id, { method: 'DELETE' })
      setSources((old) => old?.filter((v) => v.id !== s.id))
      setError('')
    } catch (e) {
      setError(translateError(e))
    }
  }
  async function toggleYmyl(s: ContentSource) {
    try {
      const updated = await request<ContentSource>(root + '/' + s.id, {
        method: 'PATCH',
        body: { ymyl: !s.ymyl },
      })
      setSources((old) => old?.map((v) => (v.id === s.id ? updated : v)))
      setError('')
    } catch (e) {
      setError(translateError(e))
    }
  }
  return (
    <div className="ct-workspace">
      <header className="ct-split">
        <div>
          <h1>{t('content.nav')}</h1>
          <p>{t('content.intro')}</p>
        </div>
        {manage && selected && (
          <button className="ct-primary" onClick={() => setAdding(true)}>
            ＋ {t('content.add')}
          </button>
        )}
      </header>
      {error && (
        <div role="alert">
          {error} <button onClick={() => setRevision((n) => n + 1)}>{t('content.refresh')}</button>
        </div>
      )}
      {!sources && !error && <p role="status">{t('content.loading')}</p>}
      {sources && !selected && (
        <section className="ct-empty">
          <div className="ct-art" aria-hidden="true">
            ▦
          </div>
          <h2>{manage ? t('content.start') : t('content.member')}</h2>
          {manage && (
            <>
              <p>
                {sheetsOauthConnected ? t('content.oauthConnected') : t('content.oauthHint')}{' '}
                {!sheetsOauthConnected && (
                  <a href="/cai-dat?tab=integrations" onClick={handleAppLinkClick('/cai-dat?tab=integrations')}>{t('content.connectOauth')}</a>
                )}
              </p>
              <button className="ct-primary" onClick={() => setAdding(true)}>
                ＋ {t('content.add')}
              </button>
            </>
          )}
        </section>
      )}
      {selected && (
        <div
          className="ct-split"
          style={{
            padding: '8px 12px',
            marginBottom: 12,
            borderRadius: 8,
            border: '1px solid var(--mau-vien)',
            background: 'var(--mau-nen-phu)',
            fontSize: 13,
          }}
        >
          <span>
            📈{' '}
            {matchedGsc
              ? t('gsc.crossLink.banner', { label: matchedGsc.label })
              : t('gsc.crossLink.connectBanner')}
          </span>
          <a
            href={
              matchedGsc
                ? `/search-console?property=${encodeURIComponent(matchedGsc.id)}`
                : '/search-console?tab=setup'
            }
            onClick={handleAppLinkClick(
              matchedGsc
                ? `/search-console?property=${encodeURIComponent(matchedGsc.id)}`
                : '/search-console?tab=setup',
            )}
          >
            {t('gsc.crossLink.open')}
          </a>
        </div>
      )}
      {selected && (
        <Workspace
          key={selected}
          companyId={companyId}
          sources={current}
          root={root}
          canManage={manage}
          oauthConnected={sheetsOauthConnected}
          proposals={proposals}
          highlightProposalId={highlightProposalId}
          onProposalsChanged={reloadProposals}
          remove={manage ? remove : undefined}
          toggleYmyl={manage ? toggleYmyl : undefined}
          picker={
            <select
              className="ct-picker"
              aria-label={t('content.website')}
              value={selected}
              onChange={(e) => setWebsite(e.target.value)}
            >
              {sites.map((s) => (
                <option key={s}>{s}</option>
              ))}
            </select>
          }
        />
      )}
      {adding && (
        <AddSheet
          root={root}
          sites={sites}
          website={selected}
          oauthConnected={sheetsOauthConnected}
          close={() => setAdding(false)}
          saved={(book) => {
            setSources((old) => [...(old ?? []), book.source])
            setWebsite(book.source.website)
            setAdding(false)
          }}
        />
      )}
    </div>
  )
}

function Workspace({
  companyId,
  sources,
  root,
  canManage,
  oauthConnected,
  proposals,
  highlightProposalId,
  onProposalsChanged,
  picker,
  remove,
  toggleYmyl,
}: {
  companyId: string
  sources: ContentSource[]
  root: string
  canManage: boolean
  oauthConnected: boolean
  proposals: readonly SheetProposalView[]
  highlightProposalId: string | null
  onProposalsChanged: () => void
  picker: React.ReactNode
  remove?: (s: ContentSource) => void
  toggleYmyl?: (s: ContentSource) => void
}) {
  const { t, formatDateTime, translateError } = useI18n()
  const [books, setBooks] = useState<Record<string, ContentBook>>({})
  const [warnings, setWarnings] = useState<Record<string, string>>({})
  const [busy, setBusy] = useState(true)
  const [kind, setKind] = useState<'all' | 'page' | 'post'>('all')
  const [filter, setFilter] = useState(blank)
  const [view, setView] = useState<keyof typeof views>('list')
  const [detail, setDetail] = useState<Entry>()
  const [browser, setBrowser] = useState<{ id: string; name: string }>()
  const [sopOpen, setSopOpen] = useState(false)
  const reload = useRef(() => {})
  useEffect(() => {
    const controller = new AbortController()
    const { signal } = controller
    let running = false
    let nextCheck = 0
    async function load(force = false) {
      if (running || signal.aborted || (!force && Date.now() < nextCheck)) return
      running = true
      setBusy(true)
      let next = Date.now() + 60_000
      await Promise.all(
        sources.map(async (s) => {
          const path = root + '/' + s.id
          const apply = (book: ContentBook) => {
            if (!signal.aborted) setBooks((old) => ({ ...old, [s.id]: book }))
          }
          try {
            const cached = await request<ContentBook>(path, { signal })
            apply(cached)
            if (force || Date.now() - Date.parse(cached.source.updated) >= 60_000) {
              apply(await request<ContentBook>(path + '/refresh', { method: 'POST', signal }))
            } else {
              next = Math.min(next, Date.parse(cached.source.updated) + 60_000)
            }
            if (!signal.aborted) setWarnings((old) => ({ ...old, [s.id]: '' }))
          } catch (e) {
            if (signal.aborted) return
            if (e instanceof ApiError && [401, 403, 404].includes(e.status)) {
              setBooks((old) => {
                const copy = { ...old }
                delete copy[s.id]
                return copy
              })
            }
            setWarnings((old) => ({ ...old, [s.id]: translateError(e) }))
          }
        }),
      )
      nextCheck = next
      running = false
      if (!signal.aborted) setBusy(false)
    }
    reload.current = () => void load(true)
    const focus = () => {
      if (!document.hidden) void load()
    }
    void load()
    window.addEventListener('focus', focus)
    document.addEventListener('visibilitychange', focus)
    return () => {
      controller.abort()
      window.removeEventListener('focus', focus)
      document.removeEventListener('visibilitychange', focus)
    }
  }, [sources, root])
  const resolvedBooks = useMemo(() => {
    const out: Record<string, ContentBook> = {}
    for (const s of sources) {
      const book = books[s.id]
      if (book) out[s.id] = { ...book, source: { ...book.source, ymyl: s.ymyl } }
    }
    return out
  }, [books, sources])
  const all = useMemo(
    () => sources.flatMap((s) => (resolvedBooks[s.id] ? entries(resolvedBooks[s.id]!) : [])),
    [resolvedBooks, sources],
  )
  const healthReports = useMemo(
    () =>
      sources.flatMap((s) => (resolvedBooks[s.id] ? [auditWorkbook(resolvedBooks[s.id]!)] : [])),
    [resolvedBooks, sources],
  )
  const audits = useMemo(
    () => new Map(all.map((item) => [item.key, auditEntry(item, all)])),
    [all],
  )
  const items = all.filter((item) => kind === 'all' || item.book.source.kind === kind)
  const search = norm(filter.search)
  const shown = items.filter(
    (item) =>
      filters.every((field) => !filter[field] || filter[field] === item[field]) &&
      (!search || norm(item.row.cells.join(' ')).includes(search)),
  )
  const View = views[view]
  const browsing = browser && resolvedBooks[browser.id]
  const selected =
    detail &&
    all.find(
      (i) =>
        i.book.source.id === detail.book.source.id &&
        (detail.id
          ? i.id === detail.id &&
            (!all.some((other) => other !== i && other.id === i.id && other.book === i.book) ||
              i.key === detail.key)
          : i.key === detail.key && i.title === detail.title),
    )
  return (
    <>
      <div className="ct-split">
        <div className="ct-row">
          {picker}
          <span className="ct-muted">
            {t('content.sources')} · {sources.length}
          </span>
        </div>
        <div className="ct-row">
          <button onClick={() => setSopOpen(true)}>{t('content.sopBtn')}</button>
          <button disabled={busy} onClick={() => reload.current()}>
            ↻ {busy ? t('content.loading') : t('content.refresh')}
          </button>
        </div>
      </div>
      <div className="ct-sources">
        {sources.map((s) => {
          const book = resolvedBooks[s.id]
          const tab = book?.tabs.find((v) => v.name === s.tab)
          const backlink = book?.tabs.find((v) => norm(v.name) === 'backlink checklist')
          return (
            <div key={s.id}>
              <div className="ct-split">
                <div className="ct-row">
                  <strong>{s.tab}</strong>
                  <span className="ct-muted">
                    {t(`content.${s.kind}`)} · {t('content.updated')}{' '}
                    {formatDateTime(book?.source.updated ?? s.updated)}
                  </span>
                </div>
                <div className="ct-row">
                  {toggleYmyl ? (
                    <button
                      className={s.ymyl ? 'ct-ymyl-on' : ''}
                      title={t('content.ymylHint')}
                      onClick={() => void toggleYmyl(s)}
                    >
                      {s.ymyl ? t('content.ymylOn') : t('content.ymylOff')}
                    </button>
                  ) : (
                    s.ymyl && <span className="ct-badge ct-ymyl-on">{t('content.ymylOn')}</span>
                  )}
                  {backlink && (
                    <button onClick={() => setBrowser({ id: s.id, name: backlink.name })}>
                      {t('content.backlinks')} · {backlink.rows.length}
                    </button>
                  )}
                  {tab && (
                    <button onClick={() => setBrowser({ id: s.id, name: tab.name })}>
                      {t('content.browse')}
                    </button>
                  )}
                  <External url={sheetLink(s.sheetId, tab)}>{t('content.open')}</External>
                  {remove && (
                    <button className="ct-remove" onClick={() => remove(s)}>
                      {t('content.remove')}
                    </button>
                  )}
                </div>
              </div>
              {tab && !tab.gid && <p className="ct-warning">{t('content.fallback')}</p>}
              {warnings[s.id] && (
                <p role="alert">
                  {t('content.stale')} {warnings[s.id]}
                </p>
              )}
            </div>
          )
        })}
      </div>
      <WorkbookHealthBar
        reports={healthReports}
        books={resolvedBooks}
        openTab={(id, name) => setBrowser({ id, name })}
      />
      {proposals.length > 0 ? (
        <SheetProposalsPanel
          companyId={companyId}
          proposals={proposals}
          canManage={canManage}
          oauthConnected={oauthConnected}
          highlightProposalId={highlightProposalId}
          onProposalsChanged={onProposalsChanged}
          onWorkbookUpdated={(workbook) => {
            setBooks((old) => ({ ...old, [workbook.source.id]: workbook }))
          }}
        />
      ) : null}
      <div className="ct-stats">
        {groups.map((g) => (
          <div key={g} className={`ct-stat-${g}`}>
            <span>{t(`content.${g}`)}</span>
            <strong>
              {g === 'total' ? items.length : items.filter((i) => i.group === g).length}
            </strong>
          </div>
        ))}
      </div>
      <section className="ct-panel-body">
        <div className="ct-split">
          <div className="ct-segment">
            {(['all', 'page', 'post'] as const).map((k) => (
              <button
                key={k}
                aria-pressed={kind === k}
                onClick={() => {
                  setKind(k)
                  setFilter(blank)
                }}
              >
                {t(`content.${k}`)}
              </button>
            ))}
          </div>
          <div className="ct-segment">
            {(['list', 'board', 'calendar'] as const).map((v) => (
              <button key={v} aria-pressed={view === v} onClick={() => setView(v)}>
                {t(`content.${v}`)}
              </button>
            ))}
          </div>
        </div>
        <div className="ct-row ct-filters">
          <input
            type="search"
            aria-label={t('content.search')}
            placeholder={t('content.search')}
            value={filter.search}
            onChange={(e) => setFilter({ ...filter, search: e.target.value })}
          />
          {filters.map((field) => (
            <select
              key={field}
              aria-label={t(`content.${field}`)}
              value={filter[field]}
              onChange={(e) => setFilter({ ...filter, [field]: e.target.value })}
            >
              <option value="">{t(`content.${field}`)}</option>
              {[...new Set(items.map((i) => i[field]).filter(Boolean))].sort().map((v) => (
                <option value={v} key={v}>
                  {v}
                </option>
              ))}
            </select>
          ))}
          {Object.values(filter).some(Boolean) && (
            <button onClick={() => setFilter(blank)}>{t('content.clear')}</button>
          )}
        </div>
        {!shown.length ? (
          <p className="ct-none">
            {busy
              ? t('content.loading')
              : kind === 'page' && !sources.some((s) => s.kind === 'page')
                ? t('content.noPage')
                : t('content.empty')}
          </p>
        ) : (
          <View items={shown} open={setDetail} audits={audits} />
        )}
        <small>{t('content.results', { count: shown.length })}</small>
      </section>
      {selected && (
        <Detail
          companyId={companyId}
          item={selected}
          audit={audits.get(selected.key)}
          close={() => setDetail(undefined)}
        />
      )}
      {browsing && browser && (
        <TabBrowser
          book={browsing}
          initial={browsing.tabs.find((tab) => tab.name === browser.name) ?? browsing.tabs[0]!}
          close={() => setBrowser(undefined)}
        />
      )}
      {sopOpen && (
        <SopGuidePanel books={Object.values(resolvedBooks)} close={() => setSopOpen(false)} />
      )}
    </>
  )
}
