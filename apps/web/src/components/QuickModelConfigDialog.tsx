/**
 * "Quick model configuration" dialog for assigning primary and fallback models
 * across multiple agents in a single batch save.
 *
 * Only model fields (`modelFk`, `fallbackModelFks`) are sent when saving so
 * per-agent skills, tools, knowledge permissions, and enabled flags remain
 * untouched. Transient draft state clears whenever the dialog closes.
 */
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { ModelOptionView, ModelTier, TeamMemberView } from '@marketing-agent/shared'
import { MODEL_TIERS } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import {
  MAX_FALLBACK_MODELS,
  appendFallbackModelToAll,
  assignPrimaryModelByTier,
  assignPrimaryModelToAll,
  buildQuickModelUpdates,
  createQuickModelDrafts,
  getChangedAgentRoles,
  type QuickModelDraftByRole,
} from '../lib/team-quick-model.ts'
import { Dialog } from './Dialog.tsx'
import { Alert, Badge, Button, SelectInput } from './ui.tsx'

/** Translation keys for model tiers so switching locale updates labels automatically. */
const TIER_LABEL_KEY: Readonly<Record<ModelTier, MessageKey>> = {
  light: 'modelTier.light',
  standard: 'modelTier.standard',
  deep: 'modelTier.deep',
}

const EMPTY_TIER_MODELS: Readonly<Record<ModelTier, string>> = { light: '', standard: '', deep: '' }

