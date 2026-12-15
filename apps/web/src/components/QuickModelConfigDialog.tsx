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

/** Summary returned to the parent screen once batch saving finishes. */
export interface QuickModelConfigResult {
  /** Number of agents updated successfully. */
  readonly updatedCount: number
  /** Agent roles that failed to save; parent displays a warning and reloads. */
  readonly failedRoles: readonly string[]
}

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
  onComplete: (result: QuickModelConfigResult) => void
}): ReactNode {
  const { t, formatNumber } = useI18n()

  const [drafts, setDrafts] = useState<QuickModelDraftByRole>({})
  const [allModelId, setAllModelId] = useState('')
  const [tierModelIds, setTierModelIds] = useState<Readonly<Record<ModelTier, string>>>(EMPTY_TIER_MODELS)
  const [fallbackModelId, setFallbackModelId] = useState('')
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState<string | null>(null)

  // Reinitialize draft state whenever the dialog opens; intentionally omit
  // `members` from deps so background updates do not discard in-progress edits.
  useEffect(() => {
    if (!open) return
    setDrafts(createQuickModelDrafts(members))
    setAllModelId('')
    setTierModelIds(EMPTY_TIER_MODELS)
    setFallbackModelId('')
    setError(null)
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

  const changedCount = getChangedAgentRoles(members, drafts).length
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
    const updates = buildQuickModelUpdates(members, drafts)
    if (updates.length === 0) return
    setSaving(true)
    setError(null)
    try {
      // Save agents concurrently using `allSettled` so one failure does not block others.
      const results = await Promise.allSettled(
        updates.map((update) =>
          api.updateTeamMember(companyId, update.role, {
            modelFk: update.modelFk,
            ...(update.fallbackModelFks ? { fallbackModelFks: update.fallbackModelFks } : {}),
          }),
        ),
      )
      const failedRoles = updates
        .filter((_update, index) => results[index]?.status === 'rejected')
        .map((update) => update.role)
      onComplete({ updatedCount: updates.length - failedRoles.length, failedRoles })
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('team.saveError'))
    } finally {
      setSaving(false)
    }
  }

  function handleClose(): void {
    setDrafts({})
    setError(null)
    onClose()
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
      {error ? <Alert tone="error">{error}</Alert> : null}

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
