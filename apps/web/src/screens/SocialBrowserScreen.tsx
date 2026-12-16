/**
 * Social Browser management screen: remote browser desktops, social channels,
 * publishable content assets, execution jobs, and live human takeover viewer.
 */
import { useCallback, useEffect, useId, useRef, useState, type ReactNode } from 'react'
import {
  SOCIAL_PLATFORMS,
  type BrowserChannelView,
  type BrowserContentView,
  type BrowserDesktopView,
  type BrowserHumanInput,
  type BrowserJobEvent,
  type BrowserJobView,
  type BrowserOverview,
} from '@marketing-agent/shared'
import { request } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { ConfirmDialog, Dialog } from '../components/Dialog.tsx'
import { Alert, Button, Card, LoadingSpinner, PageContainer, PageHeader } from '../components/ui.tsx'
import '../components/social-browser/social-browser.css'

const TABS = ['desktops', 'channels', 'contents', 'jobs'] as const
type BrowserTab = (typeof TABS)[number]

function readBrowserTabFromHash(): BrowserTab {
  const clean = window.location.hash.replace(/^#\/?/, '')
  const [path, query = ''] = clean.split('?')
  if (path !== 'trinh-duyet-xa-hoi') return 'desktops'
  const raw = new URLSearchParams(query).get('tab')
  return TABS.find((item) => item === raw) ?? 'desktops'
}
const PLATFORM_URLS: Record<string, { url: string; hosts: string }> = {
  facebook: { url: 'https://www.facebook.com/', hosts: 'facebook.com' },
  tiktok: { url: 'https://www.tiktok.com/tiktokstudio/upload', hosts: 'tiktok.com' },
  linkedin: { url: 'https://www.linkedin.com/feed/', hosts: 'linkedin.com' },
  youtube: { url: 'https://studio.youtube.com/', hosts: 'youtube.com' },
  x: { url: 'https://x.com/compose/post', hosts: 'x.com' },
  reddit: { url: 'https://www.reddit.com/submit', hosts: 'reddit.com' },
  threads: { url: 'https://www.threads.com/', hosts: 'threads.com, threads.net' },
  other: { url: '', hosts: '' },
}

type Perform = (work: () => Promise<void>) => Promise<void>

function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: string }): ReactNode {
  return (
    <label className="truong">
      <span className="nhan">{label}</span>
      {children}
      {hint ? <small className="chu-mo">{hint}</small> : null}
    </label>
  )
}

function Input({
  label,
  value,
  onChange,
  type = 'text',
  required = false,
  hint,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  type?: string
  required?: boolean
  hint?: string
}): ReactNode {
  const id = useId()
  return (
    <div className="truong">
      <label className="nhan" htmlFor={id}>
        {label}
      </label>
      <input
        id={id}
        aria-label={label}
        className="o-nhap"
        type={type}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        required={required}
      />
      {hint ? <small className="chu-mo">{hint}</small> : null}
    </div>
  )
}

function TextArea({
  label,
  value,
  onChange,
  hint,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  hint?: string
}): ReactNode {
  const id = useId()
  return (
    <div className="truong">
      <label className="nhan" htmlFor={id}>
        {label}
      </label>
      <textarea
        id={id}
        className="o-nhap"
        rows={5}
        value={value}
        onChange={(e) => onChange(e.target.value)}
      />
      {hint ? <small className="chu-mo">{hint}</small> : null}
    </div>
  )
}

function normalizeRemoteUrl(value: string): string | undefined {
  const trimmed = value.trim()
  if (!trimmed) return undefined
  const candidate = /^[a-z][a-z\d+.-]*:\/\//i.test(trimmed) ? trimmed : `https://${trimmed}`
  try {
    const parsed = new URL(candidate)
    if (
      !['http:', 'https:'].includes(parsed.protocol) ||
      !parsed.hostname ||
      /[\s%]/.test(parsed.hostname) ||
      parsed.username ||
      parsed.password ||
      parsed.href.length > 2000
    ) {
      return undefined
    }
    return parsed.href
  } catch {
    return undefined
  }
}