/** Modal dialog for bulk-configuring primary and fallback models across the agent team. */
export function QuickModelConfigDialog({
  open,
  companyId,
  members,
  models,
  onClose,
  onComplete,
}: {
  open: boolean
  companyId: string
  members: readonly TeamMemberView[]
  models: readonly ModelOptionView[]
  onClose: () => void
  onComplete: (updatedCount: number) => void
}): ReactNode {
  const { t, formatNumber, translateError } = useI18n()

  const [drafts, setDrafts] = useState<QuickModelDraftByRole>({})
  const [allModelId, setAllModelId] = useState('')
  const [tierModelIds, setTierModelIds] = useState<Readonly<Record<ModelTier, string>>>(EMPTY_TIER_MODELS)
  const [fallbackModelId, setFallbackModelId] = useState('')
  const [saving, setSaving] = useState(false)
  const [errors, setErrors] = useState<string[]>([])
  const [saved, setSaved] = useState<Record<string, TeamMemberView>>({})
  const baseline = members.map((member) => saved[member.role] ?? member)

  // Reinitialize draft state whenever the dialog opens; intentionally omit
  // `members` from deps so background updates do not discard in-progress edits.
  useEffect(() => {
    if (!open) return
    setDrafts(createQuickModelDrafts(members))
    setAllModelId('')
    setTierModelIds(EMPTY_TIER_MODELS)
    setFallbackModelId('')
    setErrors([])
    setSaved({})
    setSaving(false)
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open])

  const modelOptions = useMemo(
    () =>
      models.map((model) => ({
        value: model.id,
        label: t('team.modelOption', { model: model.label, provider: model.providerName }),
      })),
    [models, t],
  )

  const changedCount = getChangedAgentRoles(baseline, drafts).length
  const hasNoModels = models.length === 0

  function applyToAll(): void {
    setDrafts((previous) => assignPrimaryModelToAll(previous, allModelId))
  }

  function applyByTier(): void {
    setDrafts((previous) => assignPrimaryModelByTier(members, previous, tierModelIds))
  }

  function applyFallbackToAll(): void {
    setDrafts((previous) => appendFallbackModelToAll(previous, fallbackModelId, MAX_FALLBACK_MODELS))
  }

  async function handleSave(): Promise<void> {
    const updates = buildQuickModelUpdates(baseline, drafts)
    if (saving || updates.length === 0) return
    setSaving(true)
    setErrors([])
    try {
      // Save agents concurrently using `allSettled` so one failure does not block others.
      const results = await Promise.allSettled(
        updates.map(({ role, ...patch }) => api.updateTeamMember(companyId, role, patch)),
      )
      const nextSaved = { ...saved }
      const failures = new Map<string, string[]>()
      updates.forEach(({ role }, index) => {
        const result = results[index]
        if (result?.status === 'fulfilled') {
          nextSaved[role] = result.value.member
          return
        }
        const cause = result?.reason
        const message = cause instanceof ApiError && cause.code !== 'invalid_response'
          ? translateError(cause)
          : t('common.cannotConnectServer')
        const name = members.find((member) => member.role === role)?.displayName ?? role
        failures.set(message, [...(failures.get(message) ?? []), name])
      })
      if (failures.size === 0) {
        onComplete(Object.keys(nextSaved).length)
        return
      }
      setSaved(nextSaved)
      setErrors(Array.from(failures, ([reason, names]) =>
        t('team.quickSaveFailed', { roles: names.join(', '), reason }),
      ))
    } finally {
      setSaving(false)
    }
  }

  function handleClose(): void {
    if (saving) return
    const count = Object.keys(saved).length
    if (count > 0) onComplete(count)
    else onClose()
  }

  return (
    <Dialog
      open={open}
      wide
      title={t('team.quickTitle')}
      onClose={handleClose}
      footer={
        <>
          <span style={{ marginRight: 'auto', fontSize: 13, color: 'var(--mau-chu-mo)' }}>
            {changedCount > 0
              ? t('team.quickChanged', { n: formatNumber(changedCount) })
              : t('team.quickUnchanged')}
          </span>
          <Button variant="secondary" small onClick={handleClose} disabled={saving}>
            {t('common.cancel')}
          </Button>
          <Button small onClick={() => void handleSave()} loading={saving} disabled={changedCount === 0}>
            {t('team.quickSave')}
          </Button>
        </>
      }
    >
      <p style={{ marginTop: 0, fontSize: 13, color: 'var(--mau-chu-mo)' }}>{t('team.quickHint')}</p>

      {hasNoModels ? <Alert tone="warning">{t('team.quickNoModels')}</Alert> : null}
      {errors.map((message) => <Alert key={message} tone="error">{message}</Alert>)}

      <div className="cot" style={{ gap: 8, marginTop: hasNoModels ? 12 : 0 }}>
        <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 13, minWidth: '12rem' }}>{t('team.quickAllLabel')}</span>
          <SelectInput
            value={allModelId}
            onChange={setAllModelId}
            options={[{ value: '', label: t('team.quickPickPlaceholder') }, ...modelOptions]}
            disabled={hasNoModels || saving}
          />
          <Button
            variant="secondary"
            small
            onClick={applyToAll}
            disabled={hasNoModels || saving || allModelId.length === 0}
          >
            {t('team.quickApplyAll')}
          </Button>
        </div>

        <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 13, minWidth: '12rem' }}>{t('team.quickTierLabel')}</span>
          {MODEL_TIERS.map((tier) => (
            <SelectInput
              key={tier}
              value={tierModelIds[tier]}
              onChange={(value) => setTierModelIds((previous) => ({ ...previous, [tier]: value }))}
              options={[
                { value: '', label: t('team.quickTierKeep', { tier: t(TIER_LABEL_KEY[tier]) }) },
                ...modelOptions,
              ]}
              disabled={hasNoModels || saving}
            />
          ))}
          <Button
            variant="secondary"
            small
            onClick={applyByTier}
            disabled={
              hasNoModels || saving || MODEL_TIERS.every((tier) => tierModelIds[tier].length === 0)
            }
          >
            {t('team.quickApplyTier')}
          </Button>
        </div>
        <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('team.quickTierHint')}</div>

        <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
          <span style={{ fontSize: 13, minWidth: '12rem' }}>{t('team.quickFallbackLabel')}</span>
          <SelectInput
            value={fallbackModelId}
            onChange={setFallbackModelId}
            options={[{ value: '', label: t('team.quickPickPlaceholder') }, ...modelOptions]}
            disabled={hasNoModels || saving}
          />
          <Button
            variant="secondary"
            small
            onClick={applyFallbackToAll}
            disabled={hasNoModels || saving || fallbackModelId.length === 0}
          >
            {t('team.quickApplyFallback')}
          </Button>
        </div>
        <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{t('team.quickFallbackHint')}</div>
      </div>

      <table className="bang" style={{ marginTop: 14 }}>
        <thead>
          <tr>
            <th>{t('team.quickColAgent')}</th>
            <th>{t('team.quickColTier')}</th>
            <th>{t('team.quickColModel')}</th>
            <th>{t('team.quickColFallback')}</th>
          </tr>
        </thead>
        <tbody>
          {members.map((member) => {
            const draft = drafts[member.role]
            return (
              <tr key={member.agentDefId}>
                <td>
                  <span className="hang" style={{ gap: 6 }}>
                    {member.displayName}
                    {member.isLeader ? <Badge tone="primary">Leader</Badge> : null}
                    <Badge tone="muted">{member.role}</Badge>
                  </span>
                </td>
                <td>{t(TIER_LABEL_KEY[member.tier])}</td>
                <td>
                  <SelectInput
                    value={draft?.modelFk ?? ''}
                    onChange={(value) =>
                      setDrafts((previous) => {
                        const current = previous[member.role]
                        if (!current) return previous
                        return { ...previous, [member.role]: { ...current, modelFk: value } }
                      })
                    }
                    options={[{ value: '', label: t('team.useTierDefault') }, ...modelOptions]}
                    disabled={hasNoModels || saving}
                  />
                </td>
                <td className="so">
                  {t('team.quickFallbackCount', {
                    n: formatNumber(draft?.fallbackModelFks.length ?? 0),
                    max: formatNumber(MAX_FALLBACK_MODELS),
                  })}
                </td>
              </tr>
            )
          })}
        </tbody>
      </table>
    </Dialog>
  )
}
