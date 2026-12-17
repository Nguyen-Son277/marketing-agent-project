/**
 * Dashboard — default landing screen after sign-in.
 *
 * Gives operators an immediate operational summary: open vs completed tasks,
 * active agent readiness, daily spend against budget caps, and recent activity.
 */
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { DashboardActionItem, DashboardResponse, TaskStatus } from '@marketing-agent/shared'
import { TASK_STATUSES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import type { RouteId } from '../Shell.tsx'
import { DashboardGscCard } from '../components/gsc/DashboardGscCard.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadingSpinner,
  PageContainer,
  PageHeader,
} from '../components/ui.tsx'

/** Task statuses counted as actively open and requiring follow-up. */
const OPEN_TASK_STATUSES: readonly TaskStatus[] = ['draft', 'assigned', 'in_progress', 'blocked', 'review']

const ACTION_KIND_LABEL_KEY: Readonly<Record<DashboardActionItem['kind'], MessageKey>> = {
  task_review: 'dashboard.actionInbox.kind.task_review',
  task_blocked: 'dashboard.actionInbox.kind.task_blocked',
  wordpress_approval: 'dashboard.actionInbox.kind.wordpress_approval',
  browser_human: 'dashboard.actionInbox.kind.browser_human',
  kb_failed: 'dashboard.actionInbox.kind.kb_failed',
  budget_alert: 'dashboard.actionInbox.kind.budget_alert',
  customer_email: 'dashboard.actionInbox.kind.customer_email',
}

