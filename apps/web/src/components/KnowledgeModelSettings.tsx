import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { ModelOptionView, ProviderView } from '@marketing-agent/shared'
import { ApiError, api, type ClassificationModelSettings } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import { useSettingsNotifications } from '../lib/settings-notifications.ts'
import { Alert, Button, Card, FormField, LoadingSpinner, SelectInput } from './ui.tsx'
import { useSettingsTabActive } from './SettingsTabs.tsx'

const EMPTY_SETTINGS: ClassificationModelSettings = { mode: 'leader', modelFk: null, fallbackModelFks: [] }

/** Model selection for automatic company knowledge classification. */
export function KnowledgeModelSettings({ companyId }: { companyId: string }): ReactNode {
  const tabActive = useSettingsTabActive()
  const wasActive = useRef(tabActive)
  const { t } = useI18n()
  const { company } = useSession()
  const canManage = company?.role === 'owner' || company?.role === 'admin'
  const { begin } = useSettingsNotifications(companyId)
  const activeCompany=useRef(companyId)
  activeCompany.current=companyId
  const [providers, setProviders] = useState<readonly ProviderView[]>([])
  const [saved, setSaved] = useState<ClassificationModelSettings>(EMPTY_SETTINGS)
  const [draft, setDraft] = useState<ClassificationModelSettings>(EMPTY_SETTINGS)
  const [loading, setLoading] = useState(true)
  const [saving, setSaving] = useState(false)
  const [testing, setTesting] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [loadAttempt, setLoadAttempt] = useState(0)
  const [issues, setIssues] = useState<string[]>([])
  const changed = draft.mode !== saved.mode || draft.modelFk !== saved.modelFk ||
    draft.fallbackModelFks.length !== saved.fallbackModelFks.length ||
    draft.fallbackModelFks.some((id, index) => id !== saved.fallbackModelFks[index])
  const dirtyDraft = useRef(changed), settingsCompany = useRef(companyId)
  dirtyDraft.current = changed

  // Refresh choices on return without replacing saved/draft settings being edited.
  useEffect(() => {
    const returned = tabActive && !wasActive.current
    wasActive.current = tabActive
    if (!returned) return
    let cancelled = false
    void api.providers(companyId).then(response => {
      if (!cancelled) setProviders(response.providers)
    }).catch(() => { if (!cancelled) setError(t('settings.knowledgeModel.loadFailed')) })
    return () => { cancelled = true }
  }, [tabActive, companyId, t])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setSaving(false);setTesting(false);setIssues([]);setProviders([])
    setError(null)
    Promise.all([api.providers(companyId), api.classificationModelSettings(companyId)])
      .then(([providerResponse, response]) => {
        if (cancelled) return
        setProviders(providerResponse.providers)
        setSaved(response.settings)
        if (!dirtyDraft.current || settingsCompany.current !== companyId) {
          setDraft({ ...response.settings, fallbackModelFks: [...response.settings.fallbackModelFks] })
        }
        settingsCompany.current = companyId
        setIssues(response.issues)
      })
      .catch((cause: unknown) => {
        if (!cancelled) setError(cause instanceof ApiError ? cause.message : t('settings.knowledgeModel.loadFailed'))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => { cancelled = true }
  }, [companyId, t, loadAttempt])

  const models = useMemo<readonly ModelOptionView[]>(
    () => providers.filter((provider) => provider.enabled).flatMap((provider) => provider.models.filter((model) => model.enabled)),
    [providers],
  )
  function updateFallback(index: number, modelFk: string): void {
    const next = [...draft.fallbackModelFks]
    if (modelFk) next[index] = modelFk
    else next.splice(index, 1)
    setDraft({ ...draft, fallbackModelFks: next })
  }

  async function save(): Promise<void> {
    if (!changed || (draft.mode === 'custom' && (!draft.modelFk || draft.fallbackModelFks.some((id) => !id)))) return
    const finish = begin('knowledgeModel.save')
    const requestCompany = companyId
    setSaving(true)
    try {
      const response = await api.saveClassificationModelSettings(requestCompany, draft)
      if (activeCompany.current === requestCompany) {
        setSaved(response.settings)
        setDraft({ ...response.settings, fallbackModelFks: [...response.settings.fallbackModelFks] })
        setIssues(response.issues)
      }
      finish(response.issues.length > 0 ? 'warning' : 'success')
    } catch {
      finish('error')
    } finally { if (activeCompany.current === requestCompany) setSaving(false) }
  }

  async function test(): Promise<void> {
    const finish = begin('knowledgeModel.test')
    const requestCompany = companyId
    setTesting(true)
    try {
      const result = await api.testClassificationModelSettings(requestCompany)
      finish(result.ok ? 'success' : 'error')
    } catch {
      finish('error')
    } finally { if (activeCompany.current === requestCompany) setTesting(false) }
  }

  return (
    <Card title={t('settings.knowledgeModel.title')} subtitle={t('settings.knowledgeModel.subtitle')}>
      {loading ? <LoadingSpinner label={t('common.loading')} /> : <>
        {error ? <><Alert tone="error">{error}</Alert><Button variant="secondary" onClick={() => setLoadAttempt((attempt) => attempt + 1)}>{t('common.retry')}</Button></> : null}
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(220px, 1fr))', gap: 12 }}>
          <FormField label={t('settings.knowledgeModel.mode')}>
            <SelectInput disabled={!canManage} value={draft.mode} onChange={(value) => { setDraft({ ...draft, mode: value as 'leader' | 'custom' }) }} options={[
              { value: 'leader', label: t('settings.knowledgeModel.modeLeader') },
              { value: 'custom', label: t('settings.knowledgeModel.modeCustom') },
            ]} />
          </FormField>
          {draft.mode === 'custom' ? <>
            <FormField label={t('settings.knowledgeModel.primary')}>
              <SelectInput disabled={!canManage} value={draft.modelFk ?? ''} onChange={(value) => { setDraft({ ...draft, modelFk: value || null, fallbackModelFks: draft.fallbackModelFks.filter((id) => id !== value) }) }} options={[
                { value: '', label: t('settings.knowledgeModel.chooseModel') },
                ...models.filter((model) => !draft.fallbackModelFks.includes(model.id)).map((model) => ({ value: model.id, label: `${model.providerName} · ${model.label} (${model.modelId})` })),
              ]} />
            </FormField>
            {draft.fallbackModelFks.map((id, index) => <FormField key={`${index}-${id}`} label={t('settings.knowledgeModel.fallback', { number: index + 1 })}>
              <SelectInput disabled={!canManage} value={id} onChange={(value) => updateFallback(index, value)} options={[
                { value: '', label: t('settings.knowledgeModel.chooseModel') },
                ...models.filter((model) => model.id === id || (model.id !== draft.modelFk && !draft.fallbackModelFks.some((other, i) => i !== index && other === model.id))).map((model) => ({ value: model.id, label: `${model.providerName} · ${model.label} (${model.modelId})` })),
              ]} />
            </FormField>)}
            {canManage && draft.fallbackModelFks.length < 3 ? <div style={{ alignSelf: 'end' }}><Button variant="secondary" small disabled={models.length === 0} onClick={() => { setDraft({ ...draft, fallbackModelFks: [...draft.fallbackModelFks, ''] }) }}>{t('settings.knowledgeModel.addFallback')}</Button></div> : null}
          </> : null}
        </div>
        <p className="card__phu" style={{ marginTop: 12 }}>{t('settings.knowledgeModel.costWarning')}</p>
        {issues.map((issue, index) => <Alert key={`${index}-${issue}`} tone="warning">{issue}</Alert>)}
        {canManage ? (
          <div className="hang" style={{ marginTop: 12 }}>
            <Button onClick={() => void save()} loading={saving} disabled={!changed || (draft.mode === 'custom' && (!draft.modelFk || draft.fallbackModelFks.some((id) => !id)))}>{t('settings.knowledgeModel.save')}</Button>
            <Button variant="secondary" onClick={() => void test()} loading={testing} disabled={changed}>{t('settings.knowledgeModel.test')}</Button>
          </div>
        ) : null}
      </>}
    </Card>
  )
}

export default KnowledgeModelSettings