/** Manages remote browser desktops, social channels, content drafts, and automation jobs. */
export function SocialBrowserScreen({ companyId }: { companyId: string }): ReactNode {
  const { t } = useI18n()
  const base = `/api/companies/${encodeURIComponent(companyId)}/social-browser`
  const [tab, setTab] = useState<BrowserTab>(readBrowserTabFromHash)
  const [data, setData] = useState<BrowserOverview | null>(null)
  const [error, setError] = useState('')
  const [notice, setNotice] = useState('')
  const [busy, setBusy] = useState(false)
  const [remote, setRemote] = useState<string | null>(null)
  const [handoverDesktop, setHandoverDesktop] = useState<BrowserDesktopView | null>(null)
  const alive = useRef(true)
  const inFlight = useRef(false)

  useEffect(() => {
    const onHashChange = () => {
      if (window.location.hash.replace(/^#\/?/, '').split('?')[0] === 'trinh-duyet-xa-hoi') {
        setTab(readBrowserTabFromHash())
      }
    }
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [])

  const selectTab = useCallback((next: BrowserTab) => {
    setTab(next)
    const nextHash = `#/trinh-duyet-xa-hoi?tab=${next}`
    if (window.location.hash !== nextHash) {
      history.replaceState(null, '', nextHash)
    }
  }, [])

  useEffect(() => {
    alive.current = true
    return () => {
      alive.current = false
    }
  }, [])

  const reload = useCallback(async () => {
    const next = await request<BrowserOverview>(base)
    if (alive.current) setData(next)
  }, [base])

  useEffect(() => {
    void reload().catch((e) => {
      if (alive.current) setError(e.message)
    })
  }, [reload])

  const hasRunningJobs = Boolean(data?.jobs.some((j) => j.status === 'running'))
  useEffect(() => {
    if (!hasRunningJobs) return
    let stopped = false
    const timer = window.setInterval(() => {
      void request<{ jobs: BrowserJobView[] }>(`${base}/jobs`)
        .then((next) => {
          if (!stopped) setData((old) => (old ? { ...old, jobs: next.jobs } : old))
        })
        .catch(() => {})
    }, 3000)
    return () => {
      stopped = true
      window.clearInterval(timer)
    }
  }, [base, hasRunningJobs])

  const perform: Perform = async (work) => {
    if (inFlight.current) return
    inFlight.current = true
    setBusy(true)
    setError('')
    setNotice('')
    try {
      await work()
      await reload()
    } catch (e) {
      if (alive.current) setError(e instanceof Error ? e.message : String(e))
      // A create-and-run or multi-file upload may have succeeded partially.
      await reload().catch(() => {})
    } finally {
      inFlight.current = false
      if (alive.current) setBusy(false)
    }
  }

  return (
    <PageContainer wide>
      <div className="social-browser">
        <header className="browser-heading">
          <div>
            <PageHeader description={t('browser.subtitle')}>{t('browser.title')}</PageHeader>
          </div>
          <Button
            variant="secondary"
            disabled={busy}
            loading={busy}
            onClick={() => {
              void perform(async () => {})
            }}
          >
            {t('common.refresh')}
          </Button>
        </header>
        <div aria-live="polite">
          {error ? <div role="alert"><Alert tone="error">{error}</Alert></div> : null}
          {notice ? <Alert tone="success">{notice}</Alert> : null}
        </div>
        {data && !data.canManage ? <Alert>{t('browser.readOnly')}</Alert> : null}
        <Alert tone="info">
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <span>{t('browser.scopeHint')}</span>
            <Button small variant="secondary" onClick={() => { window.location.hash = '#/campaign-loop' }}>
              {t('browser.openCampaignLoop')}
            </Button>
          </div>
        </Alert>
        <div className="browser-toolbar">
          <div className="browser-tabs" role="tablist" aria-label={t('browser.title')}>
            {TABS.map((item, index) => (
              <button
                key={item}
                id={`browser-tab-${item}`}
                role="tab"
                className={tab === item ? 'btn' : 'btn btn--phu'}
                aria-selected={tab === item}
                tabIndex={tab === item ? 0 : -1}
                aria-controls={`browser-panel-${item}`}
                onClick={() => selectTab(item)}
                onKeyDown={(e) => {
                  const next =
                    e.key === 'ArrowRight'
                      ? (index + 1) % TABS.length
                      : e.key === 'ArrowLeft'
                        ? (index + TABS.length - 1) % TABS.length
                        : e.key === 'Home'
                          ? 0
                          : e.key === 'End'
                            ? TABS.length - 1
                            : -1
                  if (next < 0) return
                  e.preventDefault()
                  selectTab(TABS[next]!)
                  document.getElementById(`browser-tab-${TABS[next]}`)?.focus()
                }}
              >
                {t(`browser.step.${item}`)}
                {data ? <span className="browser-status">{data[item].length}</span> : null}
              </button>
            ))}
          </div>
        </div>
        {!data ? (
          !error ? <LoadingSpinner /> : null
        ) : (
          <section className="browser-tab-panel" role="tabpanel" id={`browser-panel-${tab}`} aria-labelledby={`browser-tab-${tab}`}>
            {tab === 'desktops' ? (
              <Desktops
                data={data}
                base={base}
                busy={busy}
                perform={perform}
                notice={setNotice}
                remote={setRemote}
              />
            ) : null}
            {tab === 'channels' ? <Channels data={data} base={base} busy={busy} perform={perform} notice={setNotice} /> : null}
            {tab === 'contents' ? <Contents data={data} base={base} busy={busy} perform={perform} notice={setNotice} /> : null}
            {tab === 'jobs' ? <Jobs data={data} base={base} busy={busy} perform={perform} /> : null}
          </section>
        )}
        {remote && data ? (
          <RemoteDesktop
            key={remote}
            base={base}
            desktop={data.desktops.find((d) => d.id === remote)!}
            onClose={() => {
              const closing = data.desktops.find((d) => d.id === remote) ?? null
              setRemote(null)
              if (closing && closing.mode === 'human' && data.canManage) {
                setHandoverDesktop(closing)
              }
            }}
          />
        ) : null}
        <Dialog
          open={handoverDesktop !== null}
          title={handoverDesktop ? t('browser.handoverTitle', { name: handoverDesktop.name }) : ''}
          onClose={() => setHandoverDesktop(null)}
          footer={
            <>
              <Button variant="secondary" small onClick={() => setHandoverDesktop(null)}>
                {t('browser.keepHuman')}
              </Button>
              <Button
                small
                disabled={busy}
                onClick={() => {
                  const target = handoverDesktop
                  setHandoverDesktop(null)
                  if (!target) return
                  void perform(async () => {
                    await request(`${base}/desktops/${target.id}/mode`, {
                      method: 'POST',
                      body: { mode: 'agent' },
                    })
                    setNotice(t('browser.agent'))
                  })
                }}
              >
                {t('browser.handoverNow')}
              </Button>
            </>
          }
        >
          <p style={{ margin: 0, fontSize: 14 }}>{t('browser.handoverBody')}</p>
        </Dialog>
      </div>
    </PageContainer>
  )
}

function Desktops({
  data,
  base,
  busy,
  perform,
  notice,
  remote,
}: {
  data: BrowserOverview
  base: string
  busy: boolean
  perform: Perform
  notice: (s: string) => void
  remote: (s: string) => void
}): ReactNode {
  const { t } = useI18n()
  const [name, setName] = useState('')
  const [endpoint, setEndpoint] = useState('http://127.0.0.1:4090')
  const [token, setToken] = useState('')
  const [region, setRegion] = useState('')
  const [editing, setEditing] = useState<string | null>(null)
  const [deletingDesktop, setDeletingDesktop] = useState<BrowserDesktopView | null>(null)

  return (
    <div className="browser-section">
      <p className="browser-card-meta">{t('browser.desktopHelp')}</p>
      {!data.desktops.length ? <div className="browser-empty">{t('browser.empty')}</div> : null}
      <div className="browser-grid browser-collection">
        {data.desktops.map((d) => (
          <Card key={d.id} title={d.name} subtitle={d.region} action={<span className={`browser-status browser-status--${d.mode}`}>{t(`browser.${d.mode}`)}</span>}>
            <p className="browser-url">{d.endpoint}</p>
            {data.canManage ? (
              <div className="hang browser-actions">
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() => {
                    setEditing(d.id)
                    setName(d.name)
                    setEndpoint(d.endpoint)
                    setRegion(d.region)
                    setToken('')
                  }}
                >
                  {t('common.edit')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/desktops/${d.id}/test`, { method: 'POST' })
                      notice(t('browser.connected'))
                    })
                  }}
                >
                  {t('browser.test')}
                </Button>
                <Button
                  disabled={busy}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/desktops/${d.id}/mode`, {
                        method: 'POST',
                        body: { mode: 'human' },
                      })
                      remote(d.id)
                    })
                  }}
                >
                  {t('browser.takeover')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={busy || d.mode === 'agent'}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/desktops/${d.id}/mode`, {
                        method: 'POST',
                        body: { mode: 'agent' },
                      })
                    })
                  }}
                >
                  {t('browser.allowAgent')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={busy || d.mode === 'paused'}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/desktops/${d.id}/mode`, {
                        method: 'POST',
                        body: { mode: 'paused' },
                      })
                    })
                  }}
                >
                  {t('browser.pause')}
                </Button>
                <Button
                  variant="danger"
                  disabled={busy}
                  onClick={() => setDeletingDesktop(d)}
                >
                  {t('common.delete')}
                </Button>
              </div>
            ) : null}
          </Card>
        ))}
      </div>
      <ConfirmDialog
        open={deletingDesktop !== null}
        title={t('browser.deleteDesktopTitle')}
        description={deletingDesktop ? t('browser.deleteDesktopConfirm', { name: deletingDesktop.name }) : ''}
        confirmLabel={t('common.delete')}
        busy={busy}
        onCancel={() => setDeletingDesktop(null)}
        onConfirm={() => {
          const target = deletingDesktop
          setDeletingDesktop(null)
          if (!target) return
          void perform(async () => {
            await request(`${base}/desktops/${target.id}`, { method: 'DELETE' })
            notice(t('browser.deleted'))
          })
        }}
      />
      {data.canManage ? (
        <div className="browser-form-panel">
          <Card title={t(editing ? 'browser.editDesktop' : 'browser.addDesktop')}>
            <form
              onSubmit={(e) => {
                e.preventDefault()
                void perform(async () => {
                  await request(`${base}/desktops${editing ? `/${editing}` : ''}`, {
                    method: editing ? 'PATCH' : 'POST',
                    body: { name, endpoint, ...(token ? { token } : {}), region },
                  })
                  setEditing(null)
                  setName('')
                  setToken('')
                  setRegion('')
                })
              }}
            >
              <div className="browser-form-grid">
                <Input label={t('browser.name')} value={name} onChange={setName} required />
                <Input label={t('browser.region')} value={region} onChange={setRegion} required />
              </div>
              <Input
                label={t('browser.endpoint')}
                value={endpoint}
                onChange={setEndpoint}
                type="url"
                required
              />
              <Input
                label={t('browser.token')}
                value={token}
                onChange={setToken}
                type="password"
                required={!editing}
                hint={t(editing ? 'browser.keepToken' : 'browser.tokenHelp')}
              />
              <div className="hang browser-actions">
                <Button type="submit" disabled={busy}>
                  {t(editing ? 'common.save' : 'browser.addDesktop')}
                </Button>
                {editing ? (
                  <Button
                    variant="secondary"
                    onClick={() => {
                      setEditing(null)
                      setName('')
                      setToken('')
                      setRegion('')
                    }}
                  >
                    {t('common.cancel')}
                  </Button>
                ) : null}
              </div>
            </form>
          </Card>
        </div>
      ) : null}
    </div>
  )
}

