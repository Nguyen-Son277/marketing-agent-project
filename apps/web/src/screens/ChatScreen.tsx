/**
 * Chat screen with the Marketing Leader agent.
 *
 * Serves as the primary workspace for aligning on campaign briefs, answering
 * structured clarification cards, viewing live SSE execution events, and
 * triggering explicit workflow steps (plan, run, report).
 */
import {
  Fragment,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from 'react'
import type { MessageKey, Translate } from '@marketing-agent/i18n'
import type {
  ChatMode,
  ClarificationAnswer,
  ClarificationRequest,
  ConversationDetailResponse,
  ConversationPhase,
  ConversationView,
  IdeaCategory,
  IdeaLevel,
  MessageView,
  SheetProposalView,
  TaskView,
} from '@marketing-agent/shared'
import { IDEA_CATEGORIES, IDEA_LEVELS, parseDeliverableSpec } from '@marketing-agent/shared'
import { api, ApiError, openConversationStream, type StreamEvent } from '../lib/api.ts'
import {
  copyTextToClipboard,
  downloadMarkdownFile,
  printMarkdownReport,
  slugifyFilename,
} from '../lib/export-report.ts'
import { consumeChatPrefill, consumeChatPrefillMode } from '../lib/handoff.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import { getRouteSearchParams, getRouteSlug, navigateTo, subscribeNavigation } from '../lib/router.ts'
import type { RouteId } from '../Shell.tsx'
import { ChatComposer } from '../components/ChatComposer.tsx'
import { acquireChatSend } from '../lib/chat-composer.ts'
import { useChatAttachments } from '../lib/useChatAttachments.ts'
import { Markdown } from '../components/Markdown.tsx'
import { Dialog } from '../components/Dialog.tsx'
import { ClarificationCard } from '../components/ClarificationCard.tsx'
import { TaskResultModal, DELIVERABLE_ICON, DELIVERABLE_LABEL_KEY } from '../components/TaskResultModal.tsx'
import { SheetProposalsPanel } from './content/SheetProposalsPanel.tsx'
import { WorkflowStepper } from '../components/chat/WorkflowStepper.tsx'
import {
  InlineDeliverablesCard,
  InlineExecutionCard,
  InlinePlanCard,
  type LiveTaskActivity,
} from '../components/chat/InlineWorkflowCards.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  FormField,
  LoadingSpinner,
  PageContainer,
  SelectInput,
  TextAreaInput,
  TextInput,
} from '../components/ui.tsx'

/** Em-dash placeholder for empty table cells. */
const EMPTY_CELL = '\u2014'

/** Decorative author role icons rendered inside message avatars. */
const USER_ICON = '\u{1F9D1}'
const SYSTEM_ICON = '\u2699\uFE0F'
const LEADER_ICON = '\u{1F3AF}'

/** Distance from the bottom (in px) still treated as pinned to the latest message. */
const NEAR_BOTTOM_THRESHOLD = 80

/** Explicit translation map for brief fields coming from API strings. */
const BRIEF_FIELD_KEY: Readonly<Record<string, MessageKey>> = {
  objective: 'chat.briefField.objective',
  kpi: 'chat.briefField.kpi',
  scope: 'chat.briefField.scope',
  deadline: 'chat.briefField.deadline',
  budget: 'chat.briefField.budget',
  constraints: 'chat.briefField.constraints',
}

/** Translation keys for all nine conversation lifecycle phases. */
const PHASE_LABEL_KEY: Readonly<Record<ConversationPhase, MessageKey>> = {
  intake: 'phase.intake',
  clarify: 'phase.clarify',
  brief: 'phase.brief',
  plan: 'phase.plan',
  assign: 'phase.assign',
  execute: 'phase.execute',
  review: 'phase.review',
  report: 'phase.report',
  closed: 'phase.closed',
}

/** Transient live SSE event line displayed beneath messages during execution. */
interface StreamLogEntry {
  readonly id: number
  readonly text: string
  readonly at: number
}

/** Display state for an inline clarification card attached to a Leader message. */
interface ClarificationCardState {
  /** Answers already submitted for this card, if any. */
  readonly submittedAnswers?: ClarificationAnswer[]
  /** True when superseded by a later user turn so duplicate submissions are blocked. */
  readonly disabled: boolean
}

/**
 * Read a `/trao-doi?conversation=ID` deep link (emitted by agent notifications).
 * Returns `null` when not on the chat route or when no conversation is requested.
 */
function readConversationParam(): string | null {
  if (getRouteSlug() !== 'trao-doi') return null
  const id = getRouteSearchParams().get('conversation')
  return id && id.length > 0 ? id : null
}

/** Drop the one-shot `?conversation=` param so reloads fall back to normal selection. */
function clearConversationParam(): void {
  if (getRouteSlug() === 'trao-doi' && getRouteSearchParams().has('conversation')) {
    navigateTo('/trao-doi', { replace: true, skipLeaveGuard: true })
  }
}

