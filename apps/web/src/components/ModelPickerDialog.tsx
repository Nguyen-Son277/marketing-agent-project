/**
 * Dialog for fetching available models from an LLM provider and selecting models
 * to import into the company workspace.
 *
 * Kept as a dedicated wide modal rather than inline inside the provider keys
 * table because gateways may return hundreds of models requiring search and
 * filtering. All transient selection state resets whenever the dialog closes so
 * reopening always starts a clean session.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type {
  FetchedModelView,
  FetchModelsResponse,
  ProviderView,
} from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSettingsNotifications } from '../lib/settings-notifications.ts'
import {
  DEFAULT_MODEL_FILTER,
  countSelectedModels,
  filterModels,
  toggleModelSelection,
  toggleSelectAllVisible,
} from '../lib/model-filter.ts'
import { Dialog } from './Dialog.tsx'
import { Alert, Badge, Button, FormField, LoadingSpinner, SelectInput, TextInput } from './ui.tsx'

/**
 * Shared empty model array used as a stable fallback reference so `useMemo` for
 * the filtered list does not recompute on every render when no fetch result exists.
 */
const EMPTY_MODELS: readonly FetchedModelView[] = []

/** Modal dialog to discover and bulk-import models from a configured provider. */
export function ModelPickerDialog({
  open,
  companyId,
  onClose,
  onImported,
  providerId,
}: {
  open: boolean
  companyId: string
  onClose: () => void
  onImported: () => void
  /** Preselected provider ID; hides the provider selector when supplied. */
  providerId?: string
}): ReactNode {
  const { t, formatNumber } = useI18n()
  const { begin } = useSettingsNotifications(companyId)
  const activeCompany = useRef(companyId)
  activeCompany.current = companyId
  const [loadAttempt, setLoadAttempt] = useState(0)

  const [providers, setProviders] = useState<readonly ProviderView[]>([])
  const [loadingProviders, setLoadingProviders] = useState(false)
  const [providerError, setProviderError] = useState<string | null>(null)
  const [selectedProviderId, setSelectedProviderId] = useState('')
  const [keyId, setKeyId] = useState('')

  const [fetchResult, setFetchResult] = useState<FetchModelsResponse | null>(null)
  const [fetching, setFetching] = useState(false)

  const [query, setQuery] = useState<string>(DEFAULT_MODEL_FILTER.query)
  const [onlyUnadded, setOnlyUnadded] = useState<boolean>(DEFAULT_MODEL_FILTER.onlyUnadded)
  const [selectedIds, setSelectedIds] = useState<readonly string[]>([])

  const [importing, setImporting] = useState(false)

  /**
   * Reset all transient user selection and fetched results.
   *
   * Cached read-only providers are kept so reopening the dialog renders
   * immediately while refreshing in the background.
   */
  const resetState = useCallback((): void => {
    setSelectedProviderId(providerId ?? '')
    setKeyId('')
    setFetchResult(null)
    setQuery(DEFAULT_MODEL_FILTER.query)
    setOnlyUnadded(DEFAULT_MODEL_FILTER.onlyUnadded)
    setSelectedIds([])
  }, [providerId])

  useEffect(() => {
    if (!open) return
    // Start each open as a fresh session in case the dialog closed externally.
    resetState()
    let cancelled = false
    setLoadingProviders(true)
    setProviderError(null)
    api
      .providers(companyId)
      .then((result) => {
        if (cancelled) return
        setProviders(result.providers)
        // Preselect the first provider to reduce friction when none is pinned.
        setSelectedProviderId((current) => current || (result.providers[0]?.id ?? ''))
      })
      .catch((error: unknown) => {
        if (cancelled) return
        setProviderError(error instanceof ApiError ? error.message : t('common.cannotConnectServer'))
      })
      .finally(() => {
        if (!cancelled) setLoadingProviders(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, companyId, t, resetState, loadAttempt])

  const selectedProvider = useMemo(
    () => providers.find((item) => item.id === selectedProviderId) ?? null,
    [providers, selectedProviderId],
  )

  const providerKeys = selectedProvider?.keys ?? []

  const allModels = fetchResult?.models ?? EMPTY_MODELS

  const visibleModels = useMemo(
    () => filterModels(allModels, { query, onlyUnadded }),
    [allModels, query, onlyUnadded],
  )

  // Use a Set for O(1) per-row lookup across potentially hundreds of models.
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds])

  const selectedCount = countSelectedModels(allModels, selectedIds)

  const selectableVisible = visibleModels.filter((model) => !model.alreadyAdded)
  const allVisibleSelected =
    selectableVisible.length > 0 && selectableVisible.every((model) => selectedSet.has(model.modelId))

  const canFetch = !loadingProviders && selectedProviderId.length > 0 && selectedProvider !== null

  function handleProviderChange(id: string): void {
    setSelectedProviderId(id)
    setKeyId('')
    // Discard previous provider's fetched list so results always match selection.
    setFetchResult(null)
    setSelectedIds([])
  }

  function handleKeyChange(id: string): void {
    setKeyId(id)
    // Some gateways scope available models per API key.
    setFetchResult(null)
    setSelectedIds([])
  }

  async function fetchModels(): Promise<void> {
    if (selectedProviderId.length === 0) return
    const finish = begin('model.fetch')
    const requestCompany = companyId
    setFetching(true)
    setSelectedIds([])
    try {
      const result = await api.fetchProviderModels(
        companyId,
        selectedProviderId,
        keyId.length > 0 ? keyId : undefined,
      )
      finish(result.ok ? 'success' : 'error')
      if (activeCompany.current !== requestCompany) return
      setFetchResult(result)
    } catch {
      // Clear stale results so prior data is never shown alongside a failed fetch.
      finish('error')
      if (activeCompany.current === requestCompany) setFetchResult(null)
    } finally {
      if (activeCompany.current === requestCompany) setFetching(false)
    }
  }

  function toggleAllVisible(): void {
    // Invariant: pass the filtered `visibleModels`, never `allModels`, so users
    // only toggle what is currently visible under their search filter.
    setSelectedIds((previous) => toggleSelectAllVisible(visibleModels, previous))
  }

  async function importSelected(): Promise<void> {
    if (selectedProviderId.length === 0 || selectedIds.length === 0) return
    const finish = begin('model.save')
    const requestCompany = companyId
    setImporting(true)
    const submittedIds = [...selectedIds]
    try {
      const result = await api.importProviderModels(companyId, selectedProviderId, {
        models: submittedIds.map((modelId) => {
          const model = allModels.find((item) => item.modelId === modelId)
          // Provider-supplied model labels are passed through untranslated.
          return model ? { modelId, label: model.label } : { modelId }
        }),
      })
      if (activeCompany.current !== requestCompany) {
        finish(result.skipped.length > 0 ? 'warning' : 'success')
        return
      }
      // Every submitted model is now either created or already present on the server.
      const importedSet = new Set(submittedIds)
      setFetchResult((previous) =>
        previous
          ? {
              ...previous,
              models: previous.models.map((item) =>
                importedSet.has(item.modelId) ? { ...item, alreadyAdded: true } : item,
              ),
            }
          : previous,
      )
      setSelectedIds([])
      // Notify parent so the models table reloads newly added entries.
      onImported()
      finish(result.skipped.length > 0 ? 'warning' : 'success')
    } catch {
      finish('error')
    } finally {
      if (activeCompany.current === requestCompany) setImporting(false)
    }
  }

  function handleClose(): void {
    // Reset before closing so the next open always begins cleanly.
    resetState()
    onClose()
  }

  return (
    <Dialog
      open={open}
      wide
      title={t('settings.models.fetch.title')}
      onClose={handleClose}
      footer={
        <>
          <span style={{ marginRight: 'auto', fontSize: 13, color: 'var(--mau-chu-mo)' }}>
            {t('settings.models.fetch.selectedCount', { n: formatNumber(selectedCount) })}
          </span>
          <Button variant="secondary" small onClick={handleClose}>
            {t('common.cancel')}
          </Button>
          <Button small onClick={() => void importSelected()} loading={importing} disabled={selectedCount === 0}>
            {t('settings.models.fetch.import', { n: formatNumber(selectedCount) })}
          </Button>
        </>
      }
    >
      <p style={{ marginTop: 0, fontSize: 13, color: 'var(--mau-chu-mo)' }}>
        {t('settings.models.fetch.hint')}
      </p>

      {providerError ? (
        <>
          <Alert tone="error">{providerError}</Alert>
          <Button variant="secondary" onClick={() => setLoadAttempt((attempt) => attempt + 1)}>
            {t('common.retry')}
          </Button>
        </>
      ) : null}
      {loadingProviders ? <LoadingSpinner /> : null}

      {!providerId ? (
        <FormField label={t('settings.models.fetch.providerLabel')}>
          <SelectInput
            value={selectedProviderId}
            onChange={handleProviderChange}
            options={providers.map((item) => ({ value: item.id, label: item.name }))}
            disabled={loadingProviders || providers.length === 0}
          />
        </FormField>
      ) : null}

      {!loadingProviders && !providerError && providers.length === 0 ? (
        <Alert tone="warning">{t('settings.models.fetch.noProviders')}</Alert>
      ) : null}

      {selectedProvider ? (
        <FormField label={t('settings.models.fetch.keyLabel')} hint={t('settings.models.fetch.keyHint')}>
          <SelectInput
            value={keyId}
            onChange={handleKeyChange}
            options={[
              { value: '', label: t('settings.models.fetch.keyAuto') },
              ...providerKeys.map((key) => ({ value: key.id, label: key.label })),
            ]}
          />
        </FormField>
      ) : null}

      <div className="hang" style={{ marginTop: 10 }}>
        <Button onClick={() => void fetchModels()} loading={fetching} disabled={!canFetch}>
          {t('settings.models.fetch.action')}
        </Button>
      </div>

      {/* Render list only on successful fetch so a connection failure never looks like zero models. */}
      {fetchResult?.ok ? (
        <>
          <div className="htm__loc">
            <TextInput
              value={query}
              onChange={setQuery}
              placeholder={t('settings.models.fetch.searchPlaceholder')}
            />
            <label className="hang" style={{ gap: 6 }}>
              <input
                type="checkbox"
                checked={onlyUnadded}
                onChange={(event) => setOnlyUnadded(event.target.checked)}
              />
              {t('settings.models.fetch.onlyNew')}
            </label>
            <Button variant="secondary" small onClick={toggleAllVisible} disabled={visibleModels.length === 0}>
              {allVisibleSelected
                ? t('settings.models.fetch.clearVisible')
                : t('settings.models.fetch.selectVisible')}
            </Button>
            <span style={{ color: 'var(--mau-chu-mo)' }}>
              {t('settings.models.fetch.showing', {
                hien: formatNumber(visibleModels.length),
                tong: formatNumber(allModels.length),
              })}
            </span>
          </div>

          <div className="htm__danh-sach">
            {visibleModels.length === 0 ? (
              <div style={{ padding: 10, fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                {t('settings.models.fetch.noMatch')}
              </div>
            ) : (
              visibleModels.map((model) => (
                <label
                  key={model.modelId}
                  className={model.alreadyAdded ? 'htm__dong is-da-co' : 'htm__dong'}
                >
                  <input
                    type="checkbox"
                    checked={model.alreadyAdded || selectedSet.has(model.modelId)}
                    disabled={model.alreadyAdded}
                    onChange={() => setSelectedIds((previous) => toggleModelSelection(previous, model))}
                  />
                  {/* Provider model IDs and labels are external data and not translated client-side. */}
                  <span className="htm__ma">{model.modelId}</span>
                  <span className="htm__nhan">{model.label}</span>
                  {model.alreadyAdded ? (
                    <Badge tone="muted">{t('settings.models.fetch.alreadyAdded')}</Badge>
                  ) : null}
                </label>
              ))
            )}
          </div>
        </>
      ) : null}
    </Dialog>
  )
}
