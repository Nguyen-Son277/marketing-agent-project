/**
 * Tasks screen — kanban board and human-in-the-loop review workspace.
 *
 * Groups agent-created tasks by lifecycle status so bottlenecks stand out,
 * and opens full task details inline (brief, deliverable, artifacts,
 * inter-agent messages, timeline, and approve/request-changes/cancel controls).
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { Translate } from '@marketing-agent/i18n'
import type { TaskDetailResponse, TaskListResponse, TaskStatus, TaskView } from '@marketing-agent/shared'
import { TASK_STATUSES, TERMINAL_TASK_STATUSES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { Markdown } from '../components/Markdown.tsx'
import { WorkflowRealtime } from '../components/workflow/WorkflowRealtime.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  SelectInput,
  TextAreaInput,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

type TasksViewTab = 'review' | 'kanban' | 'workflow'

/** Parse `#/cong-viec?view=...&task=...&conversation=...` query parameters. */
function parseTasksHash(): {
  view: TasksViewTab
  taskId: string | null
  conversationId: string | null
} {
  const clean = window.location.hash.replace(/^#\/?/, '')
  const [path, query = ''] = clean.split('?')
  if (path !== 'cong-viec') {
    return { view: 'kanban', taskId: null, conversationId: null }
  }
  const params = new URLSearchParams(query)
  const rawView = params.get('view')
  const taskId = params.get('task')
  const conversationId = params.get('conversation')
  const view: TasksViewTab =
    rawView === 'review' || rawView === 'kanban' || rawView === 'workflow' ? rawView : 'kanban'
  return {
    view,
    taskId: taskId && taskId.length > 0 ? taskId : null,
    conversationId: conversationId && conversationId.length > 0 ? conversationId : null,
  }
}

/** Directional arrow glyph indicating message flow between two agents. */
const ARROW_RIGHT = '\u2192'

function getMessageKindBadge(kind: string, t: Translate): { label: string; tone: BadgeTone } {
  if (kind === 'request') return { label: t('tasks.messageKind.request'), tone: 'primary' }
  if (kind === 'reply') return { label: t('tasks.messageKind.reply'), tone: 'success' }
  if (kind === 'blocker') return { label: t('tasks.messageKind.blocker'), tone: 'error' }
  if (kind === 'handoff') return { label: t('tasks.messageKind.handoff'), tone: 'muted' }
  return { label: kind, tone: 'muted' }
}

function getTaskStatusTone(status: TaskStatus): BadgeTone {
  if (status === 'done') return 'success'
  if (status === 'failed' || status === 'blocked') return 'error'
  if (status === 'review') return 'warning'
  if (status === 'in_progress') return 'primary'
  return 'muted'
}

/** Lower priority numbers represent higher urgency (queue sorts ascending). */
function getPriorityBadge(priority: number, t: Translate): { label: string; tone: BadgeTone } {
  if (priority <= 1) return { label: t('tasks.priorityHighest', { priority }), tone: 'error' }
  if (priority === 2) return { label: t('tasks.priorityHigh', { priority }), tone: 'warning' }
  if (priority === 3) return { label: t('tasks.priorityMedium', { priority }), tone: 'muted' }
  return { label: t('tasks.priorityLow', { priority }), tone: 'muted' }
}

function ScreenErrorAlert({ error }: { error: ApiError }): ReactNode {
  const { t } = useI18n()
  return (
    <Alert tone="error">
      {error.message}
      {error.needsConfiguration ? ` ${t('dashboard.finishSetup')}` : null}
    </Alert>
  )
}

/** Safely serialize arbitrary event payloads without throwing on circular data. */
function formatPayloadJson(value: unknown): string {
  if (value === null || value === undefined) return ''
  if (typeof value === 'string') return value
  try {
    return JSON.stringify(value, null, 2)
  } catch {
    return String(value)
  }
}

/** Kanban task board with inline inspection and human review controls. */
export function TasksScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate?: (route: RouteId) => void
}): ReactNode {
  const { t, translateError, formatNumber, formatDateTime } = useI18n()
  const { company } = useSession()
  const canWork = company?.role !== 'viewer'
  const detailRef = useRef<HTMLDivElement>(null)
  const [data, setData] = useState<TaskListResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const initialHash = useMemo(() => parseTasksHash(), [])
  const [activeView, setActiveView] = useState<TasksViewTab>(initialHash.view)
  const [queryConversationId, setQueryConversationId] = useState<string | null>(initialHash.conversationId)
  const [searchQuery, setSearchQuery] = useState('')
  const [agentFilter, setAgentFilter] = useState('')
  const [statusFilter, setStatusFilter] = useState('')
  const [showEmptyColumns, setShowEmptyColumns] = useState(false)
  const [liveConnected, setLiveConnected] = useState(false)

  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(initialHash.taskId)
  const [detailReloadTick, setDetailReloadTick] = useState(0)
  const [taskDetail, setTaskDetail] = useState<TaskDetailResponse | null>(null)
  const [loadingDetail, setLoadingDetail] = useState(false)
  const [detailError, setDetailError] = useState<ApiError | null>(null)

  const [reviewNote, setReviewNote] = useState('')
  const [reviewing, setReviewing] = useState(false)
  const [runningTask, setRunningTask] = useState(false)
  const [blockedAnswer, setBlockedAnswer] = useState('')
  const [resumeDownstream, setResumeDownstream] = useState(true)
  const [responding, setResponding] = useState(false)
  const [reviewNotice, setReviewNotice] = useState<string | null>(null)
  const [reviewError, setReviewError] = useState<string | null>(null)

  useEffect(() => {
    const onHashChange = () => {
      const parsed = parseTasksHash()
      if (window.location.hash.replace(/^#\/?/, '').split('?')[0] !== 'cong-viec') return
      setActiveView(parsed.view)
      setQueryConversationId(parsed.conversationId)
      if (parsed.taskId) setSelectedTaskId(parsed.taskId)
    }
    window.addEventListener('hashchange', onHashChange)
    return () => window.removeEventListener('hashchange', onHashChange)
  }, [])

  const selectView = useCallback((view: TasksViewTab) => {
    setActiveView(view)
    const nextHash = view === 'kanban' ? '#/cong-viec' : `#/cong-viec?view=${view}`
    if (window.location.hash !== nextHash) {
      history.replaceState(null, '', nextHash)
    }
  }, [])

  useEffect(() => {
    if (activeView === 'workflow' || typeof EventSource === 'undefined') {
      setLiveConnected(false)
      return
    }
    let disposed = false
    let debounceTimer: ReturnType<typeof setTimeout> | undefined
    const source = new EventSource(`/api/companies/${encodeURIComponent(companyId)}/office/stream`, {
      withCredentials: true,
    })
    source.onopen = () => {
      if (!disposed) setLiveConnected(true)
    }
    source.onmessage = (event) => {
      if (disposed) return
      try {
        const parsed = JSON.parse(event.data) as { type?: string; companyId?: string }
        if (parsed.companyId && parsed.companyId !== companyId) return
        if (
          parsed.type === 'task.updated' ||
          parsed.type === 'agent.message' ||
          parsed.type === 'plan.created' ||
          parsed.type === 'review.completed'
        ) {
          if (debounceTimer !== undefined) clearTimeout(debounceTimer)
          debounceTimer = setTimeout(() => {
            if (!disposed) {
              setReloadTick((tick) => tick + 1)
              setDetailReloadTick((tick) => tick + 1)
            }
          }, 400)
        }
      } catch {
        // Ignore heartbeat frames.
      }
    }
    source.onerror = () => {
      if (!disposed) setLiveConnected(false)
    }
    return () => {
      disposed = true
      setLiveConnected(false)
      if (debounceTimer !== undefined) clearTimeout(debounceTimer)
      source.close()
    }
  }, [companyId, activeView])

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    api
      .tasks(companyId)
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

  useEffect(() => {
    setReviewNotice(null)
    setReviewError(null)
    setReviewNote('')
    setBlockedAnswer('')
    setResumeDownstream(true)
  }, [selectedTaskId])

  useEffect(() => {
    if (!selectedTaskId) {
      setTaskDetail(null)
      return
    }
    let cancelled = false
    setLoadingDetail(taskDetail === null || taskDetail.task.id !== selectedTaskId)
    setDetailError(null)
    api
      .task(selectedTaskId)
      .then((result) => {
        if (!cancelled) setTaskDetail(result)
      })
      .catch((cause: unknown) => {
        if (cancelled) return
        setDetailError(cause instanceof ApiError ? cause : new ApiError(0, 'network', t('common.cannotConnectServer')))
      })
      .finally(() => {
        if (!cancelled) setLoadingDetail(false)
      })
    return () => {
      cancelled = true
    }
  }, [selectedTaskId, detailReloadTick, t])

  useEffect(() => {
    if (!selectedTaskId) return
    requestAnimationFrame(() => detailRef.current?.scrollIntoView({ behavior: 'smooth', block: 'nearest' }))
  }, [selectedTaskId])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const taskTitleById = useMemo(() => {
    const map = new Map<string, string>()
    for (const task of data?.tasks ?? []) map.set(task.id, task.title)
    return map
  }, [data])

  const agentNameByRole = useMemo(() => {
    const map = new Map<string, string>()
    for (const task of data?.tasks ?? []) {
      if (task.assigneeRole && task.assigneeName) {
        map.set(task.assigneeRole, task.assigneeName)
      }
    }
    return map
  }, [data])

  const formatMessageParty = useCallback(
    (party: string): string => {
      if (party === 'user') return t('tasks.senderUser')
      const display = agentNameByRole.get(party)
      return display ? `${display} (${party})` : party
    },
    [agentNameByRole, t],
  )

  const agentOptions = useMemo(() => {
    const seen = new Map<string, string>()
    for (const task of data?.tasks ?? []) {
      const key = task.assigneeRole ?? task.assigneeName ?? ''
      if (key && !seen.has(key)) {
        seen.set(key, task.assigneeName ?? task.assigneeRole ?? key)
      }
    }
    return [...seen.entries()].map(([value, label]) => ({ value, label }))
  }, [data])

  const attentionTasks = useMemo(() => {
    return (data?.tasks ?? [])
      .filter((task) => task.status === 'review' || task.status === 'blocked' || task.status === 'failed')
      .sort((a, b) => a.priority - b.priority)
  }, [data])

  const filteredTasks = useMemo(() => {
    const needle = searchQuery.trim().toLocaleLowerCase()
    return (data?.tasks ?? []).filter((task) => {
      if (statusFilter && task.status !== statusFilter) return false
      if (agentFilter) {
        const key = task.assigneeRole ?? task.assigneeName ?? ''
        if (key !== agentFilter) return false
      }
      if (needle.length > 0) {
        const hay = `${task.title} ${task.briefMd} ${task.assigneeName ?? ''}`.toLocaleLowerCase()
        if (!hay.includes(needle)) return false
      }
      return true
    })
  }, [data, searchQuery, agentFilter, statusFilter])

  const tasksByStatus = useMemo(() => {
    const map = new Map<TaskStatus, TaskView[]>()
    for (const status of TASK_STATUSES) map.set(status, [])
    for (const task of filteredTasks) {
      const bucket = map.get(task.status)
      if (bucket) bucket.push(task)
    }
    return map
  }, [filteredTasks])

  async function handleRespondTask(taskId: string): Promise<void> {
    const trimmed = blockedAnswer.trim()
    if (trimmed.length === 0) {
      setReviewError(t('tasks.answerRequired'))
      return
    }
    setResponding(true)
    setReviewError(null)
    setReviewNotice(null)
    try {
      const result = await api.respondTask(taskId, {
        answer: trimmed,
        resumeDownstream,
      })
      setBlockedAnswer('')
      setReviewNotice(
        result.downstreamCount > 0
          ? t('tasks.answerQueuedWithDownstream', {
              title: result.task.title,
              count: result.downstreamCount,
            })
          : t('tasks.answerQueued', { title: result.task.title }),
      )
      setReloadTick((tick) => tick + 1)
      const refreshed = await api.task(taskId)
      setTaskDetail(refreshed)
    } catch (cause) {
      setReviewError(translateError(cause))
    } finally {
      setResponding(false)
    }
  }

  async function handleRunTask(taskId: string): Promise<void> {
    setRunningTask(true)
    setReviewError(null)
    setReviewNotice(null)
    try {
      const result = await api.runTask(taskId)
      setReviewNotice(t('tasks.runQueued', { title: result.task.title }))
      setReloadTick((tick) => tick + 1)
      const refreshed = await api.task(taskId)
      setTaskDetail(refreshed)
    } catch (cause) {
      setReviewError(translateError(cause))
    } finally {
      setRunningTask(false)
    }
  }

  async function handleReview(
    decision: 'approve' | 'request_changes' | 'cancel',
    autoRerun = false,
  ): Promise<void> {
    if (!selectedTaskId) return
    setReviewing(true)
    setReviewError(null)
    setReviewNotice(null)
    try {
      const result = await api.reviewTask(selectedTaskId, {
        decision,
        ...(reviewNote.trim().length > 0 ? { note: reviewNote.trim() } : {}),
      })
      setReviewNote('')
      if (decision === 'request_changes' && autoRerun) {
        const queued = await api.runTask(selectedTaskId)
        setReviewNotice(t('tasks.runQueued', { title: queued.task.title }))
      } else {
        const message =
          decision === 'approve'
            ? t('tasks.decisionApproved', { title: result.task.title })
            : decision === 'request_changes'
              ? t('tasks.decisionChangesRequested', { title: result.task.title })
              : t('tasks.decisionCancelled', { title: result.task.title })
        setReviewNotice(message)
      }
      setReloadTick((tick) => tick + 1)
      // Refresh detail so the newly recorded review/dispatch event appears right away.
      const refreshed = await api.task(selectedTaskId)
      setTaskDetail(refreshed)
    } catch (cause) {
      setReviewError(translateError(cause))
    } finally {
      setReviewing(false)
    }
  }

  const selectedTask = taskDetail?.task ?? null
  const canReview = canWork && selectedTask !== null && !TERMINAL_TASK_STATUSES.includes(selectedTask.status)
  const canRerun =
    canWork &&
    selectedTask !== null &&
    (selectedTask.status === 'assigned' ||
      selectedTask.status === 'blocked' ||
      selectedTask.status === 'failed' ||
      selectedTask.status === 'draft')

  return (
    <PageContainer wide>
      <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'flex-start', marginBottom: 8 }}>
        <PageHeader description={t('tasks.subtitle')}>{t('nav.tasks')}</PageHeader>
        <div className="hang" style={{ alignItems: 'center', gap: 8 }}>
          {liveConnected && activeView !== 'workflow' ? (
            <Badge tone="success">{t('tasks.liveConnected')}</Badge>
          ) : null}
          {activeView !== 'workflow' ? (
            <Button variant="secondary" small onClick={reload} loading={loading && data !== null}>
              {t('common.refresh')}
            </Button>
          ) : null}
        </div>
      </div>

      <div className="workflow__tabs" role="tablist" aria-label={t('nav.tasks')} style={{ marginBottom: 16 }}>
        <button
          type="button"
          role="tab"
          aria-selected={activeView === 'review'}
          onClick={() => selectView('review')}
        >
          {t('tasks.tab.review')}{' '}
          {attentionTasks.length > 0 ? <Badge tone="warning">{formatNumber(attentionTasks.length)}</Badge> : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeView === 'kanban'}
          onClick={() => selectView('kanban')}
        >
          {t('tasks.tab.kanban')}{' '}
          {data ? <Badge tone="muted">{formatNumber(data.tasks.length)}</Badge> : null}
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={activeView === 'workflow'}
          onClick={() => selectView('workflow')}
        >
          {t('tasks.tab.workflow')}
        </button>
      </div>

      {activeView === 'workflow' ? (
        <WorkflowRealtime key={companyId} companyId={companyId} initialConversationId={queryConversationId} />
      ) : (
      <>
      {error ? (
        <div style={{ marginBottom: 16 }}>
          <ScreenErrorAlert error={error} />
          <div style={{ marginTop: 12 }}>
            <Button variant="secondary" onClick={reload}>
              {t('common.retry')}
            </Button>
          </div>
        </div>
      ) : null}

      {loading && !data ? <LoadingSpinner label={t('tasks.loadingList')} /> : null}

      {data && data.tasks.length === 0 ? (
        <EmptyState>
          <div className="cot" style={{ alignItems: 'center', gap: 10 }}>
            <div>{t('tasks.empty')}</div>
            {onNavigate ? (
              <Button small onClick={() => onNavigate('trao-doi')}>
                {t('tasks.openChat')}
              </Button>
            ) : null}
          </div>
        </EmptyState>
      ) : null}

      {activeView === 'review' && data && data.tasks.length > 0 ? (
        attentionTasks.length === 0 ? (
          <EmptyState>{t('tasks.reviewEmpty')}</EmptyState>
        ) : (
          <div className="luoi luoi--3" style={{ marginBottom: 16 }}>
            {attentionTasks.map((task) => {
              const priority = getPriorityBadge(task.priority, t)
              return (
                <button
                  key={task.id}
                  type="button"
                  className="kanban__the"
                  style={{ display: 'block', width: '100%', textAlign: 'left' }}
                  onClick={() => setSelectedTaskId(task.id)}
                >
                  <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
                    <Badge tone={getTaskStatusTone(task.status)}>{t(`taskStatus.${task.status}`)}</Badge>
                    <Badge tone={priority.tone}>{priority.label}</Badge>
                  </div>
                  <div className="kanban__the-td">{task.title}</div>
                  <div className="hang" style={{ gap: 6, marginTop: 8 }}>
                    <Badge tone="muted">{task.assigneeName ?? t('tasks.unassigned')}</Badge>
                    {task.revisionCount > 0 ? (
                      <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                        {t('tasks.revisionCount', { count: task.revisionCount })}
                      </span>
                    ) : null}
                  </div>
                </button>
              )
            })}
          </div>
        )
      ) : null}

      {activeView === 'kanban' && data && data.tasks.length > 0 ? (
        <>
          <div className="hang" style={{ gap: 8, marginBottom: 12, flexWrap: 'wrap', alignItems: 'center' }}>
            <div style={{ flex: '1 1 220px', minWidth: 180 }}>
              <TextInput
                value={searchQuery}
                onChange={setSearchQuery}
                placeholder={t('tasks.searchPlaceholder')}
              />
            </div>
            <div style={{ minWidth: 170 }}>
              <SelectInput
                value={agentFilter}
                onChange={setAgentFilter}
                ariaLabel={t('tasks.filterAllAgents')}
                options={[
                  { value: '', label: t('tasks.filterAllAgents') },
                  ...agentOptions,
                ]}
              />
            </div>
            <div style={{ minWidth: 170 }}>
              <SelectInput
                value={statusFilter}
                onChange={setStatusFilter}
                ariaLabel={t('tasks.filterAllStatuses')}
                options={[
                  { value: '', label: t('tasks.filterAllStatuses') },
                  ...TASK_STATUSES.map((status) => ({ value: status, label: t(`taskStatus.${status}`) })),
                ]}
              />
            </div>
            <label className="hang" style={{ gap: 6, fontSize: 13 }}>
              <input
                type="checkbox"
                checked={showEmptyColumns}
                onChange={(event) => setShowEmptyColumns(event.target.checked)}
              />
              {t('tasks.showEmptyColumns')}
            </label>
          </div>

          {filteredTasks.length === 0 ? (
            <EmptyState>{t('tasks.noMatches')}</EmptyState>
          ) : (
            <div className="kanban" style={{ marginBottom: 16 }}>
              {TASK_STATUSES.filter((status) => {
                if (statusFilter && status !== statusFilter) return false
                return showEmptyColumns || (tasksByStatus.get(status)?.length ?? 0) > 0
              }).map((status) => {
                const cards = tasksByStatus.get(status) ?? []
                return (
                  <div key={status} className="kanban__cot">
                    <div className="kanban__dau">
                      <span>{t(`taskStatus.${status}`)}</span>
                      <span className="so">{formatNumber(cards.length)}</span>
                    </div>
                    {cards.map((task) => {
                      const priority = getPriorityBadge(task.priority, t)
                      return (
                        <button
                          key={task.id}
                          type="button"
                          className="kanban__the"
                          style={{ display: 'block', width: '100%', textAlign: 'left' }}
                          onClick={() => setSelectedTaskId(task.id)}
                        >
                          <div className="kanban__the-td">{task.title}</div>
                          <div className="hang" style={{ gap: 6, marginTop: 6 }}>
                            <Badge tone="muted">{task.assigneeName ?? t('tasks.unassigned')}</Badge>
                            <Badge tone={priority.tone}>{priority.label}</Badge>
                          </div>
                          {task.revisionCount > 0 ? (
                            <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 6 }}>
                              {t('tasks.revisionCount', { count: task.revisionCount })}
                            </div>
                          ) : null}
                        </button>
                      )
                    })}
                  </div>
                )
              })}
            </div>
          )}
        </>
      ) : null}

      {selectedTaskId ? (
        <div ref={detailRef}>
        <Card
          title={selectedTask ? t('tasks.detailTitle', { title: selectedTask.title }) : t('tasks.detailTitlePlain')}
          action={
            <div className="hang">
              {canRerun && selectedTask ? (
                <Button small onClick={() => void handleRunTask(selectedTask.id)} loading={runningTask} disabled={reviewing}>
                  {t('tasks.runTask')}
                </Button>
              ) : null}
              <Button variant="secondary" small onClick={() => setSelectedTaskId(null)}>
                {t('common.close')}
              </Button>
            </div>
          }
        >
          {loadingDetail ? <LoadingSpinner label={t('tasks.loadingDetail')} /> : null}

          {detailError ? <ScreenErrorAlert error={detailError} /> : null}

          {taskDetail && selectedTask ? (
            <div className="cot" style={{ gap: 16 }}>
              <div className="hang">
                <Badge tone={getTaskStatusTone(selectedTask.status)}>{t(`taskStatus.${selectedTask.status}`)}</Badge>
                <Badge tone={getPriorityBadge(selectedTask.priority, t).tone}>{getPriorityBadge(selectedTask.priority, t).label}</Badge>
                <Badge tone="muted">{selectedTask.assigneeName ?? t('tasks.unassigned')}</Badge>
                <span style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                  {t('tasks.metaCreatedUpdated', {
                    created: formatDateTime(selectedTask.createdAt),
                    updated: formatDateTime(selectedTask.updatedAt),
                  })}
                  {selectedTask.deadline ? t('tasks.metaDeadlineSuffix', { deadline: formatDateTime(selectedTask.deadline) }) : ''}
                </span>
              </div>

              {canWork && selectedTask.status === 'blocked' ? (
                <div
                  className="card"
                  style={{
                    boxShadow: 'none',
                    border: '1px solid var(--mau-canh-bao, #d97706)',
                    background: 'var(--mau-nen)',
                  }}
                >
                  <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
                    <h3 className="card__tieu-de" style={{ margin: 0 }}>{t('tasks.blockedPromptTitle')}</h3>
                    <Badge tone="error">{t('taskStatus.blocked')}</Badge>
                  </div>
                  <p style={{ marginTop: 0, color: 'var(--mau-chu-mo)', fontSize: 13 }}>
                    {t('tasks.blockedPromptHint')}
                  </p>
                  {selectedTask.resultMd && selectedTask.resultMd.trim().length > 0 ? (
                    <div
                      style={{
                        padding: '10px 12px',
                        borderRadius: 8,
                        background: 'var(--mau-be-mat, #fff)',
                        border: '1px solid var(--mau-vien)',
                        marginBottom: 12,
                      }}
                    >
                      <Markdown>{selectedTask.resultMd}</Markdown>
                    </div>
                  ) : null}
                  {reviewNotice ? (
                    <div style={{ marginBottom: 10 }}>
                      <Alert tone="success">{reviewNotice}</Alert>
                    </div>
                  ) : null}
                  {reviewError ? (
                    <div style={{ marginBottom: 10 }}>
                      <Alert tone="error">{reviewError}</Alert>
                    </div>
                  ) : null}
                  <TextAreaInput
                    value={blockedAnswer}
                    onChange={setBlockedAnswer}
                    rows={3}
                    placeholder={t('tasks.blockedAnswerPlaceholder')}
                  />
                  <label className="hang" style={{ gap: 8, marginTop: 10, fontSize: 13 }}>
                    <input
                      type="checkbox"
                      checked={resumeDownstream}
                      onChange={(event) => setResumeDownstream(event.target.checked)}
                    />
                    {t('tasks.resumeDownstreamLabel')}
                  </label>
                  <div className="hang" style={{ marginTop: 10 }}>
                    <Button
                      onClick={() => void handleRespondTask(selectedTask.id)}
                      loading={responding}
                      disabled={reviewing || runningTask}
                    >
                      {t('tasks.sendAnswerAndResume')}
                    </Button>
                  </div>
                </div>
              ) : null}

              <div className="luoi luoi--2">
                <div>
                  <h3 className="card__tieu-de">Brief</h3>
                  {selectedTask.briefMd.trim().length > 0 ? (
                    <Markdown>{selectedTask.briefMd}</Markdown>
                  ) : (
                    <EmptyState>{t('tasks.noBrief')}</EmptyState>
                  )}
                  {selectedTask.deliverableSpec ? (
                    <p style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                      {t('tasks.deliverable', { spec: selectedTask.deliverableSpec })}
                    </p>
                  ) : null}
                </div>
                <div>
                  <h3 className="card__tieu-de">{t('tasks.result')}</h3>
                  {selectedTask.resultMd && selectedTask.resultMd.trim().length > 0 ? (
                    <Markdown>{selectedTask.resultMd}</Markdown>
                  ) : (
                    <EmptyState>{t('tasks.noResult')}</EmptyState>
                  )}
                </div>
              </div>

              {canWork && selectedTask.status === 'blocked' ? (
                <div
                  className="card"
                  style={{
                    boxShadow: 'none',
                    border: '1px solid var(--mau-canh-bao, #d97706)',
                    background: 'var(--mau-nen)',
                  }}
                >
                  <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
                    <h3 className="card__tieu-de" style={{ margin: 0 }}>{t('tasks.blockedPromptTitle')}</h3>
                    <Badge tone="error">{t('taskStatus.blocked')}</Badge>
                  </div>
                  <p style={{ marginTop: 0, color: 'var(--mau-chu-mo)', fontSize: 13 }}>
                    {t('tasks.blockedPromptHint')}
                  </p>
                  {selectedTask.resultMd && selectedTask.resultMd.trim().length > 0 ? (
                    <div
                      style={{
                        padding: '10px 12px',
                        borderRadius: 8,
                        background: 'var(--mau-be-mat, #fff)',
                        border: '1px solid var(--mau-vien)',
                        marginBottom: 12,
                      }}
                    >
                      <Markdown>{selectedTask.resultMd}</Markdown>
                    </div>
                  ) : null}
                  {reviewNotice ? (
                    <div style={{ marginBottom: 10 }}>
                      <Alert tone="success">{reviewNotice}</Alert>
                    </div>
                  ) : null}
                  {reviewError ? (
                    <div style={{ marginBottom: 10 }}>
                      <Alert tone="error">{reviewError}</Alert>
                    </div>
                  ) : null}
                  <TextAreaInput
                    value={blockedAnswer}
                    onChange={setBlockedAnswer}
                    rows={3}
                    placeholder={t('tasks.blockedAnswerPlaceholder')}
                  />
                  <label className="hang" style={{ gap: 8, marginTop: 10, fontSize: 13 }}>
                    <input
                      type="checkbox"
                      checked={resumeDownstream}
                      onChange={(event) => setResumeDownstream(event.target.checked)}
                    />
                    {t('tasks.resumeDownstreamLabel')}
                  </label>
                  <div className="hang" style={{ marginTop: 10 }}>
                    <Button
                      onClick={() => void handleRespondTask(selectedTask.id)}
                      loading={responding}
                      disabled={reviewing || runningTask}
                    >
                      {t('tasks.sendAnswerAndResume')}
                    </Button>
                  </div>
                </div>
              ) : null}

              <div className="luoi luoi--2">
                <div>
                  <h3 className="card__tieu-de">{t('tasks.dependsOn')}</h3>
                  {selectedTask.dependsOn.length === 0 ? (
                    <p style={{ color: 'var(--mau-chu-mo)' }}>{t('tasks.noDependencies')}</p>
                  ) : (
                    <ul>
                      {selectedTask.dependsOn.map((id) => (
                        <li key={id}>
                          <button
                            type="button"
                            onClick={() => setSelectedTaskId(id)}
                            style={{ border: 0, background: 'none', padding: 0, color: 'var(--mau-chinh)', cursor: 'pointer', font: 'inherit', textAlign: 'left', textDecoration: 'underline' }}
                          >
                            {taskTitleById.get(id) ?? id}
                          </button>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
                <div>
                  <h3 className="card__tieu-de">{t('tasks.blocks')}</h3>
                  {selectedTask.blocks.length === 0 ? (
                    <p style={{ color: 'var(--mau-chu-mo)' }}>{t('tasks.noBlocks')}</p>
                  ) : (
                    <ul>
                      {selectedTask.blocks.map((id) => (
                        <li key={id}>
                          <button
                            type="button"
                            onClick={() => setSelectedTaskId(id)}
                            style={{ border: 0, background: 'none', padding: 0, color: 'var(--mau-chinh)', cursor: 'pointer', font: 'inherit', textAlign: 'left', textDecoration: 'underline' }}
                          >
                            {taskTitleById.get(id) ?? id}
                          </button>
                        </li>
                      ))}
                    </ul>
                  )}
                </div>
              </div>

              <div>
                <h3 className="card__tieu-de">{t('tasks.artifacts', { count: taskDetail.artifacts.length })}</h3>
                {taskDetail.artifacts.length === 0 ? (
                  <EmptyState>{t('tasks.noArtifacts')}</EmptyState>
                ) : (
                  <div className="cot">
                    {taskDetail.artifacts.map((artifact) => (
                      <div key={artifact.id}>
                        <div className="hang">
                          <strong>{artifact.name}</strong>
                          <Badge tone="muted">{artifact.kind}</Badge>
                          <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{formatDateTime(artifact.createdAt)}</span>
                        </div>
                        {artifact.content ? (
                          artifact.kind === 'markdown' ? (
                            <Markdown>{artifact.content}</Markdown>
                          ) : (
                            <pre style={{ maxHeight: 260, overflow: 'auto' }}>{artifact.content}</pre>
                          )
                        ) : (
                          <div style={{ fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                            {artifact.path ? t('tasks.filePath', { path: artifact.path }) : t('tasks.noAttachment')}
                          </div>
                        )}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div>
                <h3 className="card__tieu-de">{t('tasks.agentMessages', { count: taskDetail.messages.length })}</h3>
                {taskDetail.messages.length === 0 ? (
                  <EmptyState>{t('tasks.noAgentMessages')}</EmptyState>
                ) : (
                  <div className="cot">
                    {taskDetail.messages.map((message) => {
                      const kindBadge = getMessageKindBadge(message.kind, t)
                      return (
                        <div key={message.id} className="card" style={{ boxShadow: 'none' }}>
                          <div className="hang" style={{ justifyContent: 'space-between', marginBottom: 6 }}>
                            <span>
                              <strong>{formatMessageParty(message.fromAgent)}</strong> {ARROW_RIGHT}{' '}
                              <strong>{formatMessageParty(message.toAgent)}</strong>{' '}
                              <Badge tone={kindBadge.tone}>{kindBadge.label}</Badge>
                            </span>
                            <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                              {formatDateTime(message.createdAt)}
                            </span>
                          </div>
                          <Markdown>{message.contentMd}</Markdown>
                        </div>
                      )
                    })}
                  </div>
                )}
              </div>

              <div>
                <h3 className="card__tieu-de">{t('tasks.timeline')}</h3>
                {taskDetail.events.length === 0 ? (
                  <EmptyState>{t('tasks.noEvents')}</EmptyState>
                ) : (
                  <div className="cot">
                    {taskDetail.events.map((event) => (
                      <div key={event.id} className="hang" style={{ alignItems: 'flex-start' }}>
                        <span style={{ flex: '0 0 118px', fontSize: 13, color: 'var(--mau-chu-mo)' }} className="so">
                          {formatDateTime(event.createdAt)}
                        </span>
                        <Badge tone="muted">{event.kind}</Badge>
                        <span style={{ flex: 1, minWidth: 200, fontSize: 13, fontFamily: 'var(--font-mono)' }}>
                          {formatPayloadJson(event.payload)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              <div className="card" style={{ boxShadow: 'none', background: 'var(--mau-nen)' }}>
                <h3 className="card__tieu-de">{t('tasks.approval')}</h3>
                {reviewNotice ? (
                  <div style={{ marginBottom: 10 }}>
                    <Alert tone="success">{reviewNotice}</Alert>
                  </div>
                ) : null}
                {reviewError ? (
                  <div style={{ marginBottom: 10 }}>
                    <Alert tone="error">{reviewError}</Alert>
                  </div>
                ) : null}
                {canReview ? (
                  <>
                    <p style={{ marginTop: 0, color: 'var(--mau-chu-mo)', fontSize: 13 }}>{t('tasks.noteHint')}</p>
                    <TextAreaInput value={reviewNote} onChange={setReviewNote} rows={3} placeholder={t('tasks.notePlaceholder')} />
                    <div className="hang" style={{ marginTop: 10 }}>
                      <Button onClick={() => void handleReview('approve')} loading={reviewing} disabled={runningTask}>
                        {t('tasks.approve')}
                      </Button>
                      <Button variant="secondary" onClick={() => void handleReview('request_changes', true)} loading={reviewing} disabled={runningTask}>
                        {t('tasks.requestChangesAndRerun')}
                      </Button>
                      <Button variant="secondary" onClick={() => void handleReview('request_changes', false)} loading={reviewing} disabled={runningTask}>
                        {t('tasks.requestChanges')}
                      </Button>
                      <Button variant="danger" onClick={() => void handleReview('cancel')} loading={reviewing} disabled={runningTask}>
                        {t('tasks.cancelTask')}
                      </Button>
                    </div>
                  </>
                ) : (
                  <div className="cot" style={{ gap: 10 }}>
                    <Alert tone="info">
                      {t('tasks.terminalNotice', { status: t(`taskStatus.${selectedTask.status}`) })}
                    </Alert>
                    {canRerun ? (
                      <div>
                        <Button small onClick={() => void handleRunTask(selectedTask.id)} loading={runningTask}>
                          {t('tasks.runTask')}
                        </Button>
                      </div>
                    ) : null}
                  </div>
                )}
              </div>
            </div>
          ) : null}
        </Card>
        </div>
      ) : null}
      </>
      )}
    </PageContainer>
  )
}