/** Interactive Leader chat screen with conversation drawer, plan modal, and live stream. */
export function ChatScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate?: (route: RouteId) => void
}): ReactNode {
  const { company } = useSession()
  const { t, formatDateTime, formatCurrencyUsd } = useI18n()
  const canManage = company?.role !== 'viewer'
  const [conversations, setConversations] = useState<ConversationView[]>([])
  const [selectedConversationId, setSelectedConversationId] = useState<string | null>(null)
  const attachments = useChatAttachments(companyId, selectedConversationId)
  /** Conversation list opens on demand as an overlay rather than claiming a permanent left column. */
  const [listOpen, setListOpen] = useState(false)
  const [planModalScope, setPlanModalScope] = useState<{ companyId: string; conversationId: string } | null>(null)
  const [detail, setDetail] = useState<ConversationDetailResponse | null>(null)
  const [events, setEvents] = useState<StreamLogEntry[]>([])
  const [draft, setDraft] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [sending, setSending] = useState(false)
  const [runningStep, setRunningStep] = useState<'plan' | 'run' | 'report' | null>(null)
  const [isExecutingLocally, setIsExecutingLocally] = useState(false)
  const [liveTaskActivity, setLiveTaskActivity] = useState<Record<string, LiveTaskActivity>>({})
  const [liveRoleActivity, setLiveRoleActivity] = useState<Record<string, LiveTaskActivity>>({})
  const [inspectTaskId, setInspectTaskId] = useState<string | null>(null)
  const [finalReportModalOpen, setFinalReportModalOpen] = useState(false)
  const [finalReportDraftMd, setFinalReportDraftMd] = useState<string | null>(null)
  const [savingReportKb, setSavingReportKb] = useState(false)
  const [reportModalNotice, setReportModalNotice] = useState<string | null>(null)
  const [reportModalError, setReportModalError] = useState<string | null>(null)
  const [sheetProposals, setSheetProposals] = useState<readonly SheetProposalView[]>([])
  const [sheetProposalsModalOpen, setSheetProposalsModalOpen] = useState(false)
  const [sheetsOauthConnected, setSheetsOauthConnected] = useState(true)
  const [statusNotice, setStatusNotice] = useState<string | null>(null)
  const [hasNewMessages, setHasNewMessages] = useState(false)
  const [renamingConversation, setRenamingConversation] = useState<ConversationView | null>(null)
  const [renameTitle, setRenameTitle] = useState('')
  const [savingRename, setSavingRename] = useState(false)
  const [deletingConversation, setDeletingConversation] = useState<ConversationView | null>(null)
  const [deleteTasksWithConversation, setDeleteTasksWithConversation] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [chatMode, setChatMode] = useState<ChatMode>('campaign')
  const [savingIdeaOpen, setSavingIdeaOpen] = useState(false)
  const [ideaTitle, setIdeaTitle] = useState('')
  const [ideaCategory, setIdeaCategory] = useState<IdeaCategory>('content')
  const [ideaImpact, setIdeaImpact] = useState<IdeaLevel>('high')
  const [ideaEffort, setIdeaEffort] = useState<IdeaLevel>('medium')
  const [ideaSummary, setIdeaSummary] = useState('')
  const [ideaRationale, setIdeaRationale] = useState('')
  const [savingIdeaBusy, setSavingIdeaBusy] = useState(false)
  const [savingIdeaError, setSavingIdeaError] = useState<string | null>(null)
  /**
   * Optimistically tracks cards answered in the current session so cards become
   * read-only immediately while the server persists `meta.answers`.
   */
  const [localClarificationAnswers, setLocalClarificationAnswers] = useState<
    ReadonlyMap<string, ClarificationAnswer[]>
  >(new Map())
  /** Tracks clarification cards the user dismissed to answer in free text without spending an LLM turn. */
  const [dismissedClarificationIds, setDismissedClarificationIds] = useState<ReadonlySet<string>>(new Set())

  const composerRef = useRef<HTMLTextAreaElement>(null)
  const sendLock = useRef(false)
  const chatScope = useRef<{ companyId: string; conversationId: string | null; mode?: ChatMode }>({
    companyId,
    conversationId: selectedConversationId,
    mode: chatMode,
  })
  chatScope.current = { companyId, conversationId: selectedConversationId, mode: chatMode }
  const scrollContainerRef = useRef<HTMLDivElement>(null)
  const eventCounterRef = useRef(0)
  const nearBottomRef = useRef(true)
  /** Overlay panel and trigger button refs used for outside-click dismissal. */
  const listPanelRef = useRef<HTMLDivElement>(null)
  const listButtonRef = useRef<HTMLButtonElement>(null)

  /**
   * Dismiss the conversation list overlay on `Escape` or outside `pointerdown`.
   * Listens on `pointerdown` (excluding the toggle button) so clicking the
   * toggle button never triggers an immediate close-after-open cycle.
   */
  useEffect(() => {
    if (!listOpen) return

    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') setListOpen(false)
    }
    const onPointerDown = (event: PointerEvent): void => {
      const target = event.target as Node | null
      if (!target) return
      if (listPanelRef.current?.contains(target)) return
      if (listButtonRef.current?.contains(target)) return
      setListOpen(false)
    }

    document.addEventListener('keydown', onKeyDown)
    document.addEventListener('pointerdown', onPointerDown)
    return () => {
      document.removeEventListener('keydown', onKeyDown)
      document.removeEventListener('pointerdown', onPointerDown)
    }
  }, [listOpen])

  /** Consume one-shot cross-screen prompt handoffs (e.g. from SEO Content Plan or Ideas Hub). */
  useEffect(() => {
    const prefill = consumeChatPrefill(companyId)
    const prefillMode = consumeChatPrefillMode(companyId)
    setSavingIdeaOpen(false)
    setSavingIdeaError(null)
    setChatMode(prefillMode ?? 'campaign')
    if (!prefill) return
    setDraft(prefill)
    requestAnimationFrame(() => composerRef.current?.focus())
  }, [companyId])

  /** Load company conversations; honour a `?conversation=` deep link, else select the newest. */
  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setSelectedConversationId(null)
    setDetail(null)
    setPlanModalScope(null)
    void (async () => {
      try {
        const result = await api.conversations(companyId)
        if (cancelled) return
        setConversations(result.conversations)
        // Only select ids from this company's own list, so a foreign id can never be opened.
        const requested = readConversationParam()
        const deepLinked = requested && result.conversations.some((item) => item.id === requested) ? requested : null
        setSelectedConversationId((current) => deepLinked ?? current ?? result.conversations[0]?.id ?? null)
        clearConversationParam()
      } catch (cause) {
        if (!cancelled) setError(cause instanceof ApiError ? cause.message : t('chat.errorLoadList'))
      } finally {
        if (!cancelled) setLoading(false)
      }
    })()
    return () => {
      cancelled = true
    }
  }, [companyId, t])

  /** Follow notification deep links while already on `/trao-doi` (no remount happens). */
  useEffect(() => {
    let active = true
    const unsubscribe = subscribeNavigation(() => {
      const requested = readConversationParam()
      if (!requested) return
      void (async () => {
        try {
          const result = await api.conversations(companyId)
          if (!active) return
          setConversations(result.conversations)
          if (result.conversations.some((item) => item.id === requested)) {
            setSelectedConversationId(requested)
          }
        } catch {
          // Keep the current selection if the list cannot be refreshed.
        } finally {
          if (active) clearConversationParam()
        }
      })()
    })
    return () => {
      active = false
      unsubscribe()
    }
  }, [companyId])

  const canApproveSheets = company?.role === 'owner' || company?.role === 'admin'

  const loadConversationSheetProposals = useCallback(async (conversationId: string) => {
    try {
      const res = await api.contentProposals(companyId, { conversationId })
      if (chatScope.current.companyId === companyId && chatScope.current.conversationId === conversationId) {
        setSheetProposals(res.items)
      }
    } catch {
      // Non-blocking: chat remains fully functional even if proposals cannot be fetched.
    }
  }, [companyId])

  useEffect(() => {
    let cancelled = false
    api
      .integrations(companyId)
      .then((res) => {
        if (!cancelled) {
          setSheetsOauthConnected(
            res.integrations.some((i) => i.kind === 'google-sheets' && i.configured),
          )
        }
      })
      .catch(() => {
        if (!cancelled) setSheetsOauthConnected(true)
      })
    return () => {
      cancelled = true
    }
  }, [companyId])

  /** Reset local card answers and plan modal whenever the company or conversation changes. */
  useEffect(() => {
    setLocalClarificationAnswers(new Map())
    setDismissedClarificationIds(new Set())
    setPlanModalScope(null)
    setIsExecutingLocally(false)
    setLiveTaskActivity({})
    setLiveRoleActivity({})
    setInspectTaskId(null)
    setFinalReportModalOpen(false)
    setFinalReportDraftMd(null)
    setReportModalNotice(null)
    setReportModalError(null)
    setSheetProposals([])
    setSheetProposalsModalOpen(false)
  }, [companyId, selectedConversationId])

  useEffect(() => {
    if (!detail || detail.conversation.id !== selectedConversationId || detail.tasks.length === 0) {
      setPlanModalScope(null)
    }
  }, [detail, selectedConversationId])

  /** Fetch the latest full detail for the active conversation. */
  const loadConversationDetail = useCallback(async (conversationId: string, preserveLive = false) => {
    const company = chatScope.current.companyId
    const result = await api.conversation(conversationId)
    if (chatScope.current.companyId !== company || chatScope.current.conversationId !== conversationId) return
    setDetail(result)
    if (result.isExecuting === false) {
      setIsExecutingLocally(false)
    }
    if (!preserveLive) {
      setEvents([])
      eventCounterRef.current = 0
    }
    void loadConversationSheetProposals(conversationId)
  }, [loadConversationSheetProposals])

  useEffect(() => {
    if (!selectedConversationId) {
      setDetail(null)
      return
    }
    let cancelled = false
    void (async () => {
      try {
        const result = await api.conversation(selectedConversationId)
        if (!cancelled) {
          setDetail(result)
          setIsExecutingLocally(Boolean(result.isExecuting))
          setEvents([])
          eventCounterRef.current = 0
          void loadConversationSheetProposals(selectedConversationId)
        }
      } catch (cause) {
        if (!cancelled) setError(cause instanceof ApiError ? cause.message : t('chat.errorLoadConversation'))
      }
    })()
    return () => {
      cancelled = true
    }
  }, [selectedConversationId, loadConversationSheetProposals, t])

  /** Subscribe to the active conversation's SSE stream and clean up on switch/unmount. */
  useEffect(() => {
    if (!selectedConversationId) return
    const closeStream = openConversationStream(selectedConversationId, {
      onEvent: (event: StreamEvent) => {
        const payload =
          typeof event.data === 'object' && event.data !== null
            ? (event.data as Record<string, unknown>)
            : {}
        const taskId = typeof payload['taskId'] === 'string' ? payload['taskId'] : undefined
        const role =
          typeof payload['agentRole'] === 'string'
            ? payload['agentRole']
            : typeof payload['assigneeRole'] === 'string'
              ? payload['assigneeRole']
              : undefined

        if (event.type === 'agent.started') {
          if (taskId) {
            setLiveTaskActivity((prev) => ({ ...prev, [taskId]: { thinking: true, ...(role ? { role } : {}) } }))
          }
          if (role) {
            setLiveRoleActivity((prev) => ({ ...prev, [role]: { thinking: true, role } }))
          }
        } else if (event.type === 'tool.started' || event.type === 'tool.called') {
          const toolName =
            typeof payload['toolName'] === 'string'
              ? payload['toolName']
              : typeof payload['tool'] === 'string'
                ? payload['tool']
                : undefined
          if (toolName) {
            if (taskId) {
              setLiveTaskActivity((prev) => ({
                ...prev,
                [taskId]: { ...prev[taskId], tool: toolName, thinking: false, ...(role ? { role } : {}) },
              }))
            }
            if (role) {
              setLiveRoleActivity((prev) => ({
                ...prev,
                [role]: { ...prev[role], tool: toolName, thinking: false, role },
              }))
            }
          }
        } else if (event.type === 'tool.finished') {
          if (taskId) {
            setLiveTaskActivity((prev) => ({
              ...prev,
              [taskId]: { thinking: true, ...(role ? { role } : {}) },
            }))
          }
          if (role) {
            setLiveRoleActivity((prev) => ({
              ...prev,
              [role]: { thinking: true, role },
            }))
          }
        } else if (event.type === 'model.started') {
          if (taskId) {
            setLiveTaskActivity((prev) => ({
              ...prev,
              [taskId]: { ...prev[taskId], thinking: true, ...(role ? { role } : {}) },
            }))
          }
          if (role) {
            setLiveRoleActivity((prev) => ({
              ...prev,
              [role]: { ...prev[role], thinking: true, role },
            }))
          }
        } else if (event.type === 'run.finished' || event.type === 'task.updated') {
          if (taskId) {
            setLiveTaskActivity((prev) => {
              if (!(taskId in prev)) return prev
              const next = { ...prev }
              delete next[taskId]
              return next
            })
          }
          if (role && event.type === 'run.finished') {
            setLiveRoleActivity((prev) => {
              if (!(role in prev)) return prev
              const next = { ...prev }
              delete next[role]
              return next
            })
          }
        } else if (event.type === 'execution.completed') {
          setIsExecutingLocally(false)
          setLiveTaskActivity({})
          setLiveRoleActivity({})
          setStatusNotice(t('chat.inlineExec.completed'))
        } else if (event.type === 'execution.failed') {
          setIsExecutingLocally(false)
          setLiveTaskActivity({})
          setLiveRoleActivity({})
          const message =
            typeof payload['error'] === 'string'
              ? payload['error']
              : typeof payload['message'] === 'string'
                ? payload['message']
                : t('chat.errorStep')
          setError(t('chat.inlineExec.failed', { error: message }))
        }

        const text = describeStreamEvent(event, t)
        if (text) {
          eventCounterRef.current += 1
          setEvents((previous) => [...previous.slice(-40), { id: eventCounterRef.current, text, at: Date.now() }])
        }
        // Refresh full snapshot when events signal persisted server-side changes.
        if (
          [
            'leader.replied',
            'plan.created',
            'task.updated',
            'report.created',
            'artifact.created',
            'execution.completed',
            'execution.failed',
            'sheet_proposal.updated',
          ].includes(event.type)
        ) {
          const isTerminal = event.type === 'execution.completed' || event.type === 'execution.failed' || event.type === 'report.created'
          void loadConversationDetail(selectedConversationId, !isTerminal).catch(() => undefined)
        }
      },
    })
    return closeStream
  }, [selectedConversationId, loadConversationDetail, t])

  /** Safety fallback poll while background execution is active in case an SSE packet drops. */
  const hasInProgressTasks = detail?.tasks.some((task) => task.status === 'in_progress') ?? false
  const isActivelyExecuting = Boolean(detail?.isExecuting) || isExecutingLocally || runningStep === 'run' || hasInProgressTasks

  useEffect(() => {
    if (!selectedConversationId || !isActivelyExecuting) return
    const timer = window.setInterval(() => {
      void loadConversationDetail(selectedConversationId, true).catch(() => undefined)
    }, 4000)
    return () => window.clearInterval(timer)
  }, [selectedConversationId, isActivelyExecuting, loadConversationDetail])

  const openConversationId = detail?.conversation.id ?? null

  /**
   * Jump straight to the bottom before paint when switching conversations so
   * users never see messages flash from the top before scrolling down.
   */
  useLayoutEffect(() => {
    const container = scrollContainerRef.current
    if (!container) return
    container.scrollTop = container.scrollHeight
    nearBottomRef.current = true
    setHasNewMessages(false)
  }, [openConversationId])

  /** Auto-scroll on incoming content only when the user is already near the bottom. */
  useEffect(() => {
    const container = scrollContainerRef.current
    if (!container) return
    if (nearBottomRef.current) {
      container.scrollTop = container.scrollHeight
    } else {
      setHasNewMessages(true)
    }
  }, [detail?.messages.length, events.length])

  /** Track whether the user is near the bottom of the scroll viewport. */
  function handleScroll(): void {
    const container = scrollContainerRef.current
    if (!container) return
    const distanceFromBottom = container.scrollHeight - container.scrollTop - container.clientHeight
    const isNearBottom = distanceFromBottom <= NEAR_BOTTOM_THRESHOLD
    nearBottomRef.current = isNearBottom
    if (isNearBottom) setHasNewMessages(false)
  }

  function scrollToBottom(behavior: ScrollBehavior = 'smooth'): void {
    const container = scrollContainerRef.current
    if (!container) return
    container.scrollTo({ top: container.scrollHeight, behavior })
    nearBottomRef.current = true
    setHasNewMessages(false)
  }

  async function createNewConversation(): Promise<void> {
    setError(null)
    try {
      const result = await api.createConversation(companyId, t('chat.newConversationTitle'))
      setConversations((previous) => [result.conversation, ...previous])
      setSelectedConversationId(result.conversation.id)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorCreateConversation'))
    }
  }

  async function saveRename(): Promise<void> {
    if (!renamingConversation || !renameTitle.trim() || savingRename) return
    const id = renamingConversation.id
    const title = renameTitle.trim()
    setSavingRename(true)
    setError(null)
    try {
      const result = await api.updateConversation(id, title)
      setConversations((previous) =>
        previous.map((c) => (c.id === id ? { ...c, title: result.conversation.title } : c)),
      )
      if (detail && detail.conversation.id === id) {
        setDetail((previous) =>
          previous ? { ...previous, conversation: { ...previous.conversation, title: result.conversation.title } } : null,
        )
      }
      setRenamingConversation(null)
      setStatusNotice(t('chat.renameSuccess'))
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorUpdateConversation'))
    } finally {
      setSavingRename(false)
    }
  }

  async function confirmDelete(): Promise<void> {
    if (!deletingConversation || deleting) return
    const id = deletingConversation.id
    setDeleting(true)
    setError(null)
    try {
      await api.deleteConversation(id, deleteTasksWithConversation)
      setConversations((previous) => {
        const remaining = previous.filter((c) => c.id !== id)
        if (selectedConversationId === id) {
          setSelectedConversationId(remaining[0]?.id ?? null)
        }
        return remaining
      })
      if (selectedConversationId === id) {
        setDetail(null)
      }
      setDeletingConversation(null)
      setStatusNotice(t('chat.deleteSuccess'))
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorDeleteConversation'))
    } finally {
      setDeleting(false)
    }
  }

  /** Send a single chat turn; returns `true` when accepted by the server. */
  async function sendChatTurn(content: string, answers?: ClarificationAnswer[], attachmentIds: string[] = []): Promise<boolean> {
    if (!selectedConversationId || (!content.trim() && attachmentIds.length === 0) || !acquireChatSend(sendLock)) return false
    const scope = chatScope.current
    const currentScope = () => chatScope.current.companyId === scope.companyId && chatScope.current.conversationId === scope.conversationId
    setError(null)
    setStatusNotice(null)
    setSending(true)
    let accepted = false
    try {
      const result = await api.sendMessage(selectedConversationId, {
        content,
        ...(!answers && scope.mode === 'brainstorm' ? { mode: scope.mode } : {}),
        ...(answers ? { answers } : {}),
        ...(attachmentIds.length ? { attachmentIds } : {}),
      })
      accepted = true
      if (!currentScope()) return false
      setStatusNotice(
        !answers && scope.mode === 'brainstorm'
          ? t('chat.brainstormReplied')
          : attachmentIds.length
            ? t('chat.attachmentsAnalyzed')
            : result.briefComplete
              ? t('chat.briefCompleteHint')
              : t('chat.leaderNeedsMore', {
                  fields: result.missingFields.map((field) => getBriefFieldLabel(field, t)).join(', '),
                }),
      )
      await loadConversationDetail(selectedConversationId)
      return currentScope()
    } catch (cause) {
      if (currentScope()) setError(cause instanceof ApiError ? cause.message : t('chat.errorSendMessage'))
      return accepted && currentScope()
    } finally {
      sendLock.current = false
      setSending(false)
      requestAnimationFrame(() => { if (currentScope()) composerRef.current?.focus() })
    }
  }

  async function handleSend(): Promise<void> {
    const original = draft
    const files = attachments.files
    if ((!original.trim() && !files.length) || files.some((file) => file.status !== 'ready') || sendLock.current) return
    const scope = chatScope.current
    // Keep the original multiline draft verbatim for recovery, including whitespace.
    setDraft('')
    const ok = await sendChatTurn(original, undefined, files.flatMap((file) => (file.attachment ? [file.attachment.id] : [])))
    if (ok) attachments.clearSent()
    if (!ok && chatScope.current.companyId === scope.companyId && chatScope.current.conversationId === scope.conversationId) setDraft(original)
  }

  /** Submit structured clarification answers together with a readable text summary. */
  async function submitClarificationAnswers(
    messageId: string,
    clarify: ClarificationRequest,
    answers: ClarificationAnswer[],
  ): Promise<void> {
    const content = formatClarificationAnswersText(clarify, answers, t)
    if (content.trim().length === 0) return
    const ok = await sendChatTurn(content, answers)
    if (ok) {
      setLocalClarificationAnswers((previous) => {
        const next = new Map(previous)
        next.set(messageId, answers)
        return next
      })
    }
  }

  /**
   * Dismiss a clarification card locally and focus the free-text composer so the user
   * can write in their own words without triggering an unnecessary LLM turn.
   */
  function skipClarificationCard(messageId: string): void {
    setDismissedClarificationIds((previous) => {
      const next = new Set(previous)
      next.add(messageId)
      return next
    })
    requestAnimationFrame(() => composerRef.current?.focus())
  }

  async function runWorkflowStep(step: 'plan' | 'run' | 'report'): Promise<void> {
    if (!selectedConversationId) return
    setError(null)
    setStatusNotice(null)
    setRunningStep(step)
    try {
      if (step === 'plan') {
        const result = await api.planConversation(selectedConversationId)
        setStatusNotice(t('chat.planCreated', { count: result.tasks.length }))
        await loadConversationDetail(selectedConversationId)
      } else if (step === 'run') {
        await api.runConversation(selectedConversationId, { async: true })
        setIsExecutingLocally(true)
        setStatusNotice(t('chat.inlineExec.started'))
        await loadConversationDetail(selectedConversationId, true)
      } else {
        const result = await api.reportConversation(selectedConversationId)
        setFinalReportDraftMd(result.markdown)
        setReportModalNotice(null)
        setReportModalError(null)
        setFinalReportModalOpen(true)
        nearBottomRef.current = true
        setStatusNotice(t('chat.reportCreated', { artifactId: result.artifactId }))
        await loadConversationDetail(selectedConversationId)
      }
    } catch (cause) {
      if (step === 'run') setIsExecutingLocally(false)
      setError(cause instanceof ApiError ? cause.message : t('chat.errorStep'))
    } finally {
      setRunningStep(null)
    }
  }

  function focusComposerWithPrefix(prefix: string): void {
    setDraft((current) => (current.trim().length > 0 ? current : prefix))
    requestAnimationFrame(() => composerRef.current?.focus())
  }

  function openSaveIdeaDialog(message: MessageView): void {
    const firstMeaningfulLine = message.contentMd
      .split('\n')
      .map((line) => line.replace(/^#+\s*/, '').replace(/^[-*•]\s*/, '').trim())
      .find((line) => line.length > 0)
    const suggestedTitle = (firstMeaningfulLine ?? t('chat.saveIdeaTitle')).slice(0, 120)
    setIdeaTitle(suggestedTitle)
    setIdeaCategory('content')
    setIdeaImpact('high')
    setIdeaEffort('medium')
    setIdeaSummary(message.contentMd.trim().slice(0, 1800))
    setIdeaRationale('')
    setSavingIdeaError(null)
    setSavingIdeaOpen(true)
  }

  async function saveIdeaFromChat(): Promise<void> {
    if (!ideaTitle.trim() || savingIdeaBusy || !canManage) return
    setSavingIdeaBusy(true)
    setSavingIdeaError(null)
    try {
      await api.ideasCreate(companyId, {
        title: ideaTitle.trim(),
        category: ideaCategory,
        summary: ideaSummary.trim(),
        rationale: ideaRationale.trim(),
        impact: ideaImpact,
        effort: ideaEffort,
        generatedByRole: 'marketing-leader',
        sourceConvId: selectedConversationId,
      })
      setSavingIdeaOpen(false)
      setStatusNotice(t('chat.saveIdeaSaved'))
    } catch (cause) {
      setSavingIdeaError(cause instanceof ApiError ? cause.message : t('chat.saveIdeaError'))
    } finally {
      setSavingIdeaBusy(false)
    }
  }

  /**
   * Compute answered/disabled state for every clarification card in message order.
   * Any subsequent user message marks pending cards as answered or superseded so
   * duplicate answers cannot be submitted.
   */
  const clarificationStates = useMemo(() => {
    const result = new Map<string, ClarificationCardState>()
    let pending: string[] = []
    for (const message of detail?.messages ?? []) {
      if (message.clarify) {
        pending.push(message.id)
        result.set(message.id, { disabled: false })
        continue
      }
      if (message.authorKind !== 'user') continue
      const parsed = parseClarificationAnswers(message.meta)
      const latest = pending.pop()
      if (latest !== undefined) {
        result.set(latest, parsed ? { submittedAnswers: parsed, disabled: true } : { disabled: true })
      }
      for (const id of pending) result.set(id, { disabled: true })
      pending = []
    }
    for (const [id, answers] of localClarificationAnswers) {
      result.set(id, { submittedAnswers: [...answers], disabled: true })
    }
    return result
  }, [detail, localClarificationAnswers])

  const latestFinalReportMessage = useMemo(() => {
    const msgs = detail?.messages ?? []
    for (let i = msgs.length - 1; i >= 0; i -= 1) {
      if (readMessageMetaKind(msgs[i]?.meta) === 'final-report') {
        return msgs[i] ?? null
      }
    }
    return null
  }, [detail?.messages])

  const activeFinalReportMd = finalReportDraftMd ?? latestFinalReportMessage?.contentMd ?? null
  const hasActiveFinalReport = Boolean(activeFinalReportMd && activeFinalReportMd.trim().length > 0)

  function openFinalReportModal(overrideMd?: string): void {
    if (overrideMd !== undefined) {
      setFinalReportDraftMd(overrideMd)
    } else if (latestFinalReportMessage?.contentMd) {
      setFinalReportDraftMd(latestFinalReportMessage.contentMd)
    }
    setReportModalNotice(null)
    setReportModalError(null)
    setFinalReportModalOpen(true)
  }

  async function saveFinalReportToKb(): Promise<void> {
    if (!canManage || !activeFinalReportMd || !detail || savingReportKb) return
    setSavingReportKb(true)
    setReportModalError(null)
    setReportModalNotice(null)
    try {
      const slug = slugifyFilename(detail.conversation.title)
      await api.upsertKnowledge(companyId, {
        path: `90-ket-qua/${slug}-bao-cao.md`,
        title: `${detail.conversation.title} — ${t('chat.finalReport.modalTitle')}`,
        category: '90-ket-qua',
        tags: ['final-report', 'campaign-result'],
        content: activeFinalReportMd,
      })
      setReportModalNotice(t('chat.finalReport.savedKb'))
    } catch (cause) {
      setReportModalError(cause instanceof ApiError ? cause.message : t('chat.inlineResult.saveKbError'))
    } finally {
      setSavingReportKb(false)
    }
  }

  if (loading) {
    return (
      <PageContainer>
        <LoadingSpinner label={t('chat.loadingList')} />
      </PageContainer>
    )
  }

  return (
    <PageContainer wide fullHeight>
      {/*
        Full-height layout invariant: `.the--cao-day` is a flex column where ONLY
        the chat card below is a direct `.card` child (receiving `flex: 1`).
        Wrapping the overview header in `.chat__overview` keeps it fixed-height.
      */}
      <div className="chat__overview" style={{ flex: '0 0 auto', display: 'flex', flexDirection: 'column', gap: 8 }}>
        {error ? <Alert tone="error">{error}</Alert> : null}
        {(() => {
          const pendingProposalsCount = sheetProposals.filter(
            (p) => p.status === 'pending' || p.status === 'failed',
          ).length
          if (pendingProposalsCount === 0) return null
          return (
            <Alert tone="warning">
              <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                <span>{t('content.proposals.chatBanner', { count: pendingProposalsCount })}</span>
                <div className="hang" style={{ gap: 8 }}>
                  <Button small onClick={() => setSheetProposalsModalOpen(true)}>
                    {t('content.proposals.openReview', { count: pendingProposalsCount })}
                  </Button>
                  {onNavigate ? (
                    <Button small variant="secondary" onClick={() => onNavigate('noi-dung')}>
                      {t('content.proposals.openInContent')}
                    </Button>
                  ) : null}
                </div>
              </div>
            </Alert>
          )
        })()}
        {statusNotice ? (
          <Alert tone="info">
            <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
              <span>{statusNotice}</span>
              <div className="hang">
                {hasActiveFinalReport ? (
                  <Button small onClick={() => openFinalReportModal()}>
                    {t('chat.stepper.cta.viewReport')}
                  </Button>
                ) : null}
                {statusNotice === t('chat.saveIdeaSaved') && onNavigate ? (
                  <Button small variant="secondary" onClick={() => onNavigate('y-tuong')}>
                    {t('chat.openIdeasHub')}
                  </Button>
                ) : null}
                {detail && detail.tasks.length > 0 && onNavigate ? (
                  <>
                    <Button small variant="secondary" onClick={() => onNavigate('cong-viec')}>
                      {t('chat.openTasks')}
                    </Button>
                    <Button
                      small
                      variant="secondary"
                      onClick={() => {
                        navigateTo(
                          selectedConversationId
                            ? `/cong-viec?view=workflow&conversation=${encodeURIComponent(selectedConversationId)}`
                            : '/cong-viec?view=workflow',
                        )
                      }}
                    >
                      {t('chat.openWorkflow')}
                    </Button>
                  </>
                ) : null}
              </div>
            </div>
          </Alert>
        ) : null}

        {detail ? (
          <Card>
            <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10 }}>
              <div style={{ minWidth: 0 }}>
                <div className="hang" style={{ alignItems: 'center', gap: 6 }}>
                  <div style={{ fontWeight: 650 }}>{detail.conversation.title}</div>
                  <button
                    type="button"
                    className="btn-icon"
                    title={t('chat.rename')}
                    aria-label={t('chat.rename')}
                    onClick={() => {
                      setRenamingConversation(detail.conversation)
                      setRenameTitle(detail.conversation.title)
                    }}
                  >
                    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
                      <path d="M17 3a2.828 2.828 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5L17 3z" />
                    </svg>
                  </button>
                  <button
                    type="button"
                    className="btn-icon btn-icon--danger"
                    title={t('chat.delete')}
                    aria-label={t('chat.delete')}
                    onClick={() => {
                      setDeletingConversation(detail.conversation)
                      setDeleteTasksWithConversation(false)
                    }}
                  >
                    <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
                      <polyline points="3 6 5 6 21 6" />
                      <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
                    </svg>
                  </button>
                </div>
                <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                  {t('chat.metaLine', {
                    phase: t(PHASE_LABEL_KEY[detail.conversation.phase]),
                    cost: formatCurrencyUsd(detail.costUsd),
                    runs: detail.usage.runs,
                  })}
                </div>
              </div>
            </div>

            <WorkflowStepper
              conversation={detail.conversation}
              tasks={detail.tasks}
              chatMode={chatMode}
              isExecuting={isActivelyExecuting}
              runningStep={runningStep}
              canManage={canManage}
              hasFinalReport={hasActiveFinalReport}
              onPlan={() => void runWorkflowStep('plan')}
              onRun={() => void runWorkflowStep('run')}
              onReport={() => void runWorkflowStep('report')}
              onViewReport={() => openFinalReportModal()}
              onOpenOffice={onNavigate ? () => onNavigate('van-phong') : undefined}
            />

            {detail.conversation.briefComplete || chatMode === 'brainstorm' ? null : (
              <div style={{ marginTop: 10 }}>
                <Alert tone="warning">
                  <div style={{ marginBottom: 6 }}>
                    <strong>
                      {t('chat.briefProgress', {
                        done: Object.keys(BRIEF_FIELD_KEY).length - detail.conversation.missingFields.length,
                        total: Object.keys(BRIEF_FIELD_KEY).length,
                      })}
                    </strong>{' '}
                    — {t('chat.briefMissingPrefix')}{' '}
                    <strong>
                      {detail.conversation.missingFields
                        .map((field) => getBriefFieldLabel(field, t))
                        .join(', ') || t('chat.briefMissingUnknown')}
                    </strong>
                    {t('chat.briefMissingSuffix')}
                  </div>
                  <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                    {Object.keys(BRIEF_FIELD_KEY).map((field) => {
                      const missing = detail.conversation.missingFields.includes(field)
                      return (
                        <Badge key={field} tone={missing ? 'muted' : 'success'}>
                          {missing ? '○' : '✓'} {getBriefFieldLabel(field, t)}
                        </Badge>
                      )
                    })}
                  </div>
                </Alert>
              </div>
            )}
          </Card>
        ) : null}
      </div>

      {detail && detail.conversation.id === selectedConversationId && detail.tasks.length > 0 ? (
        <Dialog
          open={planModalScope?.companyId === companyId && planModalScope.conversationId === selectedConversationId}
          title={t('chat.planTitle')}
          onClose={() => setPlanModalScope(null)}
          wide
        >
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 12 }}>
            <p className="card__phu" style={{ margin: 0 }}>{t('chat.planSubtitle')}</p>
            {onNavigate ? (
              <div className="hang">
                <Button
                  small
                  variant="secondary"
                  onClick={() => {
                    setPlanModalScope(null)
                    onNavigate('cong-viec')
                  }}
                >
                  {t('chat.openTasks')}
                </Button>
                <Button
                  small
                  variant="secondary"
                  onClick={() => {
                    setPlanModalScope(null)
                    navigateTo(
                      selectedConversationId
                        ? `/cong-viec?view=workflow&conversation=${encodeURIComponent(selectedConversationId)}`
                        : '/cong-viec?view=workflow',
                    )
                  }}
                >
                  {t('chat.openWorkflow')}
                </Button>
              </div>
            ) : null}
          </div>
          <div className="chat__ke-hoach">
            <table className="bang">
              <thead>
                <tr>
                  <th>{t('chat.tableTask')}</th>
                  <th>{t('chat.taskModal.deliverableType')}</th>
                  <th>{t('chat.tableSpecialist')}</th>
                  <th>{t('chat.tableDependsOn')}</th>
                  <th>{t('common.status')}</th>
                  <th>{t('common.actions')}</th>
                </tr>
              </thead>
              <tbody>
                {(() => {
                  const titleById = new Map(detail.tasks.map((task: TaskView) => [task.id, task.title]))
                  return detail.tasks.map((task: TaskView) => {
                    const statusBadge = getTaskStatusBadge(task.status, t)
                    const depLabels = task.dependsOn.map((id) => titleById.get(id) ?? id)
                    const spec = parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole)
                    return (
                      <tr key={task.id}>
                        <td>{task.title}</td>
                        <td>
                          <Badge tone="primary">
                            {DELIVERABLE_ICON[spec.type]} {t(DELIVERABLE_LABEL_KEY[spec.type])}
                          </Badge>
                        </td>
                        <td>{task.assigneeName ?? task.assigneeRole ?? EMPTY_CELL}</td>
                        <td>{depLabels.length > 0 ? depLabels.join(', ') : EMPTY_CELL}</td>
                        <td>
                          <Badge tone={statusBadge.tone}>{statusBadge.label}</Badge>
                        </td>
                        <td>
                          <Button
                            small
                            variant="secondary"
                            onClick={() => {
                              setPlanModalScope(null)
                              setInspectTaskId(task.id)
                            }}
                          >
                            {t('chat.inlineResult.viewFull')}
                          </Button>
                        </td>
                      </tr>
                    )
                  })
                })()}
              </tbody>
            </table>
          </div>
        </Dialog>
      ) : null}

      <Dialog
        open={renamingConversation !== null}
        title={t('chat.renameTitle')}
        onClose={() => setRenamingConversation(null)}
        footer={
          <>
            <Button variant="secondary" small onClick={() => setRenamingConversation(null)} disabled={savingRename}>
              {t('common.cancel')}
            </Button>
            <Button small onClick={() => void saveRename()} loading={savingRename} disabled={!renameTitle.trim()}>
              {t('common.save')}
            </Button>
          </>
        }
      >
        <form
          onSubmit={(e) => {
            e.preventDefault()
            void saveRename()
          }}
          style={{ display: 'flex', flexDirection: 'column', gap: 8 }}
        >
          <label style={{ fontSize: 13, fontWeight: 600 }}>{t('chat.renameLabel')}</label>
          <input
            className="o-nhap"
            value={renameTitle}
            onChange={(e) => setRenameTitle(e.target.value)}
            maxLength={200}
            autoFocus
          />
        </form>
      </Dialog>

      <Dialog
        open={deletingConversation !== null}
        title={t('chat.deleteTitle')}
        onClose={() => {
          if (!deleting) setDeletingConversation(null)
        }}
        footer={
          <>
            <Button variant="secondary" small onClick={() => setDeletingConversation(null)} disabled={deleting}>
              {t('common.cancel')}
            </Button>
            <Button variant="danger" small onClick={() => void confirmDelete()} loading={deleting}>
              {t('common.delete')}
            </Button>
          </>
        }
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
          <p style={{ margin: 0, fontSize: 14, lineHeight: 1.55 }}>
            {t('chat.deleteConfirm', { title: deletingConversation?.title ?? '' })}
          </p>
          <label style={{ display: 'flex', alignItems: 'flex-start', gap: 8, cursor: 'pointer', marginTop: 4 }}>
            <input
              type="checkbox"
              checked={deleteTasksWithConversation}
              onChange={(e) => setDeleteTasksWithConversation(e.target.checked)}
              style={{ marginTop: 3 }}
            />
            <span style={{ fontSize: 13, lineHeight: 1.4 }}>
              <strong style={{ display: 'block' }}>{t('chat.deleteTasksOption')}</strong>
              <span style={{ color: 'var(--mau-chu-mo)' }}>{t('chat.deleteTasksOptionHint')}</span>
            </span>
          </label>
        </div>
      </Dialog>

      <Dialog
        open={savingIdeaOpen}
        title={t('chat.saveIdeaTitle')}
        onClose={() => {
          if (!savingIdeaBusy) {
            setSavingIdeaOpen(false)
            setSavingIdeaError(null)
          }
        }}
        footer={
          <>
            <Button
              variant="secondary"
              small
              onClick={() => {
                setSavingIdeaOpen(false)
                setSavingIdeaError(null)
              }}
              disabled={savingIdeaBusy}
            >
              {t('common.cancel')}
            </Button>
            <Button small onClick={() => void saveIdeaFromChat()} loading={savingIdeaBusy} disabled={!ideaTitle.trim()}>
              {t('common.save')}
            </Button>
          </>
        }
      >
        <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          {savingIdeaError ? <Alert tone="error">{savingIdeaError}</Alert> : null}
          <FormField label={t('ideas.form.titleLabel')}>
            <TextInput value={ideaTitle} onChange={setIdeaTitle} placeholder={t('ideas.form.titlePlaceholder')} autoFocus />
          </FormField>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, minmax(0, 1fr))', gap: 8 }}>
            <FormField label={t('ideas.form.categoryLabel')}>
              <SelectInput
                value={ideaCategory}
                onChange={(v) => setIdeaCategory(v as IdeaCategory)}
                options={IDEA_CATEGORIES.map((c) => ({ value: c, label: t(`ideas.category.${c}`) }))}
              />
            </FormField>
            <FormField label={t('ideas.form.impactLabel')}>
              <SelectInput
                value={ideaImpact}
                onChange={(v) => setIdeaImpact(v as IdeaLevel)}
                options={IDEA_LEVELS.map((lvl) => ({ value: lvl, label: t(`ideas.level.${lvl}`) }))}
              />
            </FormField>
            <FormField label={t('ideas.form.effortLabel')}>
              <SelectInput
                value={ideaEffort}
                onChange={(v) => setIdeaEffort(v as IdeaLevel)}
                options={IDEA_LEVELS.map((lvl) => ({ value: lvl, label: t(`ideas.level.${lvl}`) }))}
              />
            </FormField>
          </div>
          <FormField label={t('ideas.form.summaryLabel')}>
            <TextAreaInput value={ideaSummary} onChange={setIdeaSummary} rows={5} placeholder={t('ideas.form.summaryPlaceholder')} />
          </FormField>
          <FormField label={t('ideas.form.rationaleLabel')}>
            <TextAreaInput value={ideaRationale} onChange={setIdeaRationale} rows={2} placeholder={t('ideas.form.rationalePlaceholder')} />
          </FormField>
        </div>
      </Dialog>

      {/*
        The single direct `.card` child inside `.the--cao-day` receives `flex: 1`
        so `.chat__khung` scrolls cleanly while keeping the composer pinned in view.
      */}
      <div className="card">
        <div className="chat__thanh">
          <Button
            small
            variant="secondary"
            className="chat__nut-menu"
            buttonRef={listButtonRef}
            ariaLabel={t('chat.listConversations')}
            ariaExpanded={listOpen}
            ariaHasPopup
            ariaControls="ds-phien"
            onClick={() => setListOpen((previous) => !previous)}
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" focusable="false">
              <path d="M4 6h16M4 12h16M4 18h16" />
            </svg>
          </Button>
          {detail && detail.conversation.id === selectedConversationId && detail.tasks.length > 0 ? (
            <Button
              small
              variant="secondary"
              onClick={() => setPlanModalScope({ companyId, conversationId: detail.conversation.id })}
              title={t('chat.viewPlanHint')}
            >
              {t('chat.viewPlan', { count: detail.tasks.length })}
            </Button>
          ) : null}
          <Button small onClick={() => void createNewConversation()}>
            {t('chat.newConversation')}
          </Button>
        </div>

        <div className="chat__than">
          {/* Conversation list overlay rendered only while open inside `.chat__than`. */}
          {listOpen ? (
            <div className="ds-phien" id="ds-phien" ref={listPanelRef} role="group" aria-label={t('chat.listConversations')}>
              <div className="ds-phien__dau">
                <div style={{ fontWeight: 650 }}>{t('chat.conversations')}</div>
                <Button small variant="secondary" onClick={() => setListOpen(false)} title={t('chat.closeList')}>
                  {t('common.close')}
                </Button>
              </div>
              <div className="ds-phien__danh-sach">
                {conversations.length === 0 ? (
                  <p style={{ color: 'var(--mau-chu-mo)', fontSize: 14, margin: 0 }}>{t('chat.emptyList')}</p>
                ) : (
                  conversations.map((item) => (
                    <div key={item.id} className="ds-phien__muc">
                      <button
                        type="button"
                        className={item.id === selectedConversationId ? 'app__nav-item app__nav-item--active' : 'app__nav-item'}
                        // Close overlay immediately after selecting a conversation.
                        onClick={() => {
                          setSelectedConversationId(item.id)
                          setListOpen(false)
                        }}
                        style={{ display: 'block', flex: 1, minWidth: 0, textAlign: 'left' }}
                      >
                        <div style={{ fontWeight: 600, fontSize: 14, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}>{item.title}</div>
                        <div style={{ fontSize: 11, opacity: 0.8 }}>
                          {t('chat.listMeta', {
                            phase: t(PHASE_LABEL_KEY[item.phase]),
                            date: formatDateTime(item.updatedAt),
                          })}
                        </div>
                      </button>
                      <button
                        type="button"
                        className="btn-icon"
                        title={t('chat.rename')}
                        aria-label={t('chat.rename')}
                        onClick={(e) => {
                          e.stopPropagation()
                          setListOpen(false)
                          setRenamingConversation(item)
                          setRenameTitle(item.title)
                        }}
                      >
                        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
                          <path d="M17 3a2.828 2.828 0 1 1 4 4L7.5 20.5 2 22l1.5-5.5L17 3z" />
                        </svg>
                      </button>
                      <button
                        type="button"
                        className="btn-icon btn-icon--danger"
                        title={t('chat.delete')}
                        aria-label={t('chat.delete')}
                        onClick={(e) => {
                          e.stopPropagation()
                          setListOpen(false)
                          setDeletingConversation(item)
                          setDeleteTasksWithConversation(false)
                        }}
                      >
                        <svg viewBox="0 0 24 24" width="14" height="14" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
                          <polyline points="3 6 5 6 21 6" />
                          <path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6m3 0V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2" />
                        </svg>
                      </button>
                    </div>
                  ))
                )}
              </div>
            </div>
          ) : null}

          {detail ? (
            <div className="chat" style={{ minWidth: 0 }}>
              <div className="chat__khung" ref={scrollContainerRef} onScroll={handleScroll}>
                {detail.messages.length === 0 && events.length === 0 ? (
                  chatMode === 'brainstorm' ? (
                    <div className="trong chat__brainstorm-empty">
                      <p style={{ margin: 0 }}>{t('chat.brainstormEmpty')}</p>
                      <div className="chat__brainstorm-prompts">
                        {(['chat.brainstormPrompt1', 'chat.brainstormPrompt2', 'chat.brainstormPrompt3'] as const).map((promptKey) => {
                          const text = t(promptKey)
                          return (
                            <button
                              key={promptKey}
                              type="button"
                              className="chat__brainstorm-chip"
                              onClick={() => {
                                setDraft(text)
                                requestAnimationFrame(() => composerRef.current?.focus())
                              }}
                            >
                              💡 {text}
                            </button>
                          )
                        })}
                      </div>
                    </div>
                  ) : (
                    <div className="trong">{t('chat.emptyChat')}</div>
                  )
                ) : null}

                {(() => {
                  let latestPlanMsgId: string | null = null
                  let latestExecSummaryMsgId: string | null = null
                  let firstFinalReportMsgId: string | null = null
                  let hasFinalReport = false
                  for (const msg of detail.messages) {
                    const kind = readMessageMetaKind(msg.meta)
                    if (kind === 'plan') latestPlanMsgId = msg.id
                    if (kind === 'execution-summary') latestExecSummaryMsgId = msg.id
                    if (kind === 'final-report') {
                      if (!firstFinalReportMsgId) firstFinalReportMsgId = msg.id
                      hasFinalReport = true
                    }
                  }
                  const hasCompletedOrIssueTask = detail.tasks.some((task) =>
                    task.status === 'done' ||
                    task.status === 'review' ||
                    task.status === 'blocked' ||
                    task.status === 'failed',
                  )
                  const deliverablesCard = !isActivelyExecuting && detail.tasks.length > 0 ? (
                    <InlineDeliverablesCard
                      companyId={companyId}
                      conversationTitle={detail.conversation.title}
                      tasks={detail.tasks}
                      hasFinalReport={hasFinalReport || hasActiveFinalReport}
                      finalReportMarkdown={activeFinalReportMd}
                      canManage={canManage}
                      runningStep={runningStep}
                      onInspectTask={(taskId) => setInspectTaskId(taskId)}
                      onRunPlan={() => void runWorkflowStep('run')}
                      onGenerateReport={() => void runWorkflowStep('report')}
                      onViewFinalReport={() => openFinalReportModal()}
                      onRequestRevision={() => focusComposerWithPrefix(t('chat.inlineResult.revisionPrompt'))}
                      onNavigate={onNavigate}
                    />
                  ) : null

                  return (
                    <>
                      {detail.messages.map((message: MessageView) => {
                        const clarify = message.clarify
                        const cardState = clarificationStates.get(message.id)
                        const showDeliverablesBefore =
                          !latestExecSummaryMsgId &&
                          message.id === firstFinalReportMsgId &&
                          deliverablesCard !== null
                        const showDeliverablesAfter =
                          message.id === latestExecSummaryMsgId && deliverablesCard !== null
                        return (
                          <Fragment key={message.id}>
                            {showDeliverablesBefore ? deliverablesCard : null}
                            <ChatMessage
                              message={message}
                              conversationTitle={detail.conversation.title}
                              onSaveIdea={canManage ? openSaveIdeaDialog : undefined}
                              onViewFinalReport={(md) => openFinalReportModal(md)}
                            />
                            {clarify ? (
                              <ClarificationCard
                                clarify={clarify}
                                disabled={(cardState?.disabled ?? false) || sending}
                                dismissed={dismissedClarificationIds.has(message.id)}
                                submittedAnswers={cardState?.submittedAnswers}
                                onSubmit={(answers) => void submitClarificationAnswers(message.id, clarify, answers)}
                                onSkip={() => skipClarificationCard(message.id)}
                              />
                            ) : null}
                            {message.id === latestPlanMsgId && detail.tasks.length > 0 ? (
                              <InlinePlanCard
                                tasks={detail.tasks}
                                canManage={canManage}
                                isExecuting={isActivelyExecuting}
                                runningStep={runningStep}
                                onRunPlan={() => void runWorkflowStep('run')}
                                onContinueEdit={() => focusComposerWithPrefix(t('chat.inlinePlan.editPrompt'))}
                                onReplan={() => void runWorkflowStep('plan')}
                                onInspectTask={(taskId) => setInspectTaskId(taskId)}
                              />
                            ) : null}
                            {showDeliverablesAfter ? deliverablesCard : null}
                          </Fragment>
                        )
                      })}

                      {/* Fallback plan card for legacy conversations planned before inline meta cards existed */}
                      {!latestPlanMsgId && detail.tasks.length > 0 && !isActivelyExecuting && !hasCompletedOrIssueTask ? (
                        <InlinePlanCard
                          tasks={detail.tasks}
                          canManage={canManage}
                          isExecuting={isActivelyExecuting}
                          runningStep={runningStep}
                          onRunPlan={() => void runWorkflowStep('run')}
                          onContinueEdit={() => focusComposerWithPrefix(t('chat.inlinePlan.editPrompt'))}
                          onReplan={() => void runWorkflowStep('plan')}
                          onInspectTask={(taskId) => setInspectTaskId(taskId)}
                        />
                      ) : null}

                      {/* Live execution monitor shown whenever the AI team is actively executing */}
                      {isActivelyExecuting && detail.tasks.length > 0 ? (
                        <InlineExecutionCard
                          tasks={detail.tasks}
                          taskActivity={liveTaskActivity}
                          roleActivity={liveRoleActivity}
                          onInspectTask={(taskId) => setInspectTaskId(taskId)}
                          onOpenOffice={onNavigate ? () => onNavigate('van-phong') : undefined}
                        />
                      ) : null}

                      {/* Fallback deliverables hub for legacy completed conversations without execution-summary or final-report */}
                      {!latestExecSummaryMsgId && !firstFinalReportMsgId && hasCompletedOrIssueTask ? deliverablesCard : null}
                    </>
                  )
                })()}

                {events.map((entry) => (
                  <div key={entry.id} className="su-kien">
                    {entry.text}
                  </div>
                ))}

                {/* Sticky jump-to-bottom button shown only when unread updates arrive while scrolled up. */}
                {hasNewMessages ? (
                  <button
                    type="button"
                    className="btn btn--phu btn--nho"
                    style={{ position: 'sticky', bottom: 8, alignSelf: 'center' }}
                    onClick={() => scrollToBottom()}
                  >
                    {t('chat.scrollToLatest')}
                  </button>
                ) : null}
              </div>

              <div className="chat__mode-bar" role="group" aria-label={t('chat.mode.label')}>
                <button
                  type="button"
                  className={chatMode === 'campaign' ? 'chat__mode-pill chat__mode-pill--active' : 'chat__mode-pill'}
                  aria-pressed={chatMode === 'campaign'}
                  title={t('chat.mode.campaignHint')}
                  onClick={() => setChatMode('campaign')}
                >
                  {t('chat.mode.campaign')}
                </button>
                <button
                  type="button"
                  className={chatMode === 'brainstorm' ? 'chat__mode-pill chat__mode-pill--active' : 'chat__mode-pill'}
                  aria-pressed={chatMode === 'brainstorm'}
                  title={t('chat.mode.brainstormHint')}
                  onClick={() => setChatMode('brainstorm')}
                >
                  {t('chat.mode.brainstorm')}
                </button>
                <span className="chat__mode-hint">
                  {chatMode === 'brainstorm' ? t('chat.mode.brainstormHint') : t('chat.mode.campaignHint')}
                </span>
              </div>

              <ChatComposer
                value={draft}
                onChange={setDraft}
                busy={sending}
                onSend={() => void handleSend()}
                inputRef={composerRef}
                attachments={attachments.files}
                attachmentError={attachments.error}
                onFiles={attachments.add}
                onRemove={attachments.remove}
                onRetry={attachments.retry}
              />
            </div>
          ) : (
            <div className="trong" style={{ flex: 1, display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', gap: 12 }}>
              <div>{t('chat.chooseConversation')}</div>
              <Button onClick={() => void createNewConversation()}>
                {t('chat.startFirst')}
              </Button>
            </div>
          )}
        </div>
      </div>
      <TaskResultModal
        companyId={companyId}
        taskId={inspectTaskId}
        onClose={() => setInspectTaskId(null)}
        onTaskUpdated={() => {
          if (selectedConversationId) {
            void loadConversationDetail(selectedConversationId, true).catch(() => undefined)
          }
        }}
        onNavigate={onNavigate}
      />

      <Dialog
        open={finalReportModalOpen && hasActiveFinalReport}
        title={detail ? `${t('chat.finalReport.modalTitle')} — ${detail.conversation.title}` : t('chat.finalReport.modalTitle')}
        onClose={() => setFinalReportModalOpen(false)}
        wide
        footer={
          <div className="task-modal__footer">
            <div className="hang" style={{ flexWrap: 'wrap', gap: 8 }}>
              {activeFinalReportMd && detail ? (
                <>
                  <Button
                    small
                    onClick={() => downloadMarkdownFile(`${detail.conversation.title}-bao-cao`, activeFinalReportMd)}
                  >
                    {t('chat.finalReport.downloadMd')}
                  </Button>
                  <Button
                    small
                    variant="secondary"
                    onClick={() => printMarkdownReport(detail.conversation.title, activeFinalReportMd)}
                  >
                    {t('chat.finalReport.printPdf')}
                  </Button>
                  <Button
                    small
                    variant="secondary"
                    onClick={() => {
                      void copyTextToClipboard(activeFinalReportMd).then((ok) => {
                        if (ok) setReportModalNotice(t('chat.inlineResult.copied'))
                      })
                    }}
                  >
                    {t('chat.finalReport.copyMd')}
                  </Button>
                  {canManage ? (
                    <Button
                      small
                      variant="secondary"
                      loading={savingReportKb}
                      onClick={() => void saveFinalReportToKb()}
                    >
                      {t('chat.finalReport.saveKb')}
                    </Button>
                  ) : null}
                </>
              ) : null}
            </div>
            <Button small variant="secondary" onClick={() => setFinalReportModalOpen(false)}>
              {t('common.close')}
            </Button>
          </div>
        }
      >
        <div className="task-modal">
          {reportModalError ? <Alert tone="error">{reportModalError}</Alert> : null}
          {reportModalNotice ? <Alert tone="success">{reportModalNotice}</Alert> : null}
          {activeFinalReportMd ? (
            <div className="task-modal__result-body">
              <Markdown>{activeFinalReportMd}</Markdown>
            </div>
          ) : null}
        </div>
      </Dialog>

      <Dialog
        open={sheetProposalsModalOpen}
        title={t('content.proposals.title')}
        onClose={() => setSheetProposalsModalOpen(false)}
        wide
        footer={
          <div className="task-modal__footer">
            {onNavigate ? (
              <Button
                small
                variant="secondary"
                onClick={() => {
                  setSheetProposalsModalOpen(false)
                  onNavigate('noi-dung')
                }}
              >
                {t('content.proposals.openInContent')}
              </Button>
            ) : <span />}
            <Button small variant="secondary" onClick={() => setSheetProposalsModalOpen(false)}>
              {t('common.close')}
            </Button>
          </div>
        }
      >
        <SheetProposalsPanel
          companyId={companyId}
          proposals={sheetProposals}
          canManage={canApproveSheets}
          oauthConnected={sheetsOauthConnected}
          compact
          onProposalsChanged={() => {
            if (selectedConversationId) {
              void loadConversationSheetProposals(selectedConversationId)
            }
          }}
        />
      </Dialog>
    </PageContainer>
  )
}

/** Single rendered chat message bubble distinguishing user, system, and Leader turns. */
function ChatMessage({
  message,
  conversationTitle,
  onSaveIdea,
  onViewFinalReport,
}: {
  message: MessageView
  conversationTitle?: string
  onSaveIdea?: (message: MessageView) => void
  onViewFinalReport?: (markdown: string) => void
}): ReactNode {
  const { t, formatDateTime, formatCurrencyUsd } = useI18n()
  const isUser = message.authorKind === 'user'
  const isSystem = message.authorKind === 'system'
  const authorName = isUser
    ? t('chat.authorYou')
    : isSystem
      ? t('chat.authorSystem')
      : (message.authorAgent ?? 'Leader')
  const metaObj = typeof message.meta === 'object' && message.meta !== null
    ? (message.meta as { mode?: unknown; consultedRoles?: unknown; toolCalls?: unknown })
    : null
  const isBrainstorm = metaObj?.mode === 'brainstorm'
  const isFinalReport = readMessageMetaKind(message.meta) === 'final-report'
  const consultedRoles = Array.isArray(metaObj?.consultedRoles)
    ? metaObj.consultedRoles.filter((r): r is string => typeof r === 'string' && r.length > 0)
    : []
  const toolCallsCount = typeof metaObj?.toolCalls === 'number' && metaObj.toolCalls > 0 ? metaObj.toolCalls : 0

  return (
    <div className={isUser ? 'tin tin--nguoi-dung' : isFinalReport ? 'tin tin--final-report' : 'tin'}>
      <div className="tin__avatar" aria-hidden>
        {isUser ? USER_ICON : isSystem ? SYSTEM_ICON : LEADER_ICON}
      </div>
      <div className="tin__than">
        <div className="tin__dau">
          <span style={{ fontWeight: 600 }}>{authorName}</span>
          {isFinalReport ? <Badge tone="success">{t('chat.finalReport.badge')}</Badge> : null}
          {isBrainstorm ? <Badge tone="primary">{t('chat.brainstormBadge')}</Badge> : null}
          <span>{formatDateTime(message.createdAt)}</span>
          {message.costUsd > 0 ? <span>{formatCurrencyUsd(message.costUsd)}</span> : null}
        </div>
        {isUser ? (
          <div style={{ whiteSpace: 'pre-wrap' }}>{message.contentMd}</div>
        ) : (
          <Markdown>{message.contentMd}</Markdown>
        )}
        {isFinalReport ? (
          <div className="wf-card__actions" style={{ marginTop: 12 }}>
            {onViewFinalReport ? (
              <Button small onClick={() => onViewFinalReport(message.contentMd)}>
                {t('chat.finalReport.viewFull')}
              </Button>
            ) : null}
            <Button
              small
              variant="secondary"
              onClick={() => downloadMarkdownFile(`${conversationTitle ?? 'bao-cao'}-bao-cao`, message.contentMd)}
            >
              {t('chat.finalReport.downloadMd')}
            </Button>
            <Button
              small
              variant="secondary"
              onClick={() => printMarkdownReport(conversationTitle ?? t('chat.finalReport.modalTitle'), message.contentMd)}
            >
              {t('chat.finalReport.printPdf')}
            </Button>
          </div>
        ) : null}
        {!isUser && !isSystem && isBrainstorm ? (
          <div className="chat__brainstorm-footer">
            <div className="chat__brainstorm-meta">
              {consultedRoles.length > 0 ? (
                <Badge tone="success">{t('chat.brainstormConsulted', { roles: consultedRoles.join(', ') })}</Badge>
              ) : null}
              {toolCallsCount > 0 ? (
                <Badge tone="muted">{t('chat.brainstormToolCalls', { count: toolCallsCount })}</Badge>
              ) : null}
            </div>
            {onSaveIdea ? (
              <Button small variant="secondary" onClick={() => onSaveIdea(message)}>
                {t('chat.saveAsIdea')}
              </Button>
            ) : null}
          </div>
        ) : null}
        {message.attachments?.length ? (
          <ul className="chat-message-attachments" aria-label={t('chat.attachments')}>
            {message.attachments.map((file) => (
              <li key={file.id}>
                <a href={file.url} target="_blank" rel="noreferrer" className="chat-message-attachment">
                  {file.mimeType.startsWith('image/') ? <img src={file.url} alt={file.filename} loading="lazy" /> : null}
                  <span>{file.filename}</span>
                  <small>{t('chat.openAttachment')}</small>
                </a>
              </li>
            ))}
          </ul>
        ) : null}
      </div>
    </div>
  )
}

type TaskStatusBadgeTone = 'muted' | 'success' | 'warning' | 'error'

/** Explicit translation map for task status strings received from the API. */
const TASK_STATUS_KEY: Readonly<Record<string, MessageKey>> = {
  draft: 'taskStatus.draft',
  assigned: 'taskStatus.assigned',
  in_progress: 'taskStatus.in_progress',
  blocked: 'taskStatus.blocked',
  review: 'taskStatus.review',
  done: 'taskStatus.done',
  failed: 'taskStatus.failed',
  cancelled: 'taskStatus.cancelled',
}

/** Visual badge tone mapped to each known task status. */
const TASK_STATUS_TONE: Readonly<Record<string, TaskStatusBadgeTone>> = {
  done: 'success',
  in_progress: 'warning',
  blocked: 'error',
  failed: 'error',
  review: 'warning',
  assigned: 'muted',
  cancelled: 'muted',
}

/** Return localized label and semantic badge tone for a task status code. */
export function getTaskStatusBadge(status: string, t: Translate): { label: string; tone: TaskStatusBadgeTone } {
  const key = TASK_STATUS_KEY[status]
  return { label: key ? t(key) : status, tone: TASK_STATUS_TONE[status] ?? 'muted' }
}

/**
 * Convert an incoming SSE stream event into a localized human-readable log line.
 * Returns `null` for technical/noise events that should not clutter the chat log.
 */
export function describeStreamEvent(event: StreamEvent, t: Translate): string | null {
  const data = (event.data ?? {}) as Record<string, unknown>
  switch (event.type) {
    case 'leader.thinking':
      return t('chat.event.leaderThinking')
    case 'leader.replied':
      return t('chat.event.leaderReplied')
    case 'plan.created': {
      const tasks = Array.isArray(data['tasks']) ? data['tasks'].length : 0
      return t('chat.event.planCreated', { count: tasks })
    }
    case 'agent.started':
      return t('chat.event.agentStarted', {
        role: String(data['assigneeRole'] ?? 'Agent'),
        title: String(data['title'] ?? ''),
      })
    case 'tool.called': {
      const params = { role: String(data['agentRole'] ?? ''), tool: String(data['tool'] ?? '') }
      return data['ok'] === false ? t('chat.event.toolCalledFailed', params) : t('chat.event.toolCalled', params)
    }
    case 'tool.finished': {
      const params = { role: String(data['agentRole'] ?? ''), tool: String(data['toolName'] ?? '') }
      return data['outcome'] === 'succeeded' ? t('chat.event.toolCalled', params) : t('chat.event.toolCalledFailed', params)
    }
    case 'task.updated': {
      const title = String(data['title'] ?? '')
      const status = getTaskStatusBadge(String(data['status'] ?? ''), t).label
      return data['reason']
        ? t('chat.event.taskUpdatedReason', { title, status, reason: String(data['reason']) })
        : t('chat.event.taskUpdated', { title, status })
    }
    case 'artifact.created':
      return t('chat.event.artifactCreated')
    case 'agent.message':
      return t('chat.event.agentMessage', {
        from: String(data['from'] ?? ''),
        to: String(data['to'] ?? ''),
        kind: String(data['kind'] ?? ''),
      })
    case 'review.completed':
      return data['verdict'] === 'pass' ? t('chat.event.reviewPassed') : t('chat.event.reviewNeedsFix')
    case 'report.created':
      return t('chat.event.reportCreated')
    case 'execution.completed':
      return t('chat.inlineExec.completed')
    case 'execution.failed':
      return t('chat.inlineExec.failed', {
        error: String(data['error'] ?? data['message'] ?? t('chat.errorStep')),
      })
    case 'brief.updated':
      return data['complete'] === true ? t('chat.event.briefComplete') : t('chat.event.briefIncomplete')
    case 'warning':
      return t('chat.event.warning', {
        message: String(data['message'] ?? t('chat.event.systemWarning')),
      })
    default:
      return null
  }
}

/** Extract `meta.kind` discriminator from a persisted Leader message. */
function readMessageMetaKind(meta: unknown): string | null {
  if (typeof meta !== 'object' || meta === null) return null
  const kind = (meta as { kind?: unknown }).kind
  return typeof kind === 'string' && kind.length > 0 ? kind : null
}

/** Return localized label for a missing brief field, keeping unknown codes verbatim. */
function getBriefFieldLabel(field: string, t: Translate): string {
  const key = BRIEF_FIELD_KEY[field]
  return key ? t(key) : field
}

/** Safely extract structured clarification answers from message `meta`. */
function parseClarificationAnswers(meta: unknown): ClarificationAnswer[] | undefined {
  if (typeof meta !== 'object' || meta === null) return undefined
  const answers = (meta as { answers?: unknown }).answers
  if (!Array.isArray(answers) || answers.length === 0) return undefined
  const parsed: ClarificationAnswer[] = []
  for (const item of answers) {
    if (typeof item !== 'object' || item === null) continue
    const record = item as { field?: unknown; optionIds?: unknown; custom?: unknown }
    if (typeof record.field !== 'string' || record.field.length === 0) continue
    const optionIds = Array.isArray(record.optionIds)
      ? record.optionIds.filter((id): id is string => typeof id === 'string')
      : []
    const custom = typeof record.custom === 'string' && record.custom.length > 0 ? record.custom : undefined
    parsed.push(custom === undefined ? { field: record.field, optionIds } : { field: record.field, optionIds, custom })
  }
  return parsed.length > 0 ? parsed : undefined
}

/** Format structured clarification answers into human-readable chat history text. */
function formatClarificationAnswersText(
  clarify: ClarificationRequest,
  answers: readonly ClarificationAnswer[],
  t: Translate,
): string {
  const questionByField = new Map<string, ClarificationRequest['questions'][number]>(
    clarify.questions.map((question): [string, ClarificationRequest['questions'][number]] => [question.field, question]),
  )
  return answers
    .map((answer) => {
      const question = questionByField.get(answer.field)
      const optionLabels = answer.optionIds
        .map((id) => question?.options.find((option) => option.id === id)?.label)
        .filter((value): value is string => value !== undefined)
      const line = [question?.question ?? answer.field, optionLabels.join(', ')]
        .filter((part) => part.length > 0)
        .join(': ')
      return answer.custom ? `${line}\n${t('clarify.customLabel')}: ${answer.custom}` : line
    })
    .join('\n')
}
