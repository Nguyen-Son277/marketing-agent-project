/**
 * WordPress site connections management panel inside Company Settings.
 */
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import type { BrowserOverview, WordpressSiteView } from '@marketing-agent/shared'
import { api, ApiError, request } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import { useSession } from '../lib/session.tsx'
import { useSettingsTabActive } from './SettingsTabs.tsx'
import { ConfirmDialog, Dialog } from './Dialog.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  FormField,
  LoadingSpinner,
  SelectInput,
  TextInput,
} from './ui.tsx'

interface BridgeCapability {
  available?: boolean
  seo?: { yoast?: boolean; rankmath?: boolean }
  updraftplus?: boolean
  elementor?: boolean
}

/** Settings panel for connecting, testing, editing, and revoking WordPress sites. */
export function WordpressSettings({ companyId }: { companyId: string }): ReactNode {
  const { company } = useSession()
  const { t, formatDateTime } = useI18n()
  const tabActive = useSettingsTabActive()
  const manage = company?.role === 'owner' || company?.role === 'admin'

  const [sites, setSites] = useState<readonly WordpressSiteView[] | null>(null)
  const [channels, setChannels] = useState<BrowserOverview['channels']>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  // Dialog state
  const [dialogOpen, setDialogOpen] = useState(false)
  const [editingSite, setEditingSite] = useState<WordpressSiteView | null>(null)
  const [siteToRevoke, setSiteToRevoke] = useState<WordpressSiteView | null>(null)
  const [revoking, setRevoking] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<string | null>(null)
  const [testingSiteId, setTestingSiteId] = useState<string | null>(null)

  // Form state
  const [name, setName] = useState('')
  const [url, setUrl] = useState('')
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [environment, setEnvironment] = useState<'production' | 'staging'>('production')
  const [browserChannelId, setBrowserChannelId] = useState('')
  const [seoPlugin, setSeoPlugin] = useState<'' | 'yoast' | 'rankmath'>('')

  const reload = useCallback(async () => {
    try {
      const [sitesRes, browserRes] = await Promise.all([
        api.wordpressSites(companyId),
        request<BrowserOverview>(`/api/companies/${encodeURIComponent(companyId)}/social-browser`).catch(() => ({ channels: [] })),
      ])
      setSites(sitesRes.sites)
      setChannels(browserRes.channels || [])
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'))
    } finally {
      setLoading(false)
    }
  }, [companyId, t])

  useEffect(() => {
    setLoading(true)
    setError(null)
    setNotice(null)
    void reload()
  }, [reload])

  // Reload when tab becomes active again
  useEffect(() => {
    if (tabActive) {
      void reload()
    }
  }, [tabActive, reload])

  function resetForm(): void {
    setName('')
    setUrl('')
    setUsername('')
    setPassword('')
    setEnvironment('production')
    setBrowserChannelId('')
    setSeoPlugin('')
    setSaveError(null)
  }

  function openCreateDialog(): void {
    setEditingSite(null)
    resetForm()
    setDialogOpen(true)
  }

  function openEditDialog(site: WordpressSiteView): void {
    setEditingSite(site)
    setName(site.name)
    setUrl(site.url)
    setUsername(site.username)
    setPassword('')
    setEnvironment(site.environment === 'staging' ? 'staging' : 'production')
    setBrowserChannelId(site.browserChannelId ?? '')
    setSeoPlugin((site.seoPlugin as '' | 'yoast' | 'rankmath') ?? '')
    setSaveError(null)
    setDialogOpen(true)
  }

  function closeDialog(): void {
    setDialogOpen(false)
    setEditingSite(null)
    resetForm()
  }

  async function handleSave(): Promise<void> {
    setSaveError(null)
    if (!name.trim()) {
      setSaveError(t('settings.wordpress.form.siteName') + ' không được để trống')
      return
    }
    if (!editingSite && !url.trim()) {
      setSaveError(t('settings.wordpress.form.siteUrl') + ' không được để trống')
      return
    }
    if (!username.trim()) {
      setSaveError(t('settings.wordpress.form.username') + ' không được để trống')
      return
    }
    if (!editingSite && !password.trim()) {
      setSaveError(t('settings.wordpress.form.password') + ' không được để trống')
      return
    }

    setSaving(true)
    try {
      if (editingSite) {
        await api.updateWordpressSite(companyId, editingSite.id, {
          name: name.trim(),
          username: username.trim(),
          browserChannelId: browserChannelId || null,
          seoPlugin: seoPlugin || null,
          environment,
          ...(password ? { applicationPassword: password } : {}),
        })
        setNotice('Đã cập nhật kết nối website')
      } else {
        await api.createWordpressSite(companyId, {
          name: name.trim(),
          url: url.trim(),
          username: username.trim(),
          applicationPassword: password,
          environment,
          browserChannelId: browserChannelId || null,
          seoPlugin: seoPlugin || null,
        })
        setNotice('Đã thêm kết nối website mới')
      }
      closeDialog()
      await reload()
    } catch (cause) {
      setSaveError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setSaving(false)
    }
  }

  async function handleTest(site: WordpressSiteView): Promise<void> {
    setTestingSiteId(site.id)
    setError(null)
    setNotice(null)
    try {
      await api.testWordpressSite(companyId, site.id)
      setNotice(t('settings.wordpress.testSuccess'))
      await reload()
    } catch (cause) {
      setError(t('settings.wordpress.testFailed', { error: cause instanceof Error ? cause.message : String(cause) }))
    } finally {
      setTestingSiteId(null)
    }
  }

  async function handleConfirmRevoke(): Promise<void> {
    if (!siteToRevoke) return
    setRevoking(true)
    setError(null)
    try {
      await api.deleteWordpressSite(companyId, siteToRevoke.id)
      setNotice('Đã thu hồi kết nối website')
      setSiteToRevoke(null)
      await reload()
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause))
    } finally {
      setRevoking(false)
    }
  }

  const envOptions = [
    { value: 'production', label: t('settings.wordpress.form.envProduction') },
    { value: 'staging', label: t('settings.wordpress.form.envStaging') },
  ] as const

  const seoOptions = [
    { value: '', label: t('settings.wordpress.form.seoAuto') },
    { value: 'yoast', label: t('settings.wordpress.form.seoYoast') },
    { value: 'rankmath', label: t('settings.wordpress.form.seoRankMath') },
  ] as const

  const browserOptions = [
    { value: '', label: t('settings.wordpress.form.noBrowser') },
    ...channels.map((channel) => ({ value: channel.id, label: channel.name })),
  ]

  return (
    <Card
      title={t('settings.wordpress.title')}
      subtitle={t('settings.wordpress.subtitle')}
      action={
        manage ? (
          <Button small onClick={openCreateDialog}>
            {t('settings.wordpress.add')}
          </Button>
        ) : null
      }
    >
      {error ? <Alert tone="error">{error}</Alert> : null}
      {notice ? <Alert tone="success">{notice}</Alert> : null}

      {loading ? <LoadingSpinner label={t('common.loading')} /> : null}

      {!loading && sites?.length === 0 ? (
        <EmptyState>
          <div style={{ textAlign: 'center', padding: '16px 0' }}>
            <p style={{ fontWeight: 600, fontSize: 16, margin: '0 0 6px' }}>
              {t('settings.wordpress.empty.title')}
            </p>
            <p style={{ color: 'var(--mau-chu-mo)', margin: '0 0 16px' }}>
              {t('settings.wordpress.empty.desc')}
            </p>
            {manage && (
              <Button small onClick={openCreateDialog}>
                {t('settings.wordpress.add')}
              </Button>
            )}
          </div>
        </EmptyState>
      ) : null}

      {!loading && sites && sites.length > 0 ? (
        <div className="cot" style={{ gap: 14 }}>
          {sites.map((site) => {
            const bridge = site.capabilities?.bridge as BridgeCapability | undefined
            const channelName = channels.find((channel) => channel.id === site.browserChannelId)?.name

            return (
              <div
                key={site.id}
                style={{
                  padding: '14px 16px',
                  borderRadius: 'var(--ban-kinh)',
                  border: '1px solid var(--mau-vien)',
                  background: 'var(--mau-be-mat)',
                }}
              >
                <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 8 }}>
                  <div className="hang" style={{ gap: 8 }}>
                    <strong style={{ fontSize: 16 }}>{site.name}</strong>
                    <a
                      href={site.url}
                      target="_blank"
                      rel="noopener noreferrer"
                      style={{ fontSize: 13, color: 'var(--mau-chinh)' }}
                    >
                      {site.url} ↗
                    </a>
                    <Badge tone={site.environment === 'production' ? 'primary' : 'warning'}>
                      {site.environment === 'production'
                        ? t('settings.wordpress.form.envProduction')
                        : t('settings.wordpress.form.envStaging')}
                    </Badge>
                    <Badge tone={site.enabled ? 'success' : 'muted'}>
                      {site.enabled
                        ? t('settings.wordpress.status.enabled')
                        : t('settings.wordpress.status.revoked')}
                    </Badge>
                  </div>

                  <div className="hang" style={{ gap: 6 }}>
                    {manage && site.enabled && (
                      <>
                        <Button
                          small
                          onClick={() => void handleTest(site)}
                          loading={testingSiteId === site.id}
                          disabled={Boolean(testingSiteId)}
                        >
                          {t('settings.wordpress.test')}
                        </Button>
                        <Button small variant="secondary" onClick={() => openEditDialog(site)}>
                          {t('settings.wordpress.edit')}
                        </Button>
                        <Button small variant="danger" onClick={() => setSiteToRevoke(site)}>
                          {t('settings.wordpress.revoke')}
                        </Button>
                      </>
                    )}
                    <Button
                      small
                      variant="secondary"
                      onClick={() => {
                        navigateTo(`/wordpress?siteId=${encodeURIComponent(site.id)}`)
                      }}
                    >
                      {t('settings.wordpress.openWorkspace')}
                    </Button>
                  </div>
                </div>

                <div className="hang" style={{ gap: 16, fontSize: 13, color: 'var(--mau-chu-mo)', marginBottom: 10 }}>
                  <span>
                    <strong>Username:</strong> {site.username}
                  </span>
                  {channelName && (
                    <span>
                      <strong>Browser:</strong> {channelName}
                    </span>
                  )}
                  {site.checkedAt && (
                    <span>
                      {t('settings.wordpress.capabilities.lastChecked', {
                        time: formatDateTime(site.checkedAt),
                      })}
                    </span>
                  )}
                </div>

                {/* Capabilities pills */}
                <div className="hang" style={{ gap: 6, marginBottom: 8 }}>
                  <Badge tone={bridge?.available ? 'primary' : 'muted'}>
                    {t('settings.wordpress.capabilities.bridge')}:{' '}
                    {bridge?.available
                      ? t('settings.wordpress.capabilities.ready')
                      : t('settings.wordpress.capabilities.notDetected')}
                  </Badge>
                  {bridge?.available && (
                    <>
                      <Badge tone={bridge.seo?.yoast || bridge.seo?.rankmath ? 'success' : 'muted'}>
                        {t('settings.wordpress.capabilities.seo')}:{' '}
                        {site.seoPlugin === 'yoast'
                          ? 'Yoast SEO'
                          : site.seoPlugin === 'rankmath'
                            ? 'Rank Math'
                            : bridge.seo?.yoast
                              ? 'Yoast SEO'
                              : bridge.seo?.rankmath
                                ? 'Rank Math'
                                : t('settings.wordpress.capabilities.notDetected')}
                      </Badge>
                      <Badge tone={bridge.updraftplus ? 'success' : 'muted'}>
                        {t('settings.wordpress.capabilities.backup')}:{' '}
                        {bridge.updraftplus
                          ? t('settings.wordpress.capabilities.ready')
                          : t('settings.wordpress.capabilities.notDetected')}
                      </Badge>
                      <Badge tone={bridge.elementor ? 'success' : 'muted'}>
                        {t('settings.wordpress.capabilities.elementor')}:{' '}
                        {bridge.elementor
                          ? t('settings.wordpress.capabilities.ready')
                          : t('settings.wordpress.capabilities.notDetected')}
                      </Badge>
                    </>
                  )}
                </div>

                {/* Advanced details collapsible */}
                {site.checkedAt && (
                  <details style={{ marginTop: 6, fontSize: 12 }}>
                    <summary style={{ cursor: 'pointer', color: 'var(--mau-chu-mo)' }}>
                      {t('settings.wordpress.capabilities.raw')}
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
                      {JSON.stringify(site.capabilities, null, 2)}
                    </pre>
                  </details>
                )}
              </div>
            )
          })}
        </div>
      ) : null}

      {/* Add / Edit Dialog */}
      <Dialog
        open={dialogOpen}
        title={
          editingSite
            ? t('settings.wordpress.form.editTitle')
            : t('settings.wordpress.form.createTitle')
        }
        onClose={closeDialog}
        footer={
          <>
            <Button variant="secondary" small onClick={closeDialog} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button variant="primary" small onClick={() => void handleSave()} loading={saving}>
              {saving ? t('settings.wordpress.form.saving') : t('settings.wordpress.form.save')}
            </Button>
          </>
        }
      >
        <div className="cot" style={{ gap: 12 }}>
          {saveError && <Alert tone="error">{saveError}</Alert>}

          <FormField label={t('settings.wordpress.form.siteName')}>
            <TextInput
              value={name}
              onChange={setName}
              placeholder="VD: Blog Doanh Nghiệp"
              disabled={saving}
            />
          </FormField>

          <FormField label={t('settings.wordpress.form.siteUrl')}>
            <TextInput
              type="url"
              value={url}
              onChange={setUrl}
              placeholder="https://example.com"
              disabled={saving || Boolean(editingSite)}
            />
          </FormField>

          <FormField label={t('settings.wordpress.form.username')}>
            <TextInput
              value={username}
              onChange={setUsername}
              placeholder="admin_agent"
              disabled={saving}
            />
          </FormField>

          <FormField
            label={
              editingSite
                ? t('settings.wordpress.form.newPassword')
                : t('settings.wordpress.form.password')
            }
            hint={t('settings.wordpress.form.passwordHint')}
          >
            <TextInput
              type="password"
              value={password}
              onChange={setPassword}
              placeholder="xxxx xxxx xxxx xxxx"
              disabled={saving}
            />
          </FormField>

          <div className="luoi luoi--2">
            <FormField label={t('settings.wordpress.form.env')}>
              <SelectInput
                value={environment}
                onChange={(val) => setEnvironment(val as 'production' | 'staging')}
                options={envOptions}
                disabled={saving}
              />
            </FormField>

            <FormField label={t('settings.wordpress.form.seoPlugin')}>
              <SelectInput
                value={seoPlugin}
                onChange={(val) => setSeoPlugin(val as '' | 'yoast' | 'rankmath')}
                options={seoOptions}
                disabled={saving}
              />
            </FormField>
          </div>

          <FormField label={t('settings.wordpress.form.browserChannel')}>
            <SelectInput
              value={browserChannelId}
              onChange={setBrowserChannelId}
              options={browserOptions}
              disabled={saving}
            />
          </FormField>
        </div>
      </Dialog>

      {/* Revoke confirmation dialog */}
      <ConfirmDialog
        open={Boolean(siteToRevoke)}
        title={t('settings.wordpress.revoke.title')}
        description={
          siteToRevoke
            ? t('settings.wordpress.revoke.message', { name: siteToRevoke.name })
            : ''
        }
        confirmLabel={t('settings.wordpress.revoke.confirm')}
        danger
        busy={revoking}
        onConfirm={() => void handleConfirmRevoke()}
        onCancel={() => setSiteToRevoke(null)}
      />
    </Card>
  )
}
