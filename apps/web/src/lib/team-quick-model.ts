/**
 * Pure state-transition helpers for the "Quick model configuration" dialog.
 *
 * Extracted from the dialog component so bulk assignment invariants (for
 * example, leaving a tier blank preserves existing primary models, and saving
 * only patches modified agents' model fields) are covered by unit tests.
 *
 * All functions treat inputs as immutable and return either a new object or the
 * exact original reference when nothing changed.
 */
import type { ModelTier, TeamMemberView } from '@marketing-agent/shared'

/** Draft model fields for a single agent; excludes skills, tools, and knowledge settings. */
export interface QuickAgentModelDraft {
  readonly modelFk: string
  readonly fallbackModelFks: readonly string[]
}

/** Map of agent role to its quick-configuration model draft. */
export type QuickModelDraftByRole = Readonly<Record<string, QuickAgentModelDraft>>

/** Maximum fallback models per agent, matching server `updateTeamMemberSchema`. */
export const MAX_FALLBACK_MODELS = 5

/** Check whether two string arrays have identical elements in identical order. */
export function areStringArraysEqual(a: readonly string[], b: readonly string[]): boolean {
  if (a.length !== b.length) return false
  for (let i = 0; i < a.length; i += 1) {
    if (a[i] !== b[i]) return false
  }
  return true
}

/**
 * Build initial quick-configuration drafts from server team member records.
 *
 * Server `null` primary models map to `''` for `<select>` controls and are
 * converted back to `null` when building save payloads.
 */
export function createQuickModelDrafts(members: readonly TeamMemberView[]): QuickModelDraftByRole {
  const map: Record<string, QuickAgentModelDraft> = {}
  for (const member of members) {
    map[member.role] = {
      modelFk: member.modelFk ?? '',
      fallbackModelFks: [...member.fallbackModelFks],
    }
  }
  return map
}

/** Assign a single primary model to every agent. Empty `modelFk` is a no-op. */
export function assignPrimaryModelToAll(
  drafts: QuickModelDraftByRole,
  modelFk: string,
): QuickModelDraftByRole {
  if (modelFk.length === 0) return drafts
  const next: Record<string, QuickAgentModelDraft> = {}
  for (const [role, entry] of Object.entries(drafts)) next[role] = { ...entry, modelFk }
  return next
}

/**
 * Assign primary models according to each agent's tier.
 *
 * Invariant: tiers left empty (`''`) are skipped so existing assignments in
 * untouched tiers are preserved instead of cleared.
 */
export function assignPrimaryModelByTier(
  members: readonly TeamMemberView[],
  drafts: QuickModelDraftByRole,
  modelByTier: Readonly<Record<ModelTier, string>>,
): QuickModelDraftByRole {
  const next: Record<string, QuickAgentModelDraft> = { ...drafts }
  let changed = false
  for (const member of members) {
    const chosen = modelByTier[member.tier]
    if (!chosen || chosen.length === 0) continue
    const entry = next[member.role]
    if (!entry || entry.modelFk === chosen) continue
    next[member.role] = { ...entry, modelFk: chosen }
    changed = true
  }
  return changed ? next : drafts
}

/**
 * Append a fallback model to the end of every agent's fallback list.
 *
 * Appends rather than replacing so agent-specific fallbacks remain intact.
 * Agents that already include the model or have reached `maxFallbacks` are skipped.
 */
export function appendFallbackModelToAll(
  drafts: QuickModelDraftByRole,
  modelFk: string,
  maxFallbacks: number = MAX_FALLBACK_MODELS,
): QuickModelDraftByRole {
  if (modelFk.length === 0) return drafts
  let changed = false
  const next: Record<string, QuickAgentModelDraft> = {}
  for (const [role, entry] of Object.entries(drafts)) {
    if (entry.fallbackModelFks.includes(modelFk) || entry.fallbackModelFks.length >= maxFallbacks) {
      next[role] = entry
      continue
    }
    next[role] = { ...entry, fallbackModelFks: [...entry.fallbackModelFks, modelFk] }
    changed = true
  }
  return changed ? next : drafts
}

/** Return the roles whose primary or fallback models differ from server state. */
export function getChangedAgentRoles(
  members: readonly TeamMemberView[],
  drafts: QuickModelDraftByRole,
): readonly string[] {
  const out: string[] = []
  for (const member of members) {
    const entry = drafts[member.role]
    if (!entry) continue
    if (entry.modelFk !== (member.modelFk ?? '')) {
      out.push(member.role)
      continue
    }
    if (!areStringArraysEqual(entry.fallbackModelFks, member.fallbackModelFks)) out.push(member.role)
  }
  return out
}

/** Minimal patch payload sent when saving quick model configuration changes. */
export interface QuickModelUpdate {
  readonly role: string
  /** `null` clears the primary model override so the agent falls back to its tier route. */
  readonly modelFk?: string | null
  /** Present only when the agent's fallback model list actually changed. */
  readonly fallbackModelFks?: readonly string[]
}

/**
 * Build API update payloads strictly for changed agents and strictly for model
 * fields, never overwriting per-agent skills, tools, knowledge, or enabled flags.
 */
export function buildQuickModelUpdates(
  members: readonly TeamMemberView[],
  drafts: QuickModelDraftByRole,
): readonly QuickModelUpdate[] {
  const updates: QuickModelUpdate[] = []
  for (const member of members) {
    const entry = drafts[member.role]
    if (!entry) continue
    const modelChanged = entry.modelFk !== (member.modelFk ?? '')
    const fallbacksChanged = !areStringArraysEqual(entry.fallbackModelFks, member.fallbackModelFks)
    if (!modelChanged && !fallbacksChanged) continue
    updates.push({
      role: member.role,
      ...(modelChanged ? { modelFk: entry.modelFk || null } : {}),
      ...(fallbacksChanged ? { fallbackModelFks: [...entry.fallbackModelFks] } : {}),
    })
  }
  return updates
}
