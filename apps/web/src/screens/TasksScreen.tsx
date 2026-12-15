/**
 * Tasks screen — kanban board and human-in-the-loop review workspace.
 *
 * Groups agent-created tasks by lifecycle status so bottlenecks stand out,
 * and opens full task details inline (brief, deliverable, artifacts,
 * inter-agent messages, timeline, and approve/request-changes/cancel controls).
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import type { Translate } from '@marketing-agent/i18n'
import type { TaskDetailResponse, TaskListResponse, TaskStatus, TaskView } from '@marketing-agent/shared'
import { TASK_STATUSES, TERMINAL_TASK_STATUSES } from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { Markdown } from '../components/Markdown.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  TextAreaInput,
  type BadgeTone,
} from '../components/ui.tsx'

/** Directional arrow glyph indicating message flow between two agents. */
const ARROW_RIGHT = '\u2192'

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
export function TasksScreen({ companyId }: { companyId: string }): ReactNode {
  const { t, formatNumber, formatDateTime } = useI18n()
  const [data, setData] = useState<TaskListResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<ApiError | null>(null)
  const [reloadTick, setReloadTick] = useState(0)

  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null)
  const [taskDetail, setTaskDetail] = useState<TaskDetailResponse | null>(null)
  const [loadingDetail, setLoadingDetail] = useState(false)
  const [detailError, setDetailError] = useState<ApiError | null>(null)

  const [reviewNote, setReviewNote] = useState('')
  const [reviewing, setReviewing] = useState(false)
  const [reviewNotice, setReviewNotice] = useState<string | null>(null)
  const [reviewError, setReviewError] = useState<string | null>(null)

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
    if (!selectedTaskId) {
      setTaskDetail(null)
      return
    }
    let cancelled = false
    setLoadingDetail(true)
    setDetailError(null)
    setTaskDetail(null)
    setReviewNotice(null)
    setReviewError(null)
    setReviewNote('')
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
  }, [selectedTaskId, t])

  const reload = useCallback(() => setReloadTick((tick) => tick + 1), [])

  const taskTitleById = useMemo(() => {
    const map = new Map<string, string>()
    for (const task of data?.tasks ?? []) map.set(task.id, task.title)
    return map
  }, [data])

  const tasksByStatus = useMemo(() => {
    const map = new Map<TaskStatus, TaskView[]>()
    for (const status of TASK_STATUSES) map.set(status, [])
    for (const task of data?.tasks ?? []) {
      const bucket = map.get(task.status)
      if (bucket) bucket.push(task)
    }
    return map
  }, [data])

  async function handleReview(decision: 'approve' | 'request_changes' | 'cancel'): Promise<void> {
    if (!selectedTaskId) return
    setReviewing(true)
    setReviewError(null)
    setReviewNotice(null)
    try {
      const result = await api.reviewTask(selectedTaskId, {
        decision,
        ...(reviewNote.trim().length > 0 ? { note: reviewNote.trim() } : {}),
      })
      const message =
        decision === 'approve'
          ? t('tasks.decisionApproved', { title: result.task.title })
          : decision === 'request_changes'
            ? t('tasks.decisionChangesRequested', { title: result.task.title })
            : t('tasks.decisionCancelled', { title: result.task.title })
      setReviewNotice(message)
      setReviewNote('')
      setReloadTick((tick) => tick + 1)
      // Refresh detail so the newly recorded review event appears right away.
      const refreshed = await api.task(selectedTaskId)
      setTaskDetail(refreshed)
    } catch (cause) {
      setReviewError(cause instanceof ApiError ? cause.message : t('tasks.errorReview'))
    } finally {
      setReviewing(false)
    }
  }

  const selectedTask = taskDetail?.task ?? null
  const canReview = selectedTask !== null && !TERMINAL_TASK_STATUSES.includes(selectedTask.status)

  return (
    <PageContainer wide>
      <PageHeader description={t('tasks.subtitle')}>{t('nav.tasks')}</PageHeader>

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

      {data && data.tasks.length === 0 ? <EmptyState>{t('tasks.empty')}</EmptyState> : null}

      {data && data.tasks.length > 0 ? (
        <div className="kanban" style={{ marginBottom: 16 }}>
          {TASK_STATUSES.filter((status) => (tasksByStatus.get(status)?.length ?? 0) > 0).map((status) => {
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
      ) : null}

      {selectedTaskId ? (
        <Card
          title={selectedTask ? t('tasks.detailTitle', { title: selectedTask.title }) : t('tasks.detailTitlePlain')}
          action={
            <Button variant="secondary" small onClick={() => setSelectedTaskId(null)}>
              {t('common.close')}
            </Button>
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

              <div className="luoi luoi--2">
                <div>
                  <h3 className="card__tieu-de">{t('tasks.dependsOn')}</h3>
                  {selectedTask.dependsOn.length === 0 ? (
                    <p style={{ color: 'var(--mau-chu-mo)' }}>{t('tasks.noDependencies')}</p>
                  ) : (
                    <ul>
                      {selectedTask.dependsOn.map((id) => (
                        <li key={id}>{taskTitleById.get(id) ?? id}</li>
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
                        <li key={id}>{taskTitleById.get(id) ?? id}</li>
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
                    {taskDetail.messages.map((message) => (
                      <div key={message.id} className="card" style={{ boxShadow: 'none' }}>
                        <div className="hang" style={{ justifyContent: 'space-between' }}>
                          <span>
                            <strong>{message.fromAgent}</strong> {ARROW_RIGHT} <strong>{message.toAgent}</strong>{' '}
                            <Badge tone="muted">{message.kind}</Badge>
                          </span>
                          <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{formatDateTime(message.createdAt)}</span>
                        </div>
                        <Markdown>{message.contentMd}</Markdown>
                      </div>
                    ))}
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
                      <Button onClick={() => void handleReview('approve')} loading={reviewing}>
                        {t('tasks.approve')}
                      </Button>
                      <Button variant="secondary" onClick={() => void handleReview('request_changes')} loading={reviewing}>
                        {t('tasks.requestChanges')}
                      </Button>
                      <Button variant="danger" onClick={() => void handleReview('cancel')} loading={reviewing}>
                        {t('tasks.cancelTask')}
                      </Button>
                    </div>
                  </>
                ) : (
                  <Alert tone="info">
                    {t('tasks.terminalNotice', { status: t(`taskStatus.${selectedTask.status}`) })}
                  </Alert>
                )}
              </div>
            </div>
          ) : null}
        </Card>
      ) : null}
    </PageContainer>
  )
}
