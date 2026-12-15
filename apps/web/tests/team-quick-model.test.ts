/**
 * Unit tests for Quick Model Configuration helper rules.
 *
 * Covers the two critical invariants: assigning by tier never clears omitted tiers,
 * and building updates only emits changed agents with model-related fields.
 */
import { describe, expect, it } from 'vitest'
import type { AgentRole, TeamMemberView } from '@marketing-agent/shared'
import {
  appendFallbackModelToAll,
  areStringArraysEqual,
  assignPrimaryModelByTier,
  assignPrimaryModelToAll,
  buildQuickModelUpdates,
  createQuickModelDrafts,
  getChangedAgentRoles,
} from '../src/lib/team-quick-model.ts'

function member(role: string, over: Partial<TeamMemberView> = {}): TeamMemberView {
  return {
    agentDefId: `def-${role}`,
    role: role as AgentRole,
    name: role,
    displayName: role,
    description: '',
    enabled: true,
    isLeader: false,
    tier: 'standard',
    modelFk: null,
    modelId: null,
    modelLabel: null,
    providerName: null,
    fallbackModelFks: [],
    reasoningEffort: null,
    maxTokens: null,
    contextBudgetTokens: 60_000,
    requireApproval: true,
    skills: [],
    tools: [],
    knowledge: [],
    ...over,
  }
}

const team: readonly TeamMemberView[] = [
  member('marketing-leader', { tier: 'deep', modelFk: 'm-pro' }),
  member('content-writer', { tier: 'standard', modelFk: 'm-flash', fallbackModelFks: ['m-old'] }),
  member('social-media', { tier: 'light' }),
]

describe('createQuickModelDrafts', () => {
  it('converts null modelFk into empty string for controlled <select> bindings', () => {
    const drafts = createQuickModelDrafts(team)
    expect(drafts['marketing-leader']?.modelFk).toBe('m-pro')
    expect(drafts['social-media']?.modelFk).toBe('')
  })

  it('clones fallback lists instead of sharing array references with server records', () => {
    const original = [member('a', { fallbackModelFks: ['m-old'] })]
    const drafts = createQuickModelDrafts(original)
    ;(original[0]?.fallbackModelFks as string[]).push('m-external')
    expect(drafts['a']?.fallbackModelFks).toEqual(['m-old'])
  })
})

describe('assignPrimaryModelToAll', () => {
  it('assigns the primary model to every agent while keeping fallbacks intact', () => {
    const drafts = assignPrimaryModelToAll(createQuickModelDrafts(team), 'm-new')
    expect(Object.values(drafts).every((entry) => entry.modelFk === 'm-new')).toBe(true)
    expect(drafts['content-writer']?.fallbackModelFks).toEqual(['m-old'])
  })

  it('returns the existing draft map unchanged when modelFk is empty', () => {
    const before = createQuickModelDrafts(team)
    expect(assignPrimaryModelToAll(before, '')).toBe(before)
  })
})

describe('assignPrimaryModelByTier', () => {
  it('only updates agents whose tier has a selected model', () => {
    const drafts = assignPrimaryModelByTier(team, createQuickModelDrafts(team), {
      light: '',
      standard: 'm-standard',
      deep: 'm-deep',
    })
    expect(drafts['marketing-leader']?.modelFk).toBe('m-deep')
    expect(drafts['content-writer']?.modelFk).toBe('m-standard')
    expect(drafts['social-media']?.modelFk).toBe('')
  })

  it('never clears existing models for tiers left blank', () => {
    const before = createQuickModelDrafts(team)
    const after = assignPrimaryModelByTier(team, before, { light: '', standard: '', deep: 'm-deep' })
    expect(after['social-media']?.modelFk).toBe('')
    expect(after['content-writer']?.modelFk).toBe('m-flash')
    expect(after['marketing-leader']?.modelFk).toBe('m-deep')
  })

  it('returns the same reference when nothing changes', () => {
    const before = createQuickModelDrafts(team)
    expect(assignPrimaryModelByTier(team, before, { light: '', standard: '', deep: '' })).toBe(before)
  })
})

