/**
 * Project Knowledge Profile screen (`/ho-so-kien-thuc`).
 *
 * Gives managers a unified, accurate picture of what knowledge the current
 * project has accumulated across all six canonical pillars, surfaces cached
 * AI-synthesized digests (facts, conflicts, data gaps), lets them simulate live
 * hybrid agent retrieval respecting real `kb_acl` permissions, and supports
 * fast inline remediation for Markdown docs, agent-authored notes, classified
 * sections, extracted text of uploaded files, and product images.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  KnowledgeCoverageLevel,
  KnowledgeHealthStatus,
  KnowledgeProductImageSummaryView,
  KnowledgeProfileCategoryView,
  KnowledgeProfileItemView,
  KnowledgeProfileResponse,
  KnowledgeSearchResponse,
  KnowledgeSourceKind,
} from '@marketing-agent/shared'
import { KB_CATEGORIES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { getRouteSearchParams, getRouteSlug, navigateTo, subscribeNavigation } from '../lib/router.ts'
import { useOptionalSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { ConfirmDialog, Dialog } from '../components/Dialog.tsx'
import { Markdown } from '../components/Markdown.tsx'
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
  StatCard,
  TextAreaInput,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

type ProfileTab = 'explorer' | 'digest' | 'simulator'
type SourceFilter = 'all' | KnowledgeSourceKind
type HealthFilter = 'all' | KnowledgeHealthStatus | 'stale'
type ExplorerSortOrder = 'newest' | 'title'

interface QuickEditState {
  docId: string
  path: string
  originalName: string | null
  isUpload: boolean
  title: string
  category: string
  tags: string
  content: string
  reclassify: boolean
  supersedes: string[]
  loading: boolean
}

interface QuickCreateState {
  title: string
  path: string
  pathTouched: boolean
  category: string
  tags: string
  content: string
  supersedes: string[]
}

interface SupersedeModalState {
  docId: string
  title: string
  category: string
  replacementId: string
}

interface ImageEditState {
  docId: string
  title: string
  product: string
  brand: string
  description: string
  tags: string
}

/** Explicit map from canonical KB category codes to typed translation keys. */
const CATEGORY_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  '00-cong-ty': 'kbCategory.00-cong-ty',
  '10-brand': 'kbCategory.10-brand',
  '20-thi-truong': 'kbCategory.20-thi-truong',
  '30-kenh': 'kbCategory.30-kenh',
  '40-du-lieu': 'kbCategory.40-du-lieu',
  '90-ket-qua': 'kbCategory.90-ket-qua',
}

function getCategoryLabel(code: string, t: (key: MessageKey) => string): string {
  const key = CATEGORY_LABEL_KEY[code]
  return key ? t(key) : code
}

function readProfileTabFromLocation(): ProfileTab {
  if (getRouteSlug() !== 'ho-so-kien-thuc') return 'explorer'
  const raw = getRouteSearchParams().get('tab')
  if (raw === 'digest' || raw === 'simulator' || raw === 'explorer') return raw
  return 'explorer'
}

/** Convert Vietnamese or ASCII titles into clean kebab-case file slugs. */
function slugifyTitle(raw: string): string {
  const normalized = raw
    .trim()
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/gi, 'd')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
  return normalized.slice(0, 64) || 'tai-lieu-moi'
}

function coverageTone(status: KnowledgeCoverageLevel): BadgeTone {
  if (status === 'rich') return 'success'
  if (status === 'partial') return 'warning'
  return 'error'
}

function healthTone(status: KnowledgeHealthStatus): BadgeTone {
  if (status === 'ready') return 'success'
  if (status === 'failed') return 'error'
  if (status === 'processing' || status === 'keyword_only' || status === 'empty') return 'warning'
  return 'muted'
}

function severityTone(level: 'high' | 'medium' | 'low'): BadgeTone {
  if (level === 'high') return 'error'
  if (level === 'medium') return 'warning'
  return 'muted'
}