/** Displays a load error banner, appending a setup hint when configuration is incomplete. */
function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('dashboard.finishSetup')}` : null}
    </Alert>
  )
}

/** Pure-CSS accessible progress bar for daily spend tracking. */
function ProgressBar({ percent, label }: { percent: number; label: string }): ReactNode {
  const clamped = Math.max(0, Math.min(100, percent))
  const nearCap = clamped >= 80
  return (
    <div
      style={{ height: 8, borderRadius: 999, background: 'var(--mau-vien)', overflow: 'hidden' }}
      role="progressbar"
      aria-label={label}
      aria-valuenow={Math.round(clamped)}
      aria-valuemin={0}
      aria-valuemax={100}
    >
      <div
        style={{
          height: '100%',
          width: `${clamped}%`,
          borderRadius: 999,
          background: nearCap ? 'var(--mau-loi)' : 'var(--mau-chinh)',
          transition: 'width 0.2s ease',
        }}
      />
    </div>
  )
}

/** Operational overview dashboard for the active company workspace. */
export function DashboardScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate: (route: RouteId) => void
}): ReactNode {
  const { systemProblem } = useSession()
  const { t, formatNumber, formatDateTime, formatCurrencyUsd } = useI18n()
  const [snapshot, setSnapshot] = useState<DashboardResponse | null>(null)
  // Never display a previous company's metrics even on the first render after switching.
  const data = snapshot?.company.id === companyId ? snapshot : null
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .dashboard(companyId)
      .then((result) => {
        if (!cancelled) setSnapshot(result)
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(cause instanceof ApiError ? cause : new ApiError(0, 'network', t('common.cannotConnectServer')))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  if (loading && !data) {
    return (
      <PageContainer wide>
        <PageHeader>{t('dashboard.title')}</PageHeader>
        <LoadingSpinner label={t('common.loadingData')} />
      </PageContainer>
    )
  }

  if (error && !data) {
    return (
      <PageContainer wide>
        <PageHeader>{t('dashboard.title')}</PageHeader>
        <ScreenErrorAlert error={error} />
        <div style={{ marginTop: 12 }}>
          <Button variant="secondary" onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </PageContainer>
    )
  }

  if (!data) {
    return (
      <PageContainer wide>
        <PageHeader>{t('dashboard.title')}</PageHeader>
        <LoadingSpinner label={t('common.loadingData')} />
      </PageContainer>
    )
  }

  const { counts, cost, setupReadiness } = data
  const actionItems = data.actionItems ?? []
  const openTaskCount = OPEN_TASK_STATUSES.reduce((sum, status) => sum + counts.tasks[status], 0)
  const totalTasks = TASK_STATUSES.reduce((sum, status) => sum + counts.tasks[status], 0)
  const costRatioPercent = cost.limitPerDay > 0 ? (cost.today / cost.limitPerDay) * 100 : 0
  const remainingBudget = cost.limitPerDay - cost.today

  const requiredSetupDone = setupReadiness
    ? [setupReadiness.hasProvider, setupReadiness.hasModel, setupReadiness.leaderHasModel].filter(Boolean).length
    : counts.agentsEnabled > 0
      ? 3
      : 0
  const isWorkspaceReady = !systemProblem && (setupReadiness ? setupReadiness.ready : counts.agentsEnabled > 0)
  const showSetupChecklist = setupReadiness !== undefined && !setupReadiness.ready

  const goToSettingsTab = (tab: 'providers' | 'models' | 'limits') => {
    navigateTo(`/cai-dat?tab=${tab}`)
  }

  const openActionLink = (link: string) => {
    if (link.startsWith('/') || link.startsWith('#/')) {
      navigateTo(link)
    }
  }

  const formatActionTitle = (item: DashboardActionItem): string => {
    if (item.kind === 'kb_failed') {
      return t('dashboard.actionInbox.kbFailedTitle', { n: formatNumber(item.count ?? (Number(item.title) || 1)) })
    }
    if (item.kind === 'budget_alert') {
      return t('dashboard.actionInbox.budgetTitle', { percent: formatNumber(item.count ?? 80) })
    }
    return item.title
  }

  return (
    <PageContainer wide>
      <div className="dashboard">
        <header className="dashboard__header">
          <div>
            <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap', marginBottom: 4 }}>
              <PageHeader description={t('dashboard.subtitle', { company: data.company.name })}>
                {t('dashboard.title')}
              </PageHeader>
              <span className={isWorkspaceReady ? 'dashboard__status-pill' : 'dashboard__status-pill dashboard__status-pill--warning'}>
                <span className="dashboard__pulse-dot" aria-hidden="true" />
                <span>
                  {systemProblem
                    ? systemProblem
                    : isWorkspaceReady
                      ? t('dashboard.agentsReady')
                      : t('dashboard.setupRequired', { done: requiredSetupDone, total: 3 })}
                </span>
              </span>
            </div>
          </div>
          <Button variant="secondary" onClick={reload} loading={loading}>
            <svg
              className={loading ? 'dashboard__spin' : ''}
              width="15"
              height="15"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              strokeWidth="2"
              strokeLinecap="round"
              strokeLinejoin="round"
              style={{ marginRight: 6, verticalAlign: 'middle' }}
              aria-hidden="true"
            >
              <path d="M21.5 2v6h-6M2.5 22v-6h6M2 11.5a10 10 0 0 1 18.8-4.3M22 12.5a10 10 0 0 1-18.8 4.2" />
            </svg>
            {t('common.refresh')}
          </Button>
        </header>

        {error ? <ScreenErrorAlert error={error} /> : null}

        {systemProblem ? (
          <div style={{ marginBottom: 16 }}>
            <Alert tone="warning">
              <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                <span>
                  <strong>{t('dashboard.systemNotReadyTitle')}</strong> {systemProblem}.{' '}
                  {t('dashboard.finishSetup')}
                </span>
                <Button variant="secondary" small onClick={() => goToSettingsTab('providers')}>
                  {t('dashboard.openSettings')}
                </Button>
              </div>
            </Alert>
          </div>
        ) : null}

        {showSetupChecklist && setupReadiness ? (
          <Card
            title={t('dashboard.setupCardTitle')}
            subtitle={t('dashboard.setupCardSubtitle')}
            action={
              <Badge tone="warning">
                {t('dashboard.setupRequired', { done: requiredSetupDone, total: 3 })}
              </Badge>
            }
          >
            <div className="dashboard__setup-list">
              <div className={setupReadiness.hasProvider ? 'dashboard__setup-item dashboard__setup-item--done' : 'dashboard__setup-item'}>
                <div className="dashboard__setup-info">
                  <span className="dashboard__setup-title">{t('dashboard.setupStepProvider')}</span>
                  <span className="dashboard__setup-hint">{t('dashboard.setupStepProviderHint')}</span>
                </div>
                <div className="hang">
                  <Badge tone={setupReadiness.hasProvider ? 'success' : 'warning'}>
                    {setupReadiness.hasProvider ? t('dashboard.setupDoneBadge') : t('dashboard.setupPendingBadge')}
                  </Badge>
                  {!setupReadiness.hasProvider ? (
                    <Button small onClick={() => goToSettingsTab('providers')}>
                      {t('dashboard.setupActionGo')}
                    </Button>
                  ) : null}
                </div>
              </div>

              <div className={setupReadiness.hasModel ? 'dashboard__setup-item dashboard__setup-item--done' : 'dashboard__setup-item'}>
                <div className="dashboard__setup-info">
                  <span className="dashboard__setup-title">{t('dashboard.setupStepModels')}</span>
                  <span className="dashboard__setup-hint">{t('dashboard.setupStepModelsHint')}</span>
                </div>
                <div className="hang">
                  <Badge tone={setupReadiness.hasModel ? 'success' : 'warning'}>
                    {setupReadiness.hasModel ? t('dashboard.setupDoneBadge') : t('dashboard.setupPendingBadge')}
                  </Badge>
                  {!setupReadiness.hasModel ? (
                    <Button small variant={setupReadiness.hasProvider ? 'primary' : 'secondary'} onClick={() => goToSettingsTab('models')}>
                      {t('dashboard.setupActionGo')}
                    </Button>
                  ) : null}
                </div>
              </div>

              <div className={setupReadiness.leaderHasModel ? 'dashboard__setup-item dashboard__setup-item--done' : 'dashboard__setup-item'}>
                <div className="dashboard__setup-info">
                  <span className="dashboard__setup-title">{t('dashboard.setupStepAssign')}</span>
                  <span className="dashboard__setup-hint">{t('dashboard.setupStepAssignHint')}</span>
                </div>
                <div className="hang">
                  <Badge tone={setupReadiness.leaderHasModel ? 'success' : 'warning'}>
                    {setupReadiness.leaderHasModel ? t('dashboard.setupDoneBadge') : t('dashboard.setupPendingBadge')}
                  </Badge>
                  {!setupReadiness.leaderHasModel ? (
                    <Button small variant={setupReadiness.hasModel ? 'primary' : 'secondary'} onClick={() => onNavigate('doi-agent')}>
                      {t('dashboard.setupActionGo')}
                    </Button>
                  ) : null}
                </div>
              </div>

              <div className={setupReadiness.hasKnowledgeDocs ? 'dashboard__setup-item dashboard__setup-item--done' : 'dashboard__setup-item'}>
                <div className="dashboard__setup-info">
                  <span className="dashboard__setup-title">{t('dashboard.setupStepKnowledge')}</span>
                  <span className="dashboard__setup-hint">{t('dashboard.setupStepKnowledgeHint')}</span>
                </div>
                <div className="hang">
                  <Badge tone={setupReadiness.hasKnowledgeDocs ? 'success' : 'muted'}>
                    {setupReadiness.hasKnowledgeDocs ? t('dashboard.setupDoneBadge') : t('dashboard.setupOptionalBadge')}
                  </Badge>
                  {!setupReadiness.hasKnowledgeDocs ? (
                    <Button small variant="secondary" onClick={() => onNavigate('kho-kien-thuc')}>
                      {t('dashboard.setupActionGo')}
                    </Button>
                  ) : null}
                </div>
              </div>
            </div>
          </Card>
        ) : null}

        <Card
          title={t('dashboard.actionInbox.title')}
          subtitle={t('dashboard.actionInbox.subtitle')}
          action={
            actionItems.length > 0 ? (
              <Badge tone="warning">
                {t('dashboard.actionInbox.countBadge', { n: formatNumber(actionItems.length) })}
              </Badge>
            ) : null
          }
        >
          {actionItems.length === 0 ? (
            <p style={{ margin: 0, color: 'var(--mau-chu-mo)', fontSize: 13 }}>
              {t('dashboard.actionInbox.empty')}
            </p>
          ) : (
            <div className="dashboard__inbox-list">
              {actionItems.map((item) => (
                <div
                  key={item.id}
                  className={`dashboard__inbox-item dashboard__inbox-item--${item.severity}`}
                >
                  <div className="dashboard__setup-info">
                    <div className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <Badge tone={item.severity === 'error' ? 'error' : item.severity === 'warning' ? 'warning' : 'primary'}>
                        {t(ACTION_KIND_LABEL_KEY[item.kind])}
                      </Badge>
                      <span className="dashboard__setup-title">{formatActionTitle(item)}</span>
                    </div>
                    <span className="dashboard__setup-hint">
                      {item.detail}
                      {item.at ? ` · ${formatDateTime(item.at)}` : ''}
                    </span>
                  </div>
                  <Button
                    small
                    variant={item.severity === 'error' ? 'primary' : 'secondary'}
                    onClick={() => openActionLink(item.link)}
                  >
                    {t('dashboard.actionInbox.actionGo')}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </Card>

        <div className="dashboard__stats">
          <div
            className="card dashboard__stat-card"
            role="button"
            tabIndex={0}
            title={t('dashboard.viewTasks')}
            onClick={() => onNavigate('cong-viec')}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                onNavigate('cong-viec')
              }
            }}
          >
            <div className="dashboard__stat-top">
              <span className="dashboard__stat-label">{t('dashboard.openTasks')}</span>
              <span className="dashboard__stat-icon" aria-hidden="true">📋</span>
            </div>
            <div className="so dashboard__stat-val" style={{ color: 'var(--mau-chinh-dam)' }}>
              {formatNumber(openTaskCount)}
            </div>
            <div className="dashboard__stat-hint">{t('dashboard.tasksHint')}</div>
          </div>

          <div
            className="card dashboard__stat-card"
            role="button"
            tabIndex={0}
            title={t('dashboard.viewTasks')}
            onClick={() => onNavigate('cong-viec')}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                onNavigate('cong-viec')
              }
            }}
          >
            <div className="dashboard__stat-top">
              <span className="dashboard__stat-label">{t('dashboard.doneTasks')}</span>
              <span className="dashboard__stat-icon dashboard__stat-icon--success" aria-hidden="true">✅</span>
            </div>
            <div className="so dashboard__stat-val" style={{ color: 'var(--mau-thanh-cong)' }}>
              {formatNumber(counts.tasks.done)}
            </div>
            <div className="dashboard__stat-hint">{t('dashboard.throughReview')}</div>
          </div>

          <div
            className="card dashboard__stat-card"
            role="button"
            tabIndex={0}
            title={t('dashboard.openChat')}
            onClick={() => onNavigate('trao-doi')}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                onNavigate('trao-doi')
              }
            }}
          >
            <div className="dashboard__stat-top">
              <span className="dashboard__stat-label">{t('dashboard.conversations')}</span>
              <span className="dashboard__stat-icon dashboard__stat-icon--purple" aria-hidden="true">💬</span>
            </div>
            <div className="so dashboard__stat-val" style={{ color: 'var(--mau-chinh-dam)' }}>
              {formatNumber(counts.conversations)}
            </div>
            <div className="dashboard__stat-hint">{t('dashboard.withLeader')}</div>
          </div>

          <div
            className="card dashboard__stat-card"
            role="button"
            tabIndex={0}
            title={t('nav.knowledge')}
            onClick={() => onNavigate('kho-kien-thuc')}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                onNavigate('kho-kien-thuc')
              }
            }}
          >
            <div className="dashboard__stat-top">
              <span className="dashboard__stat-label">{t('dashboard.documents')}</span>
              <span className="dashboard__stat-icon dashboard__stat-icon--amber" aria-hidden="true">📚</span>
            </div>
            <div className="so dashboard__stat-val" style={{ color: 'var(--mau-chinh-dam)' }}>
              {formatNumber(counts.documents)}
            </div>
            <div className="dashboard__stat-hint">{t('dashboard.inKnowledgeBase')}</div>
          </div>

          <div
            className="card dashboard__stat-card"
            role="button"
            tabIndex={0}
            title={t('nav.team')}
            onClick={() => onNavigate('doi-agent')}
            onKeyDown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                onNavigate('doi-agent')
              }
            }}
          >
            <div className="dashboard__stat-top">
              <span className="dashboard__stat-label">{t('dashboard.agentsEnabled')}</span>
              <span
                className={`dashboard__stat-icon ${
                  counts.agentsEnabled === 0
                    ? 'dashboard__stat-icon--danger'
                    : counts.agentsEnabled < counts.agentsTotal
                      ? 'dashboard__stat-icon--warning'
                      : 'dashboard__stat-icon--success'
                }`}
                aria-hidden="true"
              >
                🤖
              </span>
            </div>
            <div
              className="so dashboard__stat-val"
              style={{
                color:
                  counts.agentsEnabled === 0
                    ? 'var(--mau-loi)'
                    : counts.agentsEnabled < counts.agentsTotal
                      ? 'var(--mau-canh-bao)'
                      : 'var(--mau-thanh-cong)',
              }}
            >
              {`${formatNumber(counts.agentsEnabled)}/${formatNumber(counts.agentsTotal)}`}
            </div>
            <div className="dashboard__stat-hint">
              {counts.agentsEnabled === 0
                ? t('dashboard.noAgents')
                : setupReadiness && !setupReadiness.ready
                  ? t('dashboard.agentsNeedModels', {
                      ready: formatNumber(setupReadiness.agentsWithModelCount),
                      enabled: formatNumber(counts.agentsEnabled),
                    })
                  : t('dashboard.agentsReady')}
            </div>
          </div>
        </div>

        <DashboardGscCard
          companyId={companyId}
          reloadTick={reloadTick}
          onNavigate={onNavigate}
        />

        <div className="dashboard__overview">
          <Card
            title={t('dashboard.costToday')}
            subtitle={t('dashboard.costLimits', {
              limit: formatCurrencyUsd(cost.limitPerDay),
              last30: formatCurrencyUsd(cost.last30Days),
            })}
            action={
              <Button variant="secondary" small onClick={() => onNavigate('chi-phi')}>
                {t('dashboard.openCosts')} →
              </Button>
            }
          >
            <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 8, alignItems: 'baseline' }}>
              <span className="so" style={{ fontWeight: 800, fontSize: 26, color: 'var(--mau-chu)' }}>
                {formatCurrencyUsd(cost.today)}
              </span>
              <span
                className="badge"
                style={{
                  background:
                    costRatioPercent >= 90
                      ? 'var(--mau-loi-nen)'
                      : costRatioPercent >= 70
                        ? 'var(--mau-canh-bao-nen)'
                        : 'var(--mau-thanh-cong-nen)',
                  color:
                    costRatioPercent >= 90
                      ? 'var(--mau-loi)'
                      : costRatioPercent >= 70
                        ? 'var(--mau-canh-bao)'
                        : 'var(--mau-thanh-cong)',
                  fontSize: 12,
                  fontWeight: 600,
                }}
              >
                {cost.limitPerDay > 0
                  ? t('dashboard.costUsedPercent', { percent: Math.round(costRatioPercent) })
                  : t('dashboard.noDailyLimit')}
              </span>
            </div>
            <ProgressBar percent={costRatioPercent} label={t('dashboard.costToday')} />
            {cost.limitPerDay > 0 && remainingBudget <= 0 ? (
              <div style={{ marginTop: 10 }}>
                <Alert tone="error">
                  <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                    <span>{t('dashboard.costCapReached')}</span>
                    <Button variant="secondary" small onClick={() => goToSettingsTab('limits')}>
                      {t('dashboard.openSettings')}
                    </Button>
                  </div>
                </Alert>
              </div>
            ) : null}

            <div className="dashboard__cost-subgrid">
              <div className="dashboard__cost-box">
                <div className="dashboard__cost-box-label">{t('dashboard.dailyLimit')}</div>
                <div className="dashboard__cost-box-value">
                  {cost.limitPerDay > 0 ? formatCurrencyUsd(cost.limitPerDay) : '—'}
                </div>
              </div>
              <div className="dashboard__cost-box">
                <div className="dashboard__cost-box-label">
                  {remainingBudget >= 0 ? t('dashboard.remainingToday') : t('dashboard.overLimit')}
                </div>
                <div
                  className="dashboard__cost-box-value"
                  style={{
                    color: remainingBudget <= 0 && cost.limitPerDay > 0 ? 'var(--mau-loi)' : 'inherit',
                  }}
                >
                  {cost.limitPerDay > 0 ? formatCurrencyUsd(Math.max(0, remainingBudget)) : '—'}
                </div>
              </div>
              <div className="dashboard__cost-box">
                <div className="dashboard__cost-box-label">{t('dashboard.last30Days')}</div>
                <div className="dashboard__cost-box-value">{formatCurrencyUsd(cost.last30Days)}</div>
              </div>
            </div>
          </Card>

          <Card
            title={t('dashboard.tasksByStatus')}
            subtitle={t('dashboard.viewTasksHint')}
            action={
              <Button variant="secondary" small onClick={() => onNavigate('cong-viec')}>
                {t('dashboard.viewTasks')} →
              </Button>
            }
          >
            {totalTasks > 0 ? (
              <div className="dashboard__distribution-bar" title={t('dashboard.tasksByStatus')}>
                {TASK_STATUSES.map((status) => {
                  const count = counts.tasks[status]
                  if (count === 0) return null
                  const pct = (count / totalTasks) * 100
                  const color =
                    status === 'in_progress'
                      ? 'var(--mau-chinh)'
                      : status === 'done'
                        ? 'var(--mau-thanh-cong)'
                        : status === 'blocked' || status === 'review'
                          ? 'var(--mau-canh-bao)'
                          : status === 'failed'
                            ? 'var(--mau-loi)'
                            : 'var(--mau-chu-mo)'
                  return (
                    <div
                      key={status}
                      className="dashboard__distribution-segment"
                      style={{ width: `${pct}%`, background: color }}
                      title={`${t(`taskStatus.${status}`)}: ${formatNumber(count)} (${Math.round(pct)}%)`}
                    />
                  )
                })}
              </div>
            ) : null}

            <div className="dashboard__statuses">
              {TASK_STATUSES.map((status) => {
                const label = t(`taskStatus.${status}`)
                return (
                  <div
                    key={status}
                    className={`dashboard__status dashboard__status--${status}`}
                    role="button"
                    tabIndex={0}
                    title={t('dashboard.viewTasks')}
                    onClick={() => onNavigate('cong-viec')}
                    onKeyDown={(event) => {
                      if (event.key === 'Enter' || event.key === ' ') {
                        event.preventDefault()
                        onNavigate('cong-viec')
                      }
                    }}
                  >
                    <div className="dashboard__status-left">
                      <span className="dashboard__status-dot" aria-hidden="true" />
                      <span>{label}</span>
                    </div>
                    <strong className="so">{formatNumber(counts.tasks[status])}</strong>
                  </div>
                )
              })}
            </div>
          </Card>
        </div>

        <div className="dashboard__bottom">
          <Card title={t('dashboard.recentActivity')} subtitle={t('dashboard.recentHint')}>
            {data.recentActivity.length === 0 ? (
              <EmptyState>{t('dashboard.noActivity')}</EmptyState>
            ) : (
              <ol className="dashboard__activity">
                {data.recentActivity.map((activity, index) => (
                  <li key={`${activity.at}-${index}`} className="dashboard__activity-item">
                    <div className="dashboard__activity-meta">
                      <time dateTime={activity.at} className="so">{formatDateTime(activity.at)}</time>
                      <span className="badge badge--mo">{activity.kind}</span>
                    </div>
                    <div className="dashboard__activity-summary">{activity.summary}</div>
                  </li>
                ))}
              </ol>
            )}
          </Card>

          <Card title={t('dashboard.quickActions')} subtitle={t('dashboard.quickHint')}>
            <div className="dashboard__actions">
              <button
                type="button"
                className="dashboard__action-tile"
                onClick={() => onNavigate('trao-doi')}
              >
                <div className="dashboard__action-tile-icon" aria-hidden="true">💬</div>
                <div className="dashboard__action-tile-body">
                  <div className="dashboard__action-tile-title">{t('dashboard.openChat')}</div>
                  <div className="dashboard__action-tile-sub">{t('dashboard.openChatDesc')}</div>
                </div>
                <div className="dashboard__action-tile-arrow" aria-hidden="true">→</div>
              </button>

              <button
                type="button"
                className="dashboard__action-tile"
                onClick={() => onNavigate('y-tuong')}
              >
                <div className="dashboard__action-tile-icon" aria-hidden="true">💡</div>
                <div className="dashboard__action-tile-body">
                  <div className="dashboard__action-tile-title">{t('nav.ideas')}</div>
                  <div className="dashboard__action-tile-sub">{t('dashboard.openIdeasDesc')}</div>
                </div>
                <div className="dashboard__action-tile-arrow" aria-hidden="true">→</div>
              </button>

              <button
                type="button"
                className="dashboard__action-tile"
                onClick={() => onNavigate('cong-viec')}
              >
                <div className="dashboard__action-tile-icon" aria-hidden="true">🗂️</div>
                <div className="dashboard__action-tile-body">
                  <div className="dashboard__action-tile-title">{t('dashboard.viewTasks')}</div>
                  <div className="dashboard__action-tile-sub">{t('dashboard.viewTasksDesc')}</div>
                </div>
                <div className="dashboard__action-tile-arrow" aria-hidden="true">→</div>
              </button>
            </div>

            <div className="dashboard__shortcuts-grid">
              <button
                type="button"
                className="dashboard__shortcut-item"
                onClick={() => onNavigate('campaign-loop')}
              >
                <span aria-hidden="true">🚀</span>
                <span>{t('campaign.nav')}</span>
              </button>
              <button
                type="button"
                className="dashboard__shortcut-item"
                onClick={() => onNavigate('kho-kien-thuc')}
              >
                <span aria-hidden="true">📚</span>
                <span>{t('nav.knowledge')}</span>
              </button>
              <button
                type="button"
                className="dashboard__shortcut-item"
                onClick={() => onNavigate('wordpress')}
              >
                <span aria-hidden="true">🌍</span>
                <span>{t('nav.wordpress')}</span>
              </button>
              <button
                type="button"
                className="dashboard__shortcut-item"
                onClick={() => onNavigate('doi-agent')}
              >
                <span aria-hidden="true">🎯</span>
                <span>{t('nav.team')}</span>
              </button>
            </div>
          </Card>
        </div>
      </div>
    </PageContainer>
  )
}