describe('appendFallbackModelToAll', () => {
  it('appends the fallback model to the end of every agent list', () => {
    const after = appendFallbackModelToAll(createQuickModelDrafts(team), 'm-fb')
    expect(after['marketing-leader']?.fallbackModelFks).toEqual(['m-fb'])
    expect(after['content-writer']?.fallbackModelFks).toEqual(['m-old', 'm-fb'])
    expect(after['social-media']?.fallbackModelFks).toEqual(['m-fb'])
  })

  it('skips agents that already contain the fallback model', () => {
    const before = createQuickModelDrafts([member('a', { fallbackModelFks: ['m-fb'] })])
    expect(appendFallbackModelToAll(before, 'm-fb')).toBe(before)
  })

  it('enforces the maximum limit of 5 fallback models', () => {
    const before = createQuickModelDrafts([member('a', { fallbackModelFks: ['1', '2', '3', '4', '5'] })])
    expect(appendFallbackModelToAll(before, 'm-new')).toBe(before)
    const four = createQuickModelDrafts([member('a', { fallbackModelFks: ['1', '2', '3', '4'] })])
    expect(appendFallbackModelToAll(four, 'm-new')['a']?.fallbackModelFks).toEqual(['1', '2', '3', '4', 'm-new'])
  })

  it('returns unchanged when fallback modelFk is empty', () => {
    const before = createQuickModelDrafts(team)
    expect(appendFallbackModelToAll(before, '')).toBe(before)
  })
})

describe('getChangedAgentRoles and buildQuickModelUpdates', () => {
  it('reports no changed roles or updates when drafts match current server state', () => {
    const drafts = createQuickModelDrafts(team)
    expect(getChangedAgentRoles(team, drafts)).toEqual([])
    expect(buildQuickModelUpdates(team, drafts)).toEqual([])
  })

  it('detects primary model changes and fallback order changes', () => {
    const drafts = assignPrimaryModelToAll(createQuickModelDrafts(team), 'm-new')
    expect(getChangedAgentRoles(team, drafts).sort()).toEqual(['content-writer', 'marketing-leader', 'social-media'])

    const reordered = {
      ...createQuickModelDrafts([member('a', { fallbackModelFks: ['1', '2'] })]),
      a: { modelFk: '', fallbackModelFks: ['2', '1'] },
    }
    expect(getChangedAgentRoles([member('a', { fallbackModelFks: ['1', '2'] })], reordered)).toEqual(['a'])
  })

  it('preserves the primary override when editing only fallbacks', () => {
    const original = [member('a', { modelFk: 'main', fallbackModelFks: ['backup'] })]
    const drafts = { a: { modelFk: 'main', fallbackModelFks: [] } }
    expect(buildQuickModelUpdates(original, drafts)).toEqual([{ role: 'a', fallbackModelFks: [] }])
  })

  it('sends null when clearing primary model and includes fallbacks only when changed', () => {
    const original = [member('a', { modelFk: 'm-old' })]
    const onlyModelChanged = { ...createQuickModelDrafts(original), a: { modelFk: '', fallbackModelFks: [] } }
    expect(buildQuickModelUpdates(original, onlyModelChanged)).toEqual([{ role: 'a', modelFk: null }])

    const bothChanged = { ...createQuickModelDrafts(original), a: { modelFk: 'm-new', fallbackModelFks: ['x'] } }
    expect(buildQuickModelUpdates(original, bothChanged)).toEqual([
      { role: 'a', modelFk: 'm-new', fallbackModelFks: ['x'] },
    ])
  })
})

describe('areStringArraysEqual', () => {
  it('compares arrays by both content and order', () => {
    expect(areStringArraysEqual([], [])).toBe(true)
    expect(areStringArraysEqual(['a'], ['a'])).toBe(true)
    expect(areStringArraysEqual(['a'], ['b'])).toBe(false)
    expect(areStringArraysEqual(['a', 'b'], ['b', 'a'])).toBe(false)
    expect(areStringArraysEqual(['a'], ['a', 'b'])).toBe(false)
  })
})
