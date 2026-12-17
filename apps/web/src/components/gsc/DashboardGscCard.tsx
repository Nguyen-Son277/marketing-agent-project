/**
 * Google Search Console performance & trend card rendered on the Dashboard.
 *
 * Reuses {@link GscTrendChart} with compact KPI summary boxes, property and
 * date-range selectors, and an optional quick-sync action while isolating
 * loaded data per `companyId`.
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import {
  GSC_RANGE_DAYS,
  type GscAnalyticsPayload,
  type GscRangeDays,
  type GscStatusResponse,
} from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api, ApiError } from '../../lib/api.ts'
import { useI18n } from '../../lib/i18n.tsx'
import { navigateTo } from '../../lib/router.ts'
import { useSession } from '../../lib/session.tsx'
import type { RouteId } from '../../Shell.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  LoadingSpinner,
  SelectInput,
  type BadgeTone,
} from '../ui.tsx'
import { GscTrendChart } from './GscTrendChart.tsx'

/** Renders a period-over-period delta badge with positive/negative coloring. */
function GscDeltaBadge({
  value,
  suffix,
  positiveIsGood = true,
  decimals = 1,
}: {
  value: number | null
  suffix: string
  positiveIsGood?: boolean
  decimals?: number
}): ReactNode {
  if (value === null || !Number.isFinite(value)) return null
  const isGood = positiveIsGood ? value >= 0 : value <= 0
  const tone: BadgeTone = Math.abs(value) < 0.05 ? 'muted' : isGood ? 'success' : 'error'
  const sign = value > 0 ? '+' : ''
  return <Badge tone={tone}>{`${sign}${value.toFixed(decimals)}${suffix}`}</Badge>
}

interface ScopedStatus {
  companyId: string
  data: GscStatusResponse
}

interface ScopedAnalytics {
  companyId: string
  propertyId: string
  rangeDays: GscRangeDays
  data: GscAnalyticsPayload | null
}

/**
 * Self-contained Search Console widget for {@link DashboardScreen}.
 *
 * Fetches company GSC status and cached analytics independently so the main
 * dashboard metrics remain fast and resilient even if GSC is not configured.
 */
