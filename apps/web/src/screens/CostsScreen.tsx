/**
 * Costs screen — breaks down LLM usage and spend by day, by agent, and by
 * individual execution run so operators can spot trends and budget anomalies.
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { CostAgentRow, CostsResponse, RunStatus, RunView } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import type { RouteId } from '../Shell.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  StatCard,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

/**
 * Reuse `taskStatus.*` keys for standard run lifecycle states so labels stay
 * consistent with the Tasks screen; only `budget_exceeded` uses a dedicated key.
 */
const RUN_STATUS_KEY: Readonly<Record<RunStatus, MessageKey>> = {
  running: 'taskStatus.in_progress',
  succeeded: 'taskStatus.done',
  failed: 'taskStatus.failed',
  cancelled: 'taskStatus.cancelled',
  budget_exceeded: 'costs.budgetExceeded',
}

function getRunStatusBadgeTone(status: RunStatus): BadgeTone {
  if (status === 'succeeded') return 'success'
  if (status === 'failed') return 'error'
  if (status === 'budget_exceeded') return 'warning'
  if (status === 'running') return 'primary'
  return 'muted'
}

function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('costs.finishSetup')}` : null}
    </Alert>
  )
}

/**
 * Format execution latency in milliseconds when under one second, or seconds
 * with one decimal place otherwise, using the active locale's number formatter.
 */
function formatLatency(
  ms: number,
  formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string,
  emptyLabel: string,
): string {
  if (!Number.isFinite(ms) || ms <= 0) return emptyLabel
  if (ms < 1000) return `${formatNumber(Math.round(ms))} ms`
  return `${formatNumber(ms / 1000, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} s`
}

interface DailyCostRow {
  readonly day: string
  readonly tokensIn: number
  readonly tokensOut: number
  readonly costUsd: number
  readonly runs: number
}

/** Displays LLM cost analytics, token usage totals, and per-run audit logs. */
export function CostsScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate?: (route: RouteId) => void
}): ReactNode {
  const { t, formatNumber, formatDateTime, formatCurrencyUsd } = useI18n()
  const [data, setData] = useState<CostsResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [from, setFrom] = useState('')
  const [to, setTo] = useState('')
  const [dateRange, setDateRange] = useState<{ from: string; to: string }>({ from: '', to: '' })

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .costs(companyId, {
        ...(dateRange.from.length > 0 ? { from: dateRange.from } : {}),
        ...(dateRange.to.length > 0 ? { to: dateRange.to } : {}),
      })
      .then((result) => {
        if (!cancelled) setData(result)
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
  }, [companyId, dateRange.from, dateRange.to, reloadTick, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const dailyRows = useMemo<readonly DailyCostRow[]>(() => {
    const grouped = new Map<string, DailyCostRow>()
    for (const row of data?.daily ?? []) {
      const existing: DailyCostRow = grouped.get(row.day) ?? { day: row.day, tokensIn: 0, tokensOut: 0, costUsd: 0, runs: 0 }
      grouped.set(row.day, {
        day: row.day,
        tokensIn: existing.tokensIn + row.tokensIn,
        tokensOut: existing.tokensOut + row.tokensOut,
        costUsd: existing.costUsd + row.costUsd,
        runs: existing.runs + row.runs,
      })
    }
    return [...grouped.values()].sort((a, b) => b.day.localeCompare(a.day))
  }, [data])

  const agentRows = useMemo<readonly CostAgentRow[]>(
    () => [...(data?.byAgent ?? [])].sort((a, b) => b.costUsd - a.costUsd),
    [data],
  )

  const maxDailyCost = dailyRows.reduce((max, row) => Math.max(max, row.costUsd), 0)
  const maxAgentCost = agentRows.reduce((max, row) => Math.max(max, row.costUsd), 0)

  const totalTokens = (data?.totals.tokensIn ?? 0) + (data?.totals.tokensOut ?? 0)

  return (
    <PageContainer wide>
      <PageHeader description={t('costs.subtitle')}>{t('nav.costs')}</PageHeader>

      <Card title={t('costs.range')} subtitle={t('costs.rangeHint')}>
        <div className="hang" style={{ alignItems: 'flex-end' }}>
          <div style={{ minWidth: 180 }}>
            <div className="nhan">{t('costs.from')}</div>
            <TextInput value={from} onChange={setFrom} type="date" />
          </div>
          <div style={{ minWidth: 180 }}>
            <div className="nhan">{t('costs.to')}</div>
            <TextInput value={to} onChange={setTo} type="date" />
          </div>
          <Button onClick={() => setDateRange({ from, to })}>{t('costs.view')}</Button>
          <Button
            variant="secondary"
            onClick={() => {
              setFrom('')
              setTo('')
              setDateRange({ from: '', to: '' })
            }}
          >
            {t('costs.clearFilter')}
          </Button>
          <Button variant="secondary" onClick={reload} loading={loading && data !== null}>
            {t('common.refresh')}
          </Button>
        </div>
        {dateRange.from.length > 0 || dateRange.to.length > 0 ? (
          <p style={{ marginBottom: 0, fontSize: 13, color: 'var(--mau-chu-mo)' }}>
            {t('costs.filtering', {
              from: dateRange.from || t('costs.rangeStart'),
              to: dateRange.to || t('costs.rangeEnd'),
            })}
          </p>
        ) : null}
      </Card>

      {error ? (
        <div style={{ marginTop: 16 }}>
          <ScreenErrorAlert error={error} />
        </div>
      ) : null}

      {loading && !data ? <LoadingSpinner label={t('costs.loading')} /> : null}

      {data ? (
        <>
          {data.limits ? (
            <div style={{ marginTop: 16 }}>
              <Card
                title={t('costs.dailyBudgetTitle')}
                subtitle={t('costs.dailyBudgetSummary', {
                  used: formatCurrencyUsd(data.limits.usedTodayUsd),
                  limit: data.limits.dailyCostUsd > 0 ? formatCurrencyUsd(data.limits.dailyCostUsd) : t('dashboard.noDailyLimit'),
                  taskLimit: data.limits.taskCostUsd > 0 ? formatCurrencyUsd(data.limits.taskCostUsd) : t('costs.noValue'),
                })}
                action={
                  <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
                    <Button small variant="secondary" onClick={() => { navigateTo('/cai-dat?tab=limits') }}>
                      {t('costs.openLimits')}
                    </Button>
                    <Button small variant="secondary" onClick={() => { navigateTo('/cai-dat?tab=models') }}>
                      {t('costs.openModels')}
                    </Button>
                    {onNavigate ? (
                      <Button small variant="secondary" onClick={() => onNavigate('doi-agent')}>
                        {t('costs.openTeam')}
                      </Button>
                    ) : null}
                  </div>
                }
              >
                {data.limits.dailyCostUsd > 0 ? (
                  <div style={{ height: 8, borderRadius: 999, background: 'var(--mau-vien)', overflow: 'hidden' }}>
                    <div
                      style={{
                        height: '100%',
                        width: `${Math.max(0, Math.min(100, (data.limits.usedTodayUsd / data.limits.dailyCostUsd) * 100))}%`,
                        background: data.limits.usedTodayUsd >= data.limits.dailyCostUsd * 0.8 ? 'var(--mau-loi)' : 'var(--mau-chinh)',
                        borderRadius: 999,
                      }}
                    />
                  </div>
                ) : null}
              </Card>
            </div>
          ) : null}

          <div className="luoi luoi--4" style={{ marginTop: 16 }}>
            <StatCard label={t('costs.totalCost')} value={formatCurrencyUsd(data.totals.costUsd)} />
            <StatCard label={t('costs.runs')} value={formatNumber(data.totals.runs)} description={t('costs.runsHint')} />
            <StatCard label={t('costs.tokensIn')} value={formatNumber(data.totals.tokensIn)} />
            <StatCard
              label={t('costs.tokensOut')}
              value={formatNumber(data.totals.tokensOut)}
              description={t('costs.totalTokens', { n: formatNumber(totalTokens) })}
            />
          </div>

          <Card title={t('costs.byDay')} subtitle={t('costs.byDayHint')}>
            {dailyRows.length === 0 ? (
              <EmptyState>{t('costs.noData')}</EmptyState>
            ) : (
              <table className="bang">
                <thead>
                  <tr>
                    <th>{t('costs.day')}</th>
                    <th>{t('costs.cost')}</th>
                    <th style={{ width: '35%' }}>{t('costs.share')}</th>
                    <th>{t('costs.tokensIn')}</th>
                    <th>{t('costs.tokensOut')}</th>
                    <th>{t('costs.runs')}</th>
                  </tr>
                </thead>
                <tbody>
                  {dailyRows.map((row) => (
                    <tr key={row.day}>
                      <td className="so">{row.day}</td>
                      <td className="so">{formatCurrencyUsd(row.costUsd)}</td>
                      <td>
                        <div style={{ height: 8, borderRadius: 999, background: 'var(--mau-vien)', overflow: 'hidden' }}>
                          <div
                            style={{
                              height: '100%',
                              width: `${maxDailyCost > 0 ? (row.costUsd / maxDailyCost) * 100 : 0}%`,
                              background: 'var(--mau-chinh)',
                              borderRadius: 999,
                            }}
                          />
                        </div>
                      </td>
                      <td className="so">{formatNumber(row.tokensIn)}</td>
                      <td className="so">{formatNumber(row.tokensOut)}</td>
                      <td className="so">{formatNumber(row.runs)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </Card>

          <Card title={t('costs.byAgent')} subtitle={t('costs.byAgentHint')}>
            {agentRows.length === 0 ? (
              <EmptyState>{t('costs.noAgentData')}</EmptyState>
            ) : (
              <table className="bang">
                <thead>
                  <tr>
                    <th>Agent</th>
                    <th>{t('costs.cost')}</th>
                    <th style={{ width: '35%' }}>{t('costs.share')}</th>
                    <th>Token</th>
                    <th>{t('costs.runs')}</th>
                  </tr>
                </thead>
                <tbody>
                  {agentRows.map((row) => (
                    <tr key={row.agentDefId}>
                      <td>
                        <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                          <strong>{row.agentName ?? row.agentDefId}</strong>
                          {row.agentRole ? <Badge tone="muted">{row.agentRole}</Badge> : null}
                        </div>
                      </td>
                      <td className="so">{formatCurrencyUsd(row.costUsd)}</td>
                      <td>
                        <div style={{ height: 8, borderRadius: 999, background: 'var(--mau-vien)', overflow: 'hidden' }}>
                          <div
                            style={{
                              height: '100%',
                              width: `${maxAgentCost > 0 ? (row.costUsd / maxAgentCost) * 100 : 0}%`,
                              background: 'var(--mau-phu)',
                              borderRadius: 999,
                            }}
                          />
                        </div>
                      </td>
                      <td className="so">{formatNumber(row.tokens)}</td>
                      <td className="so">{formatNumber(row.runs)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </Card>

          <Card title={t('costs.runs')} subtitle={t('costs.runsCardHint')}>
            {data.runs.length === 0 ? (
              <EmptyState>{t('costs.noData')}</EmptyState>
            ) : (
              <div style={{ overflowX: 'auto' }}>
                <table className="bang">
                  <thead>
                    <tr>
                      <th>{t('costs.time')}</th>
                      <th>{t('common.status')}</th>
                      <th>Agent</th>
                      <th>Model</th>
                      <th>{t('costs.tokensIn')}</th>
                      <th>{t('costs.tokensOut')}</th>
                      <th>{t('costs.cost')}</th>
                      <th>{t('costs.latency')}</th>
                      <th>{t('costs.steps')}</th>
                      <th>{t('costs.error')}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {[...data.runs]
                      .sort((a, b) => b.createdAt.localeCompare(a.createdAt))
                      .map((run: RunView) => (
                        <tr key={run.id}>
                          <td className="so">{formatDateTime(run.createdAt)}</td>
                          <td>
                            <Badge tone={getRunStatusBadgeTone(run.status)}>{t(RUN_STATUS_KEY[run.status])}</Badge>
                          </td>
                          <td>
                            <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                              <span>{run.agentName ?? run.agentDefId}</span>
                              {run.agentRole ? <Badge tone="muted">{run.agentRole}</Badge> : null}
                            </div>
                          </td>
                          <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                            {run.modelId ?? t('costs.noValue')}
                          </td>
                          <td className="so">{formatNumber(run.tokensIn)}</td>
                          <td className="so">{formatNumber(run.tokensOut)}</td>
                          <td className="so">{formatCurrencyUsd(run.costUsd)}</td>
                          <td className="so">{formatLatency(run.latencyMs, formatNumber, t('costs.noValue'))}</td>
                          <td className="so">{formatNumber(run.steps)}</td>
                          <td style={{ color: run.error ? 'var(--mau-loi)' : undefined, maxWidth: 260 }}>
                            {run.error ?? t('costs.noValue')}
                          </td>
                        </tr>
                      ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>
        </>
      ) : null}

      {!loading && !data && !error ? <EmptyState>{t('costs.empty')}</EmptyState> : null}
    </PageContainer>
  )
}
