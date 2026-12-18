/**
 * Knowledge Base screen — manage company documents, file uploads, product
 * images, auto-classification status, and vector search indexing.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { KnowledgeDocumentView, KnowledgeResponse, KnowledgeSimilarDocView, ReindexResponse } from '@marketing-agent/shared'
import type { KnowledgeClassificationFields, KnowledgeSectionView } from '../lib/api.ts'
import { KB_CATEGORIES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import { useOptionalSession } from '../lib/session.tsx'
import { KnowledgeModelStatus } from '../components/KnowledgeModelStatus.tsx'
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
} from '../components/ui.tsx'

interface QueuedFile {
  id: string
  file: File
  status: 'queued' | 'uploading' | 'success' | 'error'
  message?: string
  uploadedDocId?: string
  similarDocuments?: KnowledgeSimilarDocView[]
}

interface QueuedImageFile {
  id: string
  file: File
  previewUrl: string
  productName: string
  brandName: string
  status: 'queued' | 'uploading' | 'success' | 'error'
  message?: string
}

const MAX_UPLOAD_FILES = 10
const MAX_UPLOAD_BYTES = 10 * 1024 * 1024
const MAX_IMAGE_UPLOAD_BYTES = 5 * 1024 * 1024
const ALLOWED_UPLOAD_EXTENSIONS = new Set(['pdf', 'docx', 'txt', 'md'])
const ALLOWED_IMAGE_EXTENSIONS = new Set(['png', 'jpg', 'jpeg', 'webp'])

type ReindexUiResponse = ReindexResponse & { queued?: number; processing?: number; classificationFailed?: number }

interface DocumentFormState {
  path: string
  title: string
  category: string
  tags: string
  content: string
}

/** Explicit map from standard KB category codes to typed translation keys. */
const CATEGORY_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  '00-cong-ty': 'kbCategory.00-cong-ty',
  '10-brand': 'kbCategory.10-brand',
  '20-thi-truong': 'kbCategory.20-thi-truong',
  '30-kenh': 'kbCategory.30-kenh',
  '40-du-lieu': 'kbCategory.40-du-lieu',
  '90-ket-qua': 'kbCategory.90-ket-qua',
}

/** Create a blank document form seeded with localized sample Markdown. */
function createEmptyDocumentForm(t: (key: MessageKey) => string): DocumentFormState {
  return {
    path: '',
    title: '',
    category: KB_CATEGORIES[0].code,
    tags: '',
    content: t('knowledge.sampleContent'),
  }
}

/** Resolve localized label for standard knowledge categories, keeping custom codes verbatim. */
function getCategoryLabel(code: string, t: (key: MessageKey) => string): string {
  const key = CATEGORY_LABEL_KEY[code]
  return key ? t(key) : code
}