export function DashboardGscCard({
  companyId,
  reloadTick,
  onNavigate,
}: {
  companyId: string
  reloadTick: number
  onNavigate: (route: RouteId) => void
}): ReactNode {
  const { t, formatNumber, formatDateTime } = useI18n()
  const { company } = useSession()
  const canOperate =
    company?.role === 'owner' || company?.role === 'admin' || company?.role === 'member'

  const [statusState, setStatusState] = useState<ScopedStatus | null>(null)
  const [loadingStatus, setLoadingStatus] = useState(true)
  const [statusError, setStatusError] = useState<string | null>(null)
  const [localReload, setLocalReload] = useState(0)

  const [propertyId, setPropertyId] = useState('')
  const [rangeDays, setRangeDays] = useState<GscRangeDays>(28)

  const [analyticsState, setAnalyticsState] = useState<ScopedAnalytics | null>(null)
  const [loadingAnalytics, setLoadingAnalytics] = useState(false)
  const [syncing, setSyncing] = useState(false)
  const [syncError, setSyncError] = useState<string | null>(null)

  // Never show a previous company's GSC status or analytics after switching companies.
  const statusData = statusState?.companyId === companyId ? statusState.data : null

  useEffect(() => {
    let cancelled = false
    setLoadingStatus(true)
    setStatusError(null)
    setSyncError(null)
    api
      .gscStatus(companyId)
      .then((res) => {
        if (cancelled) return
        setStatusState({ companyId, data: res })
        if (res.properties.length > 0) {
          setPropertyId((current) => {
            if (res.properties.some((p) => p.id === current)) return current
            const defaultProp = res.properties.find((p) => p.isDefault) ?? res.properties[0]!
            return defaultProp.id
          })
        } else {
          setPropertyId('')
        }
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setStatusError(cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'))
      })
      .finally(() => {
        if (!cancelled) setLoadingStatus(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, localReload, t])

  const selectedProperty = useMemo(() => {
    if (!statusData || statusData.properties.length === 0) return null
    return (
      statusData.properties.find((p) => p.id === propertyId) ??
      statusData.properties.find((p) => p.isDefault) ??
      statusData.properties[0] ??
      null
    )
  }, [statusData, propertyId])

  const activePropertyId = selectedProperty?.id ?? ''

  useEffect(() => {
    if (!activePropertyId) {
      setLoadingAnalytics(false)
      return
    }
    let cancelled = false
    setLoadingAnalytics(true)
    setSyncError(null)
    api
      .gscAnalytics(companyId, activePropertyId, rangeDays)
      .then((res) => {
        if (cancelled) return
        setAnalyticsState({
          companyId,
          propertyId: activePropertyId,
          rangeDays,
          data: res.snapshot,
        })
      })
      .catch(() => {
        if (cancelled) return
        setAnalyticsState({
          companyId,
          propertyId: activePropertyId,
          rangeDays,
          data: null,
        })
      })
      .finally(() => {
        if (!cancelled) setLoadingAnalytics(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, activePropertyId, rangeDays, reloadTick, localReload])

  const snapshot =
    analyticsState &&
    analyticsState.companyId === companyId &&
    analyticsState.propertyId === activePropertyId &&
    analyticsState.rangeDays === rangeDays
      ? analyticsState.data
      : null

  const retryLoad = useCallback(() => setLocalReload((tick) => tick + 1), [])

  async function handleSync(): Promise<void> {
    if (!selectedProperty) return
    setSyncing(true)
    setSyncError(null)
    try {
      const res = await api.gscSync(companyId, selectedProperty.id, rangeDays)
      setAnalyticsState({
        companyId,
        propertyId: selectedProperty.id,
        rangeDays,
        data: res.snapshot,
      })
    } catch (cause) {
      setSyncError(cause instanceof Error ? cause.message : t('common.cannotConnectServer'))
    } finally {
      setSyncing(false)
    }
  }

  function openSearchConsole(): void {
    if (selectedProperty) {
      navigateTo(`/search-console?property=${encodeURIComponent(selectedProperty.id)}`)
    } else {
      onNavigate('search-console')
    }
  }

  const cardSubtitle = snapshot
    ? `${t('gsc.toolbar.periodWindow', {
        start: snapshot.startDate,
        end: snapshot.endDate,
        prevStart: snapshot.prevStartDate,
        prevEnd: snapshot.prevEndDate,
      })} · ${t('gsc.toolbar.syncedAt', { time: formatDateTime(snapshot.syncedAt) })}`
    : t('dashboard.gsc.subtitle')

  return (
    <Card
      title={t('dashboard.gsc.title')}
      subtitle={cardSubtitle}
      action={
        <Button variant="secondary" small onClick={openSearchConsole}>
          {t('gsc.crossLink.open')}
        </Button>
      }
    >
      {loadingStatus && !statusData ? (
        <LoadingSpinner label={t('common.loadingData')} />
      ) : statusError && !statusData ? (
        <div className="dashboard__gsc-empty">
          <Alert tone="error">{statusError}</Alert>
          <Button variant="secondary" small onClick={retryLoad}>
            {t('common.retry')}
          </Button>
        </div>
      ) : !statusData || statusData.properties.length === 0 ? (
        <div className="dashboard__gsc-empty">
          <p style={{ margin: 0, fontSize: 13, color: 'var(--mau-chu-mo)', flex: '1 1 240px' }}>
            {t('dashboard.gsc.notConnected')}
          </p>
          <Button small onClick={() => navigateTo('/search-console?tab=setup')}>
            {t('dashboard.gsc.connectCta')}
          </Button>
        </div>
      ) : (
        <div className="cot" style={{ gap: 12 }}>
          <div className="dashboard__gsc-toolbar">
            <div className="dashboard__gsc-controls">
              {statusData.properties.length > 1 ? (
                <div className="dashboard__gsc-property-select">
                  <SelectInput
                    ariaLabel={t('gsc.toolbar.propertyLabel')}
                    value={activePropertyId}
                    onChange={setPropertyId}
                    options={statusData.properties.map((p) => ({
                      value: p.id,
                      label: `${p.label} (${p.siteUrl})${p.isDefault ? ' ★' : ''}`,
                    }))}
                  />
                </div>
              ) : selectedProperty ? (
                <span className="dashboard__gsc-property-pill">
                  <strong>{selectedProperty.label}</strong>
                  <span style={{ color: 'var(--mau-chu-mo)' }}>{selectedProperty.siteUrl}</span>
                </span>
              ) : null}

              <div className="hang" style={{ gap: 4 }}>
                {GSC_RANGE_DAYS.map((days) => (
                  <Button
                    key={days}
                    small
                    variant={rangeDays === days ? 'primary' : 'secondary'}
                    onClick={() => setRangeDays(days)}
                  >
                    {t(`gsc.range.${days}` as MessageKey)}
                  </Button>
                ))}
              </div>
            </div>

            {canOperate && statusData.connection.connected ? (
              <Button
                small
                variant="secondary"
                loading={syncing}
                onClick={() => void handleSync()}
              >
                ↻ {syncing ? t('gsc.toolbar.syncing') : t('gsc.toolbar.sync')}
              </Button>
            ) : null}
          </div>

          {syncError ? <Alert tone="error">{syncError}</Alert> : null}

          {loadingAnalytics && !snapshot ? (
            <LoadingSpinner label={t('common.loadingData')} />
          ) : snapshot ? (
            <>
              <div className="dashboard__gsc-kpis">
                <div className="dashboard__gsc-kpi">
                  <div className="dashboard__gsc-kpi-label">{t('gsc.kpi.clicks')}</div>
                  <div className="dashboard__gsc-kpi-row">
                    <strong className="so dashboard__gsc-kpi-value">
                      {formatNumber(Math.round(snapshot.summary.clicks))}
                    </strong>
                    <GscDeltaBadge value={snapshot.summary.clicksDeltaPct} suffix="%" />
                  </div>
                  <div className="dashboard__gsc-kpi-prev">
                    {snapshot.summary.prevClicks > 0
                      ? t('gsc.kpi.prev', { value: formatNumber(Math.round(snapshot.summary.prevClicks)) })
                      : t('gsc.kpi.noPrev')}
                  </div>
                </div>

                <div className="dashboard__gsc-kpi">
                  <div className="dashboard__gsc-kpi-label">{t('gsc.kpi.impressions')}</div>
                  <div className="dashboard__gsc-kpi-row">
                    <strong className="so dashboard__gsc-kpi-value">
                      {formatNumber(Math.round(snapshot.summary.impressions))}
                    </strong>
                    <GscDeltaBadge value={snapshot.summary.impressionsDeltaPct} suffix="%" />
                  </div>
                  <div className="dashboard__gsc-kpi-prev">
                    {snapshot.summary.prevImpressions > 0
                      ? t('gsc.kpi.prev', { value: formatNumber(Math.round(snapshot.summary.prevImpressions)) })
                      : t('gsc.kpi.noPrev')}
                  </div>
                </div>

                <div className="dashboard__gsc-kpi">
                  <div className="dashboard__gsc-kpi-label">{t('gsc.kpi.ctr')}</div>
                  <div className="dashboard__gsc-kpi-row">
                    <strong className="so dashboard__gsc-kpi-value">
                      {(snapshot.summary.ctr * 100).toFixed(2)}%
                    </strong>
                    <GscDeltaBadge value={snapshot.summary.ctrDeltaPp} suffix=" pp" decimals={2} />
                  </div>
                  <div className="dashboard__gsc-kpi-prev">
                    {snapshot.summary.prevImpressions > 0
                      ? t('gsc.kpi.prev', { value: `${(snapshot.summary.prevCtr * 100).toFixed(2)}%` })
                      : t('gsc.kpi.noPrev')}
                  </div>
                </div>

                <div className="dashboard__gsc-kpi">
                  <div className="dashboard__gsc-kpi-label">{t('gsc.kpi.position')}</div>
                  <div className="dashboard__gsc-kpi-row">
                    <strong className="so dashboard__gsc-kpi-value">
                      #{snapshot.summary.position.toFixed(1)}
                    </strong>
                    <GscDeltaBadge value={snapshot.summary.positionDelta} suffix="" positiveIsGood />
                  </div>
                  <div className="dashboard__gsc-kpi-prev">
                    {snapshot.summary.prevPosition > 0
                      ? t('gsc.kpi.prev', { value: `#${snapshot.summary.prevPosition.toFixed(1)}` })
                      : t('gsc.kpi.noPrev')}
                  </div>
                </div>
              </div>

              <GscTrendChart daily={snapshot.daily} />
            </>
          ) : (
            <div className="dashboard__gsc-empty">
              <p style={{ margin: 0, fontSize: 13, color: 'var(--mau-chu-mo)', flex: '1 1 240px' }}>
                {statusData.connection.connected
                  ? t('gsc.toolbar.notSyncedYet')
                  : t('dashboard.gsc.notSyncedDisconnected')}
              </p>
              {statusData.connection.connected && canOperate ? (
                <Button small loading={syncing} onClick={() => void handleSync()}>
                  ↻ {syncing ? t('gsc.toolbar.syncing') : t('gsc.toolbar.sync')}
                </Button>
              ) : (
                <Button small variant="secondary" onClick={openSearchConsole}>
                  {t('gsc.crossLink.open')}
                </Button>
              )}
            </div>
          )}
        </div>
      )}
    </Card>
  )
}
