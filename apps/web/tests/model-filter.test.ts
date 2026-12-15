/**
 * Tests for model filtering and selection helpers.
 *
 * Focuses on the core invariant that "select all" only affects currently visible
 * rows. Local gateways can return hundreds of models, so violating this would
 * accidentally import hundreds of unintended models in one click.
 */
import { describe, expect, it } from 'vitest'
import type { FetchedModelView } from '@marketing-agent/shared'
import {
  countSelectedModels,
  filterModels,
  normalizeModelSearch,
  toggleModelSelection,
  toggleSelectAllVisible,
} from '../src/lib/model-filter.ts'

const model = (modelId: string, label = modelId, alreadyAdded = false): FetchedModelView => ({
  modelId,
  label,
  alreadyAdded,
})

const catalog: readonly FetchedModelView[] = [
  model('claude-opus-5-5', 'Claude Opus 5.5'),
  model('claude-sonnet-5-5', 'Claude Sonnet 5.5'),
  model('deepseek-v4-flash', 'DeepSeek V4 Flash'),
  model('gpt-4o-mini', 'GPT-4o mini'),
  model('da-them-roi', 'Đã thêm rồi', true),
]

describe('normalizeModelSearch', () => {
  it('strips Vietnamese diacritics and lowercases text', () => {
    expect(normalizeModelSearch('Đã Thêm Rồi')).toBe('da them roi')
    expect(normalizeModelSearch('ĐỐI THỦ')).toBe('doi thu')
  })

  it('collapses separators into single spaces', () => {
    expect(normalizeModelSearch('claude-opus_5.5')).toBe('claude opus 5 5')
    expect(normalizeModelSearch('  nhiều   khoảng   trắng  ')).toBe('nhieu khoang trang')
  })

  it('returns an empty string for empty or punctuation-only input', () => {
    expect(normalizeModelSearch('')).toBe('')
    expect(normalizeModelSearch('!!!')).toBe('')
  })
})

describe('filterModels', () => {
  it('hides already-added models by default', () => {
    const result = filterModels(catalog, { query: '', onlyUnadded: true })
    expect(result.map((m) => m.modelId)).toEqual([
      'claude-opus-5-5',
      'claude-sonnet-5-5',
      'deepseek-v4-flash',
      'gpt-4o-mini',
    ])
  })

  it('shows already-added models when onlyUnadded is disabled', () => {
    const result = filterModels(catalog, { query: '', onlyUnadded: false })
    expect(result).toHaveLength(5)
  })

  it('matches model IDs case-insensitively', () => {
    expect(filterModels(catalog, { query: 'CLAUDE', onlyUnadded: false }).map((m) => m.modelId)).toEqual([
      'claude-opus-5-5',
      'claude-sonnet-5-5',
    ])
  })

  it('matches display labels', () => {
    expect(filterModels(catalog, { query: 'flash', onlyUnadded: false }).map((m) => m.modelId)).toEqual([
      'deepseek-v4-flash',
    ])
  })

  it('requires every search token to match', () => {
    expect(filterModels(catalog, { query: 'claude opus', onlyUnadded: false }).map((m) => m.modelId)).toEqual([
      'claude-opus-5-5',
    ])
  })

  it('matches regardless of diacritics', () => {
    expect(filterModels(catalog, { query: 'da them', onlyUnadded: false }).map((m) => m.modelId)).toEqual([
      'da-them-roi',
    ])
  })

  it('returns an empty array when nothing matches', () => {
    expect(filterModels(catalog, { query: 'no-matching-model', onlyUnadded: false })).toEqual([])
  })

  it('combines both the unadded filter and search query', () => {
    expect(filterModels(catalog, { query: 'da them', onlyUnadded: true })).toEqual([])
  })
})

describe('toggleModelSelection', () => {
  it('adds and removes a model ID from the selection', () => {
    const next = toggleModelSelection([], model('a'))
    expect(next).toEqual(['a'])
    expect(toggleModelSelection(next, model('a'))).toEqual([])
  })

  it('refuses to select a model that is already added', () => {
    expect(toggleModelSelection([], model('x', 'X', true))).toEqual([])
  })
})

describe('countSelectedModels', () => {
  it('counts only selected IDs that exist in the catalog', () => {
    expect(countSelectedModels(catalog, ['claude-opus-5-5', 'gpt-4o-mini'])).toBe(2)
    expect(countSelectedModels(catalog, ['non-existent'])).toBe(0)
  })
})

describe('toggleSelectAllVisible', () => {
  it('selects only currently visible models, never filtered-out ones', () => {
    const visible = filterModels(catalog, { query: 'claude', onlyUnadded: true })
    const selected = toggleSelectAllVisible(visible, [])
    expect(selected.sort()).toEqual(['claude-opus-5-5', 'claude-sonnet-5-5'])
    expect(selected).not.toContain('gpt-4o-mini')
    expect(selected).not.toContain('deepseek-v4-flash')
  })

  it('deselects currently visible models on a second click', () => {
    const visible = filterModels(catalog, { query: 'claude', onlyUnadded: true })
    const selected = toggleSelectAllVisible(visible, [])
    expect(toggleSelectAllVisible(visible, selected)).toEqual([])
  })

  it('preserves hidden selections when deselecting visible rows', () => {
    const visible = filterModels(catalog, { query: 'claude', onlyUnadded: true })
    const selected = ['claude-opus-5-5', 'claude-sonnet-5-5', 'gpt-4o-mini']
    const result = toggleSelectAllVisible(visible, selected)
    expect(result).toEqual(['gpt-4o-mini'])
    expect(result).not.toContain('claude-opus-5-5')
    expect(result).not.toContain('claude-sonnet-5-5')
  })

  it('never selects already-added models', () => {
    const visible = filterModels(catalog, { query: 'da them', onlyUnadded: false })
    expect(toggleSelectAllVisible(visible, [])).toEqual([])
  })

  it('leaves the selection unchanged when no rows are visible', () => {
    expect(toggleSelectAllVisible([], ['existing'])).toEqual(['existing'])
  })
})