function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('knowledge.finishSetup')}` : null}
    </Alert>
  )
}

/** Manager-focused Knowledge Profile screen showing live project knowledge, AI digest, and retrieval tests. */
export function KnowledgeProfileScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate?: (route: RouteId) => void
}): ReactNode {
  const { t, locale, formatNumber, formatDateTime } = useI18n()
  const session = useOptionalSession()
  const companies = session?.companies ?? []
  const currentCompany = companies.find((c) => c.id === companyId) ?? session?.company
  const canEdit = currentCompany?.role !== 'viewer'

  const [tab, setTab] = useState<ProfileTab>(readProfileTabFromLocation)
  const [profile, setProfile] = useState<KnowledgeProfileResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [notice, setNotice] = useState<string | null>(null)
  const [actionError, setActionError] = useState<string | null>(null)

  // Explorer filters
  const [selectedCategory, setSelectedCategory] = useState<string>('all')
  const [sourceFilter, setSourceFilter] = useState<SourceFilter>('all')
  const [healthFilter, setHealthFilter] = useState<HealthFilter>('all')
  const [sortOrder, setSortOrder] = useState<ExplorerSortOrder>('newest')
  const [showSuperseded, setShowSuperseded] = useState(false)
  const [explorerQuery, setExplorerQuery] = useState('')
  const [expandedItemIds, setExpandedItemIds] = useState<Record<string, boolean>>({})

  // Inline section reclassification state
  const [editingSectionId, setEditingSectionId] = useState<string | null>(null)
  const [sectionCategoryDraft, setSectionCategoryDraft] = useState<string>('')
  const [sectionTagsDraft, setSectionTagsDraft] = useState<string>('')
  const [savingSectionId, setSavingSectionId] = useState<string | null>(null)

  // AI digest synthesis state
  const [generatingDigest, setGeneratingDigest] = useState(false)

  // Retrieval simulator state
  const [simQuery, setSimQuery] = useState('')
  const [simAgentRole, setSimAgentRole] = useState<string>('all')
  const [simTopK, setSimTopK] = useState<string>('8')
  const [simLoading, setSimLoading] = useState(false)
  const [simError, setSimError] = useState<string | null>(null)
  const [simResult, setSimResult] = useState<KnowledgeSearchResponse | null>(null)

  // Quick-Edit / Quick-Create / Image-Edit / Delete dialog states
  const [editModal, setEditModal] = useState<QuickEditState | null>(null)
  const [savingEdit, setSavingEdit] = useState(false)
  const [createModal, setCreateModal] = useState<QuickCreateState | null>(null)
  const [savingCreate, setSavingCreate] = useState(false)
  const [imageModal, setImageModal] = useState<ImageEditState | null>(null)
  const [savingImage, setSavingImage] = useState(false)
  const [supersedeModal, setSupersedeModal] = useState<SupersedeModalState | null>(null)
  const [savingSupersede, setSavingSupersede] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<{ id: string; title: string } | null>(null)
  const [deleting, setDeleting] = useState(false)

  const editEpochRef = useRef(0)
  const activeCompanyRef = useRef(companyId)
  activeCompanyRef.current = companyId

  useEffect(() => {
    return subscribeNavigation(() => {
      setTab(readProfileTabFromLocation())
    })
  }, [])

  const selectTab = useCallback((next: ProfileTab) => {
    setTab(next)
    if (getRouteSlug() === 'ho-so-kien-thuc') {
      navigateTo(`/ho-so-kien-thuc?tab=${next}`, { replace: true, skipLeaveGuard: true })
    }
  }, [])

  // Reset per-company state cleanly when switching workspaces.
  useEffect(() => {
    editEpochRef.current += 1
    setProfile(null)
    setError(null)
    setNotice(null)
    setActionError(null)
    setSelectedCategory('all')
    setSourceFilter('all')
    setHealthFilter('all')
    setExplorerQuery('')
    setExpandedItemIds({})
    setEditingSectionId(null)
    setSimResult(null)
    setSimError(null)
    setEditModal(null)
    setCreateModal(null)
    setImageModal(null)
    setSupersedeModal(null)
    setDeleteTarget(null)
    setShowSuperseded(false)
    setSortOrder('newest')
  }, [companyId])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .knowledgeProfile(companyId)
      .then((res) => {
        if (!cancelled) setProfile(res)
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setError(cause instanceof ApiError ? cause : new ApiError(0, 'network', t('common.cannotConnectServer')))
      })
      .finally(() => {
        if (!cancelled) setLoading(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  const activeProfile = profile?.companyId === companyId ? profile : null

  const categoryOptions = useMemo(
    () =>
      KB_CATEGORIES.map((cat) => ({
        value: cat.code,
        label: `${getCategoryLabel(cat.code, t)} (${cat.code})`,
      })),
    [t],
  )

  const openLibrary = useCallback(() => {
    if (onNavigate) onNavigate('kho-kien-thuc')
    else navigateTo('/kho-kien-thuc')
  }, [onNavigate])

  const openQuickEdit = useCallback(
    async (docId: string, fallbackTitle?: string) => {
      const epoch = ++editEpochRef.current
      const targetCompany = companyId
      setActionError(null)
      setNotice(null)
      setEditModal({
        docId,
        path: '',
        originalName: null,
        isUpload: false,
        title: fallbackTitle ?? '',
        category: KB_CATEGORIES[0].code,
        tags: '',
        content: '',
        reclassify: false,
        supersedes: [],
        loading: true,
      })
      try {
        const detail = await api.knowledgeDocument(targetCompany, docId)
        if (activeCompanyRef.current !== targetCompany || editEpochRef.current !== epoch) return
        const doc = detail.document
        const isUpload = Boolean(doc.originalName) || doc.source === 'upload' || doc.source === 'upload-auto'
        setEditModal({
          docId: doc.id,
          path: doc.path,
          originalName: doc.originalName ?? null,
          isUpload,
          title: doc.title,
          category: doc.category,
          tags: doc.tags.join(', '),
          content: doc.content ?? '',
          reclassify: false,
          supersedes: [],
          loading: false,
        })
      } catch (cause) {
        if (activeCompanyRef.current !== targetCompany || editEpochRef.current !== epoch) return
        setEditModal(null)
        setActionError(cause instanceof ApiError ? cause.message : t('knowledge.detailError'))
      }
    },
    [companyId, t],
  )

  const openQuickCreate = useCallback(
    (category?: string, suggestedTitle?: string, suggestedBody?: string) => {
      const cat = category && KB_CATEGORIES.some((c) => c.code === category) ? category : KB_CATEGORIES[0].code
      const title = suggestedTitle?.trim() ?? ''
      const slug = title ? slugifyTitle(title) : 'tai-lieu-moi'
      setActionError(null)
      setNotice(null)
      setCreateModal({
        title,
        path: `${cat}/${slug}.md`,
        pathTouched: false,
        category: cat,
        tags: '',
        content: suggestedBody ?? (title ? `# ${title}\n\n` : t('knowledge.sampleContent')),
        supersedes: [],
      })
    },
    [t],
  )

  const openImageEdit = useCallback((img: KnowledgeProductImageSummaryView) => {
    setActionError(null)
    setNotice(null)
    setImageModal({
      docId: img.id,
      title: img.title,
      product: img.product ?? '',
      brand: img.brand ?? '',
      description: img.description ?? '',
      tags: img.tags.join(', '),
    })
  }, [])

  async function handleSaveQuickEdit(): Promise<void> {
    if (!editModal || editModal.loading) return
    if (!editModal.title.trim()) {
      setActionError(t('knowledge.needPathAndTitle'))
      return
    }
    setSavingEdit(true)
    setActionError(null)
    setNotice(null)
    try {
      await api.updateKnowledgeContent(companyId, editModal.docId, {
        title: editModal.title.trim(),
        category: editModal.category,
        tags: editModal.tags
          .split(',')
          .map((tag) => tag.trim())
          .filter(Boolean),
        content: editModal.content,
        reclassify: editModal.isUpload ? editModal.reclassify : false,
        supersedes: editModal.supersedes.length > 0 ? editModal.supersedes : undefined,
      })
      setEditModal(null)
      setNotice(t('knowledgeProfile.edit.saveSuccess'))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledgeProfile.edit.saveError'))
    } finally {
      setSavingEdit(false)
    }
  }

  async function handleSaveQuickCreate(): Promise<void> {
    if (!createModal) return
    if (!createModal.title.trim() || !createModal.path.trim()) {
      setActionError(t('knowledge.needPathAndTitle'))
      return
    }
    setSavingCreate(true)
    setActionError(null)
    setNotice(null)
    try {
      await api.upsertKnowledge(companyId, {
        path: createModal.path.trim(),
        title: createModal.title.trim(),
        category: createModal.category,
        tags: createModal.tags
          .split(',')
          .map((tag) => tag.trim())
          .filter(Boolean),
        content: createModal.content,
        supersedes: createModal.supersedes.length > 0 ? createModal.supersedes : undefined,
      })
      setCreateModal(null)
      setNotice(t('knowledgeProfile.create.saveSuccess'))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    } finally {
      setSavingCreate(false)
    }
  }

  async function handleSaveImageEdit(): Promise<void> {
    if (!imageModal) return
    setSavingImage(true)
    setActionError(null)
    setNotice(null)
    try {
      await api.updateKnowledgeImageMetadata(companyId, imageModal.docId, {
        product: imageModal.product.trim(),
        brand: imageModal.brand.trim(),
        description: imageModal.description.trim(),
        tags: imageModal.tags
          .split(',')
          .map((tag) => tag.trim())
          .filter(Boolean),
      })
      setImageModal(null)
      setNotice(t('knowledgeProfile.edit.saveSuccess'))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    } finally {
      setSavingImage(false)
    }
  }

  async function handleConfirmSupersede(): Promise<void> {
    if (!supersedeModal || !supersedeModal.replacementId) return
    setSavingSupersede(true)
    setActionError(null)
    setNotice(null)
    try {
      await api.setKnowledgeSupersession(companyId, supersedeModal.docId, supersedeModal.replacementId)
      setNotice(t('knowledgeProfile.supersededSuccess', { title: supersedeModal.title }))
      setSupersedeModal(null)
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    } finally {
      setSavingSupersede(false)
    }
  }

  async function handleRestoreDocument(docId: string, title: string): Promise<void> {
    setActionError(null)
    setNotice(null)
    try {
      await api.setKnowledgeSupersession(companyId, docId, null)
      setNotice(t('knowledgeProfile.restoredSuccess', { title }))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    }
  }

  async function handleConfirmDelete(): Promise<void> {
    if (!deleteTarget) return
    setDeleting(true)
    setActionError(null)
    setNotice(null)
    try {
      await api.deleteKnowledge(companyId, deleteTarget.id)
      setNotice(t('knowledgeProfile.delete.success', { title: deleteTarget.title }))
      setDeleteTarget(null)
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.deleteError'))
    } finally {
      setDeleting(false)
    }
  }

  async function handleSaveSection(item: KnowledgeProfileItemView): Promise<void> {
    if (!item.sectionId) return
    setSavingSectionId(item.sectionId)
    setActionError(null)
    setNotice(null)
    try {
      await api.updateKnowledgeSection(companyId, item.documentId, item.sectionId, {
        category: sectionCategoryDraft || item.category,
        tags: sectionTagsDraft
          .split(',')
          .map((tag) => tag.trim())
          .filter(Boolean),
      })
      setEditingSectionId(null)
      setNotice(t('knowledgeProfile.explorer.sectionUpdated'))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.sectionSaveError'))
    } finally {
      setSavingSectionId(null)
    }
  }

  async function handleRetryClassification(docId: string): Promise<void> {
    setActionError(null)
    setNotice(null)
    try {
      await api.retryKnowledgeClassification(companyId, docId)
      setNotice(t('knowledgeProfile.explorer.retryingClassify'))
      reload()
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledge.classificationError'))
    }
  }

  async function handleGenerateDigest(): Promise<void> {
    setGeneratingDigest(true)
    setActionError(null)
    setNotice(null)
    try {
      const res = await api.generateKnowledgeDigest(companyId)
      setProfile((prev) => (prev && prev.companyId === companyId ? { ...prev, digest: res.digest } : prev))
      setNotice(t('knowledgeProfile.digestGenerated'))
      selectTab('digest')
    } catch (cause) {
      setActionError(cause instanceof ApiError ? cause.message : t('knowledgeProfile.digestError'))
    } finally {
      setGeneratingDigest(false)
    }
  }

  async function handleRunSimulation(event?: FormEvent): Promise<void> {
    event?.preventDefault()
    const trimmed = simQuery.trim()
    if (!trimmed) return
    setSimLoading(true)
    setSimError(null)
    try {
      const result = await api.searchKnowledge(companyId, {
        query: trimmed,
        agentRole: simAgentRole === 'all' ? null : simAgentRole,
        topK: Number(simTopK) || 8,
      })
      setSimResult(result)
    } catch (cause) {
      setSimError(cause instanceof ApiError ? cause.message : t('common.unexpectedError'))
    } finally {
      setSimLoading(false)
    }
  }

  // Deduplicated list of active text documents used by supersede pickers, newest content first.
  const activeTextDocuments = useMemo(() => {
    if (!activeProfile) return []
    const byId = new Map<
      string,
      { id: string; title: string; path: string; category: string; contentUpdatedAt: string }
    >()
    for (const cat of activeProfile.categories) {
      for (const item of cat.items) {
        if (item.isSuperseded) continue
        if (!byId.has(item.documentId)) {
          byId.set(item.documentId, {
            id: item.documentId,
            title: item.documentTitle,
            path: item.path,
            category: item.category,
            contentUpdatedAt: item.contentUpdatedAt,
          })
        }
      }
    }
    return [...byId.values()].sort((a, b) => b.contentUpdatedAt.localeCompare(a.contentUpdatedAt))
  }, [activeProfile])

  // Filtered categories & items for the Knowledge Explorer.
  const filteredCategories = useMemo<KnowledgeProfileCategoryView[]>(() => {
    if (!activeProfile) return []
    if (selectedCategory === 'images') return []
    const q = explorerQuery.trim().toLowerCase()
    const includeSuperseded = showSuperseded || healthFilter === 'superseded'
    return activeProfile.categories
      .filter((cat) => selectedCategory === 'all' || cat.code === selectedCategory)
      .map((cat) => {
        const matchingItems = cat.items
          .filter((item) => {
            if (item.isSuperseded && !includeSuperseded) return false
            if (sourceFilter !== 'all' && item.sourceKind !== sourceFilter) return false
            if (healthFilter === 'stale' && !item.isStale) return false
            if (healthFilter !== 'all' && healthFilter !== 'stale' && item.healthStatus !== healthFilter) return false
            if (!q) return true
            return (
              item.title.toLowerCase().includes(q) ||
              item.documentTitle.toLowerCase().includes(q) ||
              item.path.toLowerCase().includes(q) ||
              (item.originalName?.toLowerCase().includes(q) ?? false) ||
              item.tags.some((tag) => tag.toLowerCase().includes(q)) ||
              item.headings.some((heading) => heading.toLowerCase().includes(q)) ||
              item.excerpt.toLowerCase().includes(q)
            )
          })
          .sort((a, b) => {
            if (a.isSuperseded !== b.isSuperseded) return a.isSuperseded ? 1 : -1
            if (sortOrder === 'title') return a.title.localeCompare(b.title, locale)
            return b.contentUpdatedAt.localeCompare(a.contentUpdatedAt)
          })
        return { ...cat, items: matchingItems }
      })
      .filter((cat) => selectedCategory !== 'all' || cat.items.length > 0 || (!q && sourceFilter === 'all' && healthFilter === 'all'))
  }, [activeProfile, selectedCategory, sourceFilter, healthFilter, explorerQuery, showSuperseded, sortOrder, locale])

  const filteredProductImages = useMemo(() => {
    if (!activeProfile) return []
    if (selectedCategory !== 'all' && selectedCategory !== 'images') return []
    if (sourceFilter !== 'all' && sourceFilter !== 'upload') return []
    if (healthFilter !== 'all') return []
    const q = explorerQuery.trim().toLowerCase()
    if (!q) return activeProfile.productImages
    return activeProfile.productImages.filter(
      (img) =>
        img.title.toLowerCase().includes(q) ||
        (img.product?.toLowerCase().includes(q) ?? false) ||
        (img.brand?.toLowerCase().includes(q) ?? false) ||
        (img.description?.toLowerCase().includes(q) ?? false) ||
        img.tags.some((tag) => tag.toLowerCase().includes(q)),
    )
  }, [activeProfile, selectedCategory, sourceFilter, healthFilter, explorerQuery])

  const totalExplorerItems = useMemo(
    () => (activeProfile ? activeProfile.categories.reduce((sum, cat) => sum + cat.itemCount, 0) : 0),
    [activeProfile],
  )

  const visibleExplorerItems = useMemo(
    () => filteredCategories.reduce((sum, cat) => sum + cat.items.length, 0),
    [filteredCategories],
  )

  const selectedSimAgent = useMemo(
    () => activeProfile?.agents.find((a) => a.role === simAgentRole) ?? null,
    [activeProfile, simAgentRole],
  )

  if (loading && !activeProfile) {
    return (
      <PageContainer wide>
        <PageHeader description={t('knowledgeProfile.subtitle')}>{t('knowledgeProfile.title')}</PageHeader>
        <LoadingSpinner label={t('knowledgeProfile.loading')} />
      </PageContainer>
    )
  }

  if (error && !activeProfile) {
    return (
      <PageContainer wide>
        <PageHeader description={t('knowledgeProfile.subtitle')}>{t('knowledgeProfile.title')}</PageHeader>
        <ScreenErrorAlert error={error} />
        <div style={{ marginTop: 12 }}>
          <Button variant="secondary" onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </PageContainer>
    )
  }

  if (!activeProfile) return null

  const { overview, alerts, digest } = activeProfile
  const attentionCount = overview.failedDocuments + overview.keywordOnlyDocuments + overview.staleDocuments
  const emptyCategoryAlerts = alerts.filter((a) => a.kind === 'empty_category' && a.category)
  const failedAlert = alerts.find((a) => a.kind === 'failed_classification')
  const emptyContentAlert = alerts.find((a) => a.kind === 'empty_content')
  const unembeddedAlert = alerts.find((a) => a.kind === 'unembedded')
  const staleAlert = alerts.find((a) => a.kind === 'stale_documents')
  const hasFilters =
    selectedCategory !== 'all' ||
    sourceFilter !== 'all' ||
    healthFilter !== 'all' ||
    explorerQuery.trim().length > 0

  return (
    <PageContainer wide>
      <PageHeader description={t('knowledgeProfile.subtitle')}>{t('knowledgeProfile.title')}</PageHeader>

      {/* Company context & primary actions bar */}
      <div className="knowledge-company-bar kp__topbar">
        <div className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <span style={{ fontWeight: 600 }}>{t('knowledge.activeCompany')}</span>
          <Badge tone="primary">{currentCompany?.name ?? companyId}</Badge>
          <span className="kp__source-strip">
            <Badge tone="muted">📤 {t('knowledgeProfile.source.upload')}: {formatNumber(overview.bySource.upload)}</Badge>
            <Badge tone="muted">✍️ {t('knowledgeProfile.source.manual')}: {formatNumber(overview.bySource.manual)}</Badge>
            <Badge tone="muted">🤖 {t('knowledgeProfile.source.agent')}: {formatNumber(overview.bySource.agent)}</Badge>
            <Badge tone="muted">🖼️ {formatNumber(overview.productImageCount)}</Badge>
          </span>
        </div>

        <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
          {canEdit ? (
            <>
              <Button small onClick={() => void handleGenerateDigest()} loading={generatingDigest}>
                ✨ {digest ? t('knowledgeProfile.refreshDigest') : t('knowledgeProfile.generateDigest')}
              </Button>
              <Button small variant="secondary" onClick={() => openQuickCreate()}>
                ＋ {t('knowledgeProfile.addKnowledge')}
              </Button>
            </>
          ) : null}
          <Button small variant="secondary" onClick={openLibrary}>
            📚 {t('knowledgeProfile.openLibrary')}
          </Button>
          <Button small variant="secondary" onClick={reload} loading={loading}>
            {t('common.refresh')}
          </Button>
        </div>
      </div>

      {!canEdit ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="info">{t('knowledgeProfile.viewerHint')}</Alert>
        </div>
      ) : null}

      {notice ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="success">{notice}</Alert>
        </div>
      ) : null}
      {actionError ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone="error">{actionError}</Alert>
        </div>
      ) : null}

      {/* Top KPI overview strip */}
      <div className="kp__kpi-grid">
        <StatCard
          label={t('knowledgeProfile.kpi.coverage')}
          value={t('knowledgeProfile.kpi.coverageValue', {
            covered: formatNumber(overview.coveredCategories),
            total: formatNumber(overview.totalCategories),
          })}
          tone={
            overview.coveredCategories === overview.totalCategories
              ? 'success'
              : overview.coveredCategories > 0
                ? 'warning'
                : 'error'
          }
          description={t('knowledgeProfile.kpi.coverageHint', { percent: formatNumber(overview.coveragePercent) })}
        />
        <StatCard
          label={t('knowledgeProfile.kpi.readyDocs')}
          value={`${formatNumber(overview.readyDocuments + overview.keywordOnlyDocuments)}/${formatNumber(overview.totalDocuments)}`}
          tone={overview.totalDocuments > 0 && overview.failedDocuments === 0 ? 'success' : 'warning'}
          description={t('knowledgeProfile.kpi.readyHint', {
            sections: formatNumber(overview.totalSections),
            chunks: formatNumber(overview.totalChunks),
            tokens: formatNumber(overview.totalTokens),
          })}
        />
        <StatCard
          label={t('knowledgeProfile.kpi.attention')}
          value={formatNumber(attentionCount)}
          tone={overview.failedDocuments > 0 ? 'error' : attentionCount > 0 ? 'warning' : 'success'}
          description={
            attentionCount > 0
              ? t('knowledgeProfile.kpi.attentionHint', { days: formatNumber(activeProfile.staleThresholdDays) })
              : t('knowledgeProfile.kpi.attentionClean')
          }
        />
        <button
          type="button"
          className="kp__kpi-button"
          onClick={() => {
            setSelectedCategory('all')
            setSourceFilter('agent')
            setHealthFilter('all')
            selectTab('explorer')
          }}
        >
          <StatCard
            label={t('knowledgeProfile.kpi.agentDocs')}
            value={formatNumber(overview.bySource.agent)}
            description={t('knowledgeProfile.kpi.agentDocsHint')}
          />
        </button>
      </div>

      {/* Deterministic accuracy & health alerts */}
      {alerts.length > 0 ? (
        <Card title={t('knowledgeProfile.alertsTitle')}>
          <div className="kp__alerts-list">
            {emptyCategoryAlerts.length > 0 ? (
              <div className="kp__alert-row">
                <Alert tone="warning">
                  <div className="kp__alert-body">
                    <span>
                      {t('knowledgeProfile.alert.emptyCategories', {
                        categories: emptyCategoryAlerts
                          .map((a) => (a.category ? `${getCategoryLabel(a.category, t)} (${a.category})` : ''))
                          .filter(Boolean)
                          .join(', '),
                      })}
                    </span>
                    {canEdit && emptyCategoryAlerts[0]?.category ? (
                      <Button
                        small
                        variant="secondary"
                        onClick={() => openQuickCreate(emptyCategoryAlerts[0]?.category ?? undefined)}
                      >
                        ＋ {t('knowledgeProfile.alert.fillGap')}
                      </Button>
                    ) : null}
                  </div>
                </Alert>
              </div>
            ) : null}

            {failedAlert ? (
              <div className="kp__alert-row">
                <Alert tone="error">
                  <div className="kp__alert-body">
                    <span>{t('knowledgeProfile.alert.failedDocs', { n: formatNumber(failedAlert.count) })}</span>
                    <Button
                      small
                      variant="secondary"
                      onClick={() => {
                        setSelectedCategory('all')
                        setSourceFilter('all')
                        setHealthFilter('failed')
                        selectTab('explorer')
                      }}
                    >
                      {t('knowledgeProfile.alert.filterFailed')}
                    </Button>
                  </div>
                </Alert>
              </div>
            ) : null}

            {emptyContentAlert ? (
              <div className="kp__alert-row">
                <Alert tone="warning">
                  <div className="kp__alert-body">
                    <span>{t('knowledgeProfile.alert.emptyContent', { n: formatNumber(emptyContentAlert.count) })}</span>
                  </div>
                </Alert>
              </div>
            ) : null}

            {unembeddedAlert ? (
              <div className="kp__alert-row">
                <Alert tone="info">
                  <div className="kp__alert-body">
                    <span>{t('knowledgeProfile.alert.unembedded', { n: formatNumber(unembeddedAlert.count) })}</span>
                    <Button small variant="secondary" onClick={openLibrary}>
                      {t('knowledgeProfile.alert.goReindex')}
                    </Button>
                  </div>
                </Alert>
              </div>
            ) : null}

            {staleAlert ? (
              <div className="kp__alert-row">
                <Alert tone="warning">
                  <div className="kp__alert-body">
                    <span>
                      {t('knowledgeProfile.alert.staleDocs', {
                        n: formatNumber(staleAlert.count),
                        days: formatNumber(activeProfile.staleThresholdDays),
                      })}
                    </span>
                    <Button
                      small
                      variant="secondary"
                      onClick={() => {
                        setSelectedCategory('all')
                        setSourceFilter('all')
                        setHealthFilter('stale')
                        selectTab('explorer')
                      }}
                    >
                      {t('knowledgeProfile.alert.filterStale')}
                    </Button>
                  </div>
                </Alert>
              </div>
            ) : null}
          </div>
        </Card>
      ) : null}

      {/* Always-visible 6-pillar knowledge coverage map */}
      <Card title={t('knowledgeProfile.pillarsTitle')} subtitle={t('knowledgeProfile.pillarsHint')}>
        <div className="kp__pillars-grid">
          {activeProfile.categories.map((cat) => {
            const isActive = tab === 'explorer' && selectedCategory === cat.code
            return (
              <button
                key={cat.code}
                type="button"
                className={`kp__pillar-card kp__pillar-card--${cat.status} ${isActive ? 'kp__pillar-card--active' : ''}`}
                onClick={() => {
                  setSelectedCategory((prev) => (prev === cat.code && tab === 'explorer' ? 'all' : cat.code))
                  selectTab('explorer')
                }}
              >
                <div className="kp__pillar-head">
                  <span className="kp__pillar-code">{cat.code}</span>
                  <Badge tone={coverageTone(cat.status)}>
                    {t(`knowledgeProfile.coverage.${cat.status}` as MessageKey)}
                  </Badge>
                </div>
                <div className="kp__pillar-title">{getCategoryLabel(cat.code, t)}</div>
                <div className="kp__pillar-meta">
                  {cat.itemCount > 0
                    ? t('knowledgeProfile.pillarMeta', {
                        items: formatNumber(cat.itemCount),
                        tokens: formatNumber(cat.tokenCount),
                      })
                    : t('knowledgeProfile.pillarNoData')}
                </div>
                <div className="kp__pillar-foot">
                  <span>👁 {t('knowledgeProfile.pillarReaders', { n: formatNumber(cat.readers.length) })}</span>
                  {cat.lastUpdatedAt ? (
                    <span>{t('knowledgeProfile.pillarUpdated', { time: formatDateTime(cat.lastUpdatedAt) })}</span>
                  ) : null}
                </div>
              </button>
            )
          })}
        </div>
      </Card>

      {/* Primary workspace tabs */}
      <div className="knowledge-tabs" role="tablist">
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'explorer'}
          onClick={() => selectTab('explorer')}
        >
          📚 {t('knowledgeProfile.tab.explorer', { n: formatNumber(totalExplorerItems) })}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'digest'}
          onClick={() => selectTab('digest')}
        >
          ✨ {t('knowledgeProfile.tab.digest')}
          {digest?.isStale ? <Badge tone="warning">!</Badge> : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={tab === 'simulator'}
          onClick={() => selectTab('simulator')}
        >
          🔎 {t('knowledgeProfile.tab.simulator')}
        </button>
      </div>

      {/* TAB 1: LIVE KNOWLEDGE EXPLORER */}
      {tab === 'explorer' ? (
        <div className="cot" style={{ gap: 16 }}>
          <Card>
            <div className="kp__filters">
              <div className="kp__filters-search">
                <TextInput
                  value={explorerQuery}
                  onChange={setExplorerQuery}
                  placeholder={t('knowledgeProfile.explorer.searchPlaceholder')}
                />
              </div>
              <SelectInput
                value={selectedCategory}
                onChange={setSelectedCategory}
                options={[
                  { value: 'all', label: t('knowledgeProfile.explorer.allCategories') },
                  ...categoryOptions,
                  {
                    value: 'images',
                    label: t('knowledgeProfile.explorer.productImagesTab', {
                      n: formatNumber(activeProfile.productImages.length),
                    }),
                  },
                ]}
              />
              <SelectInput
                value={sourceFilter}
                onChange={(val) => setSourceFilter(val as SourceFilter)}
                options={[
                  { value: 'all', label: t('knowledgeProfile.source.all') },
                  { value: 'upload', label: t('knowledgeProfile.source.upload') },
                  { value: 'manual', label: t('knowledgeProfile.source.manual') },
                  { value: 'agent', label: t('knowledgeProfile.source.agent') },
                  { value: 'seed', label: t('knowledgeProfile.source.seed') },
                ]}
              />
              <SelectInput
                value={healthFilter}
                onChange={(val) => setHealthFilter(val as HealthFilter)}
                options={[
                  { value: 'all', label: t('knowledgeProfile.health.all') },
                  { value: 'ready', label: t('knowledgeProfile.health.ready') },
                  { value: 'keyword_only', label: t('knowledgeProfile.health.keyword_only') },
                  { value: 'processing', label: t('knowledgeProfile.health.processing') },
                  { value: 'failed', label: t('knowledgeProfile.health.failed') },
                  { value: 'superseded', label: t('knowledgeProfile.health.superseded') },
                  {
                    value: 'stale',
                    label: t('knowledgeProfile.health.staleOnly', {
                      days: formatNumber(activeProfile.staleThresholdDays),
                    }),
                  },
                ]}
              />
              {hasFilters ? (
                <Button
                  small
                  variant="secondary"
                  onClick={() => {
                    setSelectedCategory('all')
                    setSourceFilter('all')
                    setHealthFilter('all')
                    setExplorerQuery('')
                  }}
                >
                  {t('knowledgeProfile.explorer.clearFilters')}
                </Button>
              ) : null}
            </div>
            <div className="kp__explorer-toolbar-row">
              <div style={{ minWidth: 220 }}>
                <SelectInput
                  value={sortOrder}
                  onChange={(val) => setSortOrder(val as ExplorerSortOrder)}
                  options={[
                    { value: 'newest', label: t('knowledgeProfile.sortNewest') },
                    { value: 'title', label: t('knowledgeProfile.sortTitle') },
                  ]}
                />
              </div>
              {overview.supersededDocuments > 0 ? (
                <label className="kp__checkbox-row">
                  <input
                    type="checkbox"
                    checked={showSuperseded || healthFilter === 'superseded'}
                    disabled={healthFilter === 'superseded'}
                    onChange={(e) => setShowSuperseded(e.currentTarget.checked)}
                  />
                  <span>
                    {t('knowledgeProfile.showSuperseded', {
                      n: formatNumber(overview.supersededDocuments),
                    })}
                  </span>
                </label>
              ) : null}
            </div>
          </Card>

          {overview.totalDocuments === 0 && activeProfile.productImages.length === 0 ? (
            <Card>
              <EmptyState>{t('knowledgeProfile.explorer.emptyProject')}</EmptyState>
              <div className="hang" style={{ justifyContent: 'center', marginTop: 12, gap: 8 }}>
                {canEdit ? (
                  <Button onClick={() => openQuickCreate()}>＋ {t('knowledgeProfile.addKnowledge')}</Button>
                ) : null}
                <Button variant="secondary" onClick={openLibrary}>
                  📚 {t('knowledgeProfile.openLibrary')}
                </Button>
              </div>
            </Card>
          ) : visibleExplorerItems === 0 && filteredProductImages.length === 0 ? (
            <Card>
              <EmptyState>{t('knowledgeProfile.explorer.noMatch')}</EmptyState>
            </Card>
          ) : (
            <>
              {filteredCategories.map((cat) => (
                <Card
                  key={cat.code}
                  title={
                    <span className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                      <span>{getCategoryLabel(cat.code, t)}</span>
                      <code className="kp__code-pill">{cat.code}</code>
                      <Badge tone={coverageTone(cat.status)}>
                        {t(`knowledgeProfile.coverage.${cat.status}` as MessageKey)}
                      </Badge>
                    </span>
                  }
                  subtitle={cat.description}
                  action={
                    canEdit ? (
                      <Button small variant="secondary" onClick={() => openQuickCreate(cat.code)}>
                        ＋ {t('knowledgeProfile.explorer.addForCategory')}
                      </Button>
                    ) : null
                  }
                >
                  {/* Agent ACL strip for this pillar */}
                  <div className="kp__acl-strip">
                    <div className="kp__acl-group">
                      <span className="kp__acl-label">{t('knowledgeProfile.explorer.readersLabel')}</span>
                      {cat.readers.length > 0 ? (
                        cat.readers.map((agent) => (
                          <Badge key={`r-${cat.code}-${agent.role}`} tone="muted">
                            {agent.displayName}
                          </Badge>
                        ))
                      ) : (
                        <span className="kp__muted-text">{t('knowledgeProfile.explorer.noAgents')}</span>
                      )}
                    </div>
                    {cat.writers.length > 0 ? (
                      <div className="kp__acl-group">
                        <span className="kp__acl-label">{t('knowledgeProfile.explorer.writersLabel')}</span>
                        {cat.writers.map((agent) => (
                          <Badge key={`w-${cat.code}-${agent.role}`} tone="primary">
                            {agent.displayName}
                          </Badge>
                        ))}
                      </div>
                    ) : null}
                  </div>

                  {cat.items.length === 0 ? (
                    <EmptyState>{t('knowledgeProfile.pillarNoData')}</EmptyState>
                  ) : (
                    <div className="kp__items-list">
                      {cat.items.map((item) => {
                        const isExpanded = Boolean(expandedItemIds[item.id])
                        const hasMoreText = item.content.length > item.excerpt.length + 20
                        const displayMarkdown = isExpanded ? item.content : item.excerpt
                        const isSectionEditing = Boolean(item.sectionId && editingSectionId === item.sectionId)
                        return (
                          <article
                            key={item.id}
                            className={`kp__item-card ${item.isSuperseded ? 'kp__item-card--superseded' : ''}`}
                          >
                            <header className="kp__item-head">
                              <div className="kp__item-title-block">
                                <h3 className="kp__item-title">{item.title}</h3>
                                <div className="kp__item-sub">
                                  {item.kind === 'section' ? (
                                    <span>
                                      {t('knowledgeProfile.explorer.sectionOf', {
                                        file: item.originalName ?? item.documentTitle,
                                      })}
                                      {' · '}
                                      {item.assignmentSource === 'manual'
                                        ? t('knowledgeProfile.explorer.confidenceManual')
                                        : t('knowledgeProfile.explorer.confidenceAi', {
                                            percent: formatNumber(Math.round((item.confidence ?? 0.8) * 100)),
                                          })}
                                    </span>
                                  ) : (
                                    <code>{item.originalName ?? item.path}</code>
                                  )}
                                  <span>
                                    {' · '}
                                    {t('knowledge.versionLine', {
                                      version: formatNumber(item.version),
                                      time: formatDateTime(item.contentUpdatedAt || item.updatedAt),
                                    })}
                                  </span>
                                </div>
                                {item.isSuperseded && item.supersededBy ? (
                                  <div style={{ marginTop: 4 }}>
                                    <button
                                      type="button"
                                      className="kp__source-link"
                                      onClick={() => void openQuickEdit(item.supersededBy!.id, item.supersededBy!.title)}
                                    >
                                      ↳ {t('knowledgeProfile.supersededByBadge', { title: item.supersededBy.title })}
                                    </button>
                                  </div>
                                ) : null}
                                {!item.isSuperseded && item.supersedes.length > 0 ? (
                                  <div className="kp__muted-text" style={{ marginTop: 4 }}>
                                    {t('knowledgeProfile.supersedesNote', {
                                      titles: item.supersedes.map((s) => s.title).join(', '),
                                    })}
                                  </div>
                                ) : null}
                              </div>

                              <div className="kp__item-badges">
                                {item.isNewestInCategory && !item.isSuperseded ? (
                                  <Badge tone="success">🆕 {t('knowledgeProfile.newestBadge')}</Badge>
                                ) : null}
                                <Badge tone={item.sourceKind === 'agent' ? 'primary' : 'muted'}>
                                  {item.sourceKind === 'agent' && item.sourceAgentRole
                                    ? `🤖 ${t('knowledgeProfile.source.agentBy', { role: item.sourceAgentRole })}`
                                    : t(`knowledgeProfile.source.${item.sourceKind}` as MessageKey)}
                                </Badge>
                                <Badge tone={healthTone(item.healthStatus)}>
                                  {t(`knowledgeProfile.health.${item.healthStatus}` as MessageKey)}
                                </Badge>
                                {item.isStale ? (
                                  <Badge tone="warning">
                                    {t('knowledgeProfile.health.stale', {
                                      days: formatNumber(activeProfile.staleThresholdDays),
                                    })}
                                  </Badge>
                                ) : null}
                              </div>
                            </header>

                            {item.headings.length > 0 ? (
                              <div className="kp__headings-strip">
                                {item.headings.map((heading, idx) => (
                                  <span key={`${item.id}-h-${idx}`} className="kp__heading-chip">
                                    # {heading}
                                  </span>
                                ))}
                              </div>
                            ) : null}

                            {item.tags.length > 0 ? (
                              <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                                {item.tags.map((tag) => (
                                  <Badge key={`${item.id}-tag-${tag}`} tone="muted">
                                    #{tag}
                                  </Badge>
                                ))}
                              </div>
                            ) : null}

                            {item.classificationStatus === 'failed' && item.classificationError ? (
                              <Alert tone="error">{item.classificationError}</Alert>
                            ) : null}

                            {displayMarkdown ? (
                              <div className={`kp__item-content ${isExpanded ? 'kp__item-content--expanded' : ''}`}>
                                <Markdown>{displayMarkdown}</Markdown>
                              </div>
                            ) : (
                              <div className="kp__muted-text">{t('knowledgeProfile.health.empty')}</div>
                            )}

                            {isExpanded && item.contentTruncated ? (
                              <div className="kp__muted-text">
                                {t('knowledgeProfile.explorer.truncatedNotice', {
                                  shown: formatNumber(item.content.length),
                                  total: formatNumber(item.totalChars),
                                })}
                              </div>
                            ) : null}

                            {isSectionEditing && item.sectionId ? (
                              <div className="kp__section-editor">
                                <div className="luoi luoi--2">
                                  <FormField label={t('knowledgeProfile.edit.categoryLabel')}>
                                    <SelectInput
                                      value={sectionCategoryDraft}
                                      onChange={setSectionCategoryDraft}
                                      options={categoryOptions}
                                    />
                                  </FormField>
                                  <FormField label={t('knowledge.sectionTags')}>
                                    <TextInput
                                      value={sectionTagsDraft}
                                      onChange={setSectionTagsDraft}
                                      placeholder="tag1, tag2"
                                    />
                                  </FormField>
                                </div>
                                <div className="hang" style={{ gap: 8, marginTop: 8 }}>
                                  <Button
                                    small
                                    loading={savingSectionId === item.sectionId}
                                    onClick={() => void handleSaveSection(item)}
                                  >
                                    {t('knowledgeProfile.explorer.saveSection')}
                                  </Button>
                                  <Button small variant="secondary" onClick={() => setEditingSectionId(null)}>
                                    {t('common.cancel')}
                                  </Button>
                                </div>
                              </div>
                            ) : null}

                            <footer className="kp__item-actions">
                              <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
                                {hasMoreText ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() =>
                                      setExpandedItemIds((prev) => ({ ...prev, [item.id]: !prev[item.id] }))
                                    }
                                  >
                                    {isExpanded
                                      ? t('knowledgeProfile.explorer.collapseContent')
                                      : t('knowledgeProfile.explorer.expandContent')}
                                  </Button>
                                ) : null}
                                {canEdit ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => void openQuickEdit(item.documentId, item.documentTitle)}
                                  >
                                    ✏️ {t('knowledgeProfile.explorer.editContent')}
                                  </Button>
                                ) : null}
                                {canEdit && item.kind === 'section' && item.sectionId ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => {
                                      if (isSectionEditing) {
                                        setEditingSectionId(null)
                                      } else {
                                        setEditingSectionId(item.sectionId)
                                        setSectionCategoryDraft(item.category)
                                        setSectionTagsDraft(item.tags.join(', '))
                                      }
                                    }}
                                  >
                                    🏷️{' '}
                                    {isSectionEditing
                                      ? t('knowledgeProfile.explorer.hideSectionEdit')
                                      : t('knowledgeProfile.explorer.editSection')}
                                  </Button>
                                ) : null}
                                {canEdit && item.classificationStatus === 'failed' ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => void handleRetryClassification(item.documentId)}
                                  >
                                    🔁 {t('knowledgeProfile.explorer.retryClassify')}
                                  </Button>
                                ) : null}
                                {canEdit && !item.isSuperseded ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => {
                                      const candidates = activeTextDocuments.filter((d) => d.id !== item.documentId)
                                      const preferred =
                                        candidates.find((d) => d.category === item.category) ?? candidates[0]
                                      setSupersedeModal({
                                        docId: item.documentId,
                                        title: item.documentTitle,
                                        category: item.category,
                                        replacementId: preferred?.id ?? '',
                                      })
                                    }}
                                  >
                                    🔄 {t('knowledgeProfile.markSuperseded')}
                                  </Button>
                                ) : null}
                                {canEdit && item.isSuperseded ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => void handleRestoreDocument(item.documentId, item.documentTitle)}
                                  >
                                    ♻️ {t('knowledgeProfile.restoreActive')}
                                  </Button>
                                ) : null}
                                {item.originalName ? (
                                  <a
                                    className="btn btn--phu btn--nho"
                                    href={api.knowledgeDownloadUrl(companyId, item.documentId)}
                                    style={{ textDecoration: 'none' }}
                                  >
                                    ⬇️ {t('knowledge.downloadOriginal')}
                                  </a>
                                ) : null}
                              </div>

                              {canEdit ? (
                                <Button
                                  small
                                  variant="danger"
                                  onClick={() =>
                                    setDeleteTarget({ id: item.documentId, title: item.documentTitle })
                                  }
                                >
                                  {t('common.delete')}
                                </Button>
                              ) : null}
                            </footer>
                          </article>
                        )
                      })}
                    </div>
                  )}
                </Card>
              ))}

              {/* Product image knowledge block */}
              {filteredProductImages.length > 0 ? (
                <Card
                  title={t('knowledgeProfile.explorer.imagesTitle', {
                    n: formatNumber(filteredProductImages.length),
                  })}
                  subtitle={t('knowledgeProfile.explorer.imagesHint')}
                >
                  <div className="kp__image-grid">
                    {filteredProductImages.map((img) => (
                      <div key={img.id} className="kp__image-card">
                        <div className="knowledge-image-card__thumb-wrap">
                          <img
                            src={api.knowledgeImageUrl(companyId, img.id)}
                            alt={img.product || img.title}
                            className="knowledge-image-card__thumb"
                            loading="lazy"
                          />
                        </div>
                        <div className="kp__image-body">
                          <div className="kp__image-title">{img.product || img.title}</div>
                          {img.brand ? (
                            <div className="kp__muted-text">
                              {t('knowledge.imageBrandName')}: <strong>{img.brand}</strong>
                            </div>
                          ) : null}
                          <p className="kp__image-desc">
                            {img.description || t('knowledgeProfile.explorer.noImageDesc')}
                          </p>
                          {img.tags.length > 0 ? (
                            <div className="hang" style={{ gap: 4, flexWrap: 'wrap' }}>
                              {img.tags.map((tag) => (
                                <Badge key={`${img.id}-${tag}`} tone="muted">
                                  #{tag}
                                </Badge>
                              ))}
                            </div>
                          ) : null}
                          <div className="kp__image-foot">
                            <Badge
                              tone={
                                img.analysisStatus === 'ready'
                                  ? 'success'
                                  : img.analysisStatus === 'failed'
                                    ? 'error'
                                    : 'warning'
                              }
                            >
                              {img.analysisStatus === 'ready'
                                ? t('knowledge.imageAnalysisReady')
                                : img.analysisStatus === 'failed'
                                  ? t('knowledge.imageAnalysisFailed')
                                  : t('knowledge.imageAnalysisPending')}
                            </Badge>
                            {canEdit ? (
                              <Button small variant="secondary" onClick={() => openImageEdit(img)}>
                                ✏️ {t('knowledgeProfile.explorer.editImage')}
                              </Button>
                            ) : null}
                          </div>
                        </div>
                      </div>
                    ))}
                  </div>
                </Card>
              ) : null}
            </>
          )}
        </div>
      ) : null}

      {/* TAB 2: AI-SYNTHESIZED PROJECT KNOWLEDGE DIGEST */}
      {tab === 'digest' ? (
        <div className="cot" style={{ gap: 16 }}>
          {!digest ? (
            <Card>
              <div className="kp__digest-empty">
                <h2 style={{ margin: '0 0 8px' }}>✨ {t('knowledgeProfile.digest.emptyTitle')}</h2>
                <p className="kp__muted-text" style={{ maxWidth: 640, margin: '0 auto 16px' }}>
                  {t('knowledgeProfile.digest.emptyDesc')}
                </p>
                {canEdit ? (
                  <Button
                    onClick={() => void handleGenerateDigest()}
                    loading={generatingDigest}
                    disabled={overview.totalDocuments === 0 && overview.productImageCount === 0}
                  >
                    ✨ {generatingDigest ? t('knowledgeProfile.generatingDigest') : t('knowledgeProfile.generateDigest')}
                  </Button>
                ) : null}
              </div>
            </Card>
          ) : (
            <>
              {digest.isStale ? (
                <Alert tone="warning">
                  <div className="kp__alert-body">
                    <span>{t('knowledgeProfile.digest.staleWarning')}</span>
                    {canEdit ? (
                      <Button small onClick={() => void handleGenerateDigest()} loading={generatingDigest}>
                        ✨ {t('knowledgeProfile.refreshDigest')}
                      </Button>
                    ) : null}
                  </div>
                </Alert>
              ) : null}

              <Card
                title={t('knowledgeProfile.digest.summaryTitle')}
                subtitle={t('knowledgeProfile.digest.metaLine', {
                  docs: formatNumber(digest.documentCount),
                  time: formatDateTime(digest.generatedAt),
                  model: digest.modelId ?? t('common.unknown'),
                })}
                action={
                  canEdit ? (
                    <Button small variant="secondary" onClick={() => void handleGenerateDigest()} loading={generatingDigest}>
                      ✨ {t('knowledgeProfile.refreshDigest')}
                    </Button>
                  ) : null
                }
              >
                <div className="kp__digest-summary">
                  <Markdown>{digest.summaryMd}</Markdown>
                </div>
              </Card>

              <div className="luoi luoi--2" style={{ alignItems: 'start' }}>
                {/* Cross-document conflicts */}
                <Card
                  title={t('knowledgeProfile.digest.conflictsTitle', {
                    n: formatNumber(digest.conflicts.length),
                  })}
                >
                  {digest.conflicts.length === 0 ? (
                    <Alert tone="success">{t('knowledgeProfile.digest.noConflicts')}</Alert>
                  ) : (
                    <div className="cot" style={{ gap: 12 }}>
                      {digest.conflicts.map((conflict, idx) => (
                        <div key={`conflict-${idx}`} className="kp__conflict-card">
                          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                            <strong>{conflict.topic}</strong>
                            <Badge tone={severityTone(conflict.severity)}>
                              {t(`knowledgeProfile.severity.${conflict.severity}` as MessageKey)}
                            </Badge>
                          </div>
                          <p style={{ margin: '6px 0 8px', fontSize: 13 }}>{conflict.description}</p>
                          <div className="cot" style={{ gap: 6 }}>
                            {conflict.sources.map((src, sIdx) => (
                              <div key={`csrc-${idx}-${sIdx}`} className="kp__citation-row">
                                <span style={{ fontSize: 12 }}>{src.excerpt}</span>
                                {src.documentId ? (
                                  <Button
                                    small
                                    variant="secondary"
                                    onClick={() => void openQuickEdit(src.documentId!, src.path)}
                                  >
                                    📄 {src.path}
                                  </Button>
                                ) : (
                                  <Badge tone="muted">{src.path || t('knowledgeProfile.digest.deletedSource')}</Badge>
                                )}
                              </div>
                            ))}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                </Card>

                {/* Recommended data gaps */}
                <Card
                  title={t('knowledgeProfile.digest.gapsTitle', {
                    n: formatNumber(digest.gaps.length),
                  })}
                >
                  {digest.gaps.length === 0 ? (
                    <Alert tone="success">{t('knowledgeProfile.digest.noGaps')}</Alert>
                  ) : (
                    <div className="cot" style={{ gap: 10 }}>
                      {digest.gaps.map((gap, idx) => (
                        <div key={`gap-${idx}`} className="kp__gap-card">
                          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                            <span className="hang" style={{ gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
                              <Badge tone="primary">{getCategoryLabel(gap.category, t)}</Badge>
                              <strong>{gap.title}</strong>
                            </span>
                            <Badge tone={severityTone(gap.priority)}>
                              {t(`knowledgeProfile.severity.${gap.priority}` as MessageKey)}
                            </Badge>
                          </div>
                          {gap.reason ? <p style={{ margin: '6px 0 8px', fontSize: 13 }}>{gap.reason}</p> : null}
                          {canEdit ? (
                            <div>
                              <Button
                                small
                                variant="secondary"
                                onClick={() =>
                                  openQuickCreate(
                                    gap.category,
                                    gap.title,
                                    `# ${gap.title}\n\n> ${gap.reason}\n\n`,
                                  )
                                }
                              >
                                ＋ {t('knowledgeProfile.digest.addFromGap')}
                              </Button>
                            </div>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  )}
                </Card>
              </div>

              {/* 6-pillar structured fact sheet with clickable citations */}
              <Card title={t('knowledgeProfile.digest.pillarsTitle')}>
                <div className="luoi luoi--2" style={{ alignItems: 'stretch' }}>
                  {digest.categories.map((cat) => (
                    <div key={`dcat-${cat.code}`} className="kp__digest-pillar">
                      <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8 }}>
                        <strong>
                          {getCategoryLabel(cat.code, t)}{' '}
                          <code className="kp__code-pill">{cat.code}</code>
                        </strong>
                        <Badge tone={coverageTone(cat.status)}>
                          {t(`knowledgeProfile.coverage.${cat.status}` as MessageKey)}
                        </Badge>
                      </div>
                      {cat.headline ? <p className="kp__digest-headline">{cat.headline}</p> : null}
                      {cat.keyFacts.length === 0 ? (
                        <div className="kp__muted-text">{t('knowledgeProfile.digest.noFacts')}</div>
                      ) : (
                        <ul className="kp__fact-list">
                          {cat.keyFacts.map((fact, fIdx) => (
                            <li key={`fact-${cat.code}-${fIdx}`} className="kp__fact-item">
                              <span>{fact.fact}</span>
                              {fact.documentId ? (
                                <button
                                  type="button"
                                  className="kp__source-link"
                                  title={t('knowledgeProfile.digest.openSource')}
                                  onClick={() => void openQuickEdit(fact.documentId!, fact.sourcePath)}
                                >
                                  📄 {fact.sourcePath}
                                </button>
                              ) : fact.sourcePath ? (
                                <span className="kp__source-dead" title={t('knowledgeProfile.digest.deletedSource')}>
                                  {fact.sourcePath}
                                </span>
                              ) : null}
                            </li>
                          ))}
                        </ul>
                      )}
                    </div>
                  ))}
                </div>
              </Card>
            </>
          )}
        </div>
      ) : null}

      {/* TAB 3: LIVE AGENT RETRIEVAL SIMULATOR */}
      {tab === 'simulator' ? (
        <Card title={t('knowledgeProfile.sim.title')} subtitle={t('knowledgeProfile.sim.subtitle')}>
          <form className="kp__sim-form" onSubmit={(e) => void handleRunSimulation(e)}>
            <div className="kp__sim-input">
              <TextInput
                value={simQuery}
                onChange={setSimQuery}
                placeholder={t('knowledgeProfile.sim.queryPlaceholder')}
              />
            </div>
            <SelectInput
              value={simAgentRole}
              onChange={setSimAgentRole}
              options={[
                { value: 'all', label: t('knowledgeProfile.sim.allCategories') },
                ...activeProfile.agents.map((agent) => ({
                  value: agent.role,
                  label: `${agent.displayName} (${agent.role})`,
                })),
              ]}
            />
            <SelectInput
              value={simTopK}
              onChange={setSimTopK}
              options={[
                { value: '5', label: 'Top 5' },
                { value: '8', label: 'Top 8' },
                { value: '15', label: 'Top 15' },
              ]}
            />
            <Button type="submit" loading={simLoading} disabled={!simQuery.trim()}>
              🔎 {simLoading ? t('knowledgeProfile.sim.running') : t('knowledgeProfile.sim.runButton')}
            </Button>
          </form>

          <div className="kp__acl-strip" style={{ marginTop: 12 }}>
            <span className="kp__acl-label">{t('knowledgeProfile.sim.allowedScope')}</span>
            {simAgentRole === 'all' ? (
              KB_CATEGORIES.map((cat) => (
                <Badge key={`scope-${cat.code}`} tone="primary">
                  {getCategoryLabel(cat.code, t)}
                </Badge>
              ))
            ) : selectedSimAgent && selectedSimAgent.knowledgeRead.length > 0 ? (
              selectedSimAgent.knowledgeRead.map((code) => (
                <Badge key={`scope-${code}`} tone="primary">
                  {getCategoryLabel(code, t)}
                </Badge>
              ))
            ) : (
              <span className="kp__muted-text">{t('knowledgeProfile.sim.noAccess')}</span>
            )}
          </div>

          {simError ? (
            <div style={{ marginTop: 12 }}>
              <Alert tone="error">{simError}</Alert>
            </div>
          ) : null}

          <div style={{ marginTop: 16 }}>
            {!simResult ? (
              <EmptyState>{t('knowledgeProfile.sim.emptyPrompt')}</EmptyState>
            ) : simResult.hits.length === 0 ? (
              <EmptyState>{t('knowledgeProfile.sim.noHits')}</EmptyState>
            ) : (
              <div className="cot" style={{ gap: 12 }}>
                <div className="kp__muted-text">
                  {t('knowledgeProfile.sim.resultsSummary', {
                    n: formatNumber(simResult.hits.length),
                    model: simResult.embeddingModel,
                  })}
                </div>
                {simResult.hits.map((hit, idx) => (
                  <article key={hit.chunkId} className="kp__hit-card">
                    <header className="kp__item-head">
                      <div>
                        <div className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
                          <Badge tone="primary">#{formatNumber(idx + 1)}</Badge>
                          {hit.isNewest ? (
                            <Badge tone="success">🆕 {t('knowledgeProfile.sim.newestBadge')}</Badge>
                          ) : null}
                          <strong>{hit.title}</strong>
                          <Badge tone="muted">{getCategoryLabel(hit.category, t)}</Badge>
                        </div>
                        <div className="kp__item-sub">
                          <code>{hit.headingUrl ?? hit.path}</code>
                          {hit.headingPath ? ` · ${hit.headingPath}` : ''}
                        </div>
                      </div>
                      <div className="kp__item-badges">
                        <Badge tone="muted">
                          {t('knowledgeProfile.sim.score', { score: hit.score.toFixed(4) })}
                        </Badge>
                        {hit.lexicalRank ? (
                          <Badge tone="warning">
                            {t('knowledgeProfile.sim.lexicalRank', { rank: formatNumber(hit.lexicalRank) })}
                          </Badge>
                        ) : null}
                        {hit.vectorRank ? (
                          <Badge tone="success">
                            {t('knowledgeProfile.sim.vectorRank', { rank: formatNumber(hit.vectorRank) })}
                          </Badge>
                        ) : null}
                      </div>
                    </header>

                    <div className="kp__hit-text">
                      <Markdown>{hit.text}</Markdown>
                    </div>

                    <footer className="kp__item-actions">
                      <span className="kp__muted-text">
                        {hit.updatedAt
                          ? t('knowledgeProfile.sim.updatedAt', { time: formatDateTime(hit.updatedAt) })
                          : ''}
                      </span>
                      {canEdit ? (
                        <Button
                          small
                          variant="secondary"
                          onClick={() => void openQuickEdit(hit.documentId, hit.title)}
                        >
                          ✏️ {t('knowledgeProfile.sim.fixSource')}
                        </Button>
                      ) : null}
                    </footer>
                  </article>
                ))}
              </div>
            )}
          </div>
        </Card>
      ) : null}

      {/* INLINE QUICK-EDIT DIALOG (Markdown, Agent docs, AND Uploaded extracted text) */}
      <Dialog
        open={Boolean(editModal)}
        wide
        title={editModal?.title ? `${t('knowledgeProfile.edit.title')}: ${editModal.title}` : t('knowledgeProfile.edit.title')}
        onClose={() => {
          if (!savingEdit) setEditModal(null)
        }}
        footer={
          editModal && !editModal.loading ? (
            <>
              <Button variant="secondary" small onClick={() => setEditModal(null)} disabled={savingEdit}>
                {t('common.cancel')}
              </Button>
              <Button small onClick={() => void handleSaveQuickEdit()} loading={savingEdit}>
                {t('knowledge.saveChanges')}
              </Button>
            </>
          ) : null
        }
      >
        {editModal?.loading ? (
          <LoadingSpinner label={t('knowledgeProfile.edit.loading')} />
        ) : editModal ? (
          <div className="cot" style={{ gap: 12 }}>
            {editModal.isUpload ? (
              <Alert tone="info">
                {t('knowledgeProfile.edit.uploadBanner', {
                  name: editModal.originalName ?? editModal.path,
                })}
              </Alert>
            ) : null}

            <div className="luoi luoi--2">
              <FormField label={t('knowledgeProfile.edit.titleLabel')}>
                <TextInput
                  value={editModal.title}
                  onChange={(value) => setEditModal((prev) => (prev ? { ...prev, title: value } : prev))}
                />
              </FormField>
              <FormField label={t('knowledgeProfile.edit.categoryLabel')}>
                <SelectInput
                  value={editModal.category}
                  onChange={(value) => setEditModal((prev) => (prev ? { ...prev, category: value } : prev))}
                  options={categoryOptions}
                />
              </FormField>
            </div>

            <FormField label={t('knowledgeProfile.edit.tagsLabel')}>
              <TextInput
                value={editModal.tags}
                onChange={(value) => setEditModal((prev) => (prev ? { ...prev, tags: value } : prev))}
                placeholder="tag1, tag2"
              />
            </FormField>

            {editModal.isUpload ? (
              <label className="kp__checkbox-row">
                <input
                  type="checkbox"
                  checked={editModal.reclassify}
                  onChange={(e) =>
                    setEditModal((prev) => (prev ? { ...prev, reclassify: e.currentTarget.checked } : prev))
                  }
                />
                <span>{t('knowledgeProfile.edit.reclassifyLabel')}</span>
              </label>
            ) : null}

            {(() => {
              const candidates = activeTextDocuments
                .filter((d) => d.id !== editModal.docId)
                .sort((a, b) => {
                  const aSame = a.category === editModal.category ? 0 : 1
                  const bSame = b.category === editModal.category ? 0 : 1
                  if (aSame !== bSame) return aSame - bSame
                  return b.contentUpdatedAt.localeCompare(a.contentUpdatedAt)
                })
              if (candidates.length === 0) return null
              return (
                <FormField
                  label={t('knowledgeProfile.supersedesFieldLabel')}
                  hint={t('knowledgeProfile.supersedesFieldHint')}
                >
                  <div className="kp__supersede-picker">
                    {candidates.map((cand) => {
                      const checked = editModal.supersedes.includes(cand.id)
                      return (
                        <label key={`edit-sup-${cand.id}`} className="kp__supersede-option">
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) => {
                              const nextChecked = e.currentTarget.checked
                              setEditModal((prev) => {
                                if (!prev) return prev
                                const nextList = nextChecked
                                  ? [...prev.supersedes, cand.id]
                                  : prev.supersedes.filter((id) => id !== cand.id)
                                return { ...prev, supersedes: nextList }
                              })
                            }}
                          />
                          <span>
                            <strong>{cand.title}</strong>{' '}
                            <span className="kp__muted-text">
                              ({getCategoryLabel(cand.category, t)} · {formatDateTime(cand.contentUpdatedAt)})
                            </span>
                          </span>
                        </label>
                      )
                    })}
                  </div>
                </FormField>
              )
            })()}

            <div className="luoi luoi--2" style={{ alignItems: 'start' }}>
              <FormField label={t('knowledgeProfile.edit.contentLabel')}>
                <TextAreaInput
                  value={editModal.content}
                  onChange={(value) => setEditModal((prev) => (prev ? { ...prev, content: value } : prev))}
                  rows={18}
                />
              </FormField>
              <div>
                <div className="nhan">{t('knowledgeProfile.edit.previewLabel')}</div>
                <div className="kp__preview-box">
                  <Markdown>{editModal.content}</Markdown>
                </div>
              </div>
            </div>
          </div>
        ) : null}
      </Dialog>

      {/* INLINE QUICK-CREATE DIALOG */}
      <Dialog
        open={Boolean(createModal)}
        wide
        title={t('knowledgeProfile.create.title')}
        onClose={() => {
          if (!savingCreate) setCreateModal(null)
        }}
        footer={
          createModal ? (
            <>
              <Button variant="secondary" small onClick={() => setCreateModal(null)} disabled={savingCreate}>
                {t('common.cancel')}
              </Button>
              <Button small onClick={() => void handleSaveQuickCreate()} loading={savingCreate}>
                {t('knowledge.createDocument')}
              </Button>
            </>
          ) : null
        }
      >
        {createModal ? (
          <div className="cot" style={{ gap: 12 }}>
            <div className="luoi luoi--2">
              <FormField label={t('knowledgeProfile.edit.titleLabel')}>
                <TextInput
                  value={createModal.title}
                  onChange={(value) =>
                    setCreateModal((prev) => {
                      if (!prev) return prev
                      const nextPath = prev.pathTouched
                        ? prev.path
                        : `${prev.category}/${slugifyTitle(value)}.md`
                      return { ...prev, title: value, path: nextPath }
                    })
                  }
                  placeholder={t('knowledge.titlePlaceholder')}
                />
              </FormField>
              <FormField label={t('knowledgeProfile.edit.categoryLabel')}>
                <SelectInput
                  value={createModal.category}
                  onChange={(value) =>
                    setCreateModal((prev) => {
                      if (!prev) return prev
                      const nextPath = prev.pathTouched
                        ? prev.path
                        : `${value}/${slugifyTitle(prev.title)}.md`
                      return { ...prev, category: value, path: nextPath }
                    })
                  }
                  options={categoryOptions}
                />
              </FormField>
            </div>

            <div className="luoi luoi--2">
              <FormField label={t('knowledgeProfile.create.pathLabel')} hint={t('knowledgeProfile.create.pathHint')}>
                <TextInput
                  value={createModal.path}
                  onChange={(value) =>
                    setCreateModal((prev) => (prev ? { ...prev, path: value, pathTouched: true } : prev))
                  }
                />
              </FormField>
              <FormField label={t('knowledgeProfile.edit.tagsLabel')}>
                <TextInput
                  value={createModal.tags}
                  onChange={(value) => setCreateModal((prev) => (prev ? { ...prev, tags: value } : prev))}
                  placeholder="tag1, tag2"
                />
              </FormField>
            </div>

            {(() => {
              const candidates = [...activeTextDocuments].sort((a, b) => {
                const aSame = a.category === createModal.category ? 0 : 1
                const bSame = b.category === createModal.category ? 0 : 1
                if (aSame !== bSame) return aSame - bSame
                return b.contentUpdatedAt.localeCompare(a.contentUpdatedAt)
              })
              if (candidates.length === 0) return null
              return (
                <FormField
                  label={t('knowledgeProfile.supersedesFieldLabel')}
                  hint={t('knowledgeProfile.supersedesFieldHint')}
                >
                  <div className="kp__supersede-picker">
                    {candidates.map((cand) => {
                      const checked = createModal.supersedes.includes(cand.id)
                      return (
                        <label key={`create-sup-${cand.id}`} className="kp__supersede-option">
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(e) => {
                              const nextChecked = e.currentTarget.checked
                              setCreateModal((prev) => {
                                if (!prev) return prev
                                const nextList = nextChecked
                                  ? [...prev.supersedes, cand.id]
                                  : prev.supersedes.filter((id) => id !== cand.id)
                                return { ...prev, supersedes: nextList }
                              })
                            }}
                          />
                          <span>
                            <strong>{cand.title}</strong>{' '}
                            <span className="kp__muted-text">
                              ({getCategoryLabel(cand.category, t)} · {formatDateTime(cand.contentUpdatedAt)})
                            </span>
                          </span>
                        </label>
                      )
                    })}
                  </div>
                </FormField>
              )
            })()}

            <div className="luoi luoi--2" style={{ alignItems: 'start' }}>
              <FormField label={t('knowledgeProfile.edit.contentLabel')}>
                <TextAreaInput
                  value={createModal.content}
                  onChange={(value) => setCreateModal((prev) => (prev ? { ...prev, content: value } : prev))}
                  rows={16}
                />
              </FormField>
              <div>
                <div className="nhan">{t('knowledgeProfile.edit.previewLabel')}</div>
                <div className="kp__preview-box">
                  <Markdown>{createModal.content}</Markdown>
                </div>
              </div>
            </div>
          </div>
        ) : null}
      </Dialog>

      {/* INLINE PRODUCT IMAGE METADATA DIALOG */}
      <Dialog
        open={Boolean(imageModal)}
        title={t('knowledge.editProductImage')}
        onClose={() => {
          if (!savingImage) setImageModal(null)
        }}
        footer={
          imageModal ? (
            <>
              <Button variant="secondary" small onClick={() => setImageModal(null)} disabled={savingImage}>
                {t('common.cancel')}
              </Button>
              <Button small onClick={() => void handleSaveImageEdit()} loading={savingImage}>
                {t('knowledge.saveChanges')}
              </Button>
            </>
          ) : null
        }
      >
        {imageModal ? (
          <div className="cot" style={{ gap: 12 }}>
            <div className="luoi luoi--2">
              <FormField label={t('knowledge.imageProductName')}>
                <TextInput
                  value={imageModal.product}
                  onChange={(value) => setImageModal((prev) => (prev ? { ...prev, product: value } : prev))}
                />
              </FormField>
              <FormField label={t('knowledge.imageBrandName')}>
                <TextInput
                  value={imageModal.brand}
                  onChange={(value) => setImageModal((prev) => (prev ? { ...prev, brand: value } : prev))}
                />
              </FormField>
            </div>
            <FormField label={t('knowledge.imageTags')}>
              <TextInput
                value={imageModal.tags}
                onChange={(value) => setImageModal((prev) => (prev ? { ...prev, tags: value } : prev))}
              />
            </FormField>
            <FormField label={t('knowledge.imageDescription')}>
              <TextAreaInput
                value={imageModal.description}
                onChange={(value) => setImageModal((prev) => (prev ? { ...prev, description: value } : prev))}
                rows={5}
              />
            </FormField>
          </div>
        ) : null}
      </Dialog>

      {/* MARK SUPERSEDED DIALOG */}
      <Dialog
        open={Boolean(supersedeModal)}
        title={t('knowledgeProfile.markSupersededTitle')}
        onClose={() => {
          if (!savingSupersede) setSupersedeModal(null)
        }}
        footer={
          supersedeModal ? (
            <>
              <Button variant="secondary" small onClick={() => setSupersedeModal(null)} disabled={savingSupersede}>
                {t('common.cancel')}
              </Button>
              <Button
                small
                onClick={() => void handleConfirmSupersede()}
                loading={savingSupersede}
                disabled={!supersedeModal.replacementId}
              >
                {t('knowledgeProfile.replacementConfirm')}
              </Button>
            </>
          ) : null
        }
      >
        {supersedeModal ? (
          <div className="cot" style={{ gap: 12 }}>
            <p style={{ margin: 0, fontSize: 13 }}>{t('knowledgeProfile.markSupersededHint')}</p>
            {(() => {
              const candidates = activeTextDocuments
                .filter((d) => d.id !== supersedeModal.docId)
                .sort((a, b) => {
                  const aSame = a.category === supersedeModal.category ? 0 : 1
                  const bSame = b.category === supersedeModal.category ? 0 : 1
                  if (aSame !== bSame) return aSame - bSame
                  return b.contentUpdatedAt.localeCompare(a.contentUpdatedAt)
                })
              if (candidates.length === 0) {
                return <Alert tone="warning">{t('knowledgeProfile.noReplacementCandidates')}</Alert>
              }
              return (
                <FormField label={t('knowledgeProfile.replacementLabel')}>
                  <SelectInput
                    value={supersedeModal.replacementId}
                    onChange={(value) =>
                      setSupersedeModal((prev) => (prev ? { ...prev, replacementId: value } : prev))
                    }
                    options={candidates.map((cand) => ({
                      value: cand.id,
                      label: `${cand.title} (${getCategoryLabel(cand.category, t)} · ${formatDateTime(cand.contentUpdatedAt)})`,
                    }))}
                  />
                </FormField>
              )
            })()}
          </div>
        ) : null}
      </Dialog>

      {/* ACCESSIBLE DELETE CONFIRMATION */}
      <ConfirmDialog
        open={Boolean(deleteTarget)}
        title={t('knowledgeProfile.delete.title')}
        description={t('knowledgeProfile.delete.description', { title: deleteTarget?.title ?? '' })}
        confirmLabel={t('knowledgeProfile.delete.confirm')}
        danger
        busy={deleting}
        onConfirm={() => void handleConfirmDelete()}
        onCancel={() => {
          if (!deleting) setDeleteTarget(null)
        }}
      />
    </PageContainer>
  )
}
