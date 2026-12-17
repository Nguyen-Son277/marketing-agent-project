/**
 * Growth Ideas Hub screen (`/y-tuong`).
 *
 * Lets teams trigger AI-driven, evidence-backed growth idea generation across
 * Knowledge Base, Customer Emails, Search Console, SEO Content Plans, and
 * Competitors; curate/approve/edit ideas; and hand off any idea straight to
 * the Marketing Leader (Campaign or Brainstorm mode) or a specialist agent.
 */
import { useCallback, useEffect, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  AgentRole,
  GrowthIdeaView,
  IdeaCategory,
  IdeaCountsSummary,
  IdeaLevel,
  IdeaStatus,
} from '@marketing-agent/shared'
import { IDEA_CATEGORIES, IDEA_LEVELS, IDEA_STATUSES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { saveChatPrefill } from '../lib/handoff.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { ConfirmDialog, Dialog } from '../components/Dialog.tsx'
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
  TextAreaInput,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

const EMPTY_COUNTS: IdeaCountsSummary = {
  total: 0,
  byCategory: { content: 0, productOffer: 0, growthChannel: 0 },
  byStatus: { new: 0, approved: 0, inProgress: 0, done: 0, archived: 0 },
}

const SPECIALIST_ROLES: readonly AgentRole[] = [
  'market-research',
  'content-writer',
  'seo-technical',
  'social-media',
  'paid-media',
  'email-crm',
  'design-video',
  'analytics',
  'web-technical',
  'community-care',
]

const STATUS_TONE: Readonly<Record<IdeaStatus, BadgeTone>> = {
  new: 'primary',
  approved: 'success',
  in_progress: 'warning',
  done: 'success',
  archived: 'muted',
}

const IMPACT_TONE: Readonly<Record<IdeaLevel, BadgeTone>> = {
  high: 'success',
  medium: 'warning',
  low: 'muted',
}

const EFFORT_TONE: Readonly<Record<IdeaLevel, BadgeTone>> = {
  low: 'success',
  medium: 'warning',
  high: 'error',
}

const CATEGORY_ICON: Readonly<Record<IdeaCategory, string>> = {
  content: '📝',
  product_offer: '📦',
  growth_channel: '🚀',
}

const CATEGORY_LABEL_KEY: Readonly<Record<IdeaCategory, MessageKey>> = {
  content: 'ideas.category.content',
  product_offer: 'ideas.category.product_offer',
  growth_channel: 'ideas.category.growth_channel',
}

const STATUS_LABEL_KEY: Readonly<Record<IdeaStatus, MessageKey>> = {
  new: 'ideas.status.new',
  approved: 'ideas.status.approved',
  in_progress: 'ideas.status.in_progress',
  done: 'ideas.status.done',
  archived: 'ideas.status.archived',
}

const LEVEL_LABEL_KEY: Readonly<Record<IdeaLevel, MessageKey>> = {
  high: 'ideas.level.high',
  medium: 'ideas.level.medium',
  low: 'ideas.level.low',
}

interface IdeaFormState {
  title: string
  category: IdeaCategory
  status: IdeaStatus
  impact: IdeaLevel
  effort: IdeaLevel
  summary: string
  rationale: string
  evidenceText: string
  targetAudience: string
  firstStep: string
  suggestedBrief: string
}

const DEFAULT_FORM: IdeaFormState = {
  title: '',
  category: 'content',
  status: 'new',
  impact: 'high',
  effort: 'medium',
  summary: '',
  rationale: '',
  evidenceText: '',
  targetAudience: '',
  firstStep: '',
  suggestedBrief: '',
}

function defaultRoleForCategory(category: IdeaCategory): AgentRole {
  if (category === 'content') return 'content-writer'
  if (category === 'product_offer') return 'market-research'
  return 'seo-technical'
}

/** Main Growth Ideas Hub workspace. */
export function IdeasScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate: (route: RouteId) => void
}): ReactNode {
  const { company } = useSession()
  const { t, formatDateTime, formatCurrencyUsd, formatNumber } = useI18n()
  const canManage = company?.role !== 'viewer'

  const [loadedCompanyId, setLoadedCompanyId] = useState<string | null>(null)
  const [items, setItems] = useState<readonly GrowthIdeaView[]>([])
  const [totalItems, setTotalItems] = useState(0)
  const [loadingMore, setLoadingMore] = useState(false)
  const [counts, setCounts] = useState<IdeaCountsSummary>(EMPTY_COUNTS)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  const [categoryFilter, setCategoryFilter] = useState<IdeaCategory | ''>('')
  const [statusFilter, setStatusFilter] = useState<IdeaStatus | ''>('')
  const [impactFilter, setImpactFilter] = useState<IdeaLevel | ''>('')
  const [searchQuery, setSearchQuery] = useState('')
  const [debouncedQuery, setDebouncedQuery] = useState('')
  const [reloadTick, setReloadTick] = useState(0)

  // AI Generation modal state
  const [generateOpen, setGenerateOpen] = useState(false)
  const [genFocus, setGenFocus] = useState('')
  const [genCategory, setGenCategory] = useState<'all' | IdeaCategory>('all')
  const [genCount, setGenCount] = useState('6')
  const [generating, setGenerating] = useState(false)
  const [generateError, setGenerateError] = useState<string | null>(null)

  // Create / Edit modal state
  const [editorOpen, setEditorOpen] = useState(false)
  const [editingIdea, setEditingIdea] = useState<GrowthIdeaView | null>(null)
  const [form, setForm] = useState<IdeaFormState>(DEFAULT_FORM)
  const [savingForm, setSavingForm] = useState(false)
  const [formError, setFormError] = useState<string | null>(null)

  // Quick specialist dispatch modal state
  const [dispatchIdea, setDispatchIdea] = useState<GrowthIdeaView | null>(null)
  const [dispatchRole, setDispatchRole] = useState<AgentRole>('market-research')
  const [dispatchTitle, setDispatchTitle] = useState('')
  const [dispatchBrief, setDispatchBrief] = useState('')
  const [dispatching, setDispatching] = useState(false)
  const [dispatchError, setDispatchError] = useState<string | null>(null)

  // Delete confirmation modal state
  const [deletingIdea, setDeletingIdea] = useState<GrowthIdeaView | null>(null)
  const [deleting, setDeleting] = useState(false)

  const [busyIdeaId, setBusyIdeaId] = useState<string | null>(null)

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  useEffect(() => {
    const trimmed = searchQuery.trim()
    if (!trimmed) {
      setDebouncedQuery('')
      return
    }
    const timer = window.setTimeout(() => setDebouncedQuery(trimmed), 200)
    return () => window.clearTimeout(timer)
  }, [searchQuery])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    void (async () => {
      try {
        const res = await api.ideasList(companyId, {
          category: categoryFilter,
          status: statusFilter,
          impact: impactFilter,
          q: debouncedQuery,
          limit: 100,
          offset: 0,
        })
        if (cancelled) return
        setItems(res.items)
        setTotalItems(res.total)
        setCounts(res.counts)
        setLoadedCompanyId(companyId)
      } catch (cause) {
        if (!cancelled) setError(cause instanceof ApiError ? cause.message : t('ideas.loadError'))
      } finally {
        if (!cancelled) setLoading(false)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [companyId, categoryFilter, statusFilter, impactFilter, debouncedQuery, reloadTick, t])

  async function handleLoadMore(): Promise<void> {
    if (loadingMore || loading || visibleItems.length >= visibleTotal) return
    setLoadingMore(true)
    setError(null)
    try {
      const res = await api.ideasList(companyId, {
        category: categoryFilter,
        status: statusFilter,
        impact: impactFilter,
        q: debouncedQuery,
        limit: 100,
        offset: visibleItems.length,
      })
      setItems((prev) => {
        const seen = new Set(prev.map((item) => item.id))
        const appended = res.items.filter((item) => !seen.has(item.id))
        return [...prev, ...appended]
      })
      setTotalItems(res.total)
      setCounts(res.counts)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('ideas.loadError'))
    } finally {
      setLoadingMore(false)
    }
  }

  const visibleItems = loadedCompanyId === companyId ? items : []
  const visibleTotal = loadedCompanyId === companyId ? totalItems : 0
  const visibleCounts = loadedCompanyId === companyId ? counts : EMPTY_COUNTS
  const hasFilters = Boolean(categoryFilter || statusFilter || impactFilter || searchQuery.trim())

  function openGenerateDialog(): void {
    setGenerateError(null)
    setGenerateOpen(true)
  }

  function openCreateDialog(): void {
    setEditingIdea(null)
    setForm(DEFAULT_FORM)
    setFormError(null)
    setEditorOpen(true)
  }

  function openEditDialog(idea: GrowthIdeaView): void {
    setEditingIdea(idea)
    setForm({
      title: idea.title,
      category: idea.category,
      status: idea.status,
      impact: idea.impact,
      effort: idea.effort,
      summary: idea.summary,
      rationale: idea.rationale,
      evidenceText: idea.evidenceSources.join('\n'),
      targetAudience: idea.targetAudience ?? '',
      firstStep: idea.firstStep ?? '',
      suggestedBrief: idea.suggestedBrief ?? '',
    })
    setFormError(null)
    setEditorOpen(true)
  }

  function openDispatchDialog(idea: GrowthIdeaView): void {
    setDispatchError(null)
    setDispatchIdea(idea)
    setDispatchRole(defaultRoleForCategory(idea.category))
    setDispatchTitle(idea.title)
    const parts = [
      idea.summary ? `${idea.summary}` : '',
      idea.rationale ? `${t('ideas.card.rationale')}: ${idea.rationale}` : '',
      idea.evidenceSources.length > 0 ? `${t('ideas.card.evidence')}: ${idea.evidenceSources.join('; ')}` : '',
      idea.targetAudience ? `${t('ideas.card.audience')}: ${idea.targetAudience}` : '',
      idea.firstStep ? `${t('ideas.card.firstStep')}: ${idea.firstStep}` : '',
    ].filter(Boolean)
    setDispatchBrief(parts.join('\n\n'))
  }

  async function handleGenerateIdeas(): Promise<void> {
    if (generating || !canManage) return
    setGenerating(true)
    setGenerateError(null)
    setError(null)
    setNotice(null)
    try {
      const res = await api.ideasGenerate(companyId, {
        focus: genFocus.trim() || undefined,
        category: genCategory,
        count: Number(genCount) || 6,
      })
      setGenerateOpen(false)
      setGenFocus('')
      setCategoryFilter(genCategory === 'all' ? '' : genCategory)
      setStatusFilter('')
      setImpactFilter('')
      setSearchQuery('')
      setNotice(
        t('ideas.generate.success', {
          count: res.count,
          role: res.agentRole,
          cost: formatCurrencyUsd(res.costUsd),
        }),
      )
      reload()
    } catch (cause) {
      setGenerateError(cause instanceof ApiError ? cause.message : t('ideas.generate.error'))
    } finally {
      setGenerating(false)
    }
  }

  async function handleSaveForm(): Promise<void> {
    if (!form.title.trim() || savingForm || !canManage) return
    setSavingForm(true)
    setFormError(null)
    setError(null)
    setNotice(null)
    const evidenceSources = form.evidenceText
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => line.length > 0)
    try {
      if (editingIdea) {
        await api.ideasUpdate(companyId, editingIdea.id, {
          title: form.title.trim(),
          category: form.category,
          status: form.status,
          impact: form.impact,
          effort: form.effort,
          summary: form.summary.trim(),
          rationale: form.rationale.trim(),
          evidenceSources,
          targetAudience: form.targetAudience.trim() || null,
          firstStep: form.firstStep.trim() || null,
          suggestedBrief: form.suggestedBrief.trim() || null,
        })
        setNotice(t('ideas.form.updated'))
      } else {
        await api.ideasCreate(companyId, {
          title: form.title.trim(),
          category: form.category,
          status: form.status,
          impact: form.impact,
          effort: form.effort,
          summary: form.summary.trim(),
          rationale: form.rationale.trim(),
          evidenceSources,
          targetAudience: form.targetAudience.trim() || null,
          firstStep: form.firstStep.trim() || null,
          suggestedBrief: form.suggestedBrief.trim() || null,
        })
        setNotice(t('ideas.form.created'))
      }
      setEditorOpen(false)
      setEditingIdea(null)
      reload()
    } catch (cause) {
      setFormError(cause instanceof ApiError ? cause.message : t('ideas.form.errorSave'))
    } finally {
      setSavingForm(false)
    }
  }

  async function handleQuickStatus(idea: GrowthIdeaView, nextStatus: IdeaStatus): Promise<void> {
    if (!canManage || busyIdeaId) return
    setBusyIdeaId(idea.id)
    setError(null)
    try {
      await api.ideasUpdate(companyId, idea.id, { status: nextStatus })
      reload()
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('ideas.form.errorSave'))
    } finally {
      setBusyIdeaId(null)
    }
  }

  async function handleConfirmDelete(): Promise<void> {
    if (!deletingIdea || deleting || !canManage) return
    setDeleting(true)
    setError(null)
    try {
      await api.ideasDelete(companyId, deletingIdea.id)
      setDeletingIdea(null)
      setNotice(t('ideas.delete.success'))
      reload()
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('ideas.delete.error'))
    } finally {
      setDeleting(false)
    }
  }

  async function handleHandoffToCampaign(idea: GrowthIdeaView): Promise<void> {
    const promptLines = [
      t('ideas.handoffCampaignTitle'),
      `- ${idea.title} (${t(CATEGORY_LABEL_KEY[idea.category])})`,
      idea.summary ? `- ${idea.summary}` : '',
      idea.rationale ? `- ${t('ideas.card.rationale')}: ${idea.rationale}` : '',
      idea.evidenceSources.length > 0 ? `- ${t('ideas.card.evidence')}: ${idea.evidenceSources.join(', ')}` : '',
      idea.targetAudience ? `- ${t('ideas.card.audience')}: ${idea.targetAudience}` : '',
      idea.firstStep ? `- ${t('ideas.card.firstStep')}: ${idea.firstStep}` : '',
      idea.suggestedBrief ? `\n${idea.suggestedBrief}` : '',
    ].filter(Boolean)

    saveChatPrefill(companyId, promptLines.join('\n'), 'campaign')
    if (canManage && (idea.status === 'new' || idea.status === 'approved')) {
      try {
        await api.ideasUpdate(companyId, idea.id, { status: 'in_progress' })
      } catch {
        // Non-blocking: still proceed to chat prefill even if status update fails.
      }
    }
    onNavigate('trao-doi')
  }

  function handleBrainstormDeep(idea: GrowthIdeaView): void {
    const promptLines = [
      t('ideas.handoffBrainstormTitle'),
      `- ${idea.title} (${t(CATEGORY_LABEL_KEY[idea.category])})`,
      idea.summary ? `- ${idea.summary}` : '',
      idea.rationale ? `- ${t('ideas.card.rationale')}: ${idea.rationale}` : '',
      idea.evidenceSources.length > 0 ? `- ${t('ideas.card.evidence')}: ${idea.evidenceSources.join(', ')}` : '',
      idea.targetAudience ? `- ${t('ideas.card.audience')}: ${idea.targetAudience}` : '',
    ].filter(Boolean)

    saveChatPrefill(companyId, promptLines.join('\n'), 'brainstorm')
    onNavigate('trao-doi')
  }

  async function handleQuickDispatch(): Promise<void> {
    if (!dispatchIdea || !dispatchTitle.trim() || !dispatchBrief.trim() || dispatching || !canManage) return
    setDispatching(true)
    setDispatchError(null)
    setError(null)
    setNotice(null)
    try {
      await api.officeDispatch(companyId, {
        assigneeRole: dispatchRole,
        title: dispatchTitle.trim(),
        briefMd: dispatchBrief.trim(),
        priority: dispatchIdea.impact === 'high' ? 1 : dispatchIdea.impact === 'medium' ? 2 : 3,
      })
      if (dispatchIdea.status === 'new' || dispatchIdea.status === 'approved') {
        await api.ideasUpdate(companyId, dispatchIdea.id, { status: 'in_progress' })
      }
      const assignedRole = dispatchRole
      setDispatchIdea(null)
      setNotice(t('ideas.dispatch.success', { role: assignedRole }))
      reload()
    } catch (cause) {
      setDispatchError(cause instanceof ApiError ? cause.message : t('ideas.dispatch.error'))
    } finally {
      setDispatching(false)
    }
  }

  return (
    <PageContainer wide>
      <div className="ideas">
        <header className="ideas__header">
          <div>
            <PageHeader description={t('ideas.subtitle')}>{t('ideas.title')}</PageHeader>
          </div>
          <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
            {canManage ? (
              <>
                <Button onClick={openGenerateDialog}>
                  {t('ideas.generateButton')}
                </Button>
                <Button variant="secondary" onClick={openCreateDialog}>
                  {t('ideas.addManualButton')}
                </Button>
              </>
            ) : null}
            <Button variant="secondary" onClick={reload} loading={loading}>
              {t('common.refresh')}
            </Button>
          </div>
        </header>

        {!canManage ? (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="info">{t('ideas.readOnlyHint')}</Alert>
          </div>
        ) : null}
        {error ? (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="error">{error}</Alert>
          </div>
        ) : null}
        {notice ? (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="success">{notice}</Alert>
          </div>
        ) : null}

        {/* Category & Status KPI Strip */}
        <div className="ideas__stats">
          <button
            type="button"
            className={categoryFilter === '' && statusFilter === '' ? 'ideas__stat ideas__stat--active' : 'ideas__stat'}
            onClick={() => {
              setCategoryFilter('')
              setStatusFilter('')
            }}
          >
            <span>{t('ideas.stat.total')}</span>
            <strong className="so">{formatNumber(visibleCounts.total)}</strong>
          </button>
          <button
            type="button"
            className={categoryFilter === 'content' ? 'ideas__stat ideas__stat--active' : 'ideas__stat'}
            onClick={() => setCategoryFilter(categoryFilter === 'content' ? '' : 'content')}
          >
            <span>📝 {t('ideas.stat.content')}</span>
            <strong className="so">{formatNumber(visibleCounts.byCategory.content)}</strong>
          </button>
          <button
            type="button"
            className={categoryFilter === 'product_offer' ? 'ideas__stat ideas__stat--active' : 'ideas__stat'}
            onClick={() => setCategoryFilter(categoryFilter === 'product_offer' ? '' : 'product_offer')}
          >
            <span>📦 {t('ideas.stat.productOffer')}</span>
            <strong className="so">{formatNumber(visibleCounts.byCategory.productOffer)}</strong>
          </button>
          <button
            type="button"
            className={categoryFilter === 'growth_channel' ? 'ideas__stat ideas__stat--active' : 'ideas__stat'}
            onClick={() => setCategoryFilter(categoryFilter === 'growth_channel' ? '' : 'growth_channel')}
          >
            <span>🚀 {t('ideas.stat.growthChannel')}</span>
            <strong className="so">{formatNumber(visibleCounts.byCategory.growthChannel)}</strong>
          </button>
          <button
            type="button"
            className={statusFilter === 'approved' ? 'ideas__stat ideas__stat--active' : 'ideas__stat'}
            onClick={() => setStatusFilter(statusFilter === 'approved' ? '' : 'approved')}
          >
            <span>✅ {t('ideas.stat.approved')}</span>
            <strong className="so">{formatNumber(visibleCounts.byStatus.approved)}</strong>
          </button>
        </div>

        {/* Filters */}
        <Card>
          <div className="ideas__filters">
            <TextInput
              value={searchQuery}
              onChange={setSearchQuery}
              placeholder={t('ideas.searchPlaceholder')}
            />
            <SelectInput
              ariaLabel={t('ideas.filterCategory')}
              value={categoryFilter}
              onChange={(v) => setCategoryFilter(v as IdeaCategory | '')}
              options={[
                { value: '', label: t('ideas.category.all') },
                ...IDEA_CATEGORIES.map((c) => ({ value: c, label: t(CATEGORY_LABEL_KEY[c]) })),
              ]}
            />
            <SelectInput
              ariaLabel={t('ideas.filterStatus')}
              value={statusFilter}
              onChange={(v) => setStatusFilter(v as IdeaStatus | '')}
              options={[
                { value: '', label: t('ideas.status.all') },
                ...IDEA_STATUSES.map((s) => ({ value: s, label: t(STATUS_LABEL_KEY[s]) })),
              ]}
            />
            <SelectInput
              ariaLabel={t('ideas.filterImpact')}
              value={impactFilter}
              onChange={(v) => setImpactFilter(v as IdeaLevel | '')}
              options={[
                { value: '', label: t('ideas.level.all') },
                ...IDEA_LEVELS.map((l) => ({ value: l, label: t('ideas.impactLabel', { level: t(LEVEL_LABEL_KEY[l]) }) })),
              ]}
            />
            {hasFilters ? (
              <Button
                small
                variant="secondary"
                onClick={() => {
                  setCategoryFilter('')
                  setStatusFilter('')
                  setImpactFilter('')
                  setSearchQuery('')
                }}
              >
                {t('ideas.clearFilters')}
              </Button>
            ) : null}
          </div>
        </Card>

        {/* Ideas Grid */}
        {loading && visibleItems.length === 0 ? (
          <LoadingSpinner label={t('ideas.loading')} />
        ) : visibleItems.length === 0 ? (
          <Card>
            <EmptyState>
              <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'center', gap: 10 }}>
                <strong>{hasFilters ? t('ideas.emptyFiltered') : t('ideas.emptyTitle')}</strong>
                {!hasFilters ? (
                  <p style={{ margin: 0, maxWidth: 540, color: 'var(--mau-chu-mo)', fontSize: 13 }}>
                    {t('ideas.emptyHint')}
                  </p>
                ) : null}
                {canManage && !hasFilters ? (
                  <Button onClick={openGenerateDialog}>{t('ideas.generateButton')}</Button>
                ) : null}
              </div>
            </EmptyState>
          </Card>
        ) : (
          <div className="ideas__grid">
            {visibleItems.map((idea) => (
              <article key={idea.id} className="card ideas__card">
                <div className="ideas__card-badges">
                  <Badge tone="primary">
                    {CATEGORY_ICON[idea.category]} {t(CATEGORY_LABEL_KEY[idea.category])}
                  </Badge>
                  <Badge tone={STATUS_TONE[idea.status]}>{t(STATUS_LABEL_KEY[idea.status])}</Badge>
                  <Badge tone={IMPACT_TONE[idea.impact]}>
                    {t('ideas.impactLabel', { level: t(LEVEL_LABEL_KEY[idea.impact]) })}
                  </Badge>
                  <Badge tone={EFFORT_TONE[idea.effort]}>
                    {t('ideas.effortLabel', { level: t(LEVEL_LABEL_KEY[idea.effort]) })}
                  </Badge>
                </div>

                <h3 className="ideas__card-title">{idea.title}</h3>
                {idea.summary ? <p className="ideas__card-summary">{idea.summary}</p> : null}

                {idea.rationale ? (
                  <div className="ideas__card-box">
                    <div className="ideas__card-box-label">{t('ideas.card.rationale')}</div>
                    <p className="ideas__card-box-text">{idea.rationale}</p>
                  </div>
                ) : null}

                {idea.evidenceSources.length > 0 ? (
                  <div className="ideas__evidence">
                    <span className="ideas__evidence-label">{t('ideas.card.evidence')}:</span>
                    {idea.evidenceSources.map((src) => (
                      <span key={src} className="ideas__evidence-chip">
                        {src}
                      </span>
                    ))}
                  </div>
                ) : null}

                <div className="ideas__meta-grid">
                  {idea.targetAudience ? (
                    <div className="ideas__meta-item">
                      <span>{t('ideas.card.audience')}</span>
                      <strong>{idea.targetAudience}</strong>
                    </div>
                  ) : null}
                  {idea.firstStep ? (
                    <div className="ideas__meta-item">
                      <span>{t('ideas.card.firstStep')}</span>
                      <strong>{idea.firstStep}</strong>
                    </div>
                  ) : null}
                </div>

                <div className="ideas__card-foot">
                  <span>
                    {idea.generatedByRole
                      ? t('ideas.card.generatedBy', { role: idea.generatedByRole })
                      : formatDateTime(idea.createdAt)}
                  </span>
                  <span>{formatDateTime(idea.updatedAt)}</span>
                </div>

                <div className="ideas__card-actions">
                  <Button small onClick={() => void handleHandoffToCampaign(idea)}>
                    {t('ideas.card.toCampaign')}
                  </Button>
                  <Button small variant="secondary" onClick={() => handleBrainstormDeep(idea)}>
                    {t('ideas.card.brainstormDeep')}
                  </Button>
                  {canManage ? (
                    <Button small variant="secondary" onClick={() => openDispatchDialog(idea)}>
                      {t('ideas.card.quickDispatch')}
                    </Button>
                  ) : null}
                  {canManage && idea.status === 'new' ? (
                    <Button
                      small
                      variant="secondary"
                      loading={busyIdeaId === idea.id}
                      onClick={() => void handleQuickStatus(idea, 'approved')}
                    >
                      {t('ideas.card.approve')}
                    </Button>
                  ) : null}
                  {canManage ? (
                    <Button small variant="secondary" onClick={() => openEditDialog(idea)}>
                      {t('ideas.card.edit')}
                    </Button>
                  ) : null}
                  {canManage ? (
                    <Button small variant="danger" onClick={() => setDeletingIdea(idea)}>
                      {t('ideas.card.delete')}
                    </Button>
                  ) : null}
                </div>
              </article>
            ))}
          </div>
        )}

        {visibleTotal > visibleItems.length ? (
          <div style={{ display: 'flex', justifyContent: 'center', marginTop: 14 }}>
            <Button
              variant="secondary"
              loading={loadingMore}
              onClick={() => void handleLoadMore()}
            >
              {t('ideas.loadMore', {
                shown: formatNumber(visibleItems.length),
                total: formatNumber(visibleTotal),
              })}
            </Button>
          </div>
        ) : null}

        {/* AI Generate Ideas Dialog */}
        <Dialog
          open={generateOpen}
          title={t('ideas.generate.title')}
          onClose={() => {
            if (!generating) {
              setGenerateOpen(false)
              setGenerateError(null)
            }
          }}
          footer={
            <>
              <Button
                variant="secondary"
                small
                onClick={() => {
                  setGenerateOpen(false)
                  setGenerateError(null)
                }}
                disabled={generating}
              >
                {t('common.cancel')}
              </Button>
              <Button small onClick={() => void handleGenerateIdeas()} loading={generating}>
                {generating ? t('ideas.generate.running') : t('ideas.generate.submit')}
              </Button>
            </>
          }
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
            {generateError ? <Alert tone="error">{generateError}</Alert> : null}
            <p style={{ margin: 0, fontSize: 13, color: 'var(--mau-chu-mo)', lineHeight: 1.5 }}>
              {t('ideas.generate.description')}
            </p>
            <FormField label={t('ideas.generate.focusLabel')}>
              <TextAreaInput
                value={genFocus}
                onChange={setGenFocus}
                rows={3}
                disabled={generating}
                placeholder={t('ideas.generate.focusPlaceholder')}
              />
            </FormField>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 10 }}>
              <FormField label={t('ideas.generate.categoryLabel')}>
                <SelectInput
                  value={genCategory}
                  disabled={generating}
                  onChange={(v) => setGenCategory(v as 'all' | IdeaCategory)}
                  options={[
                    { value: 'all', label: t('ideas.category.all') },
                    ...IDEA_CATEGORIES.map((c) => ({ value: c, label: t(CATEGORY_LABEL_KEY[c]) })),
                  ]}
                />
              </FormField>
              <FormField label={t('ideas.generate.countLabel')}>
                <SelectInput
                  value={genCount}
                  disabled={generating}
                  onChange={setGenCount}
                  options={['3', '6', '9', '12'].map((n) => ({
                    value: n,
                    label: t('ideas.generate.countOption', { count: n }),
                  }))}
                />
              </FormField>
            </div>
          </div>
        </Dialog>

        {/* Create / Edit Idea Dialog */}
        <Dialog
          open={editorOpen}
          title={editingIdea ? t('ideas.form.editTitle') : t('ideas.form.createTitle')}
          onClose={() => {
            if (!savingForm) {
              setEditorOpen(false)
              setFormError(null)
            }
          }}
          wide
          footer={
            <>
              <Button
                variant="secondary"
                small
                onClick={() => {
                  setEditorOpen(false)
                  setFormError(null)
                }}
                disabled={savingForm}
              >
                {t('common.cancel')}
              </Button>
              <Button small onClick={() => void handleSaveForm()} loading={savingForm} disabled={!form.title.trim()}>
                {t('common.save')}
              </Button>
            </>
          }
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {formError ? <Alert tone="error">{formError}</Alert> : null}
            <FormField label={t('ideas.form.titleLabel')}>
              <TextInput
                value={form.title}
                onChange={(v) => setForm((prev) => ({ ...prev, title: v }))}
                placeholder={t('ideas.form.titlePlaceholder')}
                autoFocus
              />
            </FormField>
            <div className="ideas__form-row4">
              <FormField label={t('ideas.form.categoryLabel')}>
                <SelectInput
                  value={form.category}
                  onChange={(v) => setForm((prev) => ({ ...prev, category: v as IdeaCategory }))}
                  options={IDEA_CATEGORIES.map((c) => ({ value: c, label: t(CATEGORY_LABEL_KEY[c]) }))}
                />
              </FormField>
              <FormField label={t('ideas.form.statusLabel')}>
                <SelectInput
                  value={form.status}
                  onChange={(v) => setForm((prev) => ({ ...prev, status: v as IdeaStatus }))}
                  options={IDEA_STATUSES.map((s) => ({ value: s, label: t(STATUS_LABEL_KEY[s]) }))}
                />
              </FormField>
              <FormField label={t('ideas.form.impactLabel')}>
                <SelectInput
                  value={form.impact}
                  onChange={(v) => setForm((prev) => ({ ...prev, impact: v as IdeaLevel }))}
                  options={IDEA_LEVELS.map((l) => ({ value: l, label: t(LEVEL_LABEL_KEY[l]) }))}
                />
              </FormField>
              <FormField label={t('ideas.form.effortLabel')}>
                <SelectInput
                  value={form.effort}
                  onChange={(v) => setForm((prev) => ({ ...prev, effort: v as IdeaLevel }))}
                  options={IDEA_LEVELS.map((l) => ({ value: l, label: t(LEVEL_LABEL_KEY[l]) }))}
                />
              </FormField>
            </div>
            <FormField label={t('ideas.form.summaryLabel')}>
              <TextAreaInput
                value={form.summary}
                onChange={(v) => setForm((prev) => ({ ...prev, summary: v }))}
                rows={3}
                placeholder={t('ideas.form.summaryPlaceholder')}
              />
            </FormField>
            <FormField label={t('ideas.form.rationaleLabel')}>
              <TextAreaInput
                value={form.rationale}
                onChange={(v) => setForm((prev) => ({ ...prev, rationale: v }))}
                rows={3}
                placeholder={t('ideas.form.rationalePlaceholder')}
              />
            </FormField>
            <FormField label={t('ideas.form.evidenceLabel')}>
              <TextAreaInput
                value={form.evidenceText}
                onChange={(v) => setForm((prev) => ({ ...prev, evidenceText: v }))}
                rows={2}
                placeholder={t('ideas.form.evidencePlaceholder')}
              />
            </FormField>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, minmax(0, 1fr))', gap: 10 }}>
              <FormField label={t('ideas.form.audienceLabel')}>
                <TextInput
                  value={form.targetAudience}
                  onChange={(v) => setForm((prev) => ({ ...prev, targetAudience: v }))}
                  placeholder={t('ideas.form.audiencePlaceholder')}
                />
              </FormField>
              <FormField label={t('ideas.form.firstStepLabel')}>
                <TextInput
                  value={form.firstStep}
                  onChange={(v) => setForm((prev) => ({ ...prev, firstStep: v }))}
                  placeholder={t('ideas.form.firstStepPlaceholder')}
                />
              </FormField>
            </div>
            <FormField label={t('ideas.form.briefLabel')}>
              <TextAreaInput
                value={form.suggestedBrief}
                onChange={(v) => setForm((prev) => ({ ...prev, suggestedBrief: v }))}
                rows={3}
                placeholder={t('ideas.form.briefPlaceholder')}
              />
            </FormField>
          </div>
        </Dialog>

        {/* Quick Specialist Dispatch Dialog */}
        <Dialog
          open={dispatchIdea !== null}
          title={t('ideas.dispatch.title')}
          onClose={() => {
            if (!dispatching) {
              setDispatchIdea(null)
              setDispatchError(null)
            }
          }}
          footer={
            <>
              <Button
                variant="secondary"
                small
                onClick={() => {
                  setDispatchIdea(null)
                  setDispatchError(null)
                }}
                disabled={dispatching}
              >
                {t('common.cancel')}
              </Button>
              <Button
                small
                onClick={() => void handleQuickDispatch()}
                loading={dispatching}
                disabled={!dispatchTitle.trim() || !dispatchBrief.trim()}
              >
                {t('ideas.dispatch.submit')}
              </Button>
            </>
          }
        >
          <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
            {dispatchError ? <Alert tone="error">{dispatchError}</Alert> : null}
            <p style={{ margin: 0, fontSize: 13, color: 'var(--mau-chu-mo)', lineHeight: 1.5 }}>
              {t('ideas.dispatch.description')}
            </p>
            <FormField label={t('ideas.dispatch.roleLabel')}>
              <SelectInput
                value={dispatchRole}
                disabled={dispatching}
                onChange={(v) => setDispatchRole(v as AgentRole)}
                options={SPECIALIST_ROLES.map((role) => ({ value: role, label: role }))}
              />
            </FormField>
            <FormField label={t('ideas.dispatch.taskTitleLabel')}>
              <TextInput value={dispatchTitle} onChange={setDispatchTitle} disabled={dispatching} />
            </FormField>
            <FormField label={t('ideas.dispatch.briefLabel')}>
              <TextAreaInput value={dispatchBrief} onChange={setDispatchBrief} rows={5} disabled={dispatching} />
            </FormField>
          </div>
        </Dialog>

        {/* Delete Confirmation Dialog */}
        <ConfirmDialog
          open={deletingIdea !== null}
          title={t('ideas.delete.title')}
          description={t('ideas.delete.confirm', { title: deletingIdea?.title ?? '' })}
          confirmLabel={t('common.delete')}
          danger
          busy={deleting}
          onConfirm={() => void handleConfirmDelete()}
          onCancel={() => {
            if (!deleting) setDeletingIdea(null)
          }}
        />
      </div>
    </PageContainer>
  )
}
