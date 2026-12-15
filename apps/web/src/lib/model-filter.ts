/**
 * Pure filtering and selection helpers for provider model lists.
 *
 * Extracted from the dialog component so critical invariants (such as "select
 * all" acting strictly on currently visible models rather than hundreds of
 * hidden gateway models) can be unit-tested directly without rendering React.
 */
import type { FetchedModelView } from '@marketing-agent/shared'

/**
 * Normalize search text by stripping diacritics, punctuation, and case so
 * queries match regardless of casing, hyphenation, or Vietnamese accents.
 *
 * `đ`/`Đ` are mapped explicitly because Unicode NFD decomposition does not
 * split them.
 */
export function normalizeModelSearch(value: string): string {
  return value
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, ' ')
    .trim()
}

/** Filter parameters applied to a fetched provider model list. */
export interface ModelFilter {
  /** Search query matched against both `modelId` and display `label`. */
  readonly query: string
  /** When true, hide models that have already been imported. */
  readonly onlyUnadded: boolean
}

/** Default filter state when the model picker dialog opens. */
export const DEFAULT_MODEL_FILTER: ModelFilter = { query: '', onlyUnadded: true }

/**
 * Filter fetched provider models by `onlyUnadded` status and multi-token search
 * query. Every token in the normalized query must appear in `modelId` or `label`.
 */
export function filterModels(
  models: readonly FetchedModelView[],
  filter: ModelFilter,
): readonly FetchedModelView[] {
  const candidates = filter.onlyUnadded ? models.filter((model) => !model.alreadyAdded) : models
  const query = normalizeModelSearch(filter.query)
  if (query.length === 0) return candidates

  // Split into space-separated tokens and require every token to match so
  // searching "claude opus" narrows to matching models rather than all Claude models.
  const tokens = query.split(' ').filter(Boolean)
  return candidates.filter((model) => {
    const haystack = normalizeModelSearch(`${model.modelId} ${model.label}`)
    return tokens.every((token) => haystack.includes(token))
  })
}

/** Count how many selected model IDs exist in the provided model list. */
export function countSelectedModels(
  models: readonly FetchedModelView[],
  selectedIds: readonly string[],
): number {
  const selected = new Set(selectedIds)
  return models.filter((model) => selected.has(model.modelId)).length
}

/** Toggle selection for a single model; already-added models are ignored. */
export function toggleModelSelection(
  selectedIds: readonly string[],
  model: FetchedModelView,
): readonly string[] {
  if (model.alreadyAdded) return selectedIds
  const selected = new Set(selectedIds)
  if (selected.has(model.modelId)) selected.delete(model.modelId)
  else selected.add(model.modelId)
  return [...selected]
}

/**
 * Select all selectable models currently visible, or deselect them if every
 * selectable visible model is already selected.
 *
 * Intentionally accepts the filtered visible list rather than the full model
 * catalog so toggling selection never imports hundreds of filtered-out models.
 */
export function toggleSelectAllVisible(
  visibleModels: readonly FetchedModelView[],
  selectedIds: readonly string[],
): readonly string[] {
  const selected = new Set(selectedIds)
  const selectable = visibleModels.filter((model) => !model.alreadyAdded)
  // Do nothing when nothing visible is selectable: calling `.every()` on an
  // empty array returns `true`, which would wrongly clear hidden selections.
  if (selectable.length === 0) return selectedIds
  const allSelected = selectable.every((model) => selected.has(model.modelId))

  if (allSelected) {
    for (const model of selectable) selected.delete(model.modelId)
  } else {
    for (const model of selectable) selected.add(model.modelId)
  }
  return [...selected]
}
