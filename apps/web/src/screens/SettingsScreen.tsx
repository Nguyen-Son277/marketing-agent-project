/**
 * Company Settings screen — infrastructure configuration for LLM providers,
 * API keys, model catalog, tier routes, knowledge classification model,
 * external integrations, WordPress sites, and operational cost/step limits.
 *
 * Each tab fetches its own data independently so a failure in one subsystem
 * never blocks the rest of the settings screen. API keys are strictly
 * write-only and never returned in plaintext after creation.
 */
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import type {
  IntegrationKind,
  IntegrationView,
  ModelOptionView,
  ModelRouteView,
  ModelTier,
  ProviderKeyView,
  ProviderKind,
  ProviderView,
} from '@marketing-agent/shared'
import {
  INTEGRATION_KINDS,
  MODEL_TIERS,
  PROVIDER_KINDS,
} from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api, ApiError } from '../lib/api.ts'
import { buildFirecrawlConfig } from '../lib/firecrawl-form.ts'
import { navigateTo } from '../lib/router.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import { useSettingsNotifications } from '../lib/settings-notifications.ts'
import { ConfirmDialog, Dialog } from '../components/Dialog.tsx'
import { ModelPickerDialog } from '../components/ModelPickerDialog.tsx'
import { KnowledgeModelSettings } from '../components/KnowledgeModelSettings.tsx'
import { McpAccessSettings } from '../components/McpAccessSettings.tsx'
import { ModelPricingDialog } from '../components/ModelPricingDialog.tsx'
import { WordpressSettings } from '../components/WordpressSettings.tsx'
import {
  SettingsTabs,
  useSettingsTabActive,
} from '../components/SettingsTabs.tsx'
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
  TextInput,
} from '../components/ui.tsx'

/** Proper provider protocol names left untranslated across locales. */
const PROVIDER_KIND_LABEL: Readonly<Record<ProviderKind, string>> = {
  openai_compatible: 'OpenAI-compatible',
  anthropic: 'Anthropic',
}

const KEY_USAGE_MODE_LABEL: Readonly<Record<ProviderView['keyUsageMode'], MessageKey>> = {
  failover: 'settings.providers.keyUsageMode.failover',
  round_robin: 'settings.providers.keyUsageMode.roundRobin',
}

/** Translation keys for every supported external integration kind. */
const INTEGRATION_KIND_LABEL: Readonly<Record<IntegrationKind, MessageKey>> = {
  firecrawl: 'settings.integrationKind.firecrawl',
  'google-search-console': 'settings.integrationKind.googleSearchConsole',
  'google-analytics': 'settings.integrationKind.googleAnalytics',
  'google-sheets': 'settings.integrationKind.googleSheets',
  meta: 'settings.integrationKind.meta',
  linkedin: 'settings.integrationKind.linkedin',
  'google-ads': 'settings.integrationKind.googleAds',
  'email-smtp': 'settings.integrationKind.emailSmtp',
  'email-imap': 'settings.integrationKind.emailImap',
}

/** Shared model tier translation keys matching the Agent Team screen. */
const TIER_LABEL_KEY: Readonly<Record<ModelTier, MessageKey>> = {
  light: 'modelTier.light',
  standard: 'modelTier.standard',
  deep: 'modelTier.deep',
}

function isProviderKind(value: string): value is ProviderKind {
  return (PROVIDER_KINDS as readonly string[]).includes(value)
}

function isIntegrationKind(value: string): value is IntegrationKind {
  return (INTEGRATION_KINDS as readonly string[]).includes(value)
}

function isModelTier(value: string): value is ModelTier {
  return (MODEL_TIERS as readonly string[]).includes(value)
}

/** Parse a numeric form string supporting comma decimal separators; invalid input defaults to 0. */
function parseDecimalInput(value: string): number {
  const num = Number(value.trim().replace(',', '.'))
  return Number.isFinite(num) ? num : 0
}

