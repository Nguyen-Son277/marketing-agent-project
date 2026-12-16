/**
 * WordPress operations workspace — create and monitor WordPress content, SEO,
 * Lighthouse audit, media optimization, and site admin jobs.
 */
import { useEffect, useState, useRef, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  WordpressSiteView,
  WordpressJobView,
  WordpressJobInput,
  WordpressResourceItem,
  GscPropertyView,
} from '@marketing-agent/shared'
import { api, request } from '../lib/api.ts'
import { consumeWordpressHandoff } from '../lib/handoff.ts'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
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

const PICKABLE_RESOURCES = new Set(['posts', 'pages', 'media', 'categories', 'tags'])

const ACTION_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  create: 'wordpress.action.create',
  update: 'wordpress.action.update',
  trash: 'wordpress.action.trash',
  seo: 'wordpress.action.seo',
  audit: 'wordpress.action.audit',
  optimize: 'wordpress.action.optimize',
  admin: 'wordpress.action.admin',
  restore: 'wordpress.action.restore',
}

function readSiteIdFromHash(): string {
  const hashQuery = window.location.hash.split('?')[1]
  return new URLSearchParams(hashQuery || '').get('siteId') || ''
}

export function Wordpress({ companyId }: { companyId: string }): ReactNode {
  const { company } = useSession()
  const { t } = useI18n()
  const manage = company?.role === 'owner' || company?.role === 'admin'
  const root = `/api/companies/${encodeURIComponent(companyId)}/wordpress`

  const [sites, setSites] = useState<WordpressSiteView[] | null>(null)
  const [jobs, setJobs] = useState<WordpressJobView[]>([])
  const [siteId, setSiteId] = useState(readSiteIdFromHash)
  const [gscProperties, setGscProperties] = useState<readonly GscPropertyView[]>([])

  // Task form state
  const [action, setAction] = useState<WordpressJobInput['action']>('audit')
  const [resource, setResource] = useState<WordpressJobInput['resource']>('posts')
  const [resourceId, setResourceId] = useState('')
  const [title, setTitle] = useState('')
  const [content, setContent] = useState('')
  const [status, setStatus] = useState('draft')
  const [description, setDescription] = useState('')
  const [canonical, setCanonical] = useState('')
  const [source, setSource] = useState('')
  const [urls, setUrls] = useState('')
  const [operation, setOperation] = useState('backup')
  const [target, setTarget] = useState('')
  const [postId, setPostId] = useState('')
  const [widgetId, setWidgetId] = useState('')
  const [widgetText, setWidgetText] = useState('')

  // Resource picker state
  const [resourceItems, setResourceItems] = useState<WordpressResourceItem[]>([])
  const [loadingResources, setLoadingResources] = useState(false)
  const [resourcesLoadedOnce, setResourcesLoadedOnce] = useState(false)

  const [handoffNotice, setHandoffNotice] = useState<string | null>(null)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState('')
  const [message, setMessage] = useState('')

  useEffect(() => {
    const onHashChange = () => {
      const next = readSiteIdFromHash()
      if (next) setSiteId(next)
    }
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [])

  useEffect(() => {
    const handoff = consumeWordpressHandoff(companyId)
    if (!handoff) return
    setAction('create')
    setResource(handoff.resource)
    setTitle(handoff.title)
    setContent(handoff.content)
    setStatus('draft')
    if (handoff.seoDescription) setDescription(handoff.seoDescription)
    if (handoff.canonical) setCanonical(handoff.canonical)
    setHandoffNotice(t('wordpress.handoffNotice', { source: handoff.sourceLabel || handoff.title }))
  }, [companyId, t])

  useEffect(() => {
    setResourceItems([])
    setResourcesLoadedOnce(false)
  }, [siteId, resource])

  useEffect(() => {
    let cancelled = false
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

  async function refresh() {
    const [s, j] = await Promise.all([
      api.wordpressSites(companyId),
      api.wordpressJobs(companyId),
    ])
    setSites(s.sites)
    setJobs(j.jobs)
    setSiteId((old) => old || s.sites[0]?.id || '')
  }

  useEffect(() => {
    let closed = false
    const load = () => {
      if (!closed)
        void refresh().catch((e) => {
          if (!closed) setError(e instanceof Error ? e.message : String(e))
        })
    }
    load()
    const timer = setInterval(load, 4000)
    return () => {
      closed = true
      clearInterval(timer)
    }
  }, [companyId])

  async function perform(work: () => Promise<void>) {
    setBusy(true)
    setError('')
    setMessage('')
    try {
      await work()
      await refresh()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  async function loadResourceList() {
    if (!siteId || !PICKABLE_RESOURCES.has(resource)) return
    setLoadingResources(true)
    setError('')
    try {
      const res = await api.wordpressResources(companyId, siteId, resource)
      setResourceItems(res.items)
      setResourcesLoadedOnce(true)
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setLoadingResources(false)
    }
  }

  const pendingKey = useRef<{ signature: string; key: string } | null>(null)
  function jobKey(signature: string) {
    if (pendingKey.current?.signature !== signature)
      pendingKey.current = { signature, key: crypto.randomUUID() }
    return pendingKey.current.key
  }

  const selected = sites?.find((s) => s.id === siteId)
  const linkedGsc = gscProperties.find((p) => p.wordpressSiteId === selected?.id) ?? null
  const bridge = selected?.capabilities.bridge as
    | {
        available?: boolean
        seo?: { yoast?: boolean; rankmath?: boolean }
        updraftplus?: boolean
        elementor?: boolean
      }
    | undefined
  const browserCapability = selected?.capabilities.browser as
    | { configured?: boolean }
    | undefined
  const seoAvailable =
    bridge?.seo &&
    (selected?.seoPlugin
      ? bridge.seo[selected.seoPlugin]
      : !!(bridge.seo.yoast !== bridge.seo.rankmath))
  const supportedActions = new Set([
    'audit',
    ...(bridge?.available
      ? [
          'create',
          'update',
          'trash',
          'optimize',
          'restore',
          ...(bridge.updraftplus ? ['admin'] : []),
          ...(seoAvailable ? ['seo'] : []),
        ]
      : []),
  ])

  // Keep selected action aligned with probed site capabilities unless a draft handoff is active.
  useEffect(() => {
    if (!selected) return
    if (!supportedActions.has(action) && !handoffNotice) {
      setAction('audit')
    }
  }, [selected?.id, bridge?.available, seoAvailable, bridge?.updraftplus, handoffNotice])

  const adminOperations = [
    ...(browserCapability?.configured
      ? [
          'backup',
          'restore_backup',
          ...(bridge?.elementor ? ['elementor'] : []),
        ]
      : []),
    'plugin_activate',
    'plugin_deactivate',
    'plugin_update',
    'plugin_install',
    'plugin_delete',
    'theme_activate',
    'theme_update',
    'theme_install',
    'theme_delete',
  ]

  const getActionLabel = (act: string): string => {
    const key = ACTION_LABEL_KEY[act]
    return key ? t(key) : act
  }

  const siteOptions = (sites || []).map((s) => ({
    value: s.id,
    label: `${s.name} (${s.environment})${!s.enabled ? ` · ${t('wordpress.status.revoked')}` : ''}`,
  }))

  const actionOptions = Object.keys(ACTION_LABEL_KEY)
    .filter((key) => supportedActions.has(key))
    .map((key) => ({ value: key, label: getActionLabel(key) }))

  const resourceOptions = [
    { value: 'pages', label: t('wordpress.resource.pages') },
    { value: 'posts', label: t('wordpress.resource.posts') },
    { value: 'media', label: t('wordpress.resource.media') },
    { value: 'categories', label: t('wordpress.resource.categories') },
    { value: 'tags', label: t('wordpress.resource.tags') },
    { value: 'templates', label: t('wordpress.resource.templates') },
    { value: 'template-parts', label: t('wordpress.resource.template-parts') },
  ] as const

  const statusOptions = [
    { value: 'draft', label: t('wordpress.status.draft') },
    { value: 'publish', label: t('wordpress.status.publish') },
    { value: 'private', label: t('wordpress.status.private') },
  ] as const

  const adminOptions = adminOperations.map((op) => ({ value: op, label: op }))

  return (
    <PageContainer wide>
      <PageHeader description={t('wordpress.subtitle')}>
        {t('wordpress.title')}
      </PageHeader>

      {handoffNotice ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="info">{handoffNotice}</Alert>
        </div>
      ) : null}
      {error && <Alert tone="error">{error}</Alert>}
      {message && <Alert tone="info">{message}</Alert>}
      {selected ? (
        <div
          className="hang"
          style={{
            justifyContent: 'space-between',
            alignItems: 'center',
            marginBottom: 12,
            padding: '8px 12px',
            borderRadius: 8,
            border: '1px solid var(--mau-vien)',
            background: 'var(--mau-nen-phu)',
            fontSize: 13,
            flexWrap: 'wrap',
            gap: 8,
          }}
        >
          <span>
            📈{' '}
            {linkedGsc
              ? t('gsc.crossLink.banner', { label: linkedGsc.label })
              : t('gsc.crossLink.connectBanner')}
          </span>
          <Button
            small
            variant="secondary"
            onClick={() => {
              window.location.hash = linkedGsc
                ? `#/search-console?property=${encodeURIComponent(linkedGsc.id)}`
                : '#/search-console?tab=setup'
            }}
          >
            {t('gsc.crossLink.open')}
          </Button>
        </div>
      ) : null}

      {sites === null ? (
        <LoadingSpinner label={t('common.loading')} />
      ) : sites.length === 0 ? (
        <Card>
          <EmptyState>
            <div style={{ textAlign: 'center', padding: '16px 0' }}>
              <p style={{ fontWeight: 650, fontSize: 16, margin: '0 0 6px' }}>
                {t('wordpress.emptyTitle')}
              </p>
              <p style={{ color: 'var(--mau-chu-mo)', margin: '0 0 16px' }}>
                {t('wordpress.emptyBody')}
              </p>
              <Button
                variant="primary"
                onClick={() => {
                  window.location.hash = '#/cai-dat?tab=wordpress'
                }}
              >
                {t('wordpress.openSettings')}
              </Button>
            </div>
          </EmptyState>
        </Card>
      ) : (
        <>
          {/* Site Selector Toolbar */}
          <Card>
            <div
              className="hang"
              style={{
                justifyContent: 'space-between',
                alignItems: 'center',
                gap: 12,
              }}
            >
              <div
                className="hang"
                style={{ gap: 10, flex: 1, minWidth: 260, alignItems: 'center' }}
              >
                <span style={{ fontWeight: 600, fontSize: 14 }}>{t('wordpress.websiteLabel')}</span>
                <div style={{ minWidth: 220, maxWidth: 320 }}>
                  <SelectInput
                    value={siteId}
                    onChange={setSiteId}
                    options={siteOptions}
                  />
                </div>

                {selected && (
                  <div className="hang" style={{ gap: 6 }}>
                    <a
                      href={selected.url}
                      target="_blank"
                      rel="noopener noreferrer"
                      style={{ fontSize: 13, color: 'var(--mau-chinh)' }}
                    >
                      {selected.url} ↗
                    </a>
                    <Badge tone={selected.environment === 'production' ? 'primary' : 'warning'}>
                      {selected.environment === 'production'
                        ? t('wordpress.env.production')
                        : t('wordpress.env.staging')}
                    </Badge>
                    <Badge tone={selected.enabled ? 'success' : 'muted'}>
                      {selected.enabled ? t('wordpress.status.active') : t('wordpress.status.revoked')}
                    </Badge>
                    {bridge?.available && (
                      <Badge tone="success">{t('wordpress.bridgeReady')}</Badge>
                    )}
                  </div>
                )}
              </div>

              <div className="hang" style={{ gap: 8 }}>
                {manage && selected?.enabled && (
                  <Button
                    small
                    onClick={() =>
                      void perform(async () => {
                        await api.testWordpressSite(companyId, selected.id)
                        setMessage(t('wordpress.testSuccess'))
                      })
                    }
                    disabled={busy}
                  >
                    {t('wordpress.testConnection')}
                  </Button>
                )}
                <Button
                  small
                  variant="secondary"
                  onClick={() => {
                    window.location.hash = '#/cai-dat?tab=wordpress'
                  }}
                >
                  {t('wordpress.manageSettings')}
                </Button>
              </div>
            </div>
          </Card>

          {/* Task Execution Form */}
          {manage && selected?.enabled && (
            <Card title={t('wordpress.taskCardTitle', { site: selected.name })}>
              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  void perform(async () => {
                    if (!supportedActions.has(action))
                      throw new Error(t('wordpress.unsupportedError'))
                    const data: Record<string, unknown> =
                      action === 'seo'
                        ? {
                            ...(title ? { title } : {}),
                            ...(description ? { description } : {}),
                            ...(canonical ? { canonical } : {}),
                          }
                        : action === 'admin'
                          ? {
                              operation,
                              ...(target ? { target } : {}),
                              ...(operation === 'elementor'
                                ? {
                                    values: {
                                      postId: Number(postId),
                                      widgetId,
                                      text: widgetText,
                                    },
                                  }
                                : {}),
                            }
                          : action === 'optimize'
                            ? { alt_text: description }
                            : action === 'trash' ||
                                action === 'restore' ||
                                action === 'audit'
                              ? {}
                              : {
                                  ...(title ? { title } : {}),
                                  ...(content ? { content } : {}),
                                  status,
                                }
                    const result = await request<{ job: WordpressJobView }>(
                      `${root}/jobs`,
                      {
                        method: 'POST',
                        body: {
                          siteId,
                          action,
                          resource,
                          ...(resourceId
                            ? { resourceId: Number(resourceId) || resourceId }
                            : {}),
                          data,
                          ...(source ? { sourceJobId: source } : {}),
                          ...(urls.trim()
                            ? {
                                urls: urls
                                  .split('\n')
                                  .map((u) => u.trim())
                                  .filter(Boolean),
                              }
                            : {}),
                          idempotencyKey: jobKey(
                            JSON.stringify({
                              siteId,
                              action,
                              resource,
                              resourceId,
                              data,
                              source,
                              urls,
                            }),
                          ),
                        },
                      },
                    )
                    pendingKey.current = null
                    setHandoffNotice(null)
                    setMessage(t('wordpress.jobCreated', { id: result.job.id }))
                  })
                }}
                className="cot"
                style={{ gap: 12, maxWidth: 840 }}
              >
                <div className="luoi luoi--2">
                  <FormField label={t('wordpress.actionLabel')}>
                    <SelectInput
                      value={supportedActions.has(action) ? action : 'audit'}
                      onChange={(val) => {
                        const act = val as WordpressJobInput['action']
                        setAction(act)
                        if (act === 'optimize') setResource('media')
                      }}
                      options={actionOptions}
                    />
                  </FormField>

                  <FormField label={t('wordpress.resourceLabel')}>
                    <SelectInput
                      value={resource}
                      onChange={(val) =>
                        setResource(val as WordpressJobInput['resource'])
                      }
                      options={resourceOptions}
                    />
                  </FormField>
                </div>

                {['update', 'seo', 'trash', 'optimize'].includes(action) && (
                  <div className="cot" style={{ gap: 8 }}>
                    {PICKABLE_RESOURCES.has(resource) ? (
                      <FormField label={t('wordpress.resourcePickerLabel')}>
                        <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
                          <Button
                            small
                            variant="secondary"
                            loading={loadingResources}
                            disabled={busy}
                            onClick={() => void loadResourceList()}
                          >
                            {t('wordpress.resourcePickerLoad')}
                          </Button>
                          {resourceItems.length > 0 ? (
                            <div style={{ flex: '1 1 260px' }}>
                              <SelectInput
                                value={resourceId}
                                onChange={(val) => {
                                  setResourceId(val)
                                  const picked = resourceItems.find((item) => String(item.id) === val)
                                  if (picked) {
                                    if (!title && picked.title) setTitle(picked.title)
                                    if (!canonical && picked.link) setCanonical(picked.link)
                                  }
                                }}
                                options={[
                                  { value: '', label: t('wordpress.resourcePickerPlaceholder') },
                                  ...resourceItems.map((item) => ({
                                    value: String(item.id),
                                    label: `#${item.id} · ${item.title || item.slug} (${item.status})`,
                                  })),
                                ]}
                              />
                            </div>
                          ) : resourcesLoadedOnce ? (
                            <span style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                              {t('wordpress.resourcePickerEmpty')}
                            </span>
                          ) : null}
                        </div>
                      </FormField>
                    ) : null}

                    <FormField label={t('wordpress.resourceIdLabel')}>
                      <TextInput
                        value={resourceId}
                        onChange={setResourceId}
                        placeholder={t('wordpress.resourceIdPlaceholder')}
                      />
                    </FormField>
                  </div>
                )}

                {['create', 'update', 'seo'].includes(action) && (
                  <FormField label={t('wordpress.titleLabel')}>
                    <TextInput
                      value={title}
                      onChange={setTitle}
                      placeholder={t('wordpress.titlePlaceholder')}
                    />
                  </FormField>
                )}

                {['create', 'update'].includes(action) && (
                  <>
                    <FormField label={t('wordpress.contentLabel')}>
                      <TextAreaInput
                        value={content}
                        onChange={setContent}
                        rows={8}
                        placeholder={t('wordpress.contentPlaceholder')}
                      />
                    </FormField>

                    <FormField label={t('wordpress.statusLabel')}>
                      <SelectInput
                        value={status}
                        onChange={setStatus}
                        options={statusOptions}
                      />
                    </FormField>
                  </>
                )}

                {['seo', 'optimize'].includes(action) && (
                  <FormField
                    label={action === 'seo' ? t('wordpress.seoDescriptionLabel') : t('wordpress.altTextLabel')}
                  >
                    <TextInput
                      value={description}
                      onChange={setDescription}
                      placeholder={
                        action === 'seo'
                          ? t('wordpress.seoDescriptionPlaceholder')
                          : t('wordpress.altTextPlaceholder')
                      }
                    />
                  </FormField>
                )}

                {action === 'seo' && (
                  <FormField label={t('wordpress.canonicalLabel')}>
                    <TextInput
                      type="url"
                      value={canonical}
                      onChange={setCanonical}
                      placeholder="https://example.com/canonical-url"
                    />
                  </FormField>
                )}

                {['restore', 'optimize'].includes(action) && (
                  <FormField label={t('wordpress.sourceJobLabel')}>
                    <TextInput
                      value={source}
                      onChange={setSource}
                      placeholder={t('wordpress.sourceJobPlaceholder')}
                    />
                  </FormField>
                )}

                {action === 'audit' && (
                  <FormField
                    label={t('wordpress.auditUrlsLabel')}
                    hint={t('wordpress.auditUrlsHint', { url: selected.url })}
                  >
                    <TextAreaInput
                      value={urls}
                      onChange={setUrls}
                      placeholder={selected.url}
                      rows={4}
                    />
                  </FormField>
                )}

                {action === 'admin' && (
                  <div className="cot" style={{ gap: 10 }}>
                    {!browserCapability?.configured ? (
                      <Alert tone="warning">
                        <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                          <span>{t('wordpress.browserMissingHint')}</span>
                          <Button
                            small
                            variant="secondary"
                            onClick={() => {
                              window.location.hash = '#/trinh-duyet-xa-hoi?tab=channels'
                            }}
                          >
                            {t('wordpress.setupBrowserBtn')}
                          </Button>
                        </div>
                      </Alert>
                    ) : null}

                    <div className="luoi luoi--2">
                      <FormField label={t('wordpress.adminOpLabel')}>
                        <SelectInput
                          value={operation}
                          onChange={setOperation}
                          options={adminOptions}
                        />
                      </FormField>

                      <FormField label={t('wordpress.adminTargetLabel')}>
                        <TextInput
                          value={target}
                          onChange={setTarget}
                          placeholder={t('wordpress.adminTargetPlaceholder')}
                        />
                      </FormField>
                    </div>

                    {operation === 'elementor' && (
                      <div className="luoi luoi--3">
                        <FormField label={t('wordpress.elementorPostId')}>
                          <TextInput
                            value={postId}
                            onChange={setPostId}
                            placeholder="Post ID"
                          />
                        </FormField>
                        <FormField label={t('wordpress.elementorWidgetId')}>
                          <TextInput
                            value={widgetId}
                            onChange={setWidgetId}
                            placeholder="Widget ID"
                          />
                        </FormField>
                        <FormField label={t('wordpress.elementorText')}>
                          <TextInput
                            value={widgetText}
                            onChange={setWidgetText}
                            placeholder={t('wordpress.elementorTextPlaceholder')}
                          />
                        </FormField>
                      </div>
                    )}

                    <p style={{ fontSize: 13, color: 'var(--mau-chu-mo)', margin: '4px 0' }}>
                      {t('wordpress.backupHint')}
                    </p>
                  </div>
                )}

                {!supportedActions.has(action) && (
                  <Alert tone="warning">{t('wordpress.unsupportedWarning')}</Alert>
                )}

                <div>
                  <Button
                    type="submit"
                    variant="primary"
                    disabled={
                      busy ||
                      !supportedActions.has(action) ||
                      (action === 'admin' && !adminOperations.includes(operation))
                    }
                    loading={busy}
                  >
                    {t('wordpress.submitJob')}
                  </Button>
                </div>
              </form>
            </Card>
          )}

          {/* Job History Card */}
          <Card title={t('wordpress.historyTitle')}>
            {jobs.filter((j) => !siteId || j.siteId === siteId).length === 0 ? (
              <p style={{ color: 'var(--mau-chu-mo)', fontStyle: 'italic', margin: 0 }}>
                {t('wordpress.historyEmpty')}
              </p>
            ) : null}

            {jobs
              .filter((j) => !siteId || j.siteId === siteId)
              .map((job) => {
                const statusTone: BadgeTone =
                  job.status === 'completed' || job.status === 'succeeded'
                    ? 'success'
                    : job.status === 'running'
                      ? 'primary'
                      : job.status === 'failed'
                        ? 'error'
                        : job.status === 'awaiting_approval' || job.status === 'waiting_human'
                          ? 'warning'
                          : 'muted'

                return (
                  <div
                    key={job.id}
                    style={{
                      padding: 14,
                      borderBottom: '1px solid var(--mau-vien)',
                    }}
                  >
                    <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
                      <div className="hang" style={{ gap: 8, alignItems: 'center' }}>
                        <strong style={{ fontSize: 15 }}>
                          {getActionLabel(job.action)}
                        </strong>
                        <Badge tone={statusTone}>{job.status}</Badge>
                      </div>
                      <small style={{ color: 'var(--mau-chu-mo)', fontFamily: 'var(--font-mono)' }}>
                        {job.id}
                      </small>
                    </div>

                    {job.error && (
                      <p style={{ color: 'var(--mau-loi)', margin: '4px 0', fontSize: 13 }}>
                        {job.error}
                      </p>
                    )}

                    <div className="hang" style={{ gap: 8, marginTop: 8, alignItems: 'center' }}>
                      {manage &&
                        job.status === 'awaiting_approval' &&
                        job.approvalHash && (
                          <Button
                            small
                            disabled={busy}
                            onClick={() =>
                              void perform(async () => {
                                await api.approveWordpressJob(companyId, job.id, job.approvalHash!)
                              })
                            }
                          >
                            {t('wordpress.approveDelete')}
                          </Button>
                        )}

                      {manage &&
                        ['queued', 'running', 'awaiting_approval', 'waiting_human'].includes(job.status) && (
                          <Button
                            small
                            variant="secondary"
                            disabled={busy}
                            onClick={() =>
                              void perform(async () => {
                                await api.cancelWordpressJob(companyId, job.id)
                              })
                            }
                          >
                            {t('common.cancel')}
                          </Button>
                        )}

                      {job.status === 'waiting_human' && (
                        <a
                          href="#/trinh-duyet-xa-hoi?tab=jobs"
                          style={{ fontSize: 13, color: 'var(--mau-chinh)', fontWeight: 600 }}
                        >
                          {t('wordpress.openBrowserWorker')}
                        </a>
                      )}
                    </div>

                    {/* Screenshot comparison */}
                    {Boolean(job.result) && typeof job.result === 'object' && (
                      <div className="hang" style={{ gap: 12, marginTop: 10, flexWrap: 'wrap' }}>
                        {['before', 'after'].map((key) => {
                          const result = job.result as {
                            before?: string
                            after?: string
                            _ma_verification?: {
                              beforeCapture?: { image?: string }
                              afterCapture?: { image?: string }
                            }
                          }
                          const data =
                            key === 'before'
                              ? (result.before ??
                                result._ma_verification?.beforeCapture?.image)
                              : (result.after ??
                                result._ma_verification?.afterCapture?.image)
                          return typeof data === 'string' &&
                            /^[A-Za-z0-9+/=]+$/.test(data) &&
                            data.length > 2000 ? (
                            <figure
                              key={key}
                              style={{
                                margin: 0,
                                border: '1px solid var(--mau-vien)',
                                borderRadius: 'var(--ban-kinh-nho)',
                                overflow: 'hidden',
                                background: 'var(--mau-be-mat)',
                              }}
                            >
                              <figcaption
                                style={{
                                  padding: '4px 8px',
                                  fontSize: 12,
                                  fontWeight: 600,
                                  background: 'var(--mau-nen)',
                                  borderBottom: '1px solid var(--mau-vien)',
                                }}
                              >
                                {key === 'before' ? t('wordpress.beforeChange') : t('wordpress.afterChange')}
                              </figcaption>
                              <img
                                src={`data:image/jpeg;base64,${data}`}
                                alt={key === 'before' ? t('wordpress.beforeChange') : t('wordpress.afterChange')}
                                style={{ maxWidth: 360, width: '100%', display: 'block' }}
                              />
                            </figure>
                          ) : null
                        })}
                      </div>
                    )}

                    <details style={{ marginTop: 8, fontSize: 12 }}>
                      <summary style={{ cursor: 'pointer', color: 'var(--mau-chu-mo)' }}>
                        {t('wordpress.detailsSummary')}
                      </summary>
                      <pre
                        style={{
                          margin: '6px 0 0',
                          padding: 10,
                          borderRadius: 'var(--ban-kinh-nho)',
                          background: 'var(--mau-nen)',
                          fontSize: 12,
                          whiteSpace: 'pre-wrap',
                          overflowWrap: 'anywhere',
                        }}
                      >
                        {JSON.stringify(
                          {
                            input: job.input,
                            snapshot: job.snapshot,
                            result: job.result,
                          },
                          (k, v) =>
                            ['before', 'after', 'image'].includes(k) &&
                            typeof v === 'string' &&
                            v.length > 2000
                              ? t('wordpress.screenshotRedacted')
                              : k === 'file_base64'
                                ? t('wordpress.imageDataRedacted')
                                : v,
                          2,
                        )}
                      </pre>
                    </details>
                  </div>
                )
              })}
          </Card>
        </>
      )}
    </PageContainer>
  )
}