function Channels({
  data,
  base,
  busy,
  perform,
  notice,
}: {
  data: BrowserOverview
  base: string
  busy: boolean
  perform: Perform
  notice: (s: string) => void
}): ReactNode {
  const { t } = useI18n()
  const [editing, setEditing] = useState<string | null>(null)
  const [deletingChannel, setDeletingChannel] = useState<BrowserChannelView | null>(null)
  const [name, setName] = useState('')
  const [desktopId, setDesktop] = useState(data.desktops[0]?.id ?? '')
  const [platform, setPlatform] = useState('facebook')
  const [url, setUrl] = useState(PLATFORM_URLS.facebook!.url)
  const [hosts, setHosts] = useState(PLATFORM_URLS.facebook!.hosts)
  const [instructions, setInstructions] = useState('')
  const [canPost, setCanPost] = useState(true)

  function edit(c: BrowserChannelView) {
    setEditing(c.id)
    setName(c.name)
    setDesktop(c.desktopId)
    setPlatform(c.platform)
    setUrl(c.entryUrl)
    setHosts(c.allowedHosts.join(', '))
    setInstructions(c.instructions)
    setCanPost(c.canPost)
  }

  return (
    <div className="browser-section">
      {!data.channels.length ? <div className="browser-empty">{t('browser.empty')}</div> : null}
      <div className="browser-grid browser-collection">
        {data.channels.map((c) => (
          <Card
            key={c.id}
            title={c.name}
            subtitle={`${c.platform} · ${data.desktops.find((d) => d.id === c.desktopId)?.name ?? ''}`}
          >
            <a className="browser-url" href={c.entryUrl} target="_blank" rel="noreferrer">
              {c.entryUrl}
            </a>
            <p>{c.canPost ? t('browser.publish') : t('browser.read')}</p>
            <p className="browser-pre">{c.instructions}</p>
            {data.canManage ? (
              <div className="hang browser-actions">
                <Button variant="secondary" onClick={() => edit(c)}>
                  {t('common.edit')}
                </Button>
                <Button variant="danger" disabled={busy} onClick={() => setDeletingChannel(c)}>
                  {t('common.delete')}
                </Button>
              </div>
            ) : null}
          </Card>
        ))}
      </div>
      <ConfirmDialog
        open={deletingChannel !== null}
        title={t('browser.deleteChannelTitle')}
        description={deletingChannel ? t('browser.deleteChannelConfirm', { name: deletingChannel.name }) : ''}
        confirmLabel={t('common.delete')}
        busy={busy}
        onCancel={() => setDeletingChannel(null)}
        onConfirm={() => {
          const target = deletingChannel
          setDeletingChannel(null)
          if (!target) return
          void perform(async () => {
            await request(`${base}/channels/${target.id}`, { method: 'DELETE' })
            notice(t('browser.deleted'))
          })
        }}
      />
      {data.canManage ? (
        <div className="browser-form-panel">
          <Card title={t(editing ? 'browser.editChannel' : 'browser.addChannel')}>
            <form
              onSubmit={(e) => {
                e.preventDefault()
                void perform(async () => {
                  await request(`${base}/channels${editing ? `/${editing}` : ''}`, {
                    method: editing ? 'PATCH' : 'POST',
                    body: {
                      desktopId,
                      name,
                      platform,
                      entryUrl: url,
                      allowedHosts: hosts
                        .split(',')
                        .map((s) => s.trim())
                        .filter(Boolean),
                      instructions,
                      canPost,
                    },
                  })
                  setEditing(null)
                  setName('')
                  setInstructions('')
                })
              }}
            >
              <Input label={t('browser.name')} value={name} onChange={setName} required />
              <div className="browser-form-grid">
                <Field label={t('browser.desktop')}>
                  <select
                    aria-label={t('browser.desktop')}
                    className="o-chon"
                    value={desktopId}
                    onChange={(e) => setDesktop(e.target.value)}
                    required
                  >
                    <option value="">{t('browser.select')}</option>
                    {data.desktops.map((d) => (
                      <option key={d.id} value={d.id}>
                        {d.name}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label={t('browser.platform')}>
                  <select
                    aria-label={t('browser.platform')}
                    className="o-chon"
                    value={platform}
                    onChange={(e) => {
                      setPlatform(e.target.value)
                      setUrl(PLATFORM_URLS[e.target.value]!.url)
                      setHosts(PLATFORM_URLS[e.target.value]!.hosts)
                    }}
                  >
                    {SOCIAL_PLATFORMS.map((p) => (
                      <option key={p} value={p}>
                        {p === 'other' ? t('browser.other') : p}
                      </option>
                    ))}
                  </select>
                </Field>
              </div>
              <Input label={t('browser.entryUrl')} value={url} onChange={setUrl} type="url" required />
              <Input label={t('browser.hosts')} value={hosts} onChange={setHosts} required />
              <TextArea
                label={t('browser.playbook')}
                value={instructions}
                onChange={setInstructions}
                hint={t('browser.playbookHint')}
              />
              <label className="browser-check">
                <input type="checkbox" checked={canPost} onChange={(e) => setCanPost(e.target.checked)} />
                {t('browser.canPost')}
              </label>
              <div className="hang">
                <Button type="submit" disabled={busy || !data.desktops.length}>
                  {t('common.save')}
                </Button>
                {editing ? (
                  <Button
                    variant="secondary"
                    onClick={() => {
                      setEditing(null)
                      setName('')
                    }}
                  >
                    {t('common.cancel')}
                  </Button>
                ) : null}
              </div>
            </form>
          </Card>
        </div>
      ) : null}
    </div>
  )
}

function Contents({
  data,
  base,
  busy,
  perform,
  notice,
}: {
  data: BrowserOverview
  base: string
  busy: boolean
  perform: Perform
  notice: (s: string) => void
}): ReactNode {
  const { t } = useI18n()
  const [editing, setEditing] = useState<string | null>(null)
  const [title, setTitle] = useState('')
  const [body, setBody] = useState('')
  const [pendingFiles, setPendingFiles] = useState<File[]>([])
  const [deletingContent, setDeletingContent] = useState<BrowserContentView | null>(null)
  const selected = data.contents.find((c) => c.id === editing)
  const locked =
    !!editing &&
    data.jobs.some(
      (j) => j.contentId === editing && ['queued', 'running', 'waiting_human'].includes(j.status),
    )

  function edit(c: BrowserContentView) {
    setEditing(c.id)
    setTitle(c.title)
    setBody(c.body)
  }

  return (
    <div className="browser-grid browser-grid--content">
      <div className="browser-list">
        {!data.contents.length ? <div className="browser-empty">{t('browser.empty')}</div> : null}
        {data.contents.map((c) => (
          <Card key={c.id} title={c.title} subtitle={`${c.assets.length} ${t('browser.media').toLowerCase()}`}>
            <p className="browser-pre browser-excerpt">{c.body}</p>
            <div className="hang browser-actions">
              <Button variant="secondary" onClick={() => edit(c)}>
                {t('browser.open')}
              </Button>
              {data.canManage ? (
                <Button variant="danger" disabled={busy} onClick={() => setDeletingContent(c)}>
                  {t('common.delete')}
                </Button>
              ) : null}
            </div>
          </Card>
        ))}
      </div>
      <ConfirmDialog
        open={deletingContent !== null}
        title={t('browser.deleteContentTitle')}
        description={deletingContent ? t('browser.deleteContentConfirm', { title: deletingContent.title }) : ''}
        confirmLabel={t('common.delete')}
        busy={busy}
        onCancel={() => setDeletingContent(null)}
        onConfirm={() => {
          const target = deletingContent
          setDeletingContent(null)
          if (!target) return
          void perform(async () => {
            await request(`${base}/contents/${target.id}`, { method: 'DELETE' })
            if (editing === target.id) {
              setEditing(null)
              setTitle('')
              setBody('')
            }
            notice(t('browser.deleted'))
          })
        }}
      />
      <Card title={t(editing ? 'browser.editContent' : 'browser.newContent')}>
        {locked ? <p role="status">{t('browser.contentLocked')}</p> : null}
        <form
          onSubmit={(e) => {
            e.preventDefault()
            const queued = [...pendingFiles]
            void perform(async () => {
              const result = await request<{ content: BrowserContentView }>(
                `${base}/contents${editing ? `/${editing}` : ''}`,
                { method: editing ? 'PATCH' : 'POST', body: { title, body } },
              )
              for (const file of queued) {
                const form = new FormData()
                form.append('file', file)
                await request(`${base}/contents/${result.content.id}/assets`, {
                  method: 'POST',
                  body: form,
                })
              }
              setPendingFiles([])
              setEditing(result.content.id)
              notice(t('browser.saved'))
            })
          }}
        >
          <fieldset className="browser-content-fields" disabled={!data.canManage || locked || busy}>
            <Input label={t('browser.contentTitle')} value={title} onChange={setTitle} required />
            <TextArea label={t('browser.body')} value={body} onChange={setBody} />
            {!selected && data.canManage ? (
              <div className="truong">
                <label className="nhan">{t('browser.upload')}</label>
                <small className="chu-mo">{t('browser.pendingMediaHint')}</small>
                <input
                  type="file"
                  accept=".png,.jpg,.jpeg,.webp,.gif,.mp4,.mov,.webm"
                  multiple
                  disabled={busy || locked}
                  onChange={(e) => {
                    const files = Array.from(e.target.files ?? [])
                    e.target.value = ''
                    if (files.length) setPendingFiles((prev) => [...prev, ...files])
                  }}
                />
                {pendingFiles.length > 0 ? (
                  <div className="cot" style={{ gap: 4, marginTop: 6 }}>
                    <small>{t('browser.pendingMedia', { n: pendingFiles.length })}</small>
                    {pendingFiles.map((file, idx) => (
                      <div className="browser-asset" key={`${file.name}-${idx}`}>
                        <span>{file.name}</span>
                        <small>{(file.size / 1048576).toFixed(1)} MiB</small>
                        <Button
                          small
                          variant="secondary"
                          onClick={() => setPendingFiles((prev) => prev.filter((_, i) => i !== idx))}
                        >
                          {t('browser.removeAsset')}
                        </Button>
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}
          </fieldset>
          {data.canManage ? (
            <div className="hang">
              <Button type="submit" disabled={busy || locked}>
                {t('browser.addContent')}
              </Button>
              <Button
                variant="secondary"
                onClick={() => {
                  setEditing(null)
                  setTitle('')
                  setBody('')
                }}
              >
                {t('browser.newContent')}
              </Button>
            </div>
          ) : null}
        </form>
        {selected ? (
          <div className="browser-media">
            <h3>{t('browser.media')}</h3>
            <p className="chu-mo">{t('browser.mediaHelp')}</p>
            {selected.assets.map((asset) => (
              <div className="browser-asset" key={asset.id}>
                <a href={`${base}/assets/${asset.id}`} download>
                  {asset.filename}
                </a>
                <small>{(asset.sizeBytes / 1048576).toFixed(1)} MiB</small>
                {data.canManage ? (
                  <Button
                    variant="secondary"
                    small
                    disabled={busy || locked}
                    onClick={() => {
                      void perform(async () => {
                        await request(`${base}/assets/${asset.id}`, { method: 'DELETE' })
                      })
                    }}
                  >
                    {t('browser.removeAsset')}
                  </Button>
                ) : null}
              </div>
            ))}
            {data.canManage ? (
              <label className="truong">
                <span className="nhan">{t('browser.upload')}</span>
                <input
                  type="file"
                  accept=".png,.jpg,.jpeg,.webp,.gif,.mp4,.mov,.webm"
                  multiple
                  disabled={busy || locked}
                  onChange={(e) => {
                    const files = Array.from(e.target.files ?? [])
                    e.target.value = ''
                    void perform(async () => {
                      for (const file of files) {
                        const form = new FormData()
                        form.append('file', file)
                        await request(`${base}/contents/${selected.id}/assets`, {
                          method: 'POST',
                          body: form,
                        })
                      }
                    })
                  }}
                />
              </label>
            ) : null}
          </div>
        ) : null}
      </Card>
    </div>
  )
}

function Jobs({
  data,
  base,
  busy,
  perform,
}: {
  data: BrowserOverview
  base: string
  busy: boolean
  perform: Perform
}): ReactNode {
  const { t } = useI18n()
  const [channelId, setChannel] = useState(data.channels[0]?.id ?? '')
  const [contentId, setContent] = useState(data.contents[0]?.id ?? '')
  const [kind, setKind] = useState<'publish' | 'read'>('publish')
  const [instructions, setInstructions] = useState('')
  const [key, setKey] = useState(() => crypto.randomUUID())
  const [detail, setDetail] = useState<{ job: BrowserJobView; events: BrowserJobEvent[] } | null>(null)

  async function create(run: boolean) {
    const result = await request<{ job: BrowserJobView }>(`${base}/jobs`, {
      method: 'POST',
      body: {
        channelId,
        ...(kind === 'publish' ? { contentId } : {}),
        kind,
        instructions,
        idempotencyKey: key,
      },
    })
    // Rotate only after creation is acknowledged; a lost response reuses the old key.
    setKey(crypto.randomUUID())
    setInstructions('')
    if (run) await request(`${base}/jobs/${result.job.id}/run`, { method: 'POST' })
  }

  return (
    <div className="browser-section">
      {data.canManage ? (
        <div className="browser-form-panel">
          <Card title={t('browser.createJob')} subtitle={t('browser.jobHelp')}>
            <form
              onSubmit={(e) => {
                e.preventDefault()
                void perform(() => create(false))
              }}
            >
              <div className="browser-form-grid">
                <Field label={t('browser.channels')}>
                  <select
                    aria-label={t('browser.channels')}
                    className="o-chon"
                    value={channelId}
                    onChange={(e) => setChannel(e.target.value)}
                    required
                  >
                    <option value="">{t('browser.select')}</option>
                    {data.channels.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.name} · {c.platform}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label={t('browser.kind')}>
                  <select
                    aria-label={t('browser.kind')}
                    className="o-chon"
                    value={kind}
                    onChange={(e) => setKind(e.target.value as 'publish' | 'read')}
                  >
                    <option value="publish">{t('browser.publish')}</option>
                    <option value="read">{t('browser.read')}</option>
                  </select>
                </Field>
              </div>
              {kind === 'publish' ? (
                <Field label={t('browser.content')}>
                  <select
                    aria-label={t('browser.content')}
                    className="o-chon"
                    value={contentId}
                    onChange={(e) => setContent(e.target.value)}
                    required
                  >
                    <option value="">{t('browser.select')}</option>
                    {data.contents.map((c) => (
                      <option key={c.id} value={c.id}>
                        {c.title}
                      </option>
                    ))}
                  </select>
                </Field>
              ) : null}
              <TextArea label={t('browser.instructions')} value={instructions} onChange={setInstructions} />
              <div className="hang browser-actions">
                <Button type="submit" disabled={busy || !channelId || (kind === 'publish' && !contentId)}>
                  {t('browser.createJob')}
                </Button>
                <Button
                  variant="secondary"
                  disabled={busy || !channelId || (kind === 'publish' && !contentId)}
                  onClick={() => {
                    void perform(() => create(true))
                  }}
                >
                  {t('browser.createRun')}
                </Button>
              </div>
            </form>
          </Card>
        </div>
      ) : null}
      {!data.channels.length ? <p>{t('browser.setupFirst')}</p> : null}
      <p className="chu-mo">{t('browser.notRetried')}</p>
      {!data.jobs.length ? <div className="browser-empty">{t('browser.empty')}</div> : null}
      <div className="browser-grid browser-collection">
        {data.jobs.map((j) => (
          <Card
            key={j.id}
            title={data.channels.find((c) => c.id === j.channelId)?.name ?? j.channelId}
            subtitle={t(`browser.${j.kind}`)}
            action={<span className={`browser-status browser-status--${j.status}`}>{t(`browser.${j.status}`)}</span>}
          >
            {j.contentId ? <p>{data.contents.find((c) => c.id === j.contentId)?.title}</p> : null}
            <p className="browser-pre">{j.instructions}</p>
            {j.result ? <p className="browser-pre">{j.result}</p> : null}
            {j.resultUrl ? (
              <a className="browser-url" href={j.resultUrl} target="_blank" rel="noreferrer">
                {j.resultUrl}
              </a>
            ) : null}
            <div className="hang browser-actions">
              {data.canManage && j.status === 'queued' ? (
                <Button
                  disabled={busy}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/jobs/${j.id}/run`, { method: 'POST' })
                    })
                  }}
                >
                  {t('browser.run')}
                </Button>
              ) : null}
              {data.canManage && ['queued', 'running', 'waiting_human'].includes(j.status) ? (
                <Button
                  variant="secondary"
                  disabled={busy}
                  onClick={() => {
                    void perform(async () => {
                      await request(`${base}/jobs/${j.id}/cancel`, { method: 'POST' })
                    })
                  }}
                >
                  {t('browser.cancelJob')}
                </Button>
              ) : null}
              <Button
                variant="secondary"
                onClick={() => {
                  void perform(async () => {
                    setDetail(await request(`${base}/jobs/${j.id}`))
                  })
                }}
              >
                {t('browser.events')}
              </Button>
            </div>
          </Card>
        ))}
      </div>
      <Dialog
        open={detail !== null}
        title={t('browser.jobDetail')}
        onClose={() => setDetail(null)}
        wide
      >
        {detail ? (
          <div className="cot" style={{ gap: 8 }}>
            <p style={{ margin: 0, fontFamily: 'var(--font-mono)', fontSize: 12 }}>{detail.job.id}</p>
            {detail.events.length ? (
              <ol style={{ margin: 0, paddingLeft: 20 }}>
                {detail.events.map((e) => (
                  <li key={e.id}>
                    {new Date(e.createdAt).toLocaleString()} · {e.operation} · {e.outcome}
                  </li>
                ))}
              </ol>
            ) : (
              <p style={{ margin: 0 }}>{t('browser.noEvents')}</p>
            )}
          </div>
        ) : null}
      </Dialog>
    </div>
  )
}

function RemoteDesktop({
  base,
  desktop,
  onClose,
}: {
  base: string
  desktop: BrowserDesktopView
  onClose: () => void
}): ReactNode {
  const { t } = useI18n()
  const root = `${base}/desktops/${desktop.id}`
  const [screen, setScreen] = useState('')
  const [error, setError] = useState('')
  const [text, setText] = useState('')
  const [hidden, setHidden] = useState(true)
  const [url, setUrl] = useState('https://www.google.com/')
  const [busy, setBusy] = useState(false)
  const image = useRef<HTMLImageElement>(null)
  const alive = useRef(true)
  const controlBusy = useRef(false)
  const dialog = useRef<HTMLDialogElement>(null)

  useEffect(() => {
    const node = dialog.current
    if (node && !node.open) node.showModal()
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    return () => {
      node?.close()
      document.body.style.overflow = previousOverflow
    }
  }, [])

  useEffect(() => {
    alive.current = true
    const controller = new AbortController()
    let current = ''
    let timer: number | undefined
    async function load() {
      try {
        const response = await fetch(`${root}/screen`, {
          credentials: 'same-origin',
          cache: 'no-store',
          signal: controller.signal,
        })
        if (!response.ok) throw new Error(t('browser.screenError'))
        const next = URL.createObjectURL(await response.blob())
        if (controller.signal.aborted) {
          URL.revokeObjectURL(next)
          return
        }
        const previous = current
        current = next
        setScreen(next)
        if (previous) URL.revokeObjectURL(previous)
      } catch (e) {
        if (!controller.signal.aborted) setError(e instanceof Error ? e.message : t('browser.screenError'))
      } finally {
        if (!controller.signal.aborted) {
          timer = window.setTimeout(() => {
            void load()
          }, 1500)
        }
      }
    }
    void load()
    return () => {
      alive.current = false
      controller.abort()
      if (timer) window.clearTimeout(timer)
      if (current) URL.revokeObjectURL(current)
    }
  }, [root, t])

  async function sendInput(action: BrowserHumanInput) {
    if (controlBusy.current) return
    controlBusy.current = true
    setBusy(true)
    setError('')
    try {
      await request(`${root}/input`, { method: 'POST', body: action })
    } catch (e) {
      if (alive.current) setError(e instanceof Error ? e.message : String(e))
    } finally {
      controlBusy.current = false
      if (alive.current) setBusy(false)
    }
  }

  return (
    <dialog
      ref={dialog}
      className="browser-remote"
      aria-label={t('browser.remoteTitle')}
      onCancel={(e) => {
        e.preventDefault()
        onClose()
      }}
    >
      <div className="browser-remote__body">
        <div className="hang browser-actions">
          <h2>
            {desktop.name} · {t('browser.remoteTitle')}
          </h2>
          <Button variant="secondary" onClick={onClose}>
            {t('common.close')}
          </Button>
        </div>
        <p>{t('browser.remoteHelp')}</p>
        {error ? <p role="alert">{error}</p> : null}
        <form
          className="hang browser-actions"
          onSubmit={(e) => {
            e.preventDefault()
            const normalized = normalizeRemoteUrl(url)
            if (!normalized) {
              setError(t('browser.remoteInvalidUrl'))
              return
            }
            setUrl(normalized)
            void sendInput({ operation: 'navigate', url: normalized })
          }}
        >
          <label className="browser-url-input">
            {t('browser.remoteUrl')}
            <input
              className="o-nhap"
              type="text"
              inputMode="url"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              required
            />
          </label>
          <Button type="submit" disabled={busy}>
            {t('browser.open')}
          </Button>
        </form>
        {screen ? (
          <button
            type="button"
            className="browser-screen"
            aria-label={t('browser.remoteScreen')}
            disabled={busy}
            onClick={(e) => {
              const img = image.current
              if (!img) return
              const rect = img.getBoundingClientRect()
              if (!rect.width || !rect.height || !img.naturalWidth || !img.naturalHeight) return
              if (e.clientX < rect.left || e.clientX > rect.right || e.clientY < rect.top || e.clientY > rect.bottom) return
              void sendInput({
                operation: 'click',
                x: Math.max(0, Math.round(((e.clientX - rect.left) * img.naturalWidth) / rect.width)),
                y: Math.max(0, Math.round(((e.clientY - rect.top) * img.naturalHeight) / rect.height)),
              })
            }}
          >
            <img ref={image} src={screen} alt={t('browser.remoteScreen')} draggable={false} />
          </button>
        ) : (
          <p>{t('common.loading')}</p>
        )}
        <form
          onSubmit={(e) => {
            e.preventDefault()
            const value = text
            setText('')
            void sendInput({ operation: 'text', text: value })
          }}
        >
          <Input
            label={t('browser.remoteText')}
            value={text}
            onChange={setText}
            type={hidden ? 'password' : 'text'}
          />
          <div className="hang browser-actions">
            <label className="browser-check">
              <input type="checkbox" checked={hidden} onChange={(e) => setHidden(e.target.checked)} />
              {t('browser.hideText')}
            </label>
            <Button type="submit" disabled={busy || !text}>
              {t('browser.sendText')}
            </Button>
            {(['Return', 'Tab', 'BackSpace', 'Escape'] as const).map((key) => (
              <Button
                key={key}
                variant="secondary"
                disabled={busy}
                onClick={() => {
                  void sendInput({ operation: 'key', key })
                }}
              >
                {key === 'Return' ? 'Enter' : key}
              </Button>
            ))}
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => {
                void sendInput({ operation: 'scroll', direction: 'up' })
              }}
            >
              {t('browser.up')}
            </Button>
            <Button
              variant="secondary"
              disabled={busy}
              onClick={() => {
                void sendInput({ operation: 'scroll', direction: 'down' })
              }}
            >
              {t('browser.down')}
            </Button>
          </div>
        </form>
      </div>
    </dialog>
  )
}