/** Sanitize backend classification error strings so private filesystem paths are never leaked. */
function formatClassificationError(error: string | null | undefined, fallback: string): string | null {
  if (!error) return null
  if (/(?:[A-Za-z]:\\\\|\\\\\\\\|\/(?:var|tmp|home|srv|app|mnt)\/)[^\s]*/i.test(error)) return fallback
  return error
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

/** Manages company knowledge documents, file uploads, product images, and indexing. */
export function KnowledgeBaseScreen({ companyId }: { companyId: string }): ReactNode {
  const { t, locale, formatNumber, formatDateTime } = useI18n()
  const session = useOptionalSession()
  const companies = session?.companies ?? []
  const currentCompany = companies.find((c) => c.id === companyId) ?? session?.company

  const [viewMode, setViewMode] = useState<'documents' | 'product-images'>('documents')
  const [data, setData] = useState<KnowledgeResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [searchQuery, setSearchQuery] = useState('')
  const [selectedCategory, setSelectedCategory] = useState<string>('all')
  const [uploadProductName, setUploadProductName] = useState('')
  const [uploadBrandName, setUploadBrandName] = useState('')
  const [uploadImageDescription, setUploadImageDescription] = useState('')
  const [selectedDocId, setSelectedDocId] = useState<string | null>(null)
  const [form, setForm] = useState<DocumentFormState>(() => createEmptyDocumentForm(t))
  const [editImageProduct, setEditImageProduct] = useState('')
  const [editImageBrand, setEditImageBrand] = useState('')
  const [editImageDescription, setEditImageDescription] = useState('')
  const [uploadImageTags, setUploadImageTags] = useState('')
  const [creatingNew, setCreatingNew] = useState(false)
  const [uploadQueue, setUploadQueue] = useState<QueuedFile[]>([])
  const [imageUploadQueue, setImageUploadQueue] = useState<QueuedImageFile[]>([])
  const [uploadingFiles, setUploadingFiles] = useState(false)
  const [uploadingImages, setUploadingImages] = useState(false)
  const [imageSearchQuery, setImageSearchQuery] = useState('')
  const [sections, setSections] = useState<KnowledgeSectionView[]>([])
  const [sectionTagDrafts, setSectionTagDrafts] = useState<Record<string, string>>({})
  const [classificationError, setClassificationError] = useState<string | null>(null)
  const [savingSection, setSavingSection] = useState<string | null>(null)
  const [uploadedContent, setUploadedContent] = useState<string | null>(null)
  const [loadingUploadedContent, setLoadingUploadedContent] = useState(false)
  const [isUploadedDoc, setIsUploadedDoc] = useState(false)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const imageFileInputRef = useRef<HTMLInputElement>(null)
  const selectionEpoch = useRef(0)
  const activeCompany = useRef(companyId)
  activeCompany.current = companyId

  useEffect(() => {
    selectionEpoch.current += 1
    setSelectedDocId(null)
    setUploadedContent(null)
    setIsUploadedDoc(false)
    setUploadQueue([])
    for (const item of imageUploadQueue) {
      try {
        URL.revokeObjectURL(item.previewUrl)
      } catch {}
    }
    setImageUploadQueue([])
    setData(null)
    setForm(createEmptyDocumentForm(t))
    setEditImageProduct('')
    setEditImageBrand('')
    setEditImageDescription('')
    setUploadImageDescription('')
    setUploadImageTags('')
    setSectionTagDrafts({})
    setCreatingNew(false)
    setUploadingFiles(false)
    setUploadingImages(false)
  }, [companyId])

  const [saving, setSaving] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [saveError, setSaveError] = useState<string | null>(null)

  const [reindexing, setReindexing] = useState(false)
  const [reindexResult, setReindexResult] = useState<ReindexUiResponse | null>(null)
  const [reindexError, setReindexError] = useState<string | null>(null)
  const [retryingBulk, setRetryingBulk] = useState(false)
  const [bulkRetryResult, setBulkRetryResult] = useState<{ queued: number; processing: number; failed: number } | null>(null)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .knowledge(companyId)
      .then((result) => {
        if (!cancelled) setData(result)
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

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  useEffect(() => {
    const processing = data?.documents.some((doc) => {
      const status = (doc as KnowledgeDocumentView & KnowledgeClassificationFields).classificationStatus
      const imageStatus = (doc as KnowledgeDocumentView & { imageAnalysisStatus?: string }).imageAnalysisStatus
      return status === 'pending' || status === 'running' || imageStatus === 'pending' || imageStatus === 'running'
    })
    if (!processing) return
    const timer = setInterval(reload, 3000)
    return () => clearInterval(timer)
  }, [data, reload])

  const documentsByCategory = useMemo(() => {
    const normalizedQuery = searchQuery.trim().toLowerCase()
    const matchesFilter = (doc: KnowledgeDocumentView): boolean => {
      const isImage = Boolean(doc.mimeType && doc.mimeType.startsWith('image/'))
      if (isImage) return false
      if (selectedCategory !== 'all' && !(doc.categories ?? [doc.category]).includes(selectedCategory)) return false
      if (normalizedQuery.length === 0) return true
      return (
        doc.title.toLowerCase().includes(normalizedQuery) ||
        doc.path.toLowerCase().includes(normalizedQuery) ||
        doc.tags.some((tag) => tag.toLowerCase().includes(normalizedQuery))
      )
    }
    const grouped = new Map<string, KnowledgeDocumentView[]>()
    for (const doc of data?.documents.filter(matchesFilter) ?? []) {
      const category = selectedCategory !== 'all' ? selectedCategory : doc.categories?.[0] ?? doc.category
      const bucket = grouped.get(category) ?? []
      bucket.push(doc)
      grouped.set(category, bucket)
    }
    return [...grouped.entries()]
      .map(([code, documents]) => ({
        code,
        label: getCategoryLabel(code, t),
        documents: [...documents].sort((a, b) => a.title.localeCompare(b.title, locale)),
      }))
      .sort((a, b) => a.code.localeCompare(b.code))
  }, [data, searchQuery, selectedCategory, t, locale])

  const visibleDocumentCount = documentsByCategory.reduce((sum, group) => sum + group.documents.length, 0)

  const categoryOptions = useMemo(() => {
    const codes = new Set<string>(KB_CATEGORIES.map((category) => category.code))
    for (const category of data?.categories ?? []) codes.add(category.code)
    return [...codes].sort().map((code) => ({ value: code, label: `${getCategoryLabel(code, t)} (${code})` }))
  }, [data, t])

  async function selectDocument(doc: KnowledgeDocumentView): Promise<void> {
    const selectedId = doc.id
    const selectedCompany = companyId
    const epoch = ++selectionEpoch.current
    setSelectedDocId(selectedId)
    setCreatingNew(false)
    setNotice(null)
    setSaveError(null)
    const uploaded = Boolean(doc.originalName)
    setIsUploadedDoc(uploaded)
    setUploadedContent(null)
    setLoadingUploadedContent(uploaded)
    setForm({
      path: doc.path,
      title: doc.title,
      category: doc.category,
      tags: doc.tags.join(', '),
      content: doc.content,
    })
    setEditImageProduct(doc.imageProduct ?? '')
    setEditImageBrand(doc.imageBrand ?? '')
    setEditImageDescription(doc.imageDescription ?? '')
    if (!uploaded) return
    try {
      const response = await api.knowledgeDocument(selectedCompany, selectedId)
      if (companyId !== selectedCompany || epoch !== selectionEpoch.current) return
      setUploadedContent(response.document.content ?? '')
      setForm((prev) => ({ ...prev, content: response.document.content ?? '' }))
    } catch (cause) {
      if (companyId === selectedCompany && epoch === selectionEpoch.current) {
        setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.detailError'))
      }
    } finally {
      if (companyId === selectedCompany && epoch === selectionEpoch.current) setLoadingUploadedContent(false)
    }
  }

  function enqueueFiles(files: FileList | File[]): void {
    const incoming = Array.from(files)
    const accepted: QueuedFile[] = []
    for (const file of incoming) {
      const extension = file.name.split('.').pop()?.toLowerCase() ?? ''
      const invalid = !ALLOWED_UPLOAD_EXTENSIONS.has(extension)
        ? t('knowledge.invalidFileType', { name: file.name })
        : file.size > MAX_UPLOAD_BYTES
          ? t('knowledge.fileTooLarge', { name: file.name })
          : undefined
      if (invalid) {
        setSaveError(invalid)
        continue
      }
      accepted.push({ id: `${file.name}-${file.lastModified}-${Math.random()}`, file, status: 'queued' })
    }
    setUploadQueue((current) => {
      const room = Math.max(0, MAX_UPLOAD_FILES - current.length)
      if (accepted.length > room) setSaveError(t('knowledge.queueLimit'))
      return [...current, ...accepted.slice(0, room)]
    })
  }

  async function processUploadQueue(): Promise<void> {
    if (uploadingFiles || !uploadQueue.some((item) => item.status === 'queued')) return
    setUploadingFiles(true)
    setSaveError(null)
    const batchCompany = companyId
    try {
      for (const item of uploadQueue) {
        if (activeCompany.current !== batchCompany) return
        if (item.status !== 'queued') continue
        setUploadQueue((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: 'uploading', message: undefined } : entry))
        try {
          const result = await api.uploadKnowledge(batchCompany, { file: item.file })
          if (activeCompany.current !== batchCompany) return
          setUploadQueue((current) =>
            current.map((entry) =>
              entry.id === item.id
                ? {
                    ...entry,
                    status: 'success',
                    message: result.warning,
                    uploadedDocId: result.document?.id,
                    similarDocuments: result.similarDocuments,
                  }
                : entry,
            ),
          )
          if (result.warning) setNotice(result.warning)
        } catch (cause) {
          if (activeCompany.current !== batchCompany) return
          setUploadQueue((current) => current.map((entry) => entry.id === item.id ? { ...entry, status: 'error', message: cause instanceof ApiError ? cause.message : t('knowledge.uploadError') } : entry))
        }
      }
      if (activeCompany.current === batchCompany) reload()
    } finally {
      if (activeCompany.current === batchCompany) setUploadingFiles(false)
    }
  }

  function retryUpload(itemId: string): void {
    setUploadQueue((current) => current.map((entry) => entry.id === itemId ? { ...entry, status: 'queued', message: undefined } : entry))
  }

  async function replaceSimilarDocument(queueItemId: string, oldDoc: KnowledgeSimilarDocView, newDocId: string): Promise<void> {
    setSaveError(null)
    try {
      await api.setKnowledgeSupersession(companyId, oldDoc.id, newDocId)
      setUploadQueue((current) =>
        current.map((entry) =>
          entry.id === queueItemId
            ? { ...entry, similarDocuments: entry.similarDocuments?.filter((d) => d.id !== oldDoc.id) }
            : entry,
        ),
      )
      setNotice(t('knowledge.replacedSuccess', { title: oldDoc.title }))
      reload()
    } catch (cause) {
      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    }
  }

  function dismissSimilarDocument(queueItemId: string, oldDocId: string): void {
    setUploadQueue((current) =>
      current.map((entry) =>
        entry.id === queueItemId
          ? { ...entry, similarDocuments: entry.similarDocuments?.filter((d) => d.id !== oldDocId) }
          : entry,
      ),
    )
  }

  async function restoreSupersededDocument(doc: KnowledgeDocumentView): Promise<void> {
    setSaveError(null)
    try {
      await api.setKnowledgeSupersession(companyId, doc.id, null)
      setNotice(t('knowledge.restoredSuccess', { title: doc.title }))
      reload()
    } catch (cause) {
      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    }
  }

  const productImages = useMemo(() => {
    const query = imageSearchQuery.trim().toLowerCase()
    const allImages = data?.documents.filter((doc) => doc.mimeType?.startsWith('image/')) ?? []
    if (!query) return allImages
    return allImages.filter(
      (doc) =>
        doc.title.toLowerCase().includes(query) ||
        (doc.imageProduct && doc.imageProduct.toLowerCase().includes(query)) ||
        (doc.imageBrand && doc.imageBrand.toLowerCase().includes(query)) ||
        (doc.imageDescription && doc.imageDescription.toLowerCase().includes(query)) ||
        doc.tags.some((tag) => tag.toLowerCase().includes(query)),
    )
  }, [data, imageSearchQuery])

  function enqueueProductImages(files: FileList | File[]): void {
    const incoming = Array.from(files)
    const accepted: QueuedImageFile[] = []
    for (const file of incoming) {
      const extension = file.name.split('.').pop()?.toLowerCase() ?? ''
      const isImage = ALLOWED_IMAGE_EXTENSIONS.has(extension) || file.type.startsWith('image/')
      const invalid = !isImage
        ? t('knowledge.invalidFileType', { name: file.name })
        : file.size > MAX_IMAGE_UPLOAD_BYTES
          ? t('knowledge.fileTooLarge', { name: file.name })
          : undefined
      if (invalid) {
        setSaveError(invalid)
        continue
      }
      accepted.push({
        id: `${file.name}-${file.lastModified}-${Math.random()}`,
        file,
        previewUrl: URL.createObjectURL(file),
        productName: uploadProductName.trim(),
        brandName: uploadBrandName.trim(),
        status: 'queued',
      })
    }
    setImageUploadQueue((current) => {
      const room = Math.max(0, MAX_UPLOAD_FILES - current.length)
      if (accepted.length > room) setSaveError(t('knowledge.queueLimit'))
      return [...current, ...accepted.slice(0, room)]
    })
  }

  function retryImageUpload(itemId: string): void {
    setImageUploadQueue((current) =>
      current.map((entry) => (entry.id === itemId ? { ...entry, status: 'queued', message: undefined } : entry)),
    )
  }

  function clearImageQueue(): void {
    for (const item of imageUploadQueue) {
      try {
        URL.revokeObjectURL(item.previewUrl)
      } catch {}
    }
    setImageUploadQueue([])
  }

  async function processImageUploadQueue(): Promise<void> {
    if (uploadingImages || !imageUploadQueue.some((item) => item.status === 'queued')) return
    setUploadingImages(true)
    setSaveError(null)
    const batchCompany = companyId
    try {
      for (const item of imageUploadQueue) {
        if (activeCompany.current !== batchCompany) return
        if (item.status !== 'queued') continue
        setImageUploadQueue((current) =>
          current.map((entry) => (entry.id === item.id ? { ...entry, status: 'uploading', message: undefined } : entry)),
        )
        try {
          const result = await api.uploadKnowledgeImage(batchCompany, {
            file: item.file,
            product: item.productName || uploadProductName.trim() || undefined,
            brand: item.brandName || uploadBrandName.trim() || undefined,
            description: uploadImageDescription.trim() || undefined,
            tags: uploadImageTags.split(',').map((tag) => tag.trim()).filter(Boolean),
          })
          if (activeCompany.current !== batchCompany) return
          setImageUploadQueue((current) =>
            current.map((entry) => (entry.id === item.id ? { ...entry, status: 'success', message: result.warning } : entry)),
          )
          if (result.warning) setNotice(result.warning)
        } catch (cause) {
          if (activeCompany.current !== batchCompany) return
          setImageUploadQueue((current) =>
            current.map((entry) =>
              entry.id === item.id
                ? {
                    ...entry,
                    status: 'error',
                    message: cause instanceof ApiError ? cause.message : t('knowledge.uploadError'),
                  }
                : entry,
            ),
          )
        }
      }
      if (activeCompany.current === batchCompany) reload()
    } finally {
      if (activeCompany.current === batchCompany) setUploadingImages(false)
    }
  }

  useEffect(() => {
    if (!uploadQueue.some((item) => item.status === 'queued') || uploadingFiles) return
    void processUploadQueue()
  }, [uploadQueue, uploadingFiles])

  useEffect(() => {
    if (!selectedDocId || !isUploadedDoc) {
      setSections([])
      setClassificationError(null)
      return
    }
    const selectedCompany = companyId
    const docId = selectedDocId
    let cancelled = false
    let timer: ReturnType<typeof setTimeout> | undefined
    const poll = async (): Promise<void> => {
      try {
        const detail = await api.knowledgeDocument(selectedCompany, docId)
        if (cancelled || activeCompany.current !== selectedCompany || selectedDocId !== docId) return
        const nextSections = detail.sections ?? []
        setSections(nextSections)
        setSectionTagDrafts((prev) => {
          const next = { ...prev }
          for (const section of nextSections) {
            if (!(section.id in next)) next[section.id] = section.tags.join(', ')
          }
          return next
        })
        const status = (detail.document as KnowledgeDocumentView & KnowledgeClassificationFields).classificationStatus
        const errText = formatClassificationError(
          (detail.document as KnowledgeDocumentView & KnowledgeClassificationFields).classificationError,
          t('knowledge.classificationError'),
        )
        setClassificationError(errText)
        if (status === 'pending' || status === 'running') {
          timer = setTimeout(() => void poll(), 3000)
        }
      } catch (cause) {
        if (!cancelled && activeCompany.current === selectedCompany) {
          setClassificationError(
            formatClassificationError(cause instanceof ApiError ? cause.message : null, t('knowledge.classificationError')),
          )
        }
      }
    }
    void poll()
    return () => {
      cancelled = true
      if (timer) clearTimeout(timer)
    }
  }, [companyId, selectedDocId, isUploadedDoc, reloadTick, t])

  async function retryClassification(): Promise<void> {
    if (!selectedDocId) return
    setClassificationError(null)
    try {
      await api.retryKnowledgeClassification(companyId, selectedDocId)
      reload()
    } catch (cause) {
      setClassificationError(
        formatClassificationError(cause instanceof ApiError ? cause.message : null, t('knowledge.classificationError')),
      )
    }
  }

  async function saveSection(sectionId: string, category: string, tags: string[]): Promise<void> {
    if (!selectedDocId) return
    setSavingSection(sectionId)
    try {
      const result = await api.updateKnowledgeSection(companyId, selectedDocId, sectionId, { category, tags })
      const updatedSections = result.sections ?? []
      setSections(updatedSections)
      setSectionTagDrafts((prev) => {
        const next = { ...prev }
        for (const section of updatedSections) {
          next[section.id] = section.tags.join(', ')
        }
        return next
      })
      setNotice(t('knowledge.sectionSaved'))
      setData((current) =>
        current ? { ...current, documents: current.documents.map((doc) => doc.id === selectedDocId ? { ...doc, ...result.document } : doc) } : current,
      )
    } catch (cause) {
      setClassificationError(cause instanceof ApiError ? cause.message : t('knowledge.sectionSaveError'))
    } finally {
      setSavingSection(null)
    }
  }

  async function saveMetadata(): Promise<void> {
    if (!selectedDocId) return
    setSaving(true)
    setSaveError(null)
    try {
      let result = await api.updateKnowledgeMetadata(companyId, selectedDocId, {
        title: form.title.trim(),
        ...(data?.documents.find((doc) => doc.id === selectedDocId)?.source === 'upload-auto' ? {} : { category: form.category }),
        tags: form.tags.split(',').map((tag) => tag.trim()).filter(Boolean),
      })
      if (data?.documents.find((doc) => doc.id === selectedDocId)?.mimeType?.startsWith('image/')) {
        result = await api.updateKnowledgeImageMetadata(companyId, selectedDocId, {
          product: editImageProduct.trim(),
          brand: editImageBrand.trim(),
          description: editImageDescription.trim(),
          tags: form.tags.split(',').map((tag) => tag.trim()).filter(Boolean),
        })
      }
      setNotice(t('knowledge.saveSuccess'))
      setData((current) =>
        current ? { ...current, documents: current.documents.map((doc) => doc.id === selectedDocId ? { ...doc, ...result.document } : doc) } : current,
      )
    } catch (cause) {
      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    } finally {
      setSaving(false)
    }
  }

  function startNewDocument(): void {
    selectionEpoch.current += 1
    setIsUploadedDoc(false)
    setUploadedContent(null)
    setLoadingUploadedContent(false)
    setSelectedDocId(null)
    setCreatingNew(true)
    setNotice(null)
    setSaveError(null)
    setForm(createEmptyDocumentForm(t))
    setEditImageProduct('')
    setEditImageBrand('')
    setEditImageDescription('')
    setUploadImageDescription('')
    setUploadImageTags('')
    setSectionTagDrafts({})
  }

  async function saveDocument(): Promise<void> {
    setSaveError(null)
    setNotice(null)
    if (form.path.trim().length === 0 || form.title.trim().length === 0) {
      setSaveError(t('knowledge.needPathAndTitle'))
      return
    }
    setSaving(true)
    try {
      const result = await api.upsertKnowledge(companyId, {
        path: form.path.trim(),
        title: form.title.trim(),
        category: form.category,
        tags: form.tags
          .split(',')
          .map((tag) => tag.trim())
          .filter((tag) => tag.length > 0),
        content: form.content,
      })
      setData(result)
      const saved = result.documents.find((doc) => doc.path === form.path.trim())
      if (saved) setSelectedDocId(saved.id)
      setCreatingNew(false)
      setNotice(t('knowledge.saveSuccess'))
    } catch (cause) {
      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.saveError'))
    } finally {
      setSaving(false)
    }
  }

  async function deleteDocument(doc: KnowledgeDocumentView): Promise<void> {
    if (!window.confirm(t('knowledge.deleteConfirm', { title: doc.title }))) return
    setSaveError(null)
    setNotice(null)
    try {
      await api.deleteKnowledge(companyId, doc.id)
      if (selectedDocId === doc.id) {
        setSelectedDocId(null)
        setForm(createEmptyDocumentForm(t))
      }
      setNotice(t('knowledge.deleteSuccess', { title: doc.title }))
      reload()
    } catch (cause) {
      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.deleteError'))
    }
  }

  async function retryAllFailed(): Promise<void> {
    setRetryingBulk(true)
    setBulkRetryResult(null)
    setReindexError(null)
    try {
      setBulkRetryResult(await api.retryFailedKnowledge(companyId))
      reload()
    } catch (cause) {
      setReindexError(cause instanceof ApiError ? cause.message : t('knowledge.classificationError'))
    } finally {
      setRetryingBulk(false)
    }
  }

  async function reindex(force: boolean): Promise<void> {
    setReindexing(true)
    setReindexError(null)
    setReindexResult(null)
    try {
      const result = await api.reindexKnowledge(companyId, force ? { force: true } : {})
      setReindexResult(result)
      reload()
    } catch (cause) {
      setReindexError(cause instanceof ApiError ? cause.message : t('knowledge.reindexError'))
    } finally {
      setReindexing(false)
    }
  }

  if (loading && !data) {
    return (
      <PageContainer>
        <PageHeader>{t('nav.knowledge')}</PageHeader>
        <LoadingSpinner label={t('knowledge.loading')} />
      </PageContainer>
    )
  }

  if (error && !data) {
    return (
      <PageContainer>
        <PageHeader>{t('nav.knowledge')}</PageHeader>
        <ScreenErrorAlert error={error} />
        <div style={{ marginTop: 12 }}>
          <Button variant="secondary" onClick={reload}>
            {t('common.retry')}
          </Button>
        </div>
      </PageContainer>
    )
  }

  if (!data) return null

  const processingCount = data.documents.filter((doc) => doc.classificationStatus === 'pending' || doc.classificationStatus === 'running').length
  const failedCount = data.documents.filter((doc) => doc.classificationStatus === 'failed').length
  const lexicalReadyCount = data.documents.filter(
    (doc) =>
      !doc.indexed &&
      (doc.chunkCount ?? 0) > 0 &&
      doc.classificationStatus !== 'pending' &&
      doc.classificationStatus !== 'running' &&
      doc.classificationStatus !== 'failed',
  ).length
  const activeDocument = selectedDocId ? data.documents.find((doc) => doc.id === selectedDocId) : undefined

  const embeddedPercent = data.stats.documents > 0 ? (data.stats.embedded / data.stats.documents) * 100 : 0

  const productImagesTotal = data.documents.filter((doc) => doc.mimeType?.startsWith('image/'))
  const imageReadyCount = productImagesTotal.filter(
    (doc) => (doc as KnowledgeDocumentView & { imageAnalysisStatus?: string }).imageAnalysisStatus === 'ready',
  ).length
  const imagePendingCount = productImagesTotal.filter((doc) => {
    const status = (doc as KnowledgeDocumentView & { imageAnalysisStatus?: string }).imageAnalysisStatus
    return status === 'pending' || status === 'running'
  }).length
  const imageFailedCount = productImagesTotal.filter(
    (doc) => (doc as KnowledgeDocumentView & { imageAnalysisStatus?: string }).imageAnalysisStatus === 'failed',
  ).length

  return (
    <PageContainer wide>
      <PageHeader description={t('knowledge.subtitle')}>{t('nav.knowledge')}</PageHeader>
      <KnowledgeModelStatus companyId={companyId} />

      <div className="knowledge-company-bar">
        <div className="hang" style={{ gap: 8, alignItems: 'center', flexWrap: 'wrap' }}>
          <span style={{ fontWeight: 600 }}>{t('knowledge.activeCompany')}</span>
          <Badge tone="primary">{currentCompany?.name ?? companyId}</Badge>
          <Button small variant="secondary" onClick={() => navigateTo('/ho-so-kien-thuc')}>
            🧠 {t('knowledgeProfile.linkFromKnowledge')}
          </Button>
        </div>

        <div className="knowledge-tabs" style={{ margin: 0, padding: 0, borderBottom: 'none' }}>
          <button
            type="button"
            aria-selected={viewMode === 'documents'}
            onClick={() => setViewMode('documents')}
          >
            📄 {t('knowledge.tabDocuments')}
          </button>
          <button
            type="button"
            aria-selected={viewMode === 'product-images'}
            onClick={() => setViewMode('product-images')}
          >
            🖼️ {t('knowledge.tabProductImages', { n: formatNumber(productImagesTotal.length) })}
          </button>
        </div>
      </div>

      {viewMode === 'product-images' ? (
        <div className="cot" style={{ gap: 16 }}>
          <div className="luoi luoi--4">
            <StatCard label={t('knowledge.productImagesCount', { n: '' }).trim()} value={formatNumber(productImagesTotal.length)} />
            <StatCard label={t('knowledge.imageAnalysisReady')} value={formatNumber(imageReadyCount)} tone="success" />
            <StatCard label={t('knowledge.imageAnalysisPending')} value={formatNumber(imagePendingCount)} tone={imagePendingCount ? 'warning' : 'success'} />
            <StatCard label={t('knowledge.imageAnalysisFailed')} value={formatNumber(imageFailedCount)} tone={imageFailedCount ? 'error' : 'success'} />
          </div>

          <Card title={t('knowledge.productImageUploadTitle')} subtitle={t('knowledge.productImageUploadHint')}>
            <div className="cot" style={{ gap: 12 }}>
              <div className="luoi luoi--2">
                <FormField label={t('knowledge.imageProductName')}>
                  <TextInput value={uploadProductName} onChange={setUploadProductName} placeholder={t('knowledge.imageProductPlaceholder')} />
                </FormField>
                <FormField label={t('knowledge.imageBrandName')}>
                  <TextInput value={uploadBrandName} onChange={setUploadBrandName} placeholder={t('knowledge.imageBrandPlaceholder')} />
                </FormField>
              </div>
              <div className="luoi luoi--2">
                <FormField label={t('knowledge.imageTags')}>
                  <TextInput value={uploadImageTags} onChange={setUploadImageTags} placeholder={t('knowledge.imageTagsPlaceholder')} />
                </FormField>
                <FormField label={t('knowledge.imageDescription')}>
                  <TextInput
                    value={uploadImageDescription}
                    onChange={setUploadImageDescription}
                    placeholder={t('knowledge.imageDescriptionPlaceholder')}
                  />
                </FormField>
              </div>
              <div>
                <Button
                  className="knowledge__choose-product-files"
                  onClick={() => imageFileInputRef.current?.click()}
                  ariaLabel={t('knowledge.chooseProductImages')}
                >
                  <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                    <rect width="18" height="18" x="3" y="3" rx="2" ry="2" />
                    <circle cx="9" cy="9" r="2" />
                    <path d="m21 15-3.086-3.086a2 2 0 0 0-2.828 0L6 21" />
                  </svg>
                  {t('knowledge.chooseProductImages')}
                </Button>
                <input
                  ref={imageFileInputRef}
                  type="file"
                  multiple
                  accept=".png,.jpg,.jpeg,.webp,image/png,image/jpeg,image/webp"
                  hidden
                  onChange={(event) => {
                    if (event.currentTarget.files) enqueueProductImages(event.currentTarget.files)
                    event.currentTarget.value = ''
                  }}
                />
              </div>
              <div
                onDragOver={(event) => event.preventDefault()}
                onDrop={(event) => {
                  event.preventDefault()
                  enqueueProductImages(event.dataTransfer.files)
                }}
                style={{
                  border: '2px dashed var(--mau-vien)',
                  borderRadius: 8,
                  padding: 20,
                  textAlign: 'center',
                  background: 'var(--mau-be-mat)',
                }}
              >
                {t('knowledge.dropProductImages')}
              </div>
              {imageUploadQueue.length ? (
                <div className="cot" style={{ gap: 8, marginTop: 8 }}>
                  <span style={{ fontWeight: 600, fontSize: 13 }}>
                    {t('knowledge.previewThumbnails')} ({formatNumber(imageUploadQueue.length)}):
                  </span>
                  {imageUploadQueue.map((item) => (
                    <div key={item.id} className="knowledge-queue-item" style={{ justifyContent: 'space-between' }}>
                      <div className="hang" style={{ gap: 12, alignItems: 'center' }}>
                        <img src={item.previewUrl} alt={item.file.name} className="knowledge-queue-thumb" />
                        <div>
                          <div style={{ fontWeight: 600 }}>{item.file.name}</div>
                          <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                            {formatNumber(Math.ceil(item.file.size / 1024))} KB
                            {item.productName ? ` · ${t('knowledge.imageProductName')}: ${item.productName}` : ''}
                            {item.brandName ? ` · ${t('knowledge.imageBrandName')}: ${item.brandName}` : ''}
                          </div>
                        </div>
                      </div>
                      <div className="hang" style={{ gap: 8, alignItems: 'center' }}>
                        <span>
                          {item.status === 'queued'
                            ? t('knowledge.queued')
                            : item.status === 'uploading'
                              ? t('knowledge.uploading')
                              : item.status === 'success'
                                ? t('knowledge.uploaded')
                                : t('knowledge.uploadFailed')}
                        </span>
                        {item.message ? <span>{item.message}</span> : null}
                        {item.status === 'error' ? (
                          <Button small variant="secondary" onClick={() => retryImageUpload(item.id)}>
                            {t('common.retry')}
                          </Button>
                        ) : null}
                      </div>
                    </div>
                  ))}
                  <div className="hang" style={{ marginTop: 8 }}>
                    {(() => {
                      const queuedImageCount = imageUploadQueue.filter((item) => item.status === 'queued').length
                      return queuedImageCount > 0 ? (
                        <Button
                          onClick={() => void processImageUploadQueue()}
                          loading={uploadingImages}
                          disabled={uploadingImages}
                        >
                          {t('knowledge.uploadImagesNow', { n: formatNumber(queuedImageCount) })}
                        </Button>
                      ) : null
                    })()}
                    {uploadingImages ? <LoadingSpinner label={t('knowledge.uploading')} /> : null}
                    <Button variant="secondary" onClick={clearImageQueue} disabled={uploadingImages}>
                      {t('knowledge.clearQueue')}
                    </Button>
                  </div>
                </div>
              ) : null}
            </div>
          </Card>

          <Card
            title={t('knowledge.productImageGalleryTitle')}
            subtitle={t('knowledge.matchCount', { n: formatNumber(productImages.length) })}
          >
            <div className="cot" style={{ gap: 12, marginBottom: 16 }}>
              <TextInput
                value={imageSearchQuery}
                onChange={setImageSearchQuery}
                placeholder={t('knowledge.searchProductImagesPlaceholder')}
              />
            </div>

            {productImages.length === 0 ? (
              <EmptyState>{t('knowledge.noProductImages')}</EmptyState>
            ) : (
              <div className="knowledge-image-grid">
                {productImages.map((doc) => {
                  const image = doc as KnowledgeDocumentView & { imageAnalysisStatus?: string; imageAnalysisError?: string | null }
                  const imagePending = image.imageAnalysisStatus === 'pending' || image.imageAnalysisStatus === 'running'
                  const imageFailed = image.imageAnalysisStatus === 'failed'
                  const isSelected = selectedDocId === doc.id
                  return (
                    <div
                      key={doc.id}
                      className={`knowledge-image-card ${isSelected ? 'knowledge-image-card--selected' : ''}`}
                      onClick={() => void selectDocument(doc)}
                    >
                      <div className="knowledge-image-card__thumb-wrap">
                        <img
                          src={api.knowledgeImageUrl(companyId, doc.id)}
                          alt={doc.title}
                          className="knowledge-image-card__thumb"
                          loading="lazy"
                        />
                      </div>
                      <div className="knowledge-image-card__body">
                        <div className="knowledge-image-card__title" title={doc.imageProduct || doc.title}>
                          {doc.imageProduct || doc.title}
                        </div>
                        {doc.imageBrand ? (
                          <div className="knowledge-image-card__meta">
                            {t('knowledge.imageBrandName')}: <strong>{doc.imageBrand}</strong>
                          </div>
                        ) : null}
                        {doc.tags?.length ? (
                          <div className="hang" style={{ gap: 4, flexWrap: 'wrap', marginTop: 4 }}>
                            {doc.tags.map((tag) => (
                              <Badge key={tag} tone="muted">{tag}</Badge>
                            ))}
                          </div>
                        ) : null}
                        <div style={{ fontSize: 11, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                          {doc.originalName ?? doc.path} · {formatNumber(Math.ceil((doc.sizeBytes ?? 0) / 1024))} KB
                        </div>
                        <div style={{ fontSize: 12, marginTop: 4, color: imageFailed ? 'var(--mau-loi)' : 'var(--mau-chu-mo)' }}>
                          {imagePending
                            ? t('knowledge.imageAnalysisPending')
                            : imageFailed
                              ? (image.imageAnalysisError ?? t('knowledge.imageAnalysisFailed'))
                              : image.imageAnalysisStatus === 'ready'
                                ? t('knowledge.imageAnalysisReady')
                                : t('knowledge.imageAnalysisUnavailable')}
                        </div>
                        <div className="knowledge-image-card__actions">
                          <span style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>
                            {formatDateTime(doc.updatedAt)}
                          </span>
                          <span className="hang" style={{ gap: 4 }} onClick={(e) => e.stopPropagation()}>
                            {imageFailed ? (
                              <Button
                                small
                                variant="secondary"
                                onClick={() => {
                                  void api
                                    .retryKnowledgeImageAnalysis(companyId, doc.id)
                                    .then(() => reload())
                                    .catch((cause) =>
                                      setSaveError(cause instanceof ApiError ? cause.message : t('knowledge.imageAnalysisFailed')),
                                    )
                                }}
                              >
                                {t('common.retry')}
                              </Button>
                            ) : null}
                            <Button
                              small
                              variant="danger"
                              onClick={() => void deleteDocument(doc)}
                            >
                              {t('common.delete')}
                            </Button>
                          </span>
                        </div>
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </Card>

          {selectedDocId && activeDocument?.mimeType?.startsWith('image/') ? (
            <Card title={t('knowledge.editProductImage')} subtitle={activeDocument.originalName ?? activeDocument.path}>
              {notice ? (
                <div style={{ marginBottom: 10 }}>
                  <Alert tone="success">{notice}</Alert>
                </div>
              ) : null}
              {saveError ? (
                <div style={{ marginBottom: 10 }}>
                  <Alert tone="error">{saveError}</Alert>
                </div>
              ) : null}
              <div className="cot" style={{ gap: 12 }}>
                <div className="luoi luoi--2">
                  <FormField label={t('knowledge.imageProductName')}>
                    <TextInput value={editImageProduct} onChange={setEditImageProduct} placeholder={t('knowledge.imageProductPlaceholder')} />
                  </FormField>
                  <FormField label={t('knowledge.imageBrandName')}>
                    <TextInput value={editImageBrand} onChange={setEditImageBrand} placeholder={t('knowledge.imageBrandPlaceholder')} />
                  </FormField>
                </div>
                <div className="luoi luoi--2">
                  <FormField label={t('knowledge.imageTags')}>
                    <TextInput
                      value={form.tags}
                      onChange={(value) => setForm((previous) => ({ ...previous, tags: value }))}
                      placeholder="tag1, tag2"
                    />
                  </FormField>
                  <FormField label={t('knowledge.imageDescription')}>
                    <TextInput value={editImageDescription} onChange={setEditImageDescription} placeholder={t('knowledge.imageDescriptionPlaceholder')} />
                  </FormField>
                </div>
                <div className="hang" style={{ gap: 8, alignItems: 'center' }}>
                  <Button onClick={() => void saveMetadata()} loading={saving}>
                    {t('knowledge.saveChanges')}
                  </Button>
                  <Button variant="secondary" onClick={() => setSelectedDocId(null)}>
                    {t('common.close')}
                  </Button>
                  <a
                    className="btn btn--phu btn--nho"
                    href={api.knowledgeDownloadUrl(companyId, selectedDocId)}
                    style={{ textDecoration: 'none', display: 'inline-flex', alignItems: 'center' }}
                  >
                    {t('knowledge.downloadOriginal')}
                  </a>
                  <Button
                    variant="danger"
                    small
                    onClick={() => void deleteDocument(activeDocument)}
                  >
                    {t('common.delete')}
                  </Button>
                </div>
              </div>
            </Card>
          ) : null}
        </div>
      ) : (
        <>
          <div className="luoi luoi--3" style={{ marginBottom: 12 }}>
            <StatCard label={t('knowledge.documents')} value={formatNumber(data.stats.documents)} />
            <StatCard
              label={t('knowledge.chunks')}
              value={formatNumber(data.stats.chunks)}
              description={t('knowledge.chunksHint')}
            />
            <StatCard label={t('knowledge.processingCount')} value={formatNumber(processingCount)} tone={processingCount ? 'warning' : 'success'} />
            <StatCard label={t('knowledge.failedCount')} value={formatNumber(failedCount)} tone={failedCount ? 'error' : 'success'} />
            <StatCard label={t('knowledge.readyNoVectors')} value={formatNumber(lexicalReadyCount)} tone={lexicalReadyCount ? 'warning' : 'success'} />
            <StatCard
              label={t('knowledge.embedded')}
              value={`${formatNumber(data.stats.embedded)}/${formatNumber(data.stats.documents)}`}
              tone={data.stats.embedded === data.stats.documents ? 'success' : 'warning'}
              description={`${t('knowledge.embeddedHint', { percent: formatNumber(Math.round(embeddedPercent)) })} · ${t('knowledge.readyNoVectors')}: ${formatNumber(lexicalReadyCount)}`}
            />
          </div>

          {failedCount > 0 ? <div style={{ marginBottom: 12 }}><Alert tone="error">{t('knowledge.failedCount')}: {formatNumber(failedCount)}</Alert></div> : null}

          <Card
            title={t('knowledge.indexStatus')}
            subtitle={t('knowledge.indexStatusHint')}
            action={
              <span className="hang">
                <Button small variant="secondary" onClick={() => void retryAllFailed()} loading={retryingBulk} disabled={failedCount === 0}>
                  {t('knowledge.retryFailed')}
                </Button>
                <Button small onClick={() => void reindex(false)} loading={reindexing}>
                  {t('knowledge.reindex')}
                </Button>
                <Button variant="secondary" small onClick={() => void reindex(true)} loading={reindexing}>
                  {t('knowledge.reindexForce')}
                </Button>
              </span>
            }
          >
            {reindexError ? <Alert tone="error">{reindexError}</Alert> : null}
            {bulkRetryResult ? (
              <Alert tone={bulkRetryResult.failed > 0 ? 'warning' : 'success'}>
                {t('knowledge.retryResult', {
                  queued: formatNumber(bulkRetryResult.queued),
                  processing: formatNumber(bulkRetryResult.processing),
                  failed: formatNumber(bulkRetryResult.failed),
                })}
              </Alert>
            ) : null}
            {reindexResult ? (
              <Alert tone={reindexResult.errors.length > 0 || (reindexResult.classificationFailed ?? 0) > 0 || (reindexResult.queued ?? 0) > 0 || (reindexResult.processing ?? 0) > 0 ? 'warning' : 'success'}>
                {(reindexResult.queued ?? 0) > 0 || (reindexResult.processing ?? 0) > 0 || (reindexResult.classificationFailed ?? 0) > 0
                  ? t('knowledge.reindexClassificationResult', {
                      queued: formatNumber(reindexResult.queued ?? 0),
                      processing: formatNumber(reindexResult.processing ?? 0),
                      failed: formatNumber(reindexResult.classificationFailed ?? 0),
                    })
                  : reindexResult.indexed === 0 && reindexResult.skipped === 0 && reindexResult.errors.length === 0
                    ? t('knowledge.empty')
                    : t('knowledge.reindexResult', {
                        indexed: formatNumber(reindexResult.indexed),
                        skipped: formatNumber(reindexResult.skipped),
                        chunks: formatNumber(reindexResult.chunks),
                      })}
                {reindexResult.errors.length > 0
                  ? ` ${t('knowledge.reindexErrors', { errors: reindexResult.errors.map((err) => formatClassificationError(err, t('knowledge.classificationError'))).join('; ') })}`
                  : ''}
              </Alert>
            ) : null}
            {!reindexResult && !reindexError ? (
              <p style={{ color: 'var(--mau-chu-mo)', margin: 0 }}>{t('knowledge.vectorNote')}</p>
            ) : null}
          </Card>

          <Card title={t('knowledge.uploadTitle')} subtitle={t('knowledge.uploadHint')}>
            <div className="cot" style={{ gap: 10 }}>
              <div style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                💡 <Button small variant="secondary" onClick={() => setViewMode('product-images')}>{t('knowledge.switchToProductImages')}</Button>
              </div>
              <div>
                <Button className="knowledge__choose-files" onClick={() => fileInputRef.current?.click()} ariaLabel={t('knowledge.chooseFiles')}>
                  <svg aria-hidden="true" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round">
                    <path d="M12 16V3m-5 5 5-5 5 5M4 15v5a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-5" />
                  </svg>
                  {t('knowledge.chooseFiles')}
                </Button>
                <input
                  ref={fileInputRef}
                  type="file"
                  multiple
                  accept=".pdf,.docx,.txt,.md"
                  hidden
                  onChange={(event) => {
                    if (event.currentTarget.files) enqueueFiles(event.currentTarget.files)
                    event.currentTarget.value = ''
                  }}
                />
              </div>
              <div
                onDragOver={(event) => event.preventDefault()}
                onDrop={(event) => {
                  event.preventDefault()
                  enqueueFiles(event.dataTransfer.files)
                }}
                style={{ border: '1px dashed var(--mau-vien)', borderRadius: 8, padding: 14, textAlign: 'center' }}
              >
                {t('knowledge.dropFiles')}
              </div>
              {uploadQueue.map((item) => (
                <div key={item.id} className="cot" style={{ gap: 6 }}>
                  <div className="hang" style={{ justifyContent: 'space-between' }}>
                    <span>{item.file.name} · {formatNumber(Math.ceil(item.file.size / 1024))} KB</span>
                    <span>
                      {item.status === 'queued'
                        ? t('knowledge.queued')
                        : item.status === 'uploading'
                          ? t('knowledge.uploading')
                          : item.status === 'success'
                            ? t('knowledge.uploaded')
                            : t('knowledge.uploadFailed')}
                    </span>
                    {item.message ? <span>{item.message}</span> : null}
                    {item.status === 'error' ? <Button small variant="secondary" onClick={() => retryUpload(item.id)}>{t('common.retry')}</Button> : null}
                  </div>
                  {item.uploadedDocId && item.similarDocuments && item.similarDocuments.length > 0 ? (
                    <div className="cot" style={{ gap: 6 }}>
                      {item.similarDocuments.map((oldDoc) => (
                        <div key={oldDoc.id} className="knowledge-similar-hint">
                          <span>
                            {t('knowledge.similarUploadPrompt', {
                              title: oldDoc.title,
                              time: formatDateTime(oldDoc.contentUpdatedAt),
                            })}
                          </span>
                          <span className="hang" style={{ gap: 6 }}>
                            <Button
                              small
                              onClick={() => void replaceSimilarDocument(item.id, oldDoc, item.uploadedDocId!)}
                            >
                              {t('knowledge.replaceOldDoc')}
                            </Button>
                            <Button
                              small
                              variant="secondary"
                              onClick={() => dismissSimilarDocument(item.id, oldDoc.id)}
                            >
                              {t('knowledge.keepBothDocs')}
                            </Button>
                          </span>
                        </div>
                      ))}
                    </div>
                  ) : null}
                </div>
              ))}
              {uploadQueue.length ? (
                <div className="hang">
                  {uploadingFiles ? <LoadingSpinner label={t('knowledge.processing')} /> : null}
                  <Button variant="secondary" onClick={() => setUploadQueue([])} disabled={uploadingFiles}>
                    {t('knowledge.clearQueue')}
                  </Button>
                </div>
              ) : null}
            </div>
          </Card>

          <div className="luoi luoi--2" style={{ alignItems: 'start' }}>
            <Card
              title={t('knowledge.documentsByCategory')}
              subtitle={t('knowledge.matchCount', { n: formatNumber(visibleDocumentCount) })}
              action={
                <Button small onClick={startNewDocument}>
                  {t('knowledge.newDocument')}
                </Button>
              }
            >
              <div className="cot" style={{ marginBottom: 10 }}>
                <TextInput value={searchQuery} onChange={setSearchQuery} placeholder={t('knowledge.searchPlaceholder')} />
                <SelectInput
                  value={selectedCategory}
                  onChange={setSelectedCategory}
                  options={[{ value: 'all', label: t('knowledge.allCategories') }, ...categoryOptions]}
                />
              </div>

              {data.documents.length === 0 ? (
                <EmptyState>{t('knowledge.empty')}</EmptyState>
              ) : documentsByCategory.length === 0 ? (
                <EmptyState>{t('knowledge.noMatch')}</EmptyState>
              ) : (
                <div className="cot" style={{ gap: 14 }}>
                  {documentsByCategory.map((group) => (
                    <div key={group.code}>
                      <div style={{ fontWeight: 650, fontSize: 13 }}>
                        {group.label} <span style={{ color: 'var(--mau-chu-mo)' }}>({group.code})</span>
                      </div>
                      <div className="cot" style={{ gap: 6, marginTop: 6 }}>
                        {group.documents.map((doc) => (
                          <button
                            key={doc.id}
                            type="button"
                            className="kanban__the"
                            style={{
                              marginBottom: 0,
                              width: '100%',
                              textAlign: 'left',
                              borderColor: selectedDocId === doc.id ? 'var(--mau-chinh)' : undefined,
                            }}
                            onClick={() => void selectDocument(doc)}
                          >
                            <div style={{ fontWeight: 600 }}>{doc.title}</div>
                            {doc.source === 'upload-auto' ? (
                              <div style={{ fontSize: 12 }}>
                                {(doc.categories ?? []).map((code) => getCategoryLabel(code, t)).join(' · ')}
                                {doc.sectionCount ? ` · ${formatNumber(doc.sectionCount)} ${t('knowledge.sections')}` : ''}
                              </div>
                            ) : null}
                            <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{doc.originalName ?? doc.path}</div>
                            {doc.originalName ? (
                              <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                                {doc.originalName.split('.').pop()?.toUpperCase()} · {formatNumber(Math.ceil((doc.sizeBytes ?? 0) / 1024))} KiB
                              </div>
                            ) : null}
                            {(() => {
                              const classifiedDoc = doc as KnowledgeDocumentView & KnowledgeClassificationFields
                              const pending = classifiedDoc.classificationStatus === 'pending' || classifiedDoc.classificationStatus === 'running'
                              const classErr = formatClassificationError(classifiedDoc.classificationError, t('knowledge.classificationError'))
                              return (
                                <>
                                  {pending ? (
                                    <div style={{ fontSize: 12 }}>
                                      {t('knowledge.processingNoSearch')}
                                      {classifiedDoc.classificationNextAttemptAt
                                        ? ` ${t('knowledge.retryBackoff', { time: formatDateTime(classifiedDoc.classificationNextAttemptAt) })}`
                                        : ''}
                                    </div>
                                  ) : null}
                                  {classifiedDoc.classificationStatus === 'failed' ? (
                                    <div style={{ fontSize: 12, color: 'var(--mau-loi)' }}>{classErr ?? t('knowledge.classificationError')}</div>
                                  ) : null}
                                  <div className="hang" style={{ gap: 6, marginTop: 6, flexWrap: 'wrap' }}>
                                    {doc.supersededBy ? (
                                      <Badge tone="muted">{t('knowledge.supersededBadge')}</Badge>
                                    ) : null}
                                    <Badge tone={doc.indexed ? 'success' : 'warning'}>
                                      {doc.indexed
                                        ? t('knowledge.embedded')
                                        : pending || classifiedDoc.classificationStatus === 'failed'
                                          ? t('knowledge.noSearchableData')
                                          : (classifiedDoc.chunkCount ?? 0) > 0
                                            ? t('knowledge.keywordOnly')
                                            : t('knowledge.noVectorsYet')}
                                    </Badge>
                                    <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                                      {t('knowledge.versionLine', {
                                        version: formatNumber(doc.version),
                                        time: formatDateTime(doc.contentUpdatedAt ?? doc.updatedAt),
                                      })}
                                    </span>
                                  </div>
                                </>
                              )
                            })()}
                          </button>
                        ))}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </Card>

            <Card
              title={
                creatingNew
                  ? t('knowledge.newDocument')
                  : selectedDocId
                    ? t('knowledge.editDocument')
                    : t('knowledge.composeDocument')
              }
              subtitle={isUploadedDoc ? t('knowledge.uploadReadonly') : t('knowledge.pathHint')}
              action={
                selectedDocId && !creatingNew ? (
                  <Button
                    variant="danger"
                    small
                    onClick={() => {
                      const doc = data.documents.find((item) => item.id === selectedDocId)
                      if (doc) void deleteDocument(doc)
                    }}
                  >
                    {t('common.delete')}
                  </Button>
                ) : null
              }
            >
              {notice ? (
                <div style={{ marginBottom: 10 }}>
                  <Alert tone="success">{notice}</Alert>
                </div>
              ) : null}
              {saveError ? (
                <div style={{ marginBottom: 10 }}>
                  <Alert tone="error">{saveError}</Alert>
                </div>
              ) : null}

              {activeDocument?.supersededBy ? (
                <div style={{ marginBottom: 10 }}>
                  <Alert tone="warning">
                    <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                      <span>{t('knowledge.supersededBadge')}</span>
                      <Button small variant="secondary" onClick={() => void restoreSupersededDocument(activeDocument)}>
                        {t('knowledge.restoreDoc')}
                      </Button>
                    </div>
                  </Alert>
                </div>
              ) : null}
              {activeDocument?.classificationStatus === 'pending' || activeDocument?.classificationStatus === 'running' ? (
                <Alert tone="warning">
                  {t('knowledge.processingNoSearch')}
                  {activeDocument.classificationNextAttemptAt
                    ? ` ${t('knowledge.retryBackoff', { time: formatDateTime(activeDocument.classificationNextAttemptAt) })}`
                    : ''}
                </Alert>
              ) : null}
              {classificationError ? <Alert tone="error">{classificationError}</Alert> : null}
              {isUploadedDoc &&
              selectedDocId &&
              (data.documents.find((doc) => doc.id === selectedDocId) as (KnowledgeDocumentView & KnowledgeClassificationFields) | undefined)?.classificationStatus === 'failed' ? (
                <Button variant="secondary" small onClick={() => void retryClassification()}>
                  {t('knowledge.retryClassification')}
                </Button>
              ) : null}
              {isUploadedDoc && sections.length ? (
                <div className="cot" style={{ gap: 10 }}>
                  <strong>{t('knowledge.sections')}</strong>
                  {sections.map((section) => {
                    const draftTagText = sectionTagDrafts[section.id] ?? section.tags.join(', ')
                    const saveDraftTags = () => {
                      const nextTags = draftTagText.split(',').map((tag) => tag.trim()).filter(Boolean)
                      void saveSection(section.id, section.category, nextTags)
                    }
                    return (
                      <div key={section.id} className="cot" style={{ border: '1px solid var(--mau-vien)', padding: 10, borderRadius: 6, gap: 8 }}>
                        <strong>{section.title}</strong>
                        <div className="luoi luoi--2">
                          <SelectInput
                            value={section.category}
                            onChange={(category) =>
                              void saveSection(
                                section.id,
                                category,
                                draftTagText.split(',').map((tag) => tag.trim()).filter(Boolean),
                              )
                            }
                            options={categoryOptions}
                          />
                          <div className="hang" style={{ gap: 6, alignItems: 'center' }}>
                            <div style={{ flex: 1 }}>
                              <TextInput
                                value={draftTagText}
                                onChange={(value) =>
                                  setSectionTagDrafts((prev) => ({ ...prev, [section.id]: value }))
                                }
                                placeholder={t('knowledge.sectionTags')}
                              />
                            </div>
                            <Button
                              small
                              variant="secondary"
                              loading={savingSection === section.id}
                              onClick={saveDraftTags}
                            >
                              {t('knowledge.saveSectionTags')}
                            </Button>
                          </div>
                        </div>
                      </div>
                    )
                  })}
                </div>
              ) : null}
              {!selectedDocId && !creatingNew ? (
                <EmptyState>{t('knowledge.selectOrCreate')}</EmptyState>
              ) : (
                <div className="cot" style={{ gap: 12 }}>
                  <div className="luoi luoi--2">
                    <TextInput
                      value={form.title}
                      onChange={(value) => setForm((previous) => ({ ...previous, title: value }))}
                      placeholder={t('knowledge.titlePlaceholder')}
                    />
                    {!isUploadedDoc ? (
                      <TextInput
                        value={form.path}
                        onChange={(value) => setForm((previous) => ({ ...previous, path: value }))}
                        placeholder="20-thi-truong/nghien-cuu-abc.md"
                      />
                    ) : (
                      <span>{data.documents.find((doc) => doc.id === selectedDocId)?.originalName}</span>
                    )}
                  </div>
                  <div className="luoi luoi--2">
                    {data.documents.find((doc) => doc.id === selectedDocId)?.source !== 'upload-auto' ? (
                      <SelectInput
                        value={form.category}
                        onChange={(value) => setForm((previous) => ({ ...previous, category: value }))}
                        options={categoryOptions}
                      />
                    ) : (
                      <span>{t('knowledge.autoClassifyHint')}</span>
                    )}
                    <TextInput
                      value={form.tags}
                      onChange={(value) => setForm((previous) => ({ ...previous, tags: value }))}
                      placeholder="tag1, tag2"
                    />
                  </div>
                  {isUploadedDoc && activeDocument?.mimeType?.startsWith('image/') ? (
                    <div className="cot" style={{ gap: 8 }}>
                      <div className="luoi luoi--2">
                        <TextInput value={editImageProduct} onChange={setEditImageProduct} placeholder={t('knowledge.imageProductPlaceholder')} />
                        <TextInput value={editImageBrand} onChange={setEditImageBrand} placeholder={t('knowledge.imageBrandPlaceholder')} />
                      </div>
                      <TextAreaInput value={editImageDescription} onChange={setEditImageDescription} rows={4} placeholder={t('knowledge.imageDescriptionPlaceholder')} />
                    </div>
                  ) : null}
                  {isUploadedDoc ? (
                    <div>
                      {loadingUploadedContent ? (
                        <LoadingSpinner label={t('knowledge.loadingContent')} />
                      ) : (
                        <>
                          <div className="nhan">{t('knowledge.markdownContent')}</div>
                          <textarea className="o-van-ban" value={uploadedContent ?? ''} readOnly rows={16} />
                          <a href={api.knowledgeDownloadUrl(companyId, selectedDocId!)}>{t('knowledge.downloadOriginal')}</a>
                        </>
                      )}
                    </div>
                  ) : (
                    <div className="luoi luoi--2" style={{ alignItems: 'start' }}>
                      <div>
                        <div className="nhan">{t('knowledge.markdownContent')}</div>
                        <TextAreaInput
                          value={form.content}
                          onChange={(value) => setForm((previous) => ({ ...previous, content: value }))}
                          rows={20}
                        />
                      </div>
                      <div>
                        <div className="nhan">{t('knowledge.preview')}</div>
                        <div
                          style={{
                            border: '1px solid var(--mau-vien)',
                            borderRadius: 6,
                            padding: 12,
                            maxHeight: 460,
                            overflow: 'auto',
                            background: 'var(--mau-be-mat)',
                          }}
                        >
                          <Markdown>{form.content}</Markdown>
                        </div>
                      </div>
                    </div>
                  )}
                  <div className="hang">
                    <Button onClick={() => void (isUploadedDoc ? saveMetadata() : saveDocument())} loading={saving}>
                      {creatingNew ? t('knowledge.createDocument') : t('knowledge.saveChanges')}
                    </Button>
                    <Button
                      variant="secondary"
                      onClick={() => {
                        setCreatingNew(false)
                        setSelectedDocId(null)
                        setForm(createEmptyDocumentForm(t))
                        setNotice(null)
                        setSaveError(null)
                      }}
                    >
                      {t('knowledge.discardDraft')}
                    </Button>
                  </div>
                </div>
              )}
            </Card>
          </div>
        </>
      )}
    </PageContainer>
  )
}
