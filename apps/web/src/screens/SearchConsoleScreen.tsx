/**
 * Multi-project Google Search Console (GSC) & SEO Performance workspace.
 *
 * Allows teams to:
 *  - Connect GSC via Google Cloud Service Account JSON or Google OAuth 2.0.
 *  - Bind multiple Search Console properties per company and link each to a WordPress
 *    site and SEO Content Plan website.
 *  - Sync two-period Search Analytics (7d / 28d / 90d), inspect daily trends, keywords,
 *    pages/posts, and live URL indexing status.
 *  - Review deterministic SEO content opportunities (Striking Distance, Low CTR,
 *    Content Decay, New Content Gap, Cannibalization) and launch 1-click refresh /
 *    new-content workflows to the Marketing Leader, AI Office specialists, WordPress,
 *    or Knowledge Base (`40-du-lieu`).
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ChangeEvent, type ReactNode } from 'react'
import {
  GSC_OPPORTUNITY_KINDS,
  GSC_RANGE_DAYS,
  type GscAnalyticsPayload,
  type GscDiscoveredSite,
  type GscOpportunity,
  type GscOpportunityKind,
  type GscPageRow,
  type GscPropertyView,
  type GscQueryRow,
  type GscRangeDays,
  type GscStatusResponse,
  type GscUrlInspectionResult,
} from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api, ApiError } from '../lib/api.ts'
import {
  buildGscKeywordBrief,
  buildGscOpportunityBrief,
  buildGscPageRefreshBrief,
  buildGscWordpressDraftPayload,
} from '../lib/gsc-briefs.ts'
import { saveChatPrefill, saveWordpressHandoff } from '../lib/handoff.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { ConfirmDialog } from '../components/Dialog.tsx'
import { GscTrendChart } from '../components/gsc/GscTrendChart.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  FormField,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  SelectInput,
  TextAreaInput,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

type GscTabId = 'opportunities' | 'keywords' | 'pages' | 'inspect' | 'setup'

const OPP_KIND_LABEL: Readonly<Record<GscOpportunityKind, MessageKey>> = {
  striking_distance: 'gsc.opp.kind.striking_distance',
  low_ctr: 'gsc.opp.kind.low_ctr',
  content_decay: 'gsc.opp.kind.content_decay',
  content_gap: 'gsc.opp.kind.content_gap',
  cannibalization: 'gsc.opp.kind.cannibalization',
}

const OPP_ACTION_LABEL: Readonly<Record<GscOpportunity['recommendedAction'], MessageKey>> = {
  update_content: 'gsc.opp.action.update_content',
  optimize_snippet: 'gsc.opp.action.optimize_snippet',
  create_new_content: 'gsc.opp.action.create_new_content',
  consolidate_pages: 'gsc.opp.action.consolidate_pages',
}

const OPP_PRIORITY_LABEL: Readonly<Record<GscOpportunity['priority'], MessageKey>> = {
  high: 'gsc.opp.priority.high',
  medium: 'gsc.opp.priority.medium',
  low: 'gsc.opp.priority.low',
}

function readGscHashParams(): { property: string; tab: GscTabId | null } {
  const query = window.location.hash.split('?')[1] ?? ''
  const params = new URLSearchParams(query)
  const rawTab = params.get('tab')
  const tab: GscTabId | null =
    rawTab === 'opportunities' ||
    rawTab === 'keywords' ||
    rawTab === 'pages' ||
    rawTab === 'inspect' ||
    rawTab === 'setup'
      ? rawTab
      : null
  return { property: params.get('property') ?? '', tab }
}

function deltaBadge(
  value: number | null,
  opts: { suffix: string; positiveIsGood?: boolean; decimals?: number },
): ReactNode {
  if (value === null || !Number.isFinite(value)) return null
  const positiveIsGood = opts.positiveIsGood ?? true
  const decimals = opts.decimals ?? 1
  const isGood = positiveIsGood ? value >= 0 : value <= 0
  const tone: BadgeTone = Math.abs(value) < 0.05 ? 'muted' : isGood ? 'success' : 'error'
  const sign = value > 0 ? '+' : ''
  return <Badge tone={tone}>{`${sign}${value.toFixed(decimals)}${opts.suffix}`}</Badge>
}

export function SearchConsoleScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate: (route: RouteId) => void
}): ReactNode {
  const { t, locale, formatDateTime, formatNumber } = useI18n()
  const { company } = useSession()
  const canManage = company?.role === 'owner' || company?.role === 'admin'
  const canOperate = canManage || company?.role === 'member'

  const initialHash = useMemo(() => readGscHashParams(), [])
  const [statusData, setStatusData] = useState<GscStatusResponse | null>(null)
  const [loadingStatus, setLoadingStatus] = useState(true)
  const [statusError, setStatusError] = useState<string | null>(null)

  const [propertyId, setPropertyId] = useState(initialHash.property)
  const [rangeDays, setRangeDays] = useState<GscRangeDays>(28)
  const [tab, setTab] = useState<GscTabId>(initialHash.tab ?? 'opportunities')

  const [snapshot, setSnapshot] = useState<GscAnalyticsPayload | null>(null)
  const [loadingAnalytics, setLoadingAnalytics] = useState(false)
  const [syncing, setSyncing] = useState(false)
  const [exportingKb, setExportingKb] = useState(false)
  const [actionMessage, setActionMessage] = useState<{ tone: 'success' | 'error' | 'info'; text: string } | null>(null)

  // Filters
  const [oppFilter, setOppFilter] = useState<'all' | GscOpportunityKind>('all')
  const [querySearch, setQuerySearch] = useState('')
  const [querySort, setQuerySort] = useState<'clicks' | 'impressions' | 'ctr' | 'position'>('clicks')
  const [pageSearch, setPageSearch] = useState('')
  const [pageFilter, setPageFilter] = useState<'all' | 'decay' | 'untracked'>('all')
  const [dispatchingKey, setDispatchingKey] = useState<string | null>(null)

  // URL Inspection state
  const [inspectUrlInput, setInspectUrlInput] = useState('')
  const [inspecting, setInspecting] = useState(false)
  const [inspectionResult, setInspectionResult] = useState<GscUrlInspectionResult | null>(null)
  const [inspectError, setInspectError] = useState<string | null>(null)

  // Setup & Properties state
  const [saJson, setSaJson] = useState('')
  const [savingSa, setSavingSa] = useState(false)
  const [discovering, setDiscovering] = useState(false)
  const [discoveredSites, setDiscoveredSites] = useState<readonly GscDiscoveredSite[]>([])
  const [manualSiteUrl, setManualSiteUrl] = useState('')
  const [manualLabel, setManualLabel] = useState('')
  const [addingSite, setAddingSite] = useState<string | null>(null)
  const [confirmDisconnectOpen, setConfirmDisconnectOpen] = useState(false)
  const [propertyToDelete, setPropertyToDelete] = useState<GscPropertyView | null>(null)
  const [mutatingSetup, setMutatingSetup] = useState(false)
  const saFileRef = useRef<HTMLInputElement>(null)

  const loadStatus = useCallback(async (): Promise<GscStatusResponse | null> => {
    setLoadingStatus(true)
    setStatusError(null)
    try {
      const res = await api.gscStatus(companyId)
      setStatusData(res)
      if (res.properties.length > 0) {
        setPropertyId((current) =>
          res.properties.some((p) => p.id === current) ? current : res.properties[0]!.id,
        )
      } else {
        setPropertyId('')
        if (!initialHash.tab) setTab('setup')
      }
      return res
    } catch (cause) {
      setStatusError(cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'))
      return null
    } finally {
      setLoadingStatus(false)
    }
  }, [companyId, initialHash.tab, t])

  useEffect(() => {
    void loadStatus()
  }, [loadStatus])

  const selectedProperty = useMemo(
    () => statusData?.properties.find((p) => p.id === propertyId) ?? null,
    [statusData, propertyId],
  )

  useEffect(() => {
    if (!selectedProperty) {
      setSnapshot(null)
      return
    }
    let cancelled = false
    setLoadingAnalytics(true)
    api
      .gscAnalytics(companyId, selectedProperty.id, rangeDays)
      .then((res) => {
        if (!cancelled) setSnapshot(res.snapshot)
      })
      .catch(() => {
        if (!cancelled) setSnapshot(null)
      })
      .finally(() => {
        if (!cancelled) setLoadingAnalytics(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, selectedProperty?.id, rangeDays])

  async function handleSync(): Promise<void> {
    if (!selectedProperty) return
    setSyncing(true)
    setActionMessage(null)
    try {
      const res = await api.gscSync(companyId, selectedProperty.id, rangeDays)
      setSnapshot(res.snapshot)
      await loadStatus()
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setSyncing(false)
    }
  }

  async function handleExportKb(): Promise<void> {
    if (!selectedProperty) return
    setExportingKb(true)
    setActionMessage(null)
    try {
      const res = await api.gscExportKb(companyId, selectedProperty.id, rangeDays)
      setActionMessage({
        tone: 'success',
        text: t('gsc.toolbar.exportedKb', { path: res.document.path }),
      })
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setExportingKb(false)
    }
  }

  function handoffToLeader(brief: string): void {
    saveChatPrefill(companyId, brief)
    onNavigate('trao-doi')
  }

  async function dispatchToAgent(
    key: string,
    role: 'seo-technical' | 'content-writer',
    title: string,
    briefMd: string,
  ): Promise<void> {
    setDispatchingKey(key)
    setActionMessage(null)
    try {
      await api.officeDispatch(companyId, {
        assigneeRole: role,
        title: title.slice(0, 120),
        briefMd,
        priority: 2,
      })
      setActionMessage({
        tone: 'success',
        text: t('gsc.cta.dispatched', { role }),
      })
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setDispatchingKey(null)
    }
  }

  function handoffToWordpress(opts: {
    title: string
    query?: string | null
    url?: string | null
    reason?: string
  }): void {
    if (!selectedProperty) return
    saveWordpressHandoff(companyId, buildGscWordpressDraftPayload(selectedProperty, opts))
    if (selectedProperty.wordpressSiteId) {
      window.location.hash = `#/wordpress?siteId=${encodeURIComponent(selectedProperty.wordpressSiteId)}`
    } else {
      onNavigate('wordpress')
    }
  }

  async function runInspectUrl(urlToInspect?: string): Promise<void> {
    if (!selectedProperty) return
    const target = (urlToInspect ?? inspectUrlInput).trim()
    if (!target) return
    if (urlToInspect) {
      setInspectUrlInput(target)
      setTab('inspect')
    }
    setInspecting(true)
    setInspectError(null)
    try {
      const res = await api.gscInspectUrl(companyId, selectedProperty.id, target)
      setInspectionResult(res.inspection)
    } catch (cause) {
      setInspectionResult(null)
      setInspectError(cause instanceof Error ? cause.message : t('common.cannotConnectServer'))
    } finally {
      setInspecting(false)
    }
  }

  /* ---------------------------------------------- Setup & Property actions */

  function onSaFileUpload(event: ChangeEvent<HTMLInputElement>): void {
    const file = event.target.files?.[0]
    if (!file) return
    const reader = new FileReader()
    reader.onload = () => {
      if (typeof reader.result === 'string') setSaJson(reader.result)
    }
    reader.readAsText(file)
    event.target.value = ''
  }

  async function handleSaveServiceAccount(): Promise<void> {
    if (!saJson.trim()) return
    setSavingSa(true)
    setActionMessage(null)
    try {
      const res = await api.gscSaveServiceAccount(companyId, { serviceAccountJson: saJson })
      setSaJson('')
      setDiscoveredSites(res.discoveredSites)
      setActionMessage({
        tone: 'success',
        text: t('gsc.setup.saSaved', {
          email: res.connection.accountLabel ?? 'service_account',
          count: formatNumber(res.discoveredSites.length),
        }),
      })
      await loadStatus()
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setSavingSa(false)
    }
  }

  async function handleDiscover(): Promise<void> {
    setDiscovering(true)
    setActionMessage(null)
    try {
      const res = await api.gscDiscoverProperties(companyId)
      setDiscoveredSites(res.sites)
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setDiscovering(false)
    }
  }

  async function handleAddProperty(siteUrl: string, label?: string, permissionLevel?: string): Promise<void> {
    const clean = siteUrl.trim()
    if (!clean) return
    setAddingSite(clean)
    setActionMessage(null)
    try {
      const res = await api.gscAddProperty(companyId, {
        siteUrl: clean,
        ...(label?.trim() ? { label: label.trim() } : {}),
        ...(permissionLevel ? { permissionLevel } : {}),
      })
      setManualSiteUrl('')
      setManualLabel('')
      setDiscoveredSites((prev) =>
        prev.map((s) => (s.siteUrl === clean ? { ...s, alreadyAdded: true } : s)),
      )
      await loadStatus()
      setPropertyId(res.property.id)
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setAddingSite(null)
    }
  }

  async function handleUpdateProperty(
    pid: string,
    patch: { label?: string; wordpressSiteId?: string | null; contentWebsite?: string | null; isDefault?: boolean },
  ): Promise<void> {
    try {
      await api.gscUpdateProperty(companyId, pid, patch)
      await loadStatus()
    } catch (cause) {
      setActionMessage({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    }
  }

  async function confirmDisconnect(): Promise<void> {
    setMutatingSetup(true)
    try {
      await api.gscDisconnect(companyId)
      setDiscoveredSites([])
      await loadStatus()
    } finally {
      setMutatingSetup(false)
      setConfirmDisconnectOpen(false)
    }
  }

  async function confirmDeleteProperty(): Promise<void> {
    if (!propertyToDelete) return
    setMutatingSetup(true)
    try {
      await api.gscDeleteProperty(companyId, propertyToDelete.id)
      setDiscoveredSites((prev) =>
        prev.map((s) => (s.siteUrl === propertyToDelete.siteUrl ? { ...s, alreadyAdded: false } : s)),
      )
      await loadStatus()
    } finally {
      setMutatingSetup(false)
      setPropertyToDelete(null)
    }
  }

  /* --------------------------------------------------- Filtered view rows */

  const filteredOpportunities = useMemo(() => {
    const list = snapshot?.opportunities ?? []
    return oppFilter === 'all' ? list : list.filter((o) => o.kind === oppFilter)
  }, [snapshot, oppFilter])

  const filteredQueries = useMemo(() => {
    const q = querySearch.trim().toLowerCase()
    const list = (snapshot?.queries ?? []).filter(
      (row) => !q || row.query.toLowerCase().includes(q) || (row.topPage ?? '').toLowerCase().includes(q),
    )
    return [...list].sort((a, b) => {
      if (querySort === 'position') return a.position - b.position
      return b[querySort] - a[querySort]
    })
  }, [snapshot, querySearch, querySort])

  const filteredPages = useMemo(() => {
    const q = pageSearch.trim().toLowerCase()
    return (snapshot?.pages ?? []).filter((row) => {
      if (pageFilter === 'decay' && !((row.clicksDeltaPct ?? 0) <= -20 || (row.positionDelta ?? 0) <= -2)) {
        return false
      }
      if (pageFilter === 'untracked' && row.inContentPlan) return false
      if (!q) return true
      return (
        row.path.toLowerCase().includes(q) ||
        row.page.toLowerCase().includes(q) ||
        row.topQueries.some((tq) => tq.query.toLowerCase().includes(q))
      )
    })
  }, [snapshot, pageSearch, pageFilter])

  const linkedWp = useMemo(
    () => statusData?.wordpressSites.find((s) => s.id === selectedProperty?.wordpressSiteId) ?? null,
    [statusData, selectedProperty],
  )

  if (loadingStatus && !statusData) {
    return (
      <PageContainer wide>
        <PageHeader description={t('gsc.subtitle')}>{t('gsc.title')}</PageHeader>
        <LoadingSpinner label={t('common.loading')} />
      </PageContainer>
    )
  }

  return (
    <PageContainer wide>
      <PageHeader description={t('gsc.subtitle')}>{t('gsc.title')}</PageHeader>

      {statusError ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="error">{statusError}</Alert>
        </div>
      ) : null}

      {actionMessage ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone={actionMessage.tone}>{actionMessage.text}</Alert>
        </div>
      ) : null}

      {/* Top Project / Property Toolbar */}
      <Card>
        <div
          className="hang"
          style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 12 }}
        >
          <div className="hang" style={{ gap: 10, flexWrap: 'wrap', alignItems: 'center' }}>
            {statusData && statusData.properties.length > 0 ? (
              <>
                <span className="nhan" style={{ margin: 0 }}>
                  {t('gsc.toolbar.propertyLabel')}:
                </span>
                <div style={{ minWidth: 240 }}>
                  <SelectInput
                    ariaLabel={t('gsc.toolbar.propertyLabel')}
                    value={propertyId}
                    onChange={setPropertyId}
                    options={statusData.properties.map((p) => ({
                      value: p.id,
                      label: `${p.label} (${p.siteUrl})${p.isDefault ? ' ★' : ''}`,
                    }))}
                  />
                </div>
              </>
            ) : null}

            <div className="hang" style={{ gap: 4 }}>
              {GSC_RANGE_DAYS.map((days) => (
                <Button
                  key={days}
                  small
                  variant={rangeDays === days ? 'primary' : 'secondary'}
                  disabled={!selectedProperty}
                  onClick={() => setRangeDays(days)}
                >
                  {t(`gsc.range.${days}` as MessageKey)}
                </Button>
              ))}
            </div>
          </div>

          <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            {statusData?.connection.connected ? (
              <Badge tone="success">
                {t('gsc.setup.connectedBadge', { mode: statusData.connection.authMode })}
              </Badge>
            ) : (
              <Badge tone="warning">{t('gsc.setup.disconnectedBadge')}</Badge>
            )}
            {selectedProperty && canOperate ? (
              <>
                <Button
                  small
                  loading={syncing}
                  disabled={!statusData?.connection.connected}
                  onClick={() => void handleSync()}
                >
                  ↻ {syncing ? t('gsc.toolbar.syncing') : t('gsc.toolbar.sync')}
                </Button>
                <Button
                  small
                  variant="secondary"
                  loading={exportingKb}
                  disabled={!snapshot}
                  onClick={() => void handleExportKb()}
                >
                  📚 {exportingKb ? t('gsc.toolbar.exportingKb') : t('gsc.toolbar.exportKb')}
                </Button>
              </>
            ) : null}
          </div>
        </div>

        {selectedProperty ? (
          <div
            className="hang"
            style={{
              gap: 10,
              marginTop: 10,
              paddingTop: 10,
              borderTop: '1px solid var(--mau-vien)',
              fontSize: 12,
              color: 'var(--mau-chu-mo)',
              flexWrap: 'wrap',
              alignItems: 'center',
            }}
          >
            {snapshot ? (
              <>
                <span>
                  {t('gsc.toolbar.periodWindow', {
                    start: snapshot.startDate,
                    end: snapshot.endDate,
                    prevStart: snapshot.prevStartDate,
                    prevEnd: snapshot.prevEndDate,
                  })}
                </span>
                <span>·</span>
                <span>{t('gsc.toolbar.syncedAt', { time: formatDateTime(snapshot.syncedAt) })}</span>
              </>
            ) : (
              <span>{t('gsc.toolbar.notSyncedYet')}</span>
            )}
            {linkedWp ? (
              <Badge tone="primary">{t('gsc.toolbar.linkedWp', { name: linkedWp.name })}</Badge>
            ) : null}
            {selectedProperty.contentWebsite ? (
              <Badge tone="muted">
                {t('gsc.toolbar.linkedPlan', { name: selectedProperty.contentWebsite })}
              </Badge>
            ) : null}
            {selectedProperty.lastSyncError ? (
              <Badge tone="error">{selectedProperty.lastSyncError}</Badge>
            ) : null}
          </div>
        ) : null}
      </Card>

      {/* Main Tab Switcher */}
      <div className="hang" style={{ gap: 6, margin: '14px 0', flexWrap: 'wrap' }}>
        {(
          [
            ['opportunities', `🎯 ${t('gsc.tabs.opportunities')}${snapshot ? ` (${snapshot.opportunities.length})` : ''}`],
            ['keywords', `🔑 ${t('gsc.tabs.keywords')}${snapshot ? ` (${snapshot.queries.length})` : ''}`],
            ['pages', `📄 ${t('gsc.tabs.pages')}${snapshot ? ` (${snapshot.pages.length})` : ''}`],
            ['inspect', `🔍 ${t('gsc.tabs.inspect')}`],
            ['setup', `🔌 ${t('gsc.tabs.setup')}`],
          ] as const
        ).map(([id, label]) => (
          <Button
            key={id}
            small
            variant={tab === id ? 'primary' : 'secondary'}
            onClick={() => setTab(id)}
          >
            {label}
          </Button>
        ))}
      </div>

      {/* KPI Strip + Trend Chart (shown on analytics tabs when snapshot exists) */}
      {tab !== 'setup' && tab !== 'inspect' && selectedProperty ? (
        loadingAnalytics && !snapshot ? (
          <LoadingSpinner label={t('common.loadingData')} />
        ) : snapshot ? (
          <div className="cot" style={{ gap: 14, marginBottom: 16 }}>
            <div className="luoi luoi--4">
              <div className="card">
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('gsc.kpi.clicks')}</div>
                <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'baseline', marginTop: 4 }}>
                  <strong className="so" style={{ fontSize: 24 }}>
                    {formatNumber(Math.round(snapshot.summary.clicks))}
                  </strong>
                  {deltaBadge(snapshot.summary.clicksDeltaPct, { suffix: '%' })}
                </div>
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                  {snapshot.summary.prevClicks > 0
                    ? t('gsc.kpi.prev', { value: formatNumber(Math.round(snapshot.summary.prevClicks)) })
                    : t('gsc.kpi.noPrev')}
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('gsc.kpi.impressions')}</div>
                <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'baseline', marginTop: 4 }}>
                  <strong className="so" style={{ fontSize: 24 }}>
                    {formatNumber(Math.round(snapshot.summary.impressions))}
                  </strong>
                  {deltaBadge(snapshot.summary.impressionsDeltaPct, { suffix: '%' })}
                </div>
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                  {snapshot.summary.prevImpressions > 0
                    ? t('gsc.kpi.prev', { value: formatNumber(Math.round(snapshot.summary.prevImpressions)) })
                    : t('gsc.kpi.noPrev')}
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('gsc.kpi.ctr')}</div>
                <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'baseline', marginTop: 4 }}>
                  <strong className="so" style={{ fontSize: 24 }}>
                    {(snapshot.summary.ctr * 100).toFixed(2)}%
                  </strong>
                  {deltaBadge(snapshot.summary.ctrDeltaPp, { suffix: ' pp', decimals: 2 })}
                </div>
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                  {snapshot.summary.prevImpressions > 0
                    ? t('gsc.kpi.prev', { value: `${(snapshot.summary.prevCtr * 100).toFixed(2)}%` })
                    : t('gsc.kpi.noPrev')}
                </div>
              </div>

              <div className="card">
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('gsc.kpi.position')}</div>
                <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'baseline', marginTop: 4 }}>
                  <strong className="so" style={{ fontSize: 24 }}>
                    #{snapshot.summary.position.toFixed(1)}
                  </strong>
                  {deltaBadge(snapshot.summary.positionDelta, { suffix: '', positiveIsGood: true })}
                </div>
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                  {snapshot.summary.prevPosition > 0
                    ? t('gsc.kpi.prev', { value: `#${snapshot.summary.prevPosition.toFixed(1)}` })
                    : t('gsc.kpi.noPrev')}
                </div>
              </div>
            </div>

            <GscTrendChart daily={snapshot.daily} />
          </div>
        ) : (
          <Card>
            <EmptyState>{t('gsc.toolbar.notSyncedYet')}</EmptyState>
          </Card>
        )
      ) : null}

      {/* TAB 1: CONTENT OPPORTUNITIES */}
      {tab === 'opportunities' && selectedProperty && snapshot ? (
        <Card title={t('gsc.tabs.opportunities')}>
          <div className="hang" style={{ gap: 6, flexWrap: 'wrap', marginBottom: 14 }}>
            <Button
              small
              variant={oppFilter === 'all' ? 'primary' : 'secondary'}
              onClick={() => setOppFilter('all')}
            >
              {t('gsc.opp.filterAll', { count: formatNumber(snapshot.opportunities.length) })}
            </Button>
            {GSC_OPPORTUNITY_KINDS.map((kind) => (
              <Button
                key={kind}
                small
                variant={oppFilter === kind ? 'primary' : 'secondary'}
                onClick={() => setOppFilter(kind)}
              >
                {t(OPP_KIND_LABEL[kind])} ({snapshot.opportunityCounts[kind] ?? 0})
              </Button>
            ))}
          </div>

          {filteredOpportunities.length === 0 ? (
            <EmptyState>{t('gsc.opp.empty')}</EmptyState>
          ) : (
            <div className="cot" style={{ gap: 10 }}>
              {filteredOpportunities.map((opp) => {
                const isNew = opp.recommendedAction === 'create_new_content'
                const targetRole = isNew ? 'content-writer' : 'seo-technical'
                const brief = buildGscOpportunityBrief(selectedProperty, snapshot, opp, locale)
                const priorityTone: BadgeTone =
                  opp.priority === 'high' ? 'error' : opp.priority === 'medium' ? 'warning' : 'muted'
                return (
                  <div
                    key={opp.id}
                    style={{
                      padding: 14,
                      borderRadius: 8,
                      border: '1px solid var(--mau-vien)',
                      background: 'var(--mau-nen-phu)',
                    }}
                  >
                    <div
                      className="hang"
                      style={{ justifyContent: 'space-between', alignItems: 'flex-start', gap: 10, flexWrap: 'wrap' }}
                    >
                      <div className="cot" style={{ gap: 6, flex: '1 1 360px' }}>
                        <div className="hang" style={{ gap: 6, flexWrap: 'wrap', alignItems: 'center' }}>
                          <Badge tone={priorityTone}>{t(OPP_PRIORITY_LABEL[opp.priority])}</Badge>
                          <Badge tone="primary">{t(OPP_KIND_LABEL[opp.kind])}</Badge>
                          <Badge tone="success">{t(OPP_ACTION_LABEL[opp.recommendedAction])}</Badge>
                          <strong style={{ fontSize: 14 }}>{opp.title}</strong>
                        </div>
                        <p style={{ margin: 0, fontSize: 13, color: 'var(--mau-chu)' }}>{opp.reason}</p>
                        {opp.page ? (
                          <div style={{ fontSize: 12, fontFamily: 'var(--font-mono)', color: 'var(--mau-chu-mo)', overflowWrap: 'anywhere' }}>
                            {opp.page}
                          </div>
                        ) : null}
                        {opp.competingPages.length > 1 ? (
                          <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', overflowWrap: 'anywhere' }}>
                            {t('gsc.opp.competing', { urls: opp.competingPages.join(' · ') })}
                          </div>
                        ) : null}
                      </div>

                      <div className="cot" style={{ alignItems: 'flex-end', gap: 6 }}>
                        <div className="hang" style={{ gap: 8, fontSize: 12 }}>
                          <span className="so">
                            <strong>{formatNumber(Math.round(opp.clicks))}</strong> clicks
                          </span>
                          <span className="so">
                            <strong>{formatNumber(Math.round(opp.impressions))}</strong> imp
                          </span>
                          <span className="so">
                            CTR <strong>{(opp.ctr * 100).toFixed(1)}%</strong>
                          </span>
                          <span className="so">
                            Pos <strong>#{opp.position.toFixed(1)}</strong>
                          </span>
                        </div>
                        <Badge tone="success">
                          {t('gsc.opp.upside', {
                            clicks: formatNumber(Math.round(opp.estimatedUpsideClicks)),
                          })}
                        </Badge>
                      </div>
                    </div>

                    <div className="hang" style={{ gap: 6, marginTop: 10, flexWrap: 'wrap' }}>
                      <Button small onClick={() => handoffToLeader(brief)}>
                        {isNew ? `✍️ ${t('gsc.cta.leaderNew')}` : `📝 ${t('gsc.cta.leaderUpdate')}`}
                      </Button>
                      {canOperate ? (
                        <Button
                          small
                          variant="secondary"
                          loading={dispatchingKey === opp.id}
                          onClick={() =>
                            void dispatchToAgent(
                              opp.id,
                              targetRole,
                              `${isNew ? 'Viết mới' : 'Tối ưu SEO'}: ${opp.title}`,
                              brief,
                            )
                          }
                        >
                          ⚡ {isNew ? t('gsc.cta.dispatchWriter') : t('gsc.cta.dispatchSeo')}
                        </Button>
                      ) : null}
                      <Button
                        small
                        variant="secondary"
                        onClick={() =>
                          handoffToWordpress({
                            title: opp.query ?? opp.title,
                            query: opp.query,
                            url: opp.page,
                            reason: opp.reason,
                          })
                        }
                      >
                        🌍 {t('gsc.cta.wpDraft')}
                      </Button>
                      {opp.page && canOperate ? (
                        <Button
                          small
                          variant="secondary"
                          onClick={() => void runInspectUrl(opp.page!)}
                        >
                          🔍 {t('gsc.cta.inspectUrl')}
                        </Button>
                      ) : null}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </Card>
      ) : null}

      {/* TAB 2: KEYWORDS */}
      {tab === 'keywords' && selectedProperty && snapshot ? (
        <Card title={t('gsc.tabs.keywords')}>
          <div className="hang" style={{ gap: 8, marginBottom: 12, flexWrap: 'wrap' }}>
            <div style={{ flex: '1 1 260px' }}>
              <TextInput
                value={querySearch}
                onChange={setQuerySearch}
                placeholder={t('gsc.table.searchQueries')}
              />
            </div>
            <SelectInput
              ariaLabel="Sort keywords"
              value={querySort}
              onChange={(val) => {
                if (val === 'clicks' || val === 'impressions' || val === 'ctr' || val === 'position') {
                  setQuerySort(val)
                }
              }}
              options={[
                { value: 'clicks', label: t('gsc.table.clicks') },
                { value: 'impressions', label: t('gsc.table.impressions') },
                { value: 'ctr', label: t('gsc.table.ctr') },
                { value: 'position', label: t('gsc.table.position') },
              ]}
            />
          </div>

          {filteredQueries.length === 0 ? (
            <EmptyState>{t('gsc.table.empty')}</EmptyState>
          ) : (
            <div className="settings-table" role="region" aria-label={t('gsc.tabs.keywords')} tabIndex={0}>
              <table className="bang">
                <thead>
                  <tr>
                    <th>{t('gsc.table.query')}</th>
                    <th>{t('gsc.table.clicks')}</th>
                    <th>{t('gsc.table.impressions')}</th>
                    <th>{t('gsc.table.ctr')}</th>
                    <th>{t('gsc.table.position')}</th>
                    <th>{t('gsc.table.deltaClicks')}</th>
                    <th>{t('gsc.table.topPage')}</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {filteredQueries.slice(0, 100).map((row: GscQueryRow) => {
                    const isNew = !row.topPage || row.position > 12
                    const brief = buildGscKeywordBrief(selectedProperty, snapshot, row, locale)
                    return (
                      <tr key={row.query}>
                        <td>
                          <strong>{row.query}</strong>
                          {row.pageCount > 1 ? (
                            <div>
                              <Badge tone="warning">{row.pageCount} URLs</Badge>
                            </div>
                          ) : null}
                        </td>
                        <td className="so">{formatNumber(Math.round(row.clicks))}</td>
                        <td className="so">{formatNumber(Math.round(row.impressions))}</td>
                        <td className="so">{(row.ctr * 100).toFixed(1)}%</td>
                        <td className="so">#{row.position.toFixed(1)}</td>
                        <td>{deltaBadge(row.clicksDeltaPct, { suffix: '%' }) ?? '—'}</td>
                        <td style={{ fontSize: 12, fontFamily: 'var(--font-mono)', maxWidth: 260, overflowWrap: 'anywhere' }}>
                          {row.topPage ?? '—'}
                        </td>
                        <td>
                          <div className="hang" style={{ gap: 6 }}>
                            <Button small variant="secondary" onClick={() => handoffToLeader(brief)}>
                              {isNew ? t('gsc.cta.leaderNew') : t('gsc.cta.leaderUpdate')}
                            </Button>
                          </div>
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      ) : null}

      {/* TAB 3: PAGES & POSTS */}
      {tab === 'pages' && selectedProperty && snapshot ? (
        <Card title={t('gsc.tabs.pages')}>
          <div className="hang" style={{ gap: 8, marginBottom: 12, flexWrap: 'wrap' }}>
            <div style={{ flex: '1 1 260px' }}>
              <TextInput
                value={pageSearch}
                onChange={setPageSearch}
                placeholder={t('gsc.table.searchPages')}
              />
            </div>
            {(
              [
                ['all', t('gsc.table.filterPagesAll')],
                ['decay', t('gsc.table.filterPagesDecay')],
                ['untracked', t('gsc.table.filterPagesUntracked')],
              ] as const
            ).map(([id, label]) => (
              <Button
                key={id}
                small
                variant={pageFilter === id ? 'primary' : 'secondary'}
                onClick={() => setPageFilter(id)}
              >
                {label}
              </Button>
            ))}
          </div>

          {filteredPages.length === 0 ? (
            <EmptyState>{t('gsc.table.empty')}</EmptyState>
          ) : (
            <div className="settings-table" role="region" aria-label={t('gsc.tabs.pages')} tabIndex={0}>
              <table className="bang">
                <thead>
                  <tr>
                    <th>{t('gsc.table.page')}</th>
                    <th>{t('gsc.table.clicks')}</th>
                    <th>{t('gsc.table.impressions')}</th>
                    <th>{t('gsc.table.ctr')}</th>
                    <th>{t('gsc.table.position')}</th>
                    <th>{t('gsc.table.deltaClicks')}</th>
                    <th>{t('gsc.table.topQueries')}</th>
                    <th>{t('gsc.table.planStatus')}</th>
                    <th />
                  </tr>
                </thead>
                <tbody>
                  {filteredPages.slice(0, 100).map((row: GscPageRow) => {
                    const brief = buildGscPageRefreshBrief(selectedProperty, snapshot, row, locale)
                    return (
                      <tr key={row.page}>
                        <td style={{ maxWidth: 260, overflowWrap: 'anywhere' }}>
                          <strong style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>{row.path}</strong>
                          <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{row.page}</div>
                        </td>
                        <td className="so">{formatNumber(Math.round(row.clicks))}</td>
                        <td className="so">{formatNumber(Math.round(row.impressions))}</td>
                        <td className="so">{(row.ctr * 100).toFixed(1)}%</td>
                        <td className="so">#{row.position.toFixed(1)}</td>
                        <td>{deltaBadge(row.clicksDeltaPct, { suffix: '%' }) ?? '—'}</td>
                        <td>
                          <div className="hang" style={{ gap: 4, flexWrap: 'wrap', maxWidth: 260 }}>
                            {row.topQueries.slice(0, 3).map((tq) => (
                              <Badge key={tq.query} tone="muted">
                                {tq.query} (#{tq.position.toFixed(0)})
                              </Badge>
                            ))}
                          </div>
                        </td>
                        <td>
                          {row.inContentPlan ? (
                            <Badge tone="success">{t('gsc.table.inPlan')}</Badge>
                          ) : (
                            <Badge tone="muted">{t('gsc.table.notInPlan')}</Badge>
                          )}
                        </td>
                        <td>
                          <div className="hang" style={{ gap: 6 }}>
                            <Button small variant="secondary" onClick={() => handoffToLeader(brief)}>
                              {t('gsc.cta.leaderUpdate')}
                            </Button>
                            {canOperate ? (
                              <Button
                                small
                                variant="secondary"
                                onClick={() => void runInspectUrl(row.page)}
                              >
                                🔍
                              </Button>
                            ) : null}
                          </div>
                        </td>
                      </tr>
                    )
                  })}
                </tbody>
              </table>
            </div>
          )}
        </Card>
      ) : null}

      {/* TAB 4: URL INSPECTION */}
      {tab === 'inspect' ? (
        <Card title={t('gsc.inspect.title')} subtitle={t('gsc.inspect.subtitle')}>
          {!selectedProperty ? (
            <EmptyState>{t('gsc.props.empty')}</EmptyState>
          ) : (
            <div className="cot" style={{ gap: 14 }}>
              <FormField label={t('gsc.inspect.urlLabel')}>
                <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
                  <div style={{ flex: '1 1 360px' }}>
                    <TextInput
                      value={inspectUrlInput}
                      onChange={setInspectUrlInput}
                      placeholder={t('gsc.inspect.urlPlaceholder')}
                      disabled={inspecting || !canOperate}
                    />
                  </div>
                  <Button
                    small
                    loading={inspecting}
                    disabled={!canOperate || !inspectUrlInput.trim() || !statusData?.connection.connected}
                    onClick={() => void runInspectUrl()}
                  >
                    {t('gsc.inspect.submit')}
                  </Button>
                </div>
              </FormField>

              {inspectError ? <Alert tone="error">{inspectError}</Alert> : null}

              {inspectionResult ? (
                <div
                  className="cot"
                  style={{
                    gap: 10,
                    padding: 14,
                    borderRadius: 8,
                    border: '1px solid var(--mau-vien)',
                    background: 'var(--mau-nen-phu)',
                  }}
                >
                  <div className="hang" style={{ justifyContent: 'space-between', flexWrap: 'wrap', gap: 8 }}>
                    <code style={{ fontFamily: 'var(--font-mono)', fontSize: 13 }}>
                      {inspectionResult.inspectedUrl}
                    </code>
                    <Badge
                      tone={
                        inspectionResult.verdict === 'PASS'
                          ? 'success'
                          : inspectionResult.verdict === 'FAIL'
                            ? 'error'
                            : 'warning'
                      }
                    >
                      {inspectionResult.verdict}
                    </Badge>
                  </div>

                  <div className="luoi luoi--3" style={{ fontSize: 13 }}>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.coverage')}</div>
                      <strong>{inspectionResult.coverageState ?? '—'}</strong>
                    </div>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.indexing')}</div>
                      <strong>{inspectionResult.indexingState ?? '—'}</strong>
                    </div>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.robots')}</div>
                      <strong>{inspectionResult.robotsTxtState ?? '—'}</strong>
                    </div>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.fetch')}</div>
                      <strong>{inspectionResult.pageFetchState ?? '—'}</strong>
                    </div>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.googleCanonical')}</div>
                      <code style={{ fontSize: 12 }}>{inspectionResult.googleCanonical ?? '—'}</code>
                    </div>
                    <div>
                      <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>{t('gsc.inspect.lastCrawl')}</div>
                      <strong>
                        {inspectionResult.lastCrawlTime
                          ? formatDateTime(inspectionResult.lastCrawlTime)
                          : '—'}
                      </strong>
                    </div>
                  </div>

                  {inspectionResult.inspectionResultLink ? (
                    <div>
                      <a
                        href={inspectionResult.inspectionResultLink}
                        target="_blank"
                        rel="noopener noreferrer"
                        style={{ fontSize: 13, color: 'var(--mau-chinh)' }}
                      >
                        {t('gsc.inspect.openGsc')}
                      </a>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          )}
        </Card>
      ) : null}

      {/* TAB 5: CONNECTION & MULTI-PROJECT PROPERTIES */}
      {tab === 'setup' && statusData ? (
        <div className="cot" style={{ gap: 16 }}>
          <Card title={t('gsc.setup.title')} subtitle={t('gsc.setup.subtitle')}>
            <div className="cot" style={{ gap: 14 }}>
              {!canManage ? <Alert tone="info">{t('gsc.setup.readOnlyNotice')}</Alert> : null}

              {statusData.connection.connected ? (
                <div
                  className="hang"
                  style={{
                    justifyContent: 'space-between',
                    alignItems: 'center',
                    padding: 12,
                    borderRadius: 8,
                    border: '1px solid var(--mau-vien)',
                    background: 'var(--mau-nen-phu)',
                    flexWrap: 'wrap',
                    gap: 8,
                  }}
                >
                  <div className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                    <Badge tone="success">
                      {t('gsc.setup.connectedBadge', { mode: statusData.connection.authMode })}
                    </Badge>
                    <strong>{statusData.connection.accountLabel ?? 'Google Search Console'}</strong>
                  </div>
                  {canManage ? (
                    <Button
                      small
                      variant="danger"
                      onClick={() => setConfirmDisconnectOpen(true)}
                    >
                      {t('gsc.setup.disconnect')}
                    </Button>
                  ) : null}
                </div>
              ) : null}

              {canManage ? (
                <div className="luoi luoi--2">
                  {/* Option 1: Service Account JSON */}
                  <div
                    className="cot"
                    style={{
                      gap: 10,
                      padding: 14,
                      borderRadius: 8,
                      border: '1px solid var(--mau-vien)',
                      background: 'var(--mau-nen-phu)',
                    }}
                  >
                    <strong>{t('gsc.setup.saTitle')}</strong>
                    <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {t('gsc.setup.saHint')}
                    </p>
                    <input
                      ref={saFileRef}
                      type="file"
                      accept=".json,application/json"
                      style={{ display: 'none' }}
                      onChange={onSaFileUpload}
                    />
                    <div className="hang" style={{ gap: 8 }}>
                      <Button
                        small
                        variant="secondary"
                        disabled={savingSa}
                        onClick={() => saFileRef.current?.click()}
                      >
                        📁 {t('gsc.setup.saUpload')}
                      </Button>
                    </div>
                    <TextAreaInput
                      value={saJson}
                      onChange={setSaJson}
                      rows={6}
                      placeholder={t('gsc.setup.saPlaceholder')}
                      disabled={savingSa}
                    />
                    <div className="hang">
                      <Button
                        small
                        loading={savingSa}
                        disabled={!saJson.trim()}
                        onClick={() => void handleSaveServiceAccount()}
                      >
                        {t('gsc.setup.saSubmit')}
                      </Button>
                    </div>
                  </div>

                  {/* Option 2: Google OAuth 2.0 */}
                  <div
                    className="cot"
                    style={{
                      gap: 10,
                      padding: 14,
                      borderRadius: 8,
                      border: '1px solid var(--mau-vien)',
                      background: 'var(--mau-nen-phu)',
                    }}
                  >
                    <strong>{t('gsc.setup.oauthTitle')}</strong>
                    <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {t('gsc.setup.oauthHint')}
                    </p>
                    {!statusData.oauthConfigured ? (
                      <Alert tone="info">{t('gsc.setup.oauthNeedApp')}</Alert>
                    ) : null}
                    <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
                      <Button
                        small
                        disabled={!statusData.oauthConfigured}
                        onClick={() => {
                          window.location.assign(
                            `${api.oauthStartUrl(companyId, 'google')}&kind=google-search-console&returnTo=search-console`,
                          )
                        }}
                      >
                        {t('gsc.setup.oauthConnect')}
                      </Button>
                      <Button
                        small
                        variant="secondary"
                        onClick={() => {
                          window.location.hash = '#/cai-dat?tab=integrations'
                        }}
                      >
                        {t('gsc.setup.openSettings')}
                      </Button>
                    </div>
                  </div>
                </div>
              ) : null}
            </div>
          </Card>

          {/* Bound Properties + Discovery */}
          <Card
            title={t('gsc.props.title', { count: formatNumber(statusData.properties.length) })}
            subtitle={t('gsc.props.subtitle')}
            action={
              canManage && statusData.connection.connected ? (
                <Button small loading={discovering} onClick={() => void handleDiscover()}>
                  🔍 {discovering ? t('gsc.props.discovering') : t('gsc.props.discover')}
                </Button>
              ) : null
            }
          >
            <div className="cot" style={{ gap: 14 }}>
              {discoveredSites.length > 0 ? (
                <div
                  className="cot"
                  style={{
                    gap: 8,
                    padding: 12,
                    borderRadius: 8,
                    border: '1px solid var(--mau-vien)',
                    background: 'var(--mau-nen-phu)',
                  }}
                >
                  <strong style={{ fontSize: 13 }}>
                    {t('gsc.props.discoveredTitle', { count: formatNumber(discoveredSites.length) })}
                  </strong>
                  {discoveredSites.map((site) => (
                    <div
                      key={site.siteUrl}
                      className="hang"
                      style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}
                    >
                      <div className="hang" style={{ gap: 8, alignItems: 'center' }}>
                        <code style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>{site.siteUrl}</code>
                        <Badge tone="muted">{site.permissionLevel}</Badge>
                      </div>
                      {site.alreadyAdded ? (
                        <Badge tone="success">{t('gsc.props.addedBadge')}</Badge>
                      ) : (
                        <Button
                          small
                          loading={addingSite === site.siteUrl}
                          onClick={() =>
                            void handleAddProperty(site.siteUrl, site.host ?? site.siteUrl, site.permissionLevel)
                          }
                        >
                          {t('gsc.props.addButton')}
                        </Button>
                      )}
                    </div>
                  ))}
                </div>
              ) : null}

              {canManage ? (
                <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'flex-end' }}>
                  <div style={{ flex: '1 1 280px' }}>
                    <FormField label={t('gsc.props.manualTitle')}>
                      <TextInput
                        value={manualSiteUrl}
                        onChange={setManualSiteUrl}
                        placeholder={t('gsc.props.siteUrlPlaceholder')}
                      />
                    </FormField>
                  </div>
                  <div style={{ flex: '1 1 200px' }}>
                    <FormField label={t('common.name')}>
                      <TextInput
                        value={manualLabel}
                        onChange={setManualLabel}
                        placeholder={t('gsc.props.labelPlaceholder')}
                      />
                    </FormField>
                  </div>
                  <Button
                    small
                    variant="secondary"
                    loading={addingSite !== null && addingSite === manualSiteUrl.trim()}
                    disabled={!manualSiteUrl.trim()}
                    onClick={() => void handleAddProperty(manualSiteUrl, manualLabel)}
                  >
                    {t('gsc.props.addButton')}
                  </Button>
                </div>
              ) : null}

              {statusData.properties.length === 0 ? (
                <EmptyState>{t('gsc.props.empty')}</EmptyState>
              ) : (
                <div className="settings-table" role="region" aria-label={t('gsc.props.title', { count: statusData.properties.length })} tabIndex={0}>
                  <table className="bang">
                    <thead>
                      <tr>
                        <th>{t('common.name')}</th>
                        <th>Property URL</th>
                        <th>{t('gsc.props.wpLink')}</th>
                        <th>{t('gsc.props.planLink')}</th>
                        <th>{t('common.updatedAt')}</th>
                        {canManage ? <th /> : null}
                      </tr>
                    </thead>
                    <tbody>
                      {statusData.properties.map((prop) => (
                        <tr key={prop.id}>
                          <td>
                            <strong>{prop.label}</strong>
                            {prop.isDefault ? (
                              <div>
                                <Badge tone="primary">{t('gsc.props.defaultBadge')}</Badge>
                              </div>
                            ) : null}
                          </td>
                          <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>{prop.siteUrl}</td>
                          <td>
                            {canManage ? (
                              <SelectInput
                                ariaLabel={t('gsc.props.wpLink')}
                                value={prop.wordpressSiteId ?? ''}
                                onChange={(val) =>
                                  void handleUpdateProperty(prop.id, { wordpressSiteId: val || null })
                                }
                                options={[
                                  { value: '', label: t('gsc.props.noLink') },
                                  ...statusData.wordpressSites.map((ws) => ({
                                    value: ws.id,
                                    label: `${ws.name} (${ws.environment})`,
                                  })),
                                ]}
                              />
                            ) : (
                              statusData.wordpressSites.find((w) => w.id === prop.wordpressSiteId)?.name ?? '—'
                            )}
                          </td>
                          <td>
                            {canManage ? (
                              <SelectInput
                                ariaLabel={t('gsc.props.planLink')}
                                value={prop.contentWebsite ?? ''}
                                onChange={(val) =>
                                  void handleUpdateProperty(prop.id, { contentWebsite: val || null })
                                }
                                options={[
                                  { value: '', label: t('gsc.props.noLink') },
                                  ...statusData.contentWebsites.map((cw) => ({
                                    value: cw,
                                    label: cw,
                                  })),
                                ]}
                              />
                            ) : (
                              prop.contentWebsite ?? '—'
                            )}
                          </td>
                          <td style={{ fontSize: 12 }}>
                            {prop.lastSyncedAt ? formatDateTime(prop.lastSyncedAt) : '—'}
                          </td>
                          {canManage ? (
                            <td>
                              <div className="hang" style={{ gap: 6 }}>
                                {!prop.isDefault ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => void handleUpdateProperty(prop.id, { isDefault: true })}
                                  >
                                    {t('gsc.props.setDefault')}
                                  </Button>
                                ) : null}
                                <Button
                                  small
                                  variant="danger"
                                  onClick={() => setPropertyToDelete(prop)}
                                >
                                  {t('common.delete')}
                                </Button>
                              </div>
                            </td>
                          ) : null}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </div>
          </Card>
        </div>
      ) : null}

      <ConfirmDialog
        open={confirmDisconnectOpen}
        title={t('gsc.setup.disconnect')}
        description={t('gsc.setup.disconnectConfirm')}
        confirmLabel={t('gsc.setup.disconnect')}
        busy={mutatingSetup}
        onConfirm={() => void confirmDisconnect()}
        onCancel={() => {
          if (!mutatingSetup) setConfirmDisconnectOpen(false)
        }}
      />

      <ConfirmDialog
        open={propertyToDelete !== null}
        title={t('gsc.props.removeTitle')}
        description={
          propertyToDelete ? t('gsc.props.removeConfirm', { name: propertyToDelete.label }) : ''
        }
        confirmLabel={t('common.delete')}
        busy={mutatingSetup}
        onConfirm={() => void confirmDeleteProperty()}
        onCancel={() => {
          if (!mutatingSetup) setPropertyToDelete(null)
        }}
      />
    </PageContainer>
  )
}
