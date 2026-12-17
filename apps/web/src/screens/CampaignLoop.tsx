/**
 * Campaign Loop screen — configure automation policy, create scheduled
 * multi-channel campaigns, manage email audiences, and monitor execution jobs.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { CampaignChannel, CampaignLoopResponse, CampaignView, IntegrationView } from '@marketing-agent/shared'
import { api } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import { useSession } from '../lib/session.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  SelectInput,
  TextAreaInput,
  TextInput,
} from '../components/ui.tsx'

const TIMEZONES = ['Asia/Ho_Chi_Minh', 'Asia/Singapore', 'Asia/Tokyo', 'Europe/London', 'America/New_York', 'America/Los_Angeles']

interface DraftCampaignItem {
  readonly id: string
  readonly channel: 'meta' | 'linkedin' | 'email'
  readonly title: string
  readonly content: string
  readonly scheduledAtLocal: string
  readonly audienceId: string
}

function createDraftItem(defaultAudienceId = ''): DraftCampaignItem {
  return {
    id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
    channel: 'meta',
    title: '',
    content: '',
    scheduledAtLocal: '',
    audienceId: defaultAudienceId,
  }
}

function localDateTimeToIso(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) return null
  const parsed = new Date(trimmed)
  return Number.isFinite(parsed.getTime()) ? parsed.toISOString() : trimmed
}

export function CampaignLoop({ companyId }: { companyId: string }): ReactNode {
  const { t, translateError, formatDateTime, formatNumber } = useI18n()
  const { company, selectCompany } = useSession()
  const canManage = company?.role === 'owner' || company?.role === 'admin'
  const canWork = company?.role !== 'viewer'
  const csvInputRef = useRef<HTMLInputElement>(null)
  const [data, setData] = useState<CampaignLoopResponse | null>(null)
  const [integrations, setIntegrations] = useState<readonly IntegrationView[]>([])
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [campaignName, setCampaignName] = useState('')
  const [campaignTimezone, setCampaignTimezone] = useState('Asia/Ho_Chi_Minh')
  const [draftItems, setDraftItems] = useState<DraftCampaignItem[]>(() => [createDraftItem()])
  const [audienceName, setAudienceName] = useState('')
  const [csv, setCsv] = useState('')
  const [selectedAudience, setSelectedAudience] = useState('')
  const [policy, setPolicy] = useState<CampaignLoopResponse['policy'] | null>(null)
  const [agencyClients, setAgencyClients] = useState<{ id: string; name: string; queuedJobs: number; activeCampaigns: number }[]>([])
  const [selectedJobId, setSelectedJobId] = useState<string | null>(null)
  const [attempts, setAttempts] = useState<{ id: string; attempt: number; status: string; error: string | null; startedAt: string; finishedAt: string | null }[]>([])

  const load = useCallback(async () => {
    setLoading(true)
    setError(null)
    try {
      const [result, intRes] = await Promise.all([
        api.campaignLoop(companyId),
        api.integrations(companyId).catch(() => ({ integrations: [] as IntegrationView[] })),
      ])
      setData(result)
      setIntegrations(intRes.integrations)
      setPolicy(result.policy)
      const firstAud = result.audiences[0]?.id || ''
      setSelectedAudience((current) => current || firstAud)
      setDraftItems((prev) =>
        prev.map((item) => (!item.audienceId && firstAud ? { ...item, audienceId: firstAud } : item)),
      )
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setLoading(false)
    }
  }, [companyId, translateError])

  useEffect(() => { void load() }, [load])

  useEffect(() => {
    let cancelled = false
    void api.agencies().then(async ({ agencies }) => {
      const first = agencies[0]
      if (!first) return
      const portfolio = await api.agency(first.id)
      if (!cancelled) setAgencyClients(portfolio.clients.map((client) => ({ id: client.id, name: client.name, queuedJobs: client.queuedJobs, activeCampaigns: client.activeCampaigns })))
    }).catch(() => undefined)
    return () => { cancelled = true }
  }, [companyId])

  const campaigns = data?.campaigns ?? []
  const audiences = data?.audiences ?? []
  const jobs = data?.jobs ?? []
  const metrics = data?.metrics ?? []

  function updateDraftItem(id: string, patch: Partial<DraftCampaignItem>): void {
    setDraftItems((prev) => prev.map((item) => (item.id === id ? { ...item, ...patch } : item)))
  }

  function addDraftItem(): void {
    setDraftItems((prev) => [...prev, createDraftItem(audiences[0]?.id || '')])
  }

  function removeDraftItem(id: string): void {
    setDraftItems((prev) => (prev.length > 1 ? prev.filter((item) => item.id !== id) : prev))
  }

  async function savePolicy(): Promise<void> {
    if (!policy || saving || !canManage) return
    setSaving(true)
    setError(null)
    try {
      const result = await api.updateAutomationPolicy(companyId, {
        enabled: policy.enabled,
        timezone: policy.timezone,
        channels: policy.channels,
        maxPostsPerDay: policy.maxPostsPerDay,
        maxEmailsPerDay: policy.maxEmailsPerDay,
        allowedHosts: policy.allowedHosts,
        quietStart: policy.quietStart,
        quietEnd: policy.quietEnd,
        killSwitch: policy.killSwitch,
      })
      setPolicy(result.policy)
      setNotice(t('common.saved'))
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setSaving(false)
    }
  }

  async function createCampaign(): Promise<void> {
    const validItems = draftItems.filter((item) => item.content.trim().length > 0)
    if (!campaignName.trim() || validItems.length === 0 || saving) return
    setSaving(true)
    setError(null)
    try {
      await api.createCampaign(companyId, {
        name: campaignName.trim(),
        timezone: campaignTimezone,
        items: validItems.map((item) => ({
          channel: item.channel,
          title: item.title.trim() || campaignName.trim(),
          content: item.content.trim(),
          scheduledAt: localDateTimeToIso(item.scheduledAtLocal),
          audienceId: item.channel === 'email' ? (item.audienceId || null) : null,
        })),
      })
      setCampaignName('')
      setDraftItems([createDraftItem(audiences[0]?.id || '')])
      setNotice(t('common.saved'))
      await load()
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setSaving(false)
    }
  }

  async function campaignAction(campaign: CampaignView, action: 'activate' | 'pause' | 'resume'): Promise<void> {
    if (saving) return
    setSaving(true)
    try {
      await api.campaignAction(companyId, campaign.id, action)
      await load()
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setSaving(false)
    }
  }

  async function createAudience(): Promise<void> {
    if (!audienceName.trim() || saving) return
    setSaving(true)
    try {
      await api.createAudience(companyId, audienceName.trim())
      setAudienceName('')
      await load()
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setSaving(false)
    }
  }

  async function handleCsvFileSelected(file: File | undefined): Promise<void> {
    if (!file) return
    try {
      const text = await file.text()
      setCsv(text)
      const lineCount = text.split(/\r?\n/).filter((line) => line.trim().length > 0).length
      setNotice(t('campaign.uploadCsvLoaded', { name: file.name, n: formatNumber(lineCount) }))
    } catch (caught) {
      setError(translateError(caught))
    }
  }

  async function importCsv(): Promise<void> {
    if (!selectedAudience || !csv.trim() || saving) return
    setSaving(true)
    try {
      const result = await api.importAudienceCsv(companyId, selectedAudience, { csv, source: 'campaign-loop-csv', consentVersion: 'v1', consentAt: new Date().toISOString() })
      setNotice(t('campaign.importResult', result.result))
      setCsv('')
      await load()
    } catch (caught) {
      setError(translateError(caught))
    } finally {
      setSaving(false)
    }
  }

  async function showAttempts(jobId: string): Promise<void> {
    setSelectedJobId(jobId)
    try {
      setAttempts((await api.jobAttempts(companyId, jobId)).attempts)
    } catch (caught) {
      setError(translateError(caught))
    }
  }

  const policyChannels = useMemo(() => new Set(policy?.channels ?? []), [policy?.channels])
  const connectedChannelMap = useMemo(() => {
    const byKind = new Set(integrations.filter((item) => item.configured).map((item) => item.kind))
    return {
      meta: byKind.has('meta'),
      linkedin: byKind.has('linkedin'),
      email: byKind.has('email-smtp'),
    }
  }, [integrations])

  function togglePolicyChannel(ch: CampaignChannel): void {
    if (!policy || !canManage) return
    const next = new Set(policy.channels)
    if (next.has(ch)) next.delete(ch)
    else next.add(ch)
    setPolicy({ ...policy, channels: [...next] })
  }

  if (loading && !data) return <PageContainer wide><LoadingSpinner label={t('common.loadingData')} /></PageContainer>

  return (
    <PageContainer wide>
      <div className="dashboard">
        <header className="dashboard__header">
          <div><PageHeader description={t('campaign.subtitle')}>{t('campaign.title')}</PageHeader></div>
          <Button variant="secondary" onClick={() => void load()} loading={loading}>{t('campaign.refresh')}</Button>
        </header>
        {error ? <Alert tone="error">{error}</Alert> : null}
        {notice ? <Alert tone="success">{notice}</Alert> : null}
        {!canManage ? <Alert tone="info">{t('campaign.readOnlyHint')}</Alert> : null}

        <Alert tone="info">
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <span>{t('campaign.scopeHint')}</span>
            <Button small variant="secondary" onClick={() => { navigateTo('/trinh-duyet-xa-hoi') }}>
              {t('campaign.openBrowser')}
            </Button>
          </div>
        </Alert>

        <Card
          title={t('campaign.connectionsTitle')}
          action={
            <Button small variant="secondary" onClick={() => { navigateTo('/cai-dat?tab=integrations') }}>
              {t('campaign.openIntegrations')}
            </Button>
          }
        >
          <div className="hang" style={{ gap: 12, flexWrap: 'wrap' }}>
            <Badge tone={connectedChannelMap.meta ? 'success' : 'warning'}>
              Meta: {connectedChannelMap.meta ? t('campaign.connected') : t('campaign.notConnected')}
            </Badge>
            <Badge tone={connectedChannelMap.linkedin ? 'success' : 'warning'}>
              LinkedIn: {connectedChannelMap.linkedin ? t('campaign.connected') : t('campaign.notConnected')}
            </Badge>
            <Badge tone={connectedChannelMap.email ? 'success' : 'warning'}>
              Email SMTP: {connectedChannelMap.email ? t('campaign.connected') : t('campaign.notConnected')}
            </Badge>
          </div>
        </Card>

        <div className="dashboard__overview">
          <Card title={t('campaign.policy')} subtitle={t('campaign.policyHint')}>
            {policy ? <div className="cot">
              <label><input type="checkbox" disabled={!canManage} checked={policy.enabled} onChange={(event) => setPolicy({ ...policy, enabled: event.target.checked })} /> {policy.enabled ? t('campaign.enabled') : t('campaign.disabled')}</label>
              <label><input type="checkbox" disabled={!canManage} checked={policy.killSwitch} onChange={(event) => setPolicy({ ...policy, killSwitch: event.target.checked })} /> {t('campaign.killSwitch')} {policy.killSwitch ? `— ${t('campaign.killSwitchOn')}` : ''}</label>
              <SelectInput disabled={!canManage} value={policy.timezone} onChange={(value) => setPolicy({ ...policy, timezone: value })} options={TIMEZONES.map((value) => ({ value, label: value }))} />
              <div className="hang">
                <NumberField disabled={!canManage} label={t('campaign.postsPerDay')} value={policy.maxPostsPerDay} onChange={(value) => setPolicy({ ...policy, maxPostsPerDay: value })} />
                <NumberField disabled={!canManage} label={t('campaign.emailsPerDay')} value={policy.maxEmailsPerDay} onChange={(value) => setPolicy({ ...policy, maxEmailsPerDay: value })} />
              </div>
              <div className="hang">
                <TextInput disabled={!canManage} value={policy.quietStart ?? ''} onChange={(value) => setPolicy({ ...policy, quietStart: value || null })} placeholder={t('campaign.quietStart')} />
                <TextInput disabled={!canManage} value={policy.quietEnd ?? ''} onChange={(value) => setPolicy({ ...policy, quietEnd: value || null })} placeholder={t('campaign.quietEnd')} />
              </div>
              <TextInput disabled={!canManage} value={policy.allowedHosts.join(', ')} onChange={(value) => setPolicy({ ...policy, allowedHosts: value.split(',').map((host) => host.trim()).filter(Boolean) })} placeholder={t('campaign.allowedHosts')} />
              <div className="hang" style={{ justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
                <div className="hang" style={{ gap: 10, flexWrap: 'wrap' }}>
                  <span>{t('campaign.channelsAllowed')}:</span>
                  {(['meta', 'linkedin', 'email'] as const).map((ch) => (
                    <label key={ch} className="hang" style={{ gap: 4 }}>
                      <input type="checkbox" disabled={!canManage} checked={policyChannels.has(ch)} onChange={() => togglePolicyChannel(ch)} />
                      {ch}
                    </label>
                  ))}
                </div>
                <Button onClick={() => void savePolicy()} loading={saving} disabled={!canManage}>{t('campaign.savePolicy')}</Button>
              </div>
            </div> : null}
          </Card>

          <Card title={t('campaign.create')}>
            <div className="cot" style={{ gap: 10 }}>
              <TextInput disabled={!canWork} value={campaignName} onChange={setCampaignName} placeholder={t('campaign.name')} />
              <SelectInput disabled={!canWork} value={campaignTimezone} onChange={setCampaignTimezone} options={TIMEZONES.map((value) => ({ value, label: value }))} />

              <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                <strong style={{ fontSize: 13 }}>{t('campaign.itemsTitle', { n: formatNumber(draftItems.length) })}</strong>
                <Button small variant="secondary" disabled={!canWork} onClick={addDraftItem}>
                  {t('campaign.addItem')}
                </Button>
              </div>

              {draftItems.map((item, idx) => (
                <div
                  key={item.id}
                  className="cot"
                  style={{ gap: 8, padding: 10, border: '1px solid var(--mau-vien)', borderRadius: 8 }}
                >
                  <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                    <Badge tone="muted">#{idx + 1}</Badge>
                    {draftItems.length > 1 ? (
                      <Button small variant="danger" disabled={!canWork} onClick={() => removeDraftItem(item.id)}>
                        {t('campaign.removeItem')}
                      </Button>
                    ) : null}
                  </div>
                  <div className="luoi luoi--2">
                    <SelectInput
                      disabled={!canWork}
                      value={item.channel}
                      onChange={(value) => updateDraftItem(item.id, { channel: value as DraftCampaignItem['channel'] })}
                      options={[{ value: 'meta', label: 'Meta' }, { value: 'linkedin', label: 'LinkedIn' }, { value: 'email', label: 'Email' }]}
                    />
                    <input
                      type="datetime-local"
                      className="o-nhap"
                      disabled={!canWork}
                      aria-label={t('campaign.scheduleLocal')}
                      title={t('campaign.scheduleLocal')}
                      value={item.scheduledAtLocal}
                      onChange={(event) => updateDraftItem(item.id, { scheduledAtLocal: event.target.value })}
                    />
                  </div>
                  <TextInput
                    disabled={!canWork}
                    value={item.title}
                    onChange={(value) => updateDraftItem(item.id, { title: value })}
                    placeholder={t('campaign.itemTitle')}
                  />
                  {item.channel === 'email' ? (
                    <SelectInput
                      disabled={!canWork}
                      value={item.audienceId}
                      onChange={(value) => updateDraftItem(item.id, { audienceId: value })}
                      options={[
                        { value: '', label: t('common.none') },
                        ...audiences.map((audience) => ({
                          value: audience.id,
                          label: `${audience.name} (${audience.optedInCount})`,
                        })),
                      ]}
                    />
                  ) : null}
                  <TextAreaInput
                    disabled={!canWork}
                    value={item.content}
                    onChange={(value) => updateDraftItem(item.id, { content: value })}
                    rows={3}
                    placeholder={t('campaign.content')}
                  />
                </div>
              ))}

              <Button onClick={() => void createCampaign()} loading={saving} disabled={!canWork}>
                {t('campaign.create')}
              </Button>
            </div>
          </Card>
        </div>

        <div className="dashboard__overview">
          {agencyClients.length > 0 ? <Card title={t('campaign.agencyClients')}>
            {agencyClients.map((client) => <div className="hang" key={client.id} style={{ justifyContent: 'space-between' }}><span>{client.name}</span><span><Badge tone={client.id === companyId ? 'success' : 'muted'}>{client.activeCampaigns} active · {client.queuedJobs} queued</Badge> <Button small variant="secondary" onClick={() => selectCompany(client.id)}>{client.id === companyId ? t('common.yes') : t('campaign.openClient')}</Button></span></div>)}
          </Card> : null}
          <Card title={t('campaign.audiences')} subtitle={t('campaign.emailHint')}>
            <div className="hang"><TextInput disabled={!canWork} value={audienceName} onChange={setAudienceName} placeholder={t('campaign.audienceName')} /><Button disabled={!canWork} onClick={() => void createAudience()}>{t('campaign.createAudience')}</Button></div>
            {audiences.map((audience) => <div className="hang" key={audience.id} style={{ justifyContent: 'space-between' }}><span>{audience.name}</span><Badge tone="muted">{formatNumber(audience.optedInCount)} opt-in / {formatNumber(audience.contactCount)}</Badge></div>)}
            {audiences.length > 0 ? (
              <div className="cot" style={{ gap: 8, marginTop: 8 }}>
                <SelectInput disabled={!canWork} value={selectedAudience} onChange={setSelectedAudience} options={audiences.map((audience) => ({ value: audience.id, label: audience.name }))} />
                <div className="hang" style={{ gap: 8 }}>
                  <input
                    ref={csvInputRef}
                    type="file"
                    accept=".csv,text/csv"
                    hidden
                    onChange={(event) => {
                      const file = event.currentTarget.files?.[0]
                      event.currentTarget.value = ''
                      void handleCsvFileSelected(file)
                    }}
                  />
                  <Button small variant="secondary" disabled={!canWork} onClick={() => csvInputRef.current?.click()}>
                    {t('campaign.uploadCsv')}
                  </Button>
                </div>
                <TextAreaInput disabled={!canWork} value={csv} onChange={setCsv} rows={4} placeholder="email,name,source,consent_at,consent_version" />
                <Button disabled={!canWork} variant="secondary" onClick={() => void importCsv()}>{t('campaign.importCsv')}</Button>
              </div>
            ) : null}
          </Card>
          <Card title={t('campaign.jobs')}>
            {jobs.length === 0 ? <p>{t('common.emptySection')}</p> : jobs.slice(0, 12).map((job) => <div className="hang" key={job.id} style={{ justifyContent: 'space-between' }}><span>{job.campaignItemId.slice(0, 12)}</span><span><Badge tone={job.status === 'accepted' ? 'success' : job.status === 'failed' ? 'error' : 'muted'}>{job.status} · {formatDateTime(job.runAt)}</Badge> <Button small variant="secondary" onClick={() => void showAttempts(job.id)}>{t('campaign.attempts')}</Button></span></div>)}
            {selectedJobId ? <div style={{ marginTop: 10 }}><strong>{t('campaign.attempts')}</strong>{attempts.map((attempt) => <div className="hang" key={attempt.id}><Badge tone={attempt.status === 'accepted' ? 'success' : attempt.status === 'failed' ? 'error' : 'muted'}>{attempt.attempt}</Badge><span>{attempt.status} · {attempt.error ?? ''}</span></div>)}</div> : null}
          </Card>
        </div>

        <Card title={t('campaign.title')}>
          {campaigns.length === 0 ? <p>{t('campaign.empty')}</p> : campaigns.map((campaign) => <CampaignCard key={campaign.id} campaign={campaign} onAction={campaignAction} saving={saving} canManage={canManage} />)}
        </Card>
        <Card title={t('campaign.metrics')}>
          {metrics.length === 0 ? (
            <p>{t('common.emptySection')}</p>
          ) : (
            <div className="cot" style={{ gap: 8 }}>
              {metrics.slice(0, 12).map((metric) => (
                <div
                  className="hang"
                  key={metric.id}
                  style={{ justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8, paddingBottom: 6, borderBottom: '1px solid var(--mau-vien)' }}
                >
                  <div className="hang" style={{ gap: 8, alignItems: 'center' }}>
                    <Badge tone="primary">{metric.channel}</Badge>
                    <span className="so" style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>{metric.metricDate}</span>
                  </div>
                  <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                    {Object.entries(metric.metrics).map(([k, v]) => (
                      <Badge key={k} tone="muted">
                        {k}: {typeof v === 'number' ? formatNumber(v) : String(v)}
                      </Badge>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </Card>
      </div>
    </PageContainer>
  )
}

function CampaignCard({ campaign, onAction, saving, canManage }: { campaign: CampaignView; onAction: (campaign: CampaignView, action: 'activate' | 'pause' | 'resume') => void; saving: boolean; canManage: boolean }): ReactNode {
  const { t, formatDateTime } = useI18n()
  const action = campaign.status === 'draft' ? 'activate' : campaign.status === 'paused' ? 'resume' : 'pause'
  return <article className="card" data-campaign-id={campaign.id}>
    <div className="hang" style={{ justifyContent: 'space-between' }}><div><h3 className="card__tieu-de">{campaign.name}</h3><p className="card__phu">{campaign.timezone} · {campaign.status}</p></div><Button variant={action === 'pause' ? 'danger' : 'primary'} small disabled={!canManage || campaign.status === 'completed'} loading={saving} onClick={() => onAction(campaign, action)}>{t(`campaign.${action}` as never)}</Button></div>
    {campaign.items.map((item) => <div key={item.id} style={{ borderTop: '1px solid var(--mau-vien)', paddingTop: 8, marginTop: 8 }}><div className="hang" style={{ justifyContent: 'space-between' }}><Badge>{item.channel}</Badge><span>{item.scheduledAt ? formatDateTime(item.scheduledAt) : t('common.none')}</span></div><p style={{ whiteSpace: 'pre-wrap' }}>{item.content}</p></div>)}
  </article>
}

/** Non-negative numeric field used for daily automation caps. */
function NumberField({ label, value, onChange, disabled }: { label: string; value: number; onChange: (value: number) => void; disabled?: boolean }): ReactNode {
  return <label className="truong" style={{ flex: 1 }}><span className="nhan">{label}</span><input className="o-nhap" type="number" min={0} disabled={disabled} value={value} onChange={(event) => onChange(Math.max(0, Number(event.target.value) || 0))} /></label>
}