function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('settings.needsConfigurationHint')}` : null}
    </Alert>
  )
}

/** Shared loading and retryable error state header for settings tab panels. */
function SectionStatus({
  loading,
  error,
  reload,
}: {
  loading: boolean
  error: ApiError | null
  reload: () => void
}): ReactNode {
  const { t } = useI18n()
  if (loading) return <LoadingSpinner label={t('common.loading')} />
  if (error) {
    return (
      <div>
        <ScreenErrorAlert error={error} />
        <div style={{ marginTop: 10 }}>
          <Button variant="secondary" small onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </div>
    )
  }
  return null
}

/* --------------------------------------------------------------- providers */

/** Settings panel for managing LLM providers and opening per-provider key drawers. */
function ProvidersSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const tabActive = useSettingsTabActive()
  const { t, formatNumber } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const [providers, setProviders] = useState<readonly ProviderView[] | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [editingId, setEditingId] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [kind, setKind] = useState<ProviderKind>('openai_compatible')
  const [keyUsageMode, setKeyUsageMode] = useState<ProviderView['keyUsageMode']>('failover')
  const [baseUrl, setBaseUrl] = useState('')
  const [apiKey, setApiKey] = useState('')
  const [apiKeyLabel, setApiKeyLabel] = useState('')
  const [enabled, setEnabled] = useState(true)
  /** Provider whose API key management panel is currently expanded. */
  const [expandedProviderId, setExpandedProviderId] = useState<string | null>(null)

  /** Shared create/edit provider modal visibility. */
  const [dialogOpen, setDialogOpen] = useState(false)
  /** Provider awaiting delete confirmation; `null` closes the confirm dialog. */
  const [providerToDelete, setProviderToDelete] = useState<ProviderView | null>(null)
  const [deleting, setDeleting] = useState(false)

  const [saving, setSaving] = useState(false)
  /** Inline validation error displayed inside the provider dialog. */
  const [saveError, setSaveError] = useState<string | null>(null)

  const [testingId, setTestingId] = useState<string | null>(null)

  useEffect(() => {
    if (!tabActive) return
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .providers(companyId)
      .then((result) => {
        if (!cancelled) setProviders(result.providers)
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(
          cause instanceof ApiError
            ? cause
            : new ApiError(0, 'network', t('common.cannotConnectServer')),
        )
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, tabActive, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  function openEdit(provider: ProviderView): void {
    setEditingId(provider.id)
    setName(provider.name)
    setKind(provider.kind)
    setKeyUsageMode(provider.keyUsageMode)
    setBaseUrl(provider.baseUrl)
    setApiKey('')
    setApiKeyLabel('')
    setEnabled(provider.enabled)
    setSaveError(null)
    setDialogOpen(true)
  }

  /** Open the provider modal with a clean form for creating a new provider. */
  function openCreate(): void {
    resetForm()
    setDialogOpen(true)
  }

  /** Clear form fields without closing the dialog. */
  function resetForm(): void {
    setEditingId(null)
    setName('')
    setKind('openai_compatible')
    setKeyUsageMode('failover')
    setBaseUrl('')
    setApiKey('')
    setApiKeyLabel('')
    setEnabled(true)
    setSaveError(null)
  }

  /** Close the modal and wipe draft values so reopening never leaks prior entries. */
  function closeDialog(): void {
    setDialogOpen(false)
    resetForm()
  }

  /** Delete the confirmed provider along with its keys, models, and dependent routes. */
  async function confirmDelete(): Promise<void> {
    const provider = providerToDelete
    if (!provider) return

    setDeleting(true)
    const finish = begin('provider.delete')
    try {
      await api.deleteProvider(companyId, provider.id)
      if (expandedProviderId === provider.id) setExpandedProviderId(null)
      finish('success')
      reload()
    } catch {
      finish('error')
    } finally {
      setDeleting(false)
      setProviderToDelete(null)
    }
  }

  async function save(): Promise<void> {
    setSaveError(null)

    if (name.trim().length === 0 || baseUrl.trim().length === 0) {
      setSaveError(t('settings.providers.needNameAndBaseUrl'))
      return
    }
    setSaving(true)
    const finish = begin('provider.save')
    try {
      if (editingId) {
        // Editing a provider does not alter API keys; keys are managed in the sub-panel.
        await api.updateProvider(companyId, editingId, {
          name: name.trim(),
          kind,
          keyUsageMode,
          baseUrl: baseUrl.trim(),
          enabled,
        })
        finish('success')
      } else {
        await api.createProvider(companyId, {
          name: name.trim(),
          kind,
          keyUsageMode,
          baseUrl: baseUrl.trim(),
          enabled,
          ...(apiKey.length > 0
            ? {
                apiKey,
                ...(apiKeyLabel.trim().length > 0
                  ? { apiKeyLabel: apiKeyLabel.trim() }
                  : {}),
              }
            : {}),
        })
        finish('success')
      }
      closeDialog()
      reload()
    } catch {
      finish('error')
    } finally {
      setSaving(false)
    }
  }

  async function testProvider(provider: ProviderView): Promise<void> {
    setTestingId(provider.id)
    const finish = begin('provider.test')
    try {
      const result = await api.testProvider(companyId, provider.id)
      finish(result.ok ? 'success' : 'error')
    } catch {
      finish('error')
    } finally {
      setTestingId(null)
    }
  }

  return (
    <Card
      title={t('settings.providers.title')}
      subtitle={t('settings.providers.subtitle')}
    >
      <SectionStatus loading={loading} error={error} reload={reload} />

      <div className="hang" style={{ marginBottom: 10 }}>
        <Button small onClick={openCreate} disabled={!canManage}>
          {t('settings.providers.add')}
        </Button>
      </div>

      {providers && providers.length === 0 ? (
        <EmptyState>{t('settings.providers.empty')}</EmptyState>
      ) : null}

      {providers && providers.length > 0 ? (
        <div
          className="settings-table"
          role="region"
          aria-label={t('settings.providers.title')}
          tabIndex={0}
        >
          <table className="bang">
            <thead>
              <tr>
                <th>{t('settings.providers.table.name')}</th>
                <th>{t('settings.providers.table.kind')}</th>
                <th>{t('settings.providers.table.baseUrl')}</th>
                <th>{t('settings.providers.table.apiKey')}</th>
                <th>{t('settings.providers.table.models')}</th>
                <th>{t('settings.providers.table.status')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {providers.map((provider) => (
                <tr key={provider.id}>
                  <td>
                    <strong>{provider.name}</strong>
                    {provider.isGlobal ? (
                      <div>
                        <Badge tone="muted">{t('settings.providers.global')}</Badge>
                      </div>
                    ) : null}
                  </td>
                  <td>{PROVIDER_KIND_LABEL[provider.kind]}</td>
                  <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                    {provider.baseUrl}
                  </td>
                  <td>
                    {provider.apiKeyConfigured ? (
                      <>
                        <Badge tone="success">
                          {t('settings.providers.keys.title', {
                            count: formatNumber(provider.keys.length),
                          })}
                        </Badge>
                        {provider.apiKeyHint ? (
                          <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                            {t('settings.providers.keyHint', {
                              hint: provider.apiKeyHint,
                            })}
                          </div>
                        ) : null}
                      </>
                    ) : (
                      <Badge tone="warning">
                        {t('settings.providers.keyMissing')}
                      </Badge>
                    )}
                  </td>
                  <td className="so">{formatNumber(provider.models.length)}</td>
                  <td>
                    {provider.enabled ? (
                      <Badge tone="success">{t('settings.providers.enabled')}</Badge>
                    ) : (
                      <Badge tone="muted">{t('settings.providers.disabled')}</Badge>
                    )}
                  </td>
                  <td>
                    <div className="hang" style={{ gap: 6 }}>
                      <Button variant="secondary" small onClick={() => openEdit(provider)} disabled={!canManage}>
                        {t('common.edit')}
                      </Button>
                      <Button
                        variant="secondary"
                        small
                        disabled={!canManage}
                        onClick={() =>
                          setExpandedProviderId((current) =>
                            current === provider.id ? null : provider.id,
                          )
                        }
                      >
                        {t('settings.providers.keys.title', {
                          count: formatNumber(provider.keys.length),
                        })}
                      </Button>
                      <Button
                        variant="secondary"
                        small
                        disabled={!canManage}
                        onClick={() => void testProvider(provider)}
                        loading={testingId === provider.id}
                      >
                        {t('settings.providers.test')}
                      </Button>
                      <Button
                        variant="danger"
                        small
                        disabled={!canManage}
                        onClick={() => setProviderToDelete(provider)}
                      >
                        {t('settings.providers.delete')}
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}

      {(providers ?? []).map((provider) =>
        expandedProviderId === provider.id ? (
          <ProviderKeysSection
            key={provider.id}
            companyId={companyId}
            provider={provider}
            onChanged={reload}
          />
        ) : null,
      )}

      {/* Single dialog serves both create and edit modes, keyed by `editingId`. */}
      <Dialog
        open={dialogOpen}
        title={
          editingId
            ? t('settings.providers.form.editTitle')
            : t('settings.providers.form.createTitle')
        }
        onClose={closeDialog}
        footer={
          <>
            <Button variant="secondary" small onClick={closeDialog} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button small onClick={() => void save()} loading={saving}>
              {editingId
                ? t('settings.providers.form.submitEdit')
                : t('settings.providers.form.submitCreate')}
            </Button>
          </>
        }
      >
        <div className="cot" style={{ gap: 10 }}>
          <div className="luoi luoi--2">
            <TextInput
              value={name}
              onChange={setName}
              placeholder={t('settings.providers.form.namePlaceholder')}
            />
            <SelectInput
              value={kind}
              onChange={(value) => {
                if (isProviderKind(value)) setKind(value)
              }}
              options={PROVIDER_KINDS.map((item) => ({
                value: item,
                label: PROVIDER_KIND_LABEL[item],
              }))}
            />
            <TextInput
              value={baseUrl}
              onChange={setBaseUrl}
              placeholder={t('settings.providers.form.baseUrlPlaceholder')}
            />
            {/* Only prompt for an initial API key when creating; existing keys live in the keys panel. */}
            {editingId === null ? (
              <>
                <TextInput
                  value={apiKeyLabel}
                  onChange={setApiKeyLabel}
                  placeholder={t('settings.providers.keys.labelPlaceholder')}
                />
                <TextInput
                  value={apiKey}
                  onChange={setApiKey}
                  type="password"
                  visibilityResetKey={dialogOpen}
                  placeholder={t('settings.providers.keys.keyPlaceholder')}
                />
              </>
            ) : null}
          </div>
          <label className="truong">
            <span className="nhan">
              {t('settings.providers.keyUsageMode.label')}
            </span>
            <SelectInput
              value={keyUsageMode}
              onChange={(value) => {
                if (value === 'failover' || value === 'round_robin') {
                  setKeyUsageMode(value)
                }
              }}
              options={[
                { value: 'failover', label: t(KEY_USAGE_MODE_LABEL.failover) },
                {
                  value: 'round_robin',
                  label: t(KEY_USAGE_MODE_LABEL.round_robin),
                },
              ]}
              disabled={saving}
            />
          </label>
          <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
            {t('settings.providers.keyUsageMode.hint')}
          </p>
          <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
            {t('settings.providers.keyUsageMode.rateLimitNote')}
          </p>
          <label className="hang" style={{ gap: 6, fontSize: 14 }}>
            <input
              type="checkbox"
              checked={enabled}
              onChange={(event) => setEnabled(event.target.checked)}
            />
            {t('settings.providers.form.enable')}
          </label>
          <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
            {t('settings.providers.form.keyNote')}
          </p>
          {/* Render form validation errors inside the modal so they remain visible above the backdrop. */}
          {saveError ? <Alert tone="error">{saveError}</Alert> : null}
        </div>
      </Dialog>

      <ConfirmDialog
        open={providerToDelete !== null}
        title={t('settings.providers.delete')}
        description={
          providerToDelete
            ? t('settings.providers.deleteConfirm', { name: providerToDelete.name })
            : ''
        }
        confirmLabel={t('settings.providers.delete')}
        busy={deleting}
        onConfirm={() => void confirmDelete()}
        onCancel={() => {
          if (!deleting) setProviderToDelete(null)
        }}
      />
    </Card>
  )
}

/* ------------------------------------------- API keys and model discovery */

/** Sub-panel managing individual API keys and model discovery/purge for one provider. */
function ProviderKeysSection({
  companyId,
  provider,
  onChanged,
}: {
  companyId: string
  provider: ProviderView
  onChanged: () => void
}): ReactNode {
  const { t, formatNumber } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const [keyForm, setKeyForm] = useState<{
    keyId: string | null
    label: string
    apiKey: string
    priority: string
    enabled: boolean
  } | null>(null)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [testingKeyId, setTestingKeyId] = useState<string | null>(null)
  /** Controls the shared model picker dialog pinned to this provider. */
  const [pickerOpen, setPickerOpen] = useState(false)
  const [purging, setPurging] = useState(false)
  /** Controls confirmation dialog for purging unused models of this provider. */
  const [confirmPurgeOpen, setConfirmPurgeOpen] = useState(false)

  function openAddKey(): void {
    setKeyForm({
      keyId: null,
      label: '',
      apiKey: '',
      priority: String((provider.keys.length + 1) * 100),
      enabled: true,
    })
    setError(null)
  }

  function openEditKey(key: ProviderKeyView): void {
    setKeyForm({
      keyId: key.id,
      label: key.label,
      apiKey: '',
      priority: String(key.priority),
      enabled: key.enabled,
    })
    setError(null)
  }

  async function saveKey(): Promise<void> {
    if (!keyForm) return
    if (
      keyForm.label.trim().length === 0 ||
      (keyForm.keyId === null && keyForm.apiKey.trim().length === 0)
    ) {
      setError(t('settings.providers.keys.needLabelAndKey'))
      return
    }
    setSaving(true)
    setError(null)
    const finish = begin('key.save')
    try {
      if (keyForm.keyId === null) {
        await api.createProviderKey(companyId, provider.id, {
          label: keyForm.label.trim(),
          apiKey: keyForm.apiKey.trim(),
          priority: Math.round(parseDecimalInput(keyForm.priority)),
          enabled: keyForm.enabled,
        })
        finish('success')
      } else {
        await api.updateProviderKey(companyId, provider.id, keyForm.keyId, {
          label: keyForm.label.trim(),
          priority: Math.round(parseDecimalInput(keyForm.priority)),
          enabled: keyForm.enabled,
          ...(keyForm.apiKey.trim().length > 0
            ? { apiKey: keyForm.apiKey.trim() }
            : {}),
        })
        finish('success')
      }
      setKeyForm(null)
      onChanged()
    } catch {
      finish('error')
    } finally {
      setSaving(false)
    }
  }

  async function deleteKey(key: ProviderKeyView): Promise<void> {
    setError(null)
    const finish = begin('key.delete')
    try {
      await api.deleteProviderKey(companyId, provider.id, key.id)
      finish('success')
      onChanged()
    } catch {
      finish('error')
    }
  }

  async function testKey(key: ProviderKeyView): Promise<void> {
    setTestingKeyId(key.id)
    const finish = begin('key.test')
    try {
      const result = await api.testProviderKey(companyId, provider.id, key.id)
      finish(result.ok ? 'success' : 'error')
    } catch {
      finish('error')
    } finally {
      setTestingKeyId(null)
    }
  }

  /** Execute unused model purge after confirmation in the shared dialog. */
  async function purgeModels(): Promise<void> {
    setPurging(true)
    setError(null)
    const finish = begin('model.purge')
    try {
      await api.purgeProviderModels(companyId, provider.id)
      finish('success')
      onChanged()
    } catch {
      finish('error')
    } finally {
      setPurging(false)
      setConfirmPurgeOpen(false)
    }
  }

  return (
    <div className="card" style={{ marginTop: 14 }}>
      <h3 className="card__tieu-de">
        {t('settings.providers.keys.title', {
          count: formatNumber(provider.keys.length),
        })}
      </h3>
      <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
        {t('settings.providers.keys.hint')}
      </p>
      <p style={{ fontSize: 12 }}>
        <strong>{t('settings.providers.keyUsageMode.label')}: </strong>
        {t(KEY_USAGE_MODE_LABEL[provider.keyUsageMode])}
      </p>
      <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
        {t('settings.providers.keyUsageMode.hint')}
      </p>
      <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
        {t('settings.providers.keyUsageMode.rateLimitNote')}
      </p>

      {error ? (
        <div style={{ marginBottom: 8 }}>
          <Alert tone="error">{error}</Alert>
        </div>
      ) : null}

      {provider.keys.length === 0 ? (
        <EmptyState>{t('settings.providers.keys.empty')}</EmptyState>
      ) : null}

      {provider.keys.length > 0 ? (
        <div
          className="settings-table"
          role="region"
          aria-label={t('settings.providers.keys.title', {
            count: provider.keys.length,
          })}
          tabIndex={0}
        >
          <table className="bang">
            <thead>
              <tr>
                <th>{t('settings.providers.keys.label')}</th>
                <th>{t('settings.providers.table.apiKey')}</th>
                <th>{t('settings.providers.keys.priority')}</th>
                <th>{t('settings.providers.keys.status')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {provider.keys.map((key) => (
                <tr key={key.id}>
                  <td>
                    <strong>{key.label}</strong>
                  </td>
                  <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                    {key.hint ?? ''}
                  </td>
                  <td className="so">{formatNumber(key.priority)}</td>
                  <td>
                    {key.enabled ? (
                      <Badge tone="success">{t('settings.providers.keys.enabled')}</Badge>
                    ) : (
                      <Badge tone="muted">{t('settings.providers.keys.disabled')}</Badge>
                    )}
                  </td>
                  <td>
                    <div className="hang" style={{ gap: 6 }}>
                      <Button
                        variant="secondary"
                        small
                        onClick={() => void testKey(key)}
                        loading={testingKeyId === key.id}
                      >
                        {t('settings.providers.keys.test')}
                      </Button>
                      <Button variant="secondary" small onClick={() => openEditKey(key)}>
                        {t('common.edit')}
                      </Button>
                      <Button variant="danger" small onClick={() => void deleteKey(key)}>
                        {t('common.delete')}
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}

      {keyForm ? (
        <div style={{ marginTop: 12 }}>
          <h4 className="card__tieu-de">
            {t('settings.providers.keys.addTitle')}
          </h4>
          <div className="luoi luoi--2">
            <TextInput
              value={keyForm.label}
              onChange={(value) => setKeyForm({ ...keyForm, label: value })}
              placeholder={t('settings.providers.keys.labelPlaceholder')}
            />
            <TextInput
              value={keyForm.apiKey}
              onChange={(value) => setKeyForm({ ...keyForm, apiKey: value })}
              type="password"
              visibilityResetKey={keyForm.keyId}
              placeholder={
                keyForm.keyId === null
                  ? t('settings.providers.keys.keyPlaceholder')
                  : t('settings.providers.keys.editPlaceholder')
              }
            />
            <TextInput
              value={keyForm.priority}
              onChange={(value) => setKeyForm({ ...keyForm, priority: value })}
              placeholder={t('settings.providers.keys.priorityPlaceholder')}
            />
          </div>
          <label className="hang" style={{ gap: 6, marginTop: 8, fontSize: 14 }}>
            <input
              type="checkbox"
              checked={keyForm.enabled}
              onChange={(event) =>
                setKeyForm({ ...keyForm, enabled: event.target.checked })
              }
            />
            {t('settings.providers.keys.enabled')}
          </label>
          <div className="hang" style={{ marginTop: 8 }}>
            <Button onClick={() => void saveKey()} loading={saving}>
              {keyForm.keyId === null
                ? t('settings.providers.keys.submit')
                : t('common.save')}
            </Button>
            <Button variant="secondary" onClick={() => setKeyForm(null)}>
              {t('settings.providers.keys.cancelEdit')}
            </Button>
          </div>
        </div>
      ) : (
        <div className="hang" style={{ marginTop: 10 }}>
          <Button variant="secondary" small onClick={openAddKey}>
            {t('settings.providers.keys.addTitle')}
          </Button>
        </div>
      )}

      {/* Model discovery delegates to the shared ModelPickerDialog pinned to this provider. */}
      <div
        style={{
          marginTop: 16,
          borderTop: '1px solid var(--mau-vien)',
          paddingTop: 12,
        }}
      >
        <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
          <Button variant="secondary" small onClick={() => setPickerOpen(true)}>
            {t('settings.models.fetch.open')}
          </Button>
          <Button
            variant="secondary"
            small
            onClick={() => setConfirmPurgeOpen(true)}
            loading={purging}
          >
            {t('settings.models.purge')}
          </Button>
        </div>
      </div>

      <ModelPickerDialog
        open={pickerOpen}
        companyId={companyId}
        providerId={provider.id}
        onImported={onChanged}
        onClose={() => setPickerOpen(false)}
      />

      <ConfirmDialog
        open={confirmPurgeOpen}
        title={t('settings.models.purge')}
        description={t('settings.models.purgeConfirm', { name: provider.name })}
        confirmLabel={t('settings.models.purge')}
        busy={purging}
        onConfirm={() => void purgeModels()}
        onCancel={() => {
          if (!purging) setConfirmPurgeOpen(false)
        }}
      />
    </div>
  )
}

/* ------------------------------------------------------------------ models */

/** Settings panel for inspecting, discovering, manually adding, pricing, and deleting models. */
function ModelsSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const tabActive = useSettingsTabActive()
  const { t, formatNumber } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const [providers, setProviders] = useState<readonly ProviderView[] | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [providerId, setProviderId] = useState('')
  const [modelId, setModelId] = useState('')
  const [label, setLabel] = useState('')
  const [contextWindow, setContextWindow] = useState('128000')
  const [costIn, setCostIn] = useState('0')
  const [costOut, setCostOut] = useState('0')
  const [supportsTools, setSupportsTools] = useState(true)
  const [supportsVision, setSupportsVision] = useState(false)
  const [togglingVisionId, setTogglingVisionId] = useState<string | null>(null)

  const [saving, setSaving] = useState(false)
  /** Validation error displayed inside the manual add-model dialog. */
  const [saveError, setSaveError] = useState<string | null>(null)
  const [purgingProviderId, setPurgingProviderId] = useState<string | null>(null)

  const [pickerOpen, setPickerOpen] = useState(false)
  /** Manual add-model dialog kept separate from provider discovery. */
  const [addModalOpen, setAddModalOpen] = useState(false)

  const [pricingTarget, setPricingTarget] = useState<{
    companyId: string
    model: ModelOptionView
  } | null>(null)
  useEffect(() => {
    setPricingTarget(null)
  }, [companyId])
  const [modelToDelete, setModelToDelete] = useState<ModelOptionView | null>(null)
  const [deletingModel, setDeletingModel] = useState(false)
  const [providerToPurge, setProviderToPurge] = useState<ProviderView | null>(null)

  useEffect(() => {
    if (!tabActive) return
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .providers(companyId)
      .then((result) => {
        if (cancelled) return
        setProviders(result.providers)
        setProviderId((current) =>
          current.length > 0 ? current : (result.providers[0]?.id ?? ''),
        )
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(
          cause instanceof ApiError
            ? cause
            : new ApiError(0, 'network', t('common.cannotConnectServer')),
        )
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, tabActive, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const allModels: readonly ModelOptionView[] = useMemo(
    () => (providers ?? []).flatMap((provider) => provider.models),
    [providers],
  )

  /** Clear all fields of the manual add-model form. */
  function resetModelForm(): void {
    setProviderId('')
    setModelId('')
    setLabel('')
    setContextWindow('128000')
    setCostIn('0')
    setCostOut('0')
    setSupportsTools(true)
    setSupportsVision(false)
    setSaveError(null)
  }

  /** Close the manual add-model dialog and reset its fields. */
  function closeAddModelDialog(): void {
    setAddModalOpen(false)
    resetModelForm()
  }

  /** Open the manual add-model dialog with clean defaults. */
  function openAddModelDialog(): void {
    resetModelForm()
    setAddModalOpen(true)
  }

  async function saveModel(): Promise<void> {
    setSaveError(null)

    if (
      providerId.length === 0 ||
      modelId.trim().length === 0 ||
      label.trim().length === 0
    ) {
      setSaveError(t('settings.models.needFields'))
      return
    }
    setSaving(true)
    const finish = begin('model.save')
    try {
      await api.createModel(companyId, {
        providerId,
        modelId: modelId.trim(),
        label: label.trim(),
        contextWindow: Math.round(parseDecimalInput(contextWindow)),
        supportsTools,
        supportsVision,
        costInPerMtok: parseDecimalInput(costIn),
        costOutPerMtok: parseDecimalInput(costOut),
      })
      finish('success')
      closeAddModelDialog()
      reload()
    } catch {
      // Keep the draft open so the user can fix and retry.
      finish('error')
    } finally {
      setSaving(false)
    }
  }

  async function deleteModel(): Promise<void> {
    const model = modelToDelete
    if (!model) return
    setDeletingModel(true)

    const finish = begin('model.delete')
    try {
      await api.deleteModel(companyId, model.id)
      finish('success')
      setModelToDelete(null)
      reload()
    } catch {
      finish('error')
      setModelToDelete(null)
    } finally {
      setDeletingModel(false)
    }
  }

  async function toggleVision(model: ModelOptionView): Promise<void> {
    setTogglingVisionId(model.id)
    const finish = begin('model.save')
    try {
      await api.updateModelVision(companyId, model.id, !model.supportsVision)
      finish('success')
      reload()
    } catch (cause) {
      finish('error')
      setError(
        cause instanceof ApiError
          ? cause
          : new ApiError(0, 'network', t('common.cannotConnectServer')),
      )
    } finally {
      setTogglingVisionId(null)
    }
  }

  async function purgeUnusedModels(): Promise<void> {
    const provider = providerToPurge
    if (!provider) return
    setPurgingProviderId(provider.id)

    const finish = begin('model.purge')
    try {
      await api.purgeProviderModels(companyId, provider.id)
      finish('success')
      setProviderToPurge(null)
      reload()
    } catch {
      finish('error')
      setProviderToPurge(null)
    } finally {
      setPurgingProviderId(null)
    }
  }

  return (
    <Card
      title={t('settings.models.title')}
      subtitle={t('settings.models.subtitle')}
      action={
        <div className="hang" style={{ gap: 8 }}>
          <Button variant="secondary" small onClick={openAddModelDialog} disabled={!canManage}>
            {t('settings.models.add')}
          </Button>
          <Button small onClick={() => setPickerOpen(true)} disabled={!canManage}>
            {t('settings.models.fetch.open')}
          </Button>
        </div>
      }
    >
      <SectionStatus loading={loading} error={error} reload={reload} />

      {providers && providers.length === 0 ? (
        <EmptyState>
          <div className="cot" style={{ alignItems: 'center', gap: 10 }}>
            <div>{t('settings.models.emptyNoProvider')}</div>
            <Button small onClick={() => { navigateTo('/cai-dat?tab=providers') }}>
              {t('settings.models.openProviders')}
            </Button>
          </div>
        </EmptyState>
      ) : null}

      {providers && providers.length > 0 && allModels.length === 0 ? (
        <EmptyState>{t('settings.models.empty')}</EmptyState>
      ) : null}

      {providers && providers.length > 0 && canManage ? (
        <div className="hang" style={{ gap: 8, flexWrap: 'wrap', marginBottom: 10 }}>
          {providers
            .filter((provider) => provider.models.length > 0)
            .map((provider) => (
              <Button
                key={provider.id}
                variant="secondary"
                small
                onClick={() => setProviderToPurge(provider)}
                loading={purgingProviderId === provider.id}
              >
                {t('settings.models.purge')} · {provider.name}
              </Button>
            ))}
        </div>
      ) : null}

      {allModels.length > 0 ? (
        <div
          className="settings-table"
          role="region"
          aria-label={t('settings.models.title')}
          tabIndex={0}
        >
          <table className="bang">
            <thead>
              <tr>
                <th>{t('settings.models.table.label')}</th>
                <th>{t('settings.models.table.modelId')}</th>
                <th>{t('settings.models.table.provider')}</th>
                <th>{t('settings.models.table.context')}</th>
                <th>{t('settings.models.table.tools')}</th>
                <th>{t('settings.models.vision')}</th>
                <th>{t('settings.models.table.usage')}</th>
                <th>{t('settings.models.table.costIn')}</th>
                <th>{t('settings.models.table.costOut')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {allModels.map((model) => (
                <tr key={model.id}>
                  <td>
                    <strong>{model.label}</strong>
                  </td>
                  <td style={{ fontFamily: 'var(--font-mono)', fontSize: 12 }}>
                    {model.modelId}
                  </td>
                  <td>{model.providerName}</td>
                  <td className="so">{formatNumber(model.contextWindow)}</td>
                  <td>
                    {model.supportsTools ? (
                      <Badge tone="success">{t('common.yes')}</Badge>
                    ) : (
                      <Badge tone="warning">{t('common.no')}</Badge>
                    )}
                  </td>
                  <td>
                    <input
                      type="checkbox"
                      checked={model.supportsVision ?? false}
                      disabled={!canManage || togglingVisionId !== null}
                      aria-label={t('settings.models.visionLabel', {
                        model: model.label,
                      })}
                      title={t('settings.models.visionNote')}
                      onChange={() => void toggleVision(model)}
                    />
                  </td>
                  <td className="so">
                    {model.usedByAgentCount > 0
                      ? t('settings.models.usageCount', {
                          count: formatNumber(model.usedByAgentCount),
                        })
                      : t('common.none')}
                  </td>
                  <td className="so">
                    {formatNumber(model.costInPerMtok, {
                      maximumFractionDigits: 12,
                    })}
                  </td>
                  <td className="so">
                    {formatNumber(model.costOutPerMtok, {
                      maximumFractionDigits: 12,
                    })}
                  </td>
                  <td>
                    <Button
                      variant="secondary"
                      small
                      disabled={!canManage}
                      onClick={() => setPricingTarget({ companyId, model })}
                    >
                      {t('settings.models.pricing.title')}
                    </Button>
                    <Button
                      variant="danger"
                      small
                      disabled={!canManage || model.usedByAgentCount > 0}
                      title={
                        model.usedByAgentCount > 0
                          ? t('settings.models.deleteFailed')
                          : undefined
                      }
                      onClick={() => setModelToDelete(model)}
                    >
                      {t('settings.models.delete')}
                    </Button>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}

      {pricingTarget?.companyId === companyId ? (
        <ModelPricingDialog
          key={`${companyId}:${pricingTarget.model.id}`}
          companyId={companyId}
          model={pricingTarget.model}
          onClose={() => setPricingTarget(null)}
          onSaved={reload}
        />
      ) : null}

      {/* Manual add-model dialog triggered from the header action bar. */}
      <Dialog
        open={addModalOpen}
        title={t('settings.models.form.title')}
        onClose={closeAddModelDialog}
        footer={
          <>
            <Button variant="secondary" small onClick={closeAddModelDialog} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button
              small
              onClick={() => void saveModel()}
              loading={saving}
              disabled={providers !== null && providers.length === 0}
            >
              {t('settings.models.form.submit')}
            </Button>
          </>
        }
      >
        <div className="cot" style={{ gap: 10 }}>
          <div className="luoi luoi--2">
            <SelectInput
              value={providerId}
              onChange={setProviderId}
              options={(providers ?? []).map((provider) => ({
                value: provider.id,
                label: provider.name,
              }))}
            />
            <TextInput
              value={modelId}
              onChange={setModelId}
              placeholder={t('settings.models.form.modelIdPlaceholder')}
            />
            <TextInput
              value={label}
              onChange={setLabel}
              placeholder={t('settings.models.form.labelPlaceholder')}
            />
            <TextInput
              value={contextWindow}
              onChange={setContextWindow}
              placeholder={t('settings.models.form.contextPlaceholder')}
            />
            <TextInput
              value={costIn}
              onChange={setCostIn}
              placeholder={t('settings.models.form.costInPlaceholder')}
            />
            <TextInput
              value={costOut}
              onChange={setCostOut}
              placeholder={t('settings.models.form.costOutPlaceholder')}
            />
          </div>
          <label className="hang" style={{ gap: 6, fontSize: 14 }}>
            <input
              type="checkbox"
              checked={supportsTools}
              onChange={(event) => setSupportsTools(event.target.checked)}
            />
            {t('settings.models.form.supportsTools')}
          </label>
          <label className="hang" style={{ gap: 6, fontSize: 14 }}>
            <input
              type="checkbox"
              checked={supportsVision}
              onChange={(event) => setSupportsVision(event.target.checked)}
            />
            {t('settings.models.vision')}
          </label>
          <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
            {t('settings.models.visionNote')}
          </p>
          <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
            {t('settings.models.form.toolsNote')}
          </p>
          {/* Display form validation errors inside the dialog so the backdrop never hides them. */}
          {saveError ? <Alert tone="error">{saveError}</Alert> : null}
        </div>
      </Dialog>

      {/* Omit `providerId` so the user can choose any provider in the Models tab. */}
      <ModelPickerDialog
        open={pickerOpen}
        companyId={companyId}
        onClose={() => setPickerOpen(false)}
        onImported={() => void reload()}
      />

      <ConfirmDialog
        open={modelToDelete !== null}
        title={t('settings.models.deleteTitle')}
        description={
          modelToDelete
            ? t('settings.models.deleteConfirm', { label: modelToDelete.label })
            : ''
        }
        confirmLabel={t('common.delete')}
        busy={deletingModel}
        onConfirm={() => void deleteModel()}
        onCancel={() => {
          if (!deletingModel) setModelToDelete(null)
        }}
      />

      <ConfirmDialog
        open={providerToPurge !== null}
        title={t('settings.models.purgeTitle')}
        description={
          providerToPurge
            ? t('settings.models.purgeConfirm', { name: providerToPurge.name })
            : ''
        }
        confirmLabel={t('settings.models.purge')}
        busy={purgingProviderId !== null}
        onConfirm={() => void purgeUnusedModels()}
        onCancel={() => {
          if (purgingProviderId === null) setProviderToPurge(null)
        }}
      />
    </Card>
  )
}

/* ----------------------------------------------------------- tier routes */

/** Settings panel mapping agents and capability tiers to specific models. */
function RoutesSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const tabActive = useSettingsTabActive()
  const { t, formatNumber } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const [routes, setRoutes] = useState<readonly ModelRouteView[] | null>(null)
  const [models, setModels] = useState<readonly ModelOptionView[]>([])
  const [agents, setAgents] = useState<readonly { id: string; label: string }[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [agentDefId, setAgentDefId] = useState('')
  const [tier, setTier] = useState<ModelTier>('standard')
  const [modelFk, setModelFk] = useState('')

  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<string | null>(null)

  useEffect(() => {
    if (!tabActive) return
    let cancelled = false
    setLoading(true)
    setError(null)
    Promise.all([
      api.routes(companyId),
      api.providers(companyId),
      api.team(companyId),
    ])
      .then(([routesRes, providersRes, teamRes]) => {
        if (cancelled) return
        setRoutes(routesRes.routes)
        const modelList = providersRes.providers.flatMap((provider) => provider.models)
        setModels(modelList)
        setAgents(
          teamRes.members.map((member) => ({
            id: member.agentDefId,
            label: member.displayName,
          })),
        )
        setAgentDefId((current) =>
          current.length > 0 ? current : (teamRes.members[0]?.agentDefId ?? ''),
        )
        setModelFk((current) =>
          current.length > 0 ? current : (modelList[0]?.id ?? ''),
        )
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(
          cause instanceof ApiError
            ? cause
            : new ApiError(0, 'network', t('common.cannotConnectServer')),
        )
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, tabActive, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const agentNameById = useMemo(() => {
    const map = new Map<string, string>()
    for (const agent of agents) map.set(agent.id, agent.label)
    return map
  }, [agents])

  async function saveRoute(): Promise<void> {
    setSaveError(null)

    if (agentDefId.length === 0 || modelFk.length === 0) {
      setSaveError(t('settings.routes.needAgentAndModel'))
      return
    }
    setSaving(true)
    const finish = begin('route.save')
    try {
      await api.upsertRoute(companyId, { agentDefId, tier, modelFk })
      finish('success')
      reload()
    } catch {
      finish('error')
    } finally {
      setSaving(false)
    }
  }

  return (
    <Card
      title={t('settings.routes.title')}
      subtitle={t('settings.routes.subtitle')}
      action={
        <Button small variant="secondary" onClick={() => { navigateTo('/doi-agent') }}>
          {t('settings.routes.openAgentTeam')}
        </Button>
      }
    >
      <div style={{ marginBottom: 12 }}>
        <Alert tone="info">
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
            <span>{t('settings.routes.primaryHint')}</span>
            <Button small onClick={() => { navigateTo('/doi-agent') }}>
              {t('settings.routes.openAgentTeam')}
            </Button>
          </div>
        </Alert>
      </div>
      <SectionStatus loading={loading} error={error} reload={reload} />

      {saveError ? (
        <div style={{ marginBottom: 10 }}>
          <Alert tone="error">{saveError}</Alert>
        </div>
      ) : null}

      {routes && routes.length === 0 ? (
        <EmptyState>{t('settings.routes.empty')}</EmptyState>
      ) : null}

      {routes && routes.length > 0 ? (
        <div
          className="settings-table"
          role="region"
          aria-label={t('settings.routes.title')}
          tabIndex={0}
        >
          <table className="bang">
            <thead>
              <tr>
                <th>{t('settings.routes.table.agent')}</th>
                <th>{t('settings.routes.table.role')}</th>
                <th>{t('settings.routes.table.tier')}</th>
                <th>{t('settings.routes.table.model')}</th>
                <th>{t('settings.routes.table.priority')}</th>
              </tr>
            </thead>
            <tbody>
              {routes.map((route) => (
                <tr key={route.id}>
                  <td>{agentNameById.get(route.agentDefId) ?? route.agentDefId}</td>
                  <td>{route.role}</td>
                  <td>
                    <Badge tone="muted">{t(TIER_LABEL_KEY[route.tier])}</Badge>
                  </td>
                  <td>{route.modelLabel}</td>
                  <td className="so">{formatNumber(route.priority)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}

      <h3 className="card__tieu-de" style={{ marginTop: 18 }}>
        {t('settings.routes.form.title')}
      </h3>
      <div className="luoi luoi--3">
        <SelectInput
          value={agentDefId}
          onChange={setAgentDefId}
          options={agents.map((agent) => ({
            value: agent.id,
            label: agent.label,
          }))}
        />
        <SelectInput
          value={tier}
          onChange={(value) => {
            if (isModelTier(value)) setTier(value)
          }}
          options={MODEL_TIERS.map((item) => ({
            value: item,
            label: t(TIER_LABEL_KEY[item]),
          }))}
        />
        <SelectInput
          value={modelFk}
          onChange={setModelFk}
          options={models.map((model) => ({
            value: model.id,
            label: t('settings.routes.modelOption', {
              label: model.label,
              provider: model.providerName,
            }),
          }))}
        />
      </div>
      <div className="hang" style={{ marginTop: 10 }}>
        <Button
          onClick={() => void saveRoute()}
          loading={saving}
          disabled={!canManage || agents.length === 0 || models.length === 0}
        >
          {t('settings.routes.form.submit')}
        </Button>
      </div>
    </Card>
  )
}

/* --------------------------------------------------- external integrations */

/** Settings panel for OAuth channels, Firecrawl, SMTP, and MCP servers. */
function IntegrationsSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const { t, formatDateTime } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const [integrations, setIntegrations] = useState<readonly IntegrationView[] | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)
  const [kind, setKind] = useState<IntegrationKind>('firecrawl')
  const [name, setName] = useState('')
  const [firecrawlKey, setFirecrawlKey] = useState('')
  const [firecrawlUrl, setFirecrawlUrl] = useState('')
  const [smtpHost, setSmtpHost] = useState('')
  const [smtpPort, setSmtpPort] = useState('587')
  const [smtpUser, setSmtpUser] = useState('')
  const [smtpPassword, setSmtpPassword] = useState('')
  const [smtpFrom, setSmtpFrom] = useState('')
  const [imapHost, setImapHost] = useState('')
  const [imapPort, setImapPort] = useState('993')
  const [imapUser, setImapUser] = useState('')
  const [imapPassword, setImapPassword] = useState('')
  const [imapFolder, setImapFolder] = useState('INBOX')
  const [imapSecure, setImapSecure] = useState(true)
  const [imapPollMinutes, setImapPollMinutes] = useState('5')
  const [clientId, setClientId] = useState('')
  const [clientSecret, setClientSecret] = useState('')
  const [oauthAppName, setOauthAppName] = useState('')
  const [oauthAppConfigured, setOauthAppConfigured] = useState(false)
  const [addModalOpen, setAddModalOpen] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saveError, setSaveError] = useState<string | null>(null)
  const [testingId, setTestingId] = useState<string | null>(null)
  const [deletingId, setDeletingId] = useState<string | null>(null)
  const [integrationToDelete, setIntegrationToDelete] = useState<IntegrationView | null>(null)
  const [options, setOptions] = useState<readonly { id: string; name: string; type?: string }[]>([])
  const [selectedOptions, setSelectedOptions] = useState<Record<string, string>>({})
  const [optionsIntegrationId, setOptionsIntegrationId] = useState<string | null>(null)
  const [optionsKind, setOptionsKind] = useState<IntegrationKind | null>(null)
  const [developerToken, setDeveloperToken] = useState('')
  const [savingOptions, setSavingOptions] = useState(false)

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])
  const oauthKind = kind !== 'firecrawl' && kind !== 'email-smtp' && kind !== 'email-imap'
  const oauthProvider = kind.startsWith('google-')
    ? 'google'
    : kind === 'meta'
      ? 'meta'
      : kind === 'linkedin'
        ? 'linkedin'
        : null

  useEffect(() => {
    let cancelled = false
    setOauthAppConfigured(false)
    if (!oauthProvider) return
    void api.oauthApp(companyId, oauthProvider)
      .then((result) => {
        if (cancelled) return
        setOauthAppConfigured(result.configured)
        if (result.name) setOauthAppName(result.name)
      })
      .catch(() => {
        // Still allow entering custom app credentials if the lookup endpoint is unavailable.
      })
    return () => { cancelled = true }
  }, [companyId, oauthProvider])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .integrations(companyId)
      .then((result) => {
        if (!cancelled) setIntegrations(result.integrations)
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setError(
            cause instanceof ApiError
              ? cause
              : new ApiError(0, 'network', t('common.cannotConnectServer')),
          )
        }
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  function reset(): void {
    setKind('firecrawl')
    setName('')
    setFirecrawlKey('')
    setFirecrawlUrl('')
    setSmtpHost('')
    setSmtpPort('587')
    setSmtpUser('')
    setSmtpPassword('')
    setSmtpFrom('')
    setImapHost('')
    setImapPort('993')
    setImapUser('')
    setImapPassword('')
    setImapFolder('INBOX')
    setImapSecure(true)
    setImapPollMinutes('5')
    setClientId('')
    setClientSecret('')
    setOauthAppName('')
    setOauthAppConfigured(false)
    setDeveloperToken('')
    setSaveError(null)
  }

  function close(): void {
    setAddModalOpen(false)
    reset()
  }

  function changeKind(value: string): void {
    if (isIntegrationKind(value)) {
      reset()
      setKind(value)
    }
  }

  async function save(): Promise<void> {
    setSaveError(null)
    if (oauthKind) {
      if (!oauthProvider) return
      const useSavedApp = oauthAppConfigured && !clientId.trim() && !clientSecret.trim()
      if (!useSavedApp && (!clientId.trim() || !clientSecret.trim())) {
        setSaveError(t('settings.integrations.oauth.required'))
        return
      }
      setSaving(true)
      try {
        if (!useSavedApp) {
          await api.saveOAuthApp(companyId, oauthProvider, {
            clientId: clientId.trim(),
            clientSecret,
            ...(oauthAppName.trim() ? { name: oauthAppName.trim() } : {}),
          })
        }
        window.location.assign(`${api.oauthStartUrl(companyId, oauthProvider)}&kind=${encodeURIComponent(kind)}`)
      } catch (cause) {
        setSaveError(
          cause instanceof ApiError
            ? cause.message
            : t('settings.integrations.saveFailed'),
        )
      } finally {
        setSaving(false)
      }
      return
    }
    if (kind === 'firecrawl') {
      const result = buildFirecrawlConfig(firecrawlKey, firecrawlUrl)
      if (!result.success) {
        setSaveError(
          t(
            firecrawlKey.trim()
              ? 'settings.integrations.firecrawl.invalidUrl'
              : 'settings.integrations.firecrawl.needKey',
          ),
        )
        return
      }
      if (!firecrawlKey.trim()) {
        setSaveError(t('settings.integrations.firecrawl.needKey'))
        return
      }
      await persist(name.trim() || 'Firecrawl', result.data)
      return
    }
    if (kind === 'email-imap') {
      if (!imapHost.trim() || !imapUser.trim() || !imapPassword.trim()) {
        setSaveError(t('settings.integrations.imap.required'))
        return
      }
      const parsedPort = Number(imapPort) || 993
      const parsedPoll = Math.max(0, Math.min(60, Number(imapPollMinutes) || 0))
      await persist(name.trim() || 'IMAP', {
        host: imapHost.trim(),
        port: parsedPort,
        user: imapUser.trim(),
        password: imapPassword,
        folder: imapFolder.trim() || 'INBOX',
        secure: imapSecure,
        pollIntervalMinutes: parsedPoll,
      })
      return
    }
    if (
      !smtpHost.trim() ||
      !smtpUser.trim() ||
      !smtpPassword.trim() ||
      !smtpFrom.trim()
    ) {
      setSaveError(t('settings.integrations.smtp.required'))
      return
    }
    await persist(name.trim() || 'SMTP', {
      host: smtpHost.trim(),
      port: Number(smtpPort) || 587,
      user: smtpUser.trim(),
      password: smtpPassword,
      from: smtpFrom.trim(),
    })
  }

  async function persist(
    connectionName: string,
    config: Record<string, unknown>,
  ): Promise<void> {
    setSaving(true)
    try {
      await api.upsertIntegration(companyId, { kind, name: connectionName, config })
      begin('integration.save')('success')
      close()
      reload()
    } catch (cause) {
      begin('integration.save')('error')
      setSaveError(
        cause instanceof ApiError
          ? cause.message
          : t('settings.integrations.saveFailed'),
      )
    } finally {
      setSaving(false)
    }
  }

  async function test(integration: IntegrationView): Promise<void> {
    setTestingId(integration.id)
    try {
      const result = await api.testIntegration(companyId, integration.id)
      begin('integration.test')(result.ok ? 'success' : 'error')
    } catch {
      begin('integration.test')('error')
    } finally {
      setTestingId(null)
    }
  }

  async function remove(integration: IntegrationView): Promise<void> {
    setDeletingId(integration.id)
    try {
      await api.deleteIntegration(companyId, integration.id)
      reload()
    } catch {
      // Failure surfaced on next refresh.
    } finally {
      setDeletingId(null)
      setIntegrationToDelete(null)
    }
  }

  async function loadOptions(integration: IntegrationView): Promise<void> {
    try {
      const result = await api.integrationOptions(companyId, integration.kind)
      setOptions(result.options)
      setOptionsIntegrationId(integration.id)
      setOptionsKind(integration.kind)
    } catch {
      setOptions([])
    }
  }

  function reconnect(integration: IntegrationView): void {
    const provider = integration.kind.startsWith('google-')
      ? 'google'
      : integration.kind === 'meta'
        ? 'meta'
        : integration.kind === 'linkedin'
          ? 'linkedin'
          : null
    if (provider) {
      window.location.assign(`${api.oauthStartUrl(companyId, provider)}&kind=${encodeURIComponent(integration.kind)}`)
    }
  }

  async function saveOption(): Promise<void> {
    if (!optionsIntegrationId || !optionsKind) return
    const selected = options.find((option) => option.id === selectedOptions[optionsKind])
    const key =
      optionsKind === 'meta'
        ? selected?.type === 'ad-account'
          ? 'adAccountId'
          : selected?.type === 'instagram'
            ? 'instagramAccountId'
            : 'pageId'
        : optionsKind === 'linkedin'
          ? 'organizationUrn'
          : optionsKind === 'google-search-console'
            ? 'siteUrl'
            : optionsKind === 'google-ads'
              ? 'customerId'
              : 'propertyId'
    const defaults: Record<string, unknown> = {}
    if (optionsKind === 'google-ads' && developerToken.trim()) defaults.developerToken = developerToken.trim()
    if (selectedOptions[optionsKind]) defaults[key] = selectedOptions[optionsKind]
    if (Object.keys(defaults).length === 0) return
    setSavingOptions(true)
    try {
      await api.updateIntegrationDefaults(companyId, optionsIntegrationId, defaults)
      setDeveloperToken('')
      reload()
    } finally {
      setSavingOptions(false)
    }
  }

  return (
    <Card
      title={t('settings.integrations.title')}
      subtitle={t('settings.integrations.subtitle')}
      action={
        <Button
          small
          disabled={!canManage}
          onClick={() => {
            reset()
            setAddModalOpen(true)
          }}
        >
          {t('settings.integrations.add')}
        </Button>
      }
    >
      <SectionStatus loading={loading} error={error} reload={reload} />
      <p style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
        {t('settings.integrations.simpleHint')}
      </p>
      {integrations?.length === 0 ? (
        <EmptyState>{t('settings.integrations.empty')}</EmptyState>
      ) : null}
      {integrations && integrations.length > 0 ? (
        <div
          className="settings-table"
          role="region"
          aria-label={t('settings.integrations.title')}
          tabIndex={0}
        >
          <table className="bang">
            <thead>
              <tr>
                <th>{t('settings.integrations.table.kind')}</th>
                <th>{t('settings.integrations.table.name')}</th>
                <th>{t('settings.integrations.table.status')}</th>
                <th>{t('settings.integrations.table.lastCheck')}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {integrations.map((integration) => (
                <tr key={integration.id}>
                  <td>{t(INTEGRATION_KIND_LABEL[integration.kind])}</td>
                  <td>{integration.name}</td>
                  <td>
                    <Badge
                      tone={
                        integration.status === 'ok' ||
                        integration.status === 'connected'
                          ? 'success'
                          : 'warning'
                      }
                    >
                      {integration.status}
                    </Badge>
                  </td>
                  <td>{formatDateTime(integration.lastCheckAt ?? '')}</td>
                  <td>
                    <div className="hang" style={{ gap: 6 }}>
                      <Button
                        variant="secondary"
                        small
                        disabled={!canManage}
                        onClick={() => void test(integration)}
                        loading={testingId === integration.id}
                      >
                        {t('settings.integrations.test')}
                      </Button>
                      {integration.kind === 'google-search-console' ? (
                        <Button
                          variant="secondary"
                          small
                          onClick={() => {
                            navigateTo('/search-console')
                          }}
                        >
                          {t('gsc.crossLink.open')}
                        </Button>
                      ) : null}
                      {integration.kind === 'email-imap' ? (
                        <Button
                          variant="secondary"
                          small
                          onClick={() => {
                            navigateTo('/hop-thu-email')
                          }}
                        >
                          {t('nav.emailInbox')} →
                        </Button>
                      ) : null}
                      {integration.kind !== 'firecrawl' && integration.kind !== 'email-smtp' && integration.kind !== 'email-imap' ? (
                        <Button variant="secondary" small disabled={!canManage} onClick={() => reconnect(integration)}>
                          {t('settings.integrations.reconnect')}
                        </Button>
                      ) : null}
                      {integration.kind !== 'firecrawl' && integration.kind !== 'email-smtp' && integration.kind !== 'email-imap' ? (
                        <Button
                          variant="secondary"
                          small
                          disabled={!canManage}
                          onClick={() => void loadOptions(integration)}
                        >
                          {t('settings.integrations.resources')}
                        </Button>
                      ) : null}
                      <Button
                        variant="danger"
                        small
                        disabled={!canManage}
                        onClick={() => setIntegrationToDelete(integration)}
                        loading={deletingId === integration.id}
                      >
                        {t('common.delete')}
                      </Button>
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : null}
      {optionsKind ? (
        <div className="cot" style={{ marginTop: 10 }}>
          <strong>{t('settings.integrations.resources')}</strong>
          {optionsKind === 'google-ads' ? (
            <TextInput type="password" value={developerToken} onChange={setDeveloperToken} placeholder="Google Ads developer token" />
          ) : null}
          {options.length > 0 ? (
            <SelectInput
              value={selectedOptions[optionsKind] ?? ''}
              onChange={(value) =>
                setSelectedOptions((current) => ({ ...current, [optionsKind]: value }))
              }
              options={options.map((option) => ({
                value: option.id,
                label: option.name,
              }))}
            />
          ) : null}
          <Button
            small
            onClick={() => void saveOption()}
            loading={savingOptions}
            disabled={!selectedOptions[optionsKind] && !(optionsKind === 'google-ads' && developerToken.trim())}
          >
            {t('common.save')}
          </Button>
        </div>
      ) : null}
      <Dialog
        open={addModalOpen}
        title={t('settings.integrations.form.title')}
        onClose={close}
        footer={
          <>
            <Button variant="secondary" small onClick={close} disabled={saving}>
              {t('common.cancel')}
            </Button>
            <Button small onClick={() => void save()} loading={saving}>
              {oauthKind
                ? t('settings.integrations.connect')
                : t('settings.integrations.form.submit')}
            </Button>
          </>
        }
      >
        <div className="cot" style={{ gap: 10 }}>
          <FormField label={t('settings.integrations.table.kind')}>
            <SelectInput
              value={kind}
              onChange={changeKind}
              disabled={saving}
              options={INTEGRATION_KINDS.map((item) => ({
                value: item,
                label: t(INTEGRATION_KIND_LABEL[item]),
              }))}
            />
          </FormField>
          {!oauthKind ? (
            <FormField label={t('settings.integrations.table.name')}>
              <TextInput
                value={name}
                onChange={setName}
                disabled={saving}
                placeholder={
                  kind === 'firecrawl'
                    ? 'Firecrawl'
                    : kind === 'email-imap'
                      ? 'IMAP công ty'
                      : 'SMTP công ty'
                }
              />
            </FormField>
          ) : null}
          {kind === 'firecrawl' ? (
            <>
              <FormField label={t('settings.integrations.firecrawl.apiKey')}>
                <TextInput
                  type="password"
                  visibilityResetKey={addModalOpen}
                  value={firecrawlKey}
                  onChange={setFirecrawlKey}
                  disabled={saving}
                  placeholder="fc-…"
                />
              </FormField>
              <FormField
                label={t('settings.integrations.firecrawl.baseUrl')}
                hint={t('settings.integrations.firecrawl.urlNote')}
              >
                <TextInput
                  value={firecrawlUrl}
                  onChange={setFirecrawlUrl}
                  disabled={saving}
                  placeholder="https://api.firecrawl.dev"
                />
              </FormField>
            </>
          ) : null}
          {kind === 'email-smtp' ? (
            <div className="luoi luoi--2">
              <TextInput
                value={smtpHost}
                onChange={setSmtpHost}
                placeholder="smtp.example.com"
              />
              <TextInput
                value={smtpPort}
                onChange={setSmtpPort}
                placeholder="587"
              />
              <TextInput
                value={smtpUser}
                onChange={setSmtpUser}
                placeholder="username"
              />
              <TextInput
                type="password"
                value={smtpPassword}
                onChange={setSmtpPassword}
                visibilityResetKey={addModalOpen}
                placeholder="App password"
              />
              <TextInput
                value={smtpFrom}
                onChange={setSmtpFrom}
                placeholder="marketing@example.com"
              />
            </div>
          ) : null}
          {kind === 'email-imap' ? (
            <div className="cot" style={{ gap: 10 }}>
              <div className="luoi luoi--2">
                <TextInput
                  value={imapHost}
                  onChange={setImapHost}
                  disabled={saving}
                  placeholder="imap.gmail.com"
                />
                <TextInput
                  value={imapPort}
                  onChange={setImapPort}
                  disabled={saving}
                  placeholder="993"
                />
                <TextInput
                  value={imapUser}
                  onChange={setImapUser}
                  disabled={saving}
                  placeholder="support@example.com"
                />
                <TextInput
                  type="password"
                  value={imapPassword}
                  onChange={setImapPassword}
                  visibilityResetKey={addModalOpen}
                  disabled={saving}
                  placeholder="App password"
                />
                <TextInput
                  value={imapFolder}
                  onChange={setImapFolder}
                  disabled={saving}
                  placeholder={t('settings.integrations.imap.folderPlaceholder')}
                />
                <TextInput
                  value={imapPollMinutes}
                  onChange={setImapPollMinutes}
                  disabled={saving}
                  placeholder={t('settings.integrations.imap.pollLabel')}
                />
              </div>
              <label className="hang" style={{ gap: 8, fontSize: 13, cursor: 'pointer' }}>
                <input
                  type="checkbox"
                  checked={imapSecure}
                  disabled={saving}
                  onChange={(e) => setImapSecure(e.target.checked)}
                />
                <span>{t('settings.integrations.imap.secureLabel')}</span>
              </label>
              <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                {t('settings.integrations.imap.hint')}
              </p>
            </div>
          ) : null}
          {oauthKind ? (
            <>
              <FormField label={t('settings.integrations.oauth.appName')}>
                <TextInput
                  value={oauthAppName}
                  onChange={setOauthAppName}
                  placeholder={t(INTEGRATION_KIND_LABEL[kind])}
                />
              </FormField>
              <div className="luoi luoi--2">
                <TextInput
                  value={clientId}
                  onChange={setClientId}
                  placeholder={t('settings.integrations.oauth.clientId')}
                />
                <TextInput
                  type="password"
                  value={clientSecret}
                  onChange={setClientSecret}
                  visibilityResetKey={addModalOpen}
                  placeholder={t('settings.integrations.oauth.clientSecret')}
                />
              </div>
              <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                {t('settings.integrations.oauth.hint')}
              </p>
            </>
          ) : null}
          {saveError ? <Alert tone="error">{saveError}</Alert> : null}
        </div>
      </Dialog>
      <ConfirmDialog
        open={integrationToDelete !== null}
        title={t('settings.integrations.title')}
        description={
          integrationToDelete
            ? t('settings.integrations.deleteConfirm', { name: integrationToDelete.name })
            : ''
        }
        confirmLabel={t('common.delete')}
        busy={deletingId !== null}
        onConfirm={() => { if (integrationToDelete) void remove(integrationToDelete) }}
        onCancel={() => { if (deletingId === null) setIntegrationToDelete(null) }}
      />
    </Card>
  )
}

/** Inline sub-panel for adding, testing, and removing company-scoped MCP servers. */
function McpServerSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const [servers, setServers] = useState<readonly Record<string, unknown>[]>([])
  const [name, setName] = useState('')
  const [endpoint, setEndpoint] = useState('')
  const [transport, setTransport] = useState('streamable_http')
  const [busy, setBusy] = useState(false)
  const [message, setMessage] = useState<string | null>(null)
  const load = useCallback(() => {
    void api.mcpServers(companyId).then((result) => setServers(result.servers)).catch(() => undefined)
  }, [companyId])
  useEffect(() => { load() }, [load])

  async function add(): Promise<void> {
    if (!name.trim() || !endpoint.trim()) return
    setBusy(true)
    setMessage(null)
    try {
      const result = await api.createMcpServer(companyId, {
        name: name.trim(),
        endpoint: endpoint.trim(),
        transport,
        authType: 'none',
        args: [],
      })
      setMessage(result.inboundApiKey ? `MCP API key: ${result.inboundApiKey}` : 'Đã thêm MCP server')
      setName('')
      setEndpoint('')
      load()
    } catch (cause) {
      setMessage(cause instanceof Error ? cause.message : 'Không thể thêm MCP server')
    } finally {
      setBusy(false)
    }
  }

  return (
    <div style={{ margin: '16px 0', padding: 12, border: '1px solid var(--mau-vien)', borderRadius: 8 }}>
      <strong>MCP servers</strong>
      <p style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
        Kết nối tool, resource và prompt từ MCP server theo công ty.
      </p>
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        <TextInput disabled={!canManage} value={name} onChange={setName} placeholder="Tên server" />
        <TextInput disabled={!canManage} value={endpoint} onChange={setEndpoint} placeholder="https://example.com/mcp" />
        <select disabled={!canManage} value={transport} onChange={(event) => setTransport(event.target.value)}>
          <option value="streamable_http">Streamable HTTP</option>
          <option value="sse">SSE</option>
        </select>
        <Button small onClick={() => void add()} disabled={!canManage || busy}>Thêm MCP</Button>
      </div>
      {message ? <p style={{ fontSize: 12 }}>{message}</p> : null}
      {servers.map((server) => (
        <div key={String(server.id)} style={{ display: 'flex', gap: 8, alignItems: 'center', marginTop: 8 }}>
          <span>{String(server.name)} · {String(server.status)}</span>
          {server.authType === 'oauth2' ? (
            <Button
              small
              variant="secondary"
              disabled={!canManage}
              onClick={() => {
                window.location.href = `/api/companies/${encodeURIComponent(companyId)}/mcp-servers/${encodeURIComponent(String(server.id))}/oauth/start`
              }}
            >
              OAuth
            </Button>
          ) : null}
          <Button
            small
            variant="secondary"
            disabled={!canManage}
            onClick={() =>
              void api
                .testMcpServer(companyId, String(server.id))
                .then((result) => setMessage(result.ok ? 'Kết nối MCP thành công' : (result.message ?? 'Kết nối thất bại')))
            }
          >
            Kiểm tra
          </Button>
          <Button
            small
            variant="secondary"
            disabled={!canManage}
            onClick={() => void api.deleteMcpServer(companyId, String(server.id)).then(load)}
          >
            Xóa
          </Button>
        </div>
      ))}
    </div>
  )
}

/* ------------------------------------------------------------------ limits */

/** Settings panel for company-scoped daily/task spend caps and execution step limits. */
function LimitsSection({ companyId, canManage = true }: { companyId: string; canManage?: boolean }): ReactNode {
  const { t, formatCurrencyUsd } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  // Show the active company name clearly because limits are scoped per company.
  const { company: activeCompany } = useSession()
  const [limits, setLimits] = useState<{
    dailyCostUsd: string
    taskCostUsd: string
    maxStepsPerRun: string
    maxPeerRounds: string
    maxRevisionsPerTask: string
    maxParallelTasks: string
  } | null>(null)
  const [usedTodayUsd, setUsedTodayUsd] = useState(0)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [saving, setSaving] = useState(false)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .limits(companyId)
      .then((result) => {
        if (cancelled) return
        setUsedTodayUsd(result.usedTodayUsd)
        setLimits({
          dailyCostUsd: String(result.dailyCostUsd),
          taskCostUsd: String(result.taskCostUsd),
          maxStepsPerRun: String(result.maxStepsPerRun),
          maxPeerRounds: String(result.maxPeerRounds),
          maxRevisionsPerTask: String(result.maxRevisionsPerTask),
          maxParallelTasks: String(result.maxParallelTasks),
        })
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(
          cause instanceof ApiError
            ? cause
            : new ApiError(0, 'network', t('common.cannotConnectServer')),
        )
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  async function save(): Promise<void> {
    if (!limits) return

    setSaving(true)
    const finish = begin('limits.save')
    try {
      const result = await api.updateLimits(companyId, {
        dailyCostUsd: parseDecimalInput(limits.dailyCostUsd),
        taskCostUsd: parseDecimalInput(limits.taskCostUsd),
        maxStepsPerRun: Math.round(parseDecimalInput(limits.maxStepsPerRun)),
        maxPeerRounds: Math.round(parseDecimalInput(limits.maxPeerRounds)),
        maxRevisionsPerTask: Math.round(parseDecimalInput(limits.maxRevisionsPerTask)),
        maxParallelTasks: Math.round(parseDecimalInput(limits.maxParallelTasks)),
      })
      setUsedTodayUsd(result.usedTodayUsd)
      finish('success')
    } catch {
      finish('error')
    } finally {
      setSaving(false)
    }
  }

  const dailyCap = limits ? parseDecimalInput(limits.dailyCostUsd) : 0
  const usagePercent = dailyCap > 0 ? (usedTodayUsd / dailyCap) * 100 : 0
  const clampedPercent = Math.max(0, Math.min(100, usagePercent))

  const DEFAULT_DAILY_COST = '20'
  const DEFAULT_TASK_COST = '2'
  const isUnlimitedCost = limits
    ? parseDecimalInput(limits.dailyCostUsd) === 0 && parseDecimalInput(limits.taskCostUsd) === 0
    : false

  function toggleUnlimitCost(): void {
    if (!limits) return
    if (isUnlimitedCost) {
      setLimits({
        ...limits,
        dailyCostUsd: DEFAULT_DAILY_COST,
        taskCostUsd: DEFAULT_TASK_COST,
      })
    } else {
      setLimits({
        ...limits,
        dailyCostUsd: '0',
        taskCostUsd: '0',
      })
    }
  }

  function toggleUnlimitDailyCost(): void {
    if (!limits) return
    const isZero = parseDecimalInput(limits.dailyCostUsd) === 0
    setLimits({
      ...limits,
      dailyCostUsd: isZero ? DEFAULT_DAILY_COST : '0',
    })
  }

  function toggleUnlimitTaskCost(): void {
    if (!limits) return
    const isZero = parseDecimalInput(limits.taskCostUsd) === 0
    setLimits({
      ...limits,
      taskCostUsd: isZero ? DEFAULT_TASK_COST : '0',
    })
  }

  return (
    <Card
      title={t('settings.limits.title')}
      subtitle={t('settings.limits.subtitle')}
    >
      <SectionStatus loading={loading} error={error} reload={reload} />

      {limits ? (
        <>
          <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
            <span>
              {t('settings.limits.used24hPrefix')}{' '}
              <strong className="so">{formatCurrencyUsd(usedTodayUsd)}</strong>{' '}
              {dailyCap > 0 ? (
                <>
                  {t('settings.limits.limitPrefix')}{' '}
                  <strong className="so">{formatCurrencyUsd(dailyCap)}</strong>
                </>
              ) : (
                <span style={{ color: 'var(--mau-chu-mo)', marginLeft: 6 }}>
                  ({t('settings.limits.unlimitedBadge')})
                </span>
              )}
            </span>
            <span style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
              {dailyCap > 0 ? `${Math.round(usagePercent)}%` : t('settings.limits.noCap')}
            </span>
          </div>
          <div
            style={{
              height: 8,
              borderRadius: 999,
              background: 'var(--mau-vien)',
              overflow: 'hidden',
            }}
          >
            <div
              style={{
                height: '100%',
                width: `${clampedPercent}%`,
                borderRadius: 999,
                background:
                  clampedPercent >= 80 ? 'var(--mau-loi)' : 'var(--mau-chinh)',
                transition: 'width 0.2s ease',
              }}
            />
          </div>

          <div style={{ marginTop: 10, fontSize: 13, color: 'var(--mau-chu-mo)' }}>
            {t('settings.limits.companyScope', {
              company: activeCompany?.name ?? companyId,
            })}
          </div>

          <div className="luoi luoi--3" style={{ marginTop: 14 }}>
            <div>
              <div
                className="hang"
                style={{
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  marginBottom: 4,
                }}
              >
                <span className="nhan">{t('settings.limits.dailyCost')}</span>
                <div className="hang" style={{ gap: 6, alignItems: 'center' }}>
                  {parseDecimalInput(limits.dailyCostUsd) === 0 ? (
                    <span
                      style={{
                        fontSize: 12,
                        color: 'var(--mau-thanh-cong)',
                        fontWeight: 500,
                      }}
                    >
                      {t('settings.limits.unlimitedBadge')}
                    </span>
                  ) : null}
                  <button
                    type="button"
                    style={{
                      fontSize: 12,
                      background: 'none',
                      border: 'none',
                      padding: 0,
                      cursor: 'pointer',
                      color: 'var(--mau-chinh)',
                      textDecoration: 'underline',
                    }}
                    onClick={toggleUnlimitDailyCost}
                  >
                    {parseDecimalInput(limits.dailyCostUsd) === 0
                      ? t('settings.limits.restoreDefault')
                      : t('settings.limits.unlimit')}
                  </button>
                </div>
              </div>
              <TextInput
                value={limits.dailyCostUsd}
                onChange={(v) => setLimits({ ...limits, dailyCostUsd: v })}
                placeholder={t('settings.limits.zeroForUnlimitedHint')}
              />
            </div>
            <div>
              <div
                className="hang"
                style={{
                  justifyContent: 'space-between',
                  alignItems: 'center',
                  marginBottom: 4,
                }}
              >
                <span className="nhan">{t('settings.limits.taskCost')}</span>
                <div className="hang" style={{ gap: 6, alignItems: 'center' }}>
                  {parseDecimalInput(limits.taskCostUsd) === 0 ? (
                    <span
                      style={{
                        fontSize: 12,
                        color: 'var(--mau-thanh-cong)',
                        fontWeight: 500,
                      }}
                    >
                      {t('settings.limits.unlimitedBadge')}
                    </span>
                  ) : null}
                  <button
                    type="button"
                    style={{
                      fontSize: 12,
                      background: 'none',
                      border: 'none',
                      padding: 0,
                      cursor: 'pointer',
                      color: 'var(--mau-chinh)',
                      textDecoration: 'underline',
                    }}
                    onClick={toggleUnlimitTaskCost}
                  >
                    {parseDecimalInput(limits.taskCostUsd) === 0
                      ? t('settings.limits.restoreDefault')
                      : t('settings.limits.unlimit')}
                  </button>
                </div>
              </div>
              <TextInput
                value={limits.taskCostUsd}
                onChange={(v) => setLimits({ ...limits, taskCostUsd: v })}
                placeholder={t('settings.limits.zeroForUnlimitedHint')}
              />
            </div>
            <div>
              <div className="nhan">{t('settings.limits.maxSteps')}</div>
              <TextInput
                value={limits.maxStepsPerRun}
                onChange={(v) => setLimits({ ...limits, maxStepsPerRun: v })}
              />
            </div>
            <div>
              <div className="nhan">{t('settings.limits.maxPeerRounds')}</div>
              <TextInput
                value={limits.maxPeerRounds}
                onChange={(v) => setLimits({ ...limits, maxPeerRounds: v })}
              />
            </div>
            <div>
              <div className="nhan">{t('settings.limits.maxRevisions')}</div>
              <TextInput
                value={limits.maxRevisionsPerTask}
                onChange={(v) => setLimits({ ...limits, maxRevisionsPerTask: v })}
              />
            </div>
            <div>
              <div className="nhan">{t('settings.limits.maxParallel')}</div>
              <TextInput
                value={limits.maxParallelTasks}
                onChange={(v) => setLimits({ ...limits, maxParallelTasks: v })}
              />
            </div>
          </div>

          <div className="hang" style={{ marginTop: 12, gap: 8 }}>
            <Button onClick={() => void save()} loading={saving} disabled={!canManage}>
              {t('settings.limits.submit')}
            </Button>
            <Button variant="secondary" onClick={toggleUnlimitCost} disabled={!canManage}>
              {isUnlimitedCost
                ? t('settings.limits.restoreDefaultCost')
                : t('settings.limits.unlimitCosts')}
            </Button>
          </div>
        </>
      ) : null}
    </Card>
  )
}

/** Tabbed company settings screen aggregating providers, models, routes, knowledge, integrations, WordPress, and limits. */
export function SettingsScreen({ companyId }: { companyId: string }): ReactNode {
  const { t } = useI18n()
  const { company } = useSession()
  const canManage = company?.role === 'owner' || company?.role === 'admin'
  return (
    <PageContainer wide>
      <PageHeader description={t('settings.subtitle')}>
        {t('settings.title')}
      </PageHeader>

      {!canManage ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="info">{t('settings.readOnlyNotice')}</Alert>
        </div>
      ) : null}

      <SettingsTabs
        panels={{
          providers: <ProvidersSection companyId={companyId} canManage={canManage} />,
          models: <ModelsSection companyId={companyId} canManage={canManage} />,
          routes: <RoutesSection companyId={companyId} canManage={canManage} />,
          knowledge: <KnowledgeModelSettings companyId={companyId} />,
          integrations: <IntegrationsSection companyId={companyId} canManage={canManage} />,
          wordpress: <WordpressSettings companyId={companyId} />,
          mcp: (
            <McpAccessSettings
              companyId={companyId}
              canManage={canManage}
              outboundSection={<McpServerSection companyId={companyId} canManage={canManage} />}
            />
          ),
          limits: <LimitsSection companyId={companyId} canManage={canManage} />,
        }}
      />
    </PageContainer>
  )
}
