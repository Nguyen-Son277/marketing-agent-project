/**
 * Shared Task Result Modal used by both Leader Chat (`/trao-doi`) and AI Office (`/van-phong`).
 *
 * Allows users to inspect the complete Markdown deliverable, deliverable type badge,
 * attached artifacts, and inter-agent Q&A for any task without leaving their current
 * workspace, plus take immediate next steps (approve/request changes, answer blockers,
 * download `.md`, print/PDF, save to Knowledge Base, send to WordPress, or open schedule).
 */
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import {
  parseDeliverableSpec,
  type DeliverableActionId,
  type DeliverableType,
  type TaskDetailResponse,
} from '@marketing-agent/shared'
import { api, ApiError } from '../lib/api.ts'
import {
  copyTextToClipboard,
  downloadMarkdownFile,
  printMarkdownReport,
  slugifyFilename,
} from '../lib/export-report.ts'
import { saveWordpressHandoff } from '../lib/handoff.ts'
import { useI18n } from '../lib/i18n.tsx'
import { navigateTo } from '../lib/router.ts'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { Dialog } from './Dialog.tsx'
import { Markdown } from './Markdown.tsx'
import { Alert, Badge, Button, LoadingSpinner, TextAreaInput } from './ui.tsx'

export const DELIVERABLE_LABEL_KEY: Readonly<Record<DeliverableType, MessageKey>> = {
  content_post: 'chat.deliverable.content_post',
  performance_report: 'chat.deliverable.performance_report',
  seo_audit: 'chat.deliverable.seo_audit',
  market_research: 'chat.deliverable.market_research',
  email_campaign: 'chat.deliverable.email_campaign',
  campaign_plan: 'chat.deliverable.campaign_plan',
}

export const DELIVERABLE_ICON: Readonly<Record<DeliverableType, string>> = {
  content_post: '📝',
  performance_report: '📊',
  seo_audit: '🔍',
  market_research: '🧭',
  email_campaign: '📧',
  campaign_plan: '🗺️',
}

const TASK_STATUS_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  draft: 'taskStatus.draft',
  assigned: 'taskStatus.assigned',
  in_progress: 'taskStatus.in_progress',
  blocked: 'taskStatus.blocked',
  review: 'taskStatus.review',
  done: 'taskStatus.done',
  failed: 'taskStatus.failed',
  cancelled: 'taskStatus.cancelled',
}

const TASK_STATUS_TONE: Readonly<Record<string, 'muted' | 'success' | 'warning' | 'error'>> = {
  done: 'success',
  in_progress: 'warning',
  blocked: 'error',
  failed: 'error',
  review: 'warning',
  assigned: 'muted',
  cancelled: 'muted',
}

export interface TaskResultModalProps {
  readonly companyId: string
  readonly taskId: string | null
  readonly onClose: () => void
  readonly onTaskUpdated?: () => void
  readonly onNavigate?: (route: RouteId) => void
}

/** Wide modal displaying a task's full Markdown deliverable, review/unblock actions, and export tools. */
export function TaskResultModal({
  companyId,
  taskId,
  onClose,
  onTaskUpdated,
  onNavigate,
}: TaskResultModalProps): ReactNode {
  const { company } = useSession()
  const { t, formatDateTime } = useI18n()
  const canManage = company?.role !== 'viewer'

  const [detail, setDetail] = useState<TaskDetailResponse | null>(null)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const [reviewNote, setReviewNote] = useState('')
  const [unblockAnswer, setUnblockAnswer] = useState('')

  useEffect(() => {
    if (!taskId) {
      setDetail(null)
      setError(null)
      setNotice(null)
      setReviewNote('')
      setUnblockAnswer('')
      return
    }
    const controller = new AbortController()
    setLoading(true)
    setError(null)
    setNotice(null)
    setReviewNote('')
    setUnblockAnswer('')
    void (async () => {
      try {
        const res = await api.task(taskId, controller.signal)
        if (!controller.signal.aborted) setDetail(res)
      } catch (cause) {
        if (!controller.signal.aborted) {
          setError(cause instanceof ApiError ? cause.message : t('chat.taskModal.loadError'))
        }
      } finally {
        if (!controller.signal.aborted) setLoading(false)
      }
    })()
    return () => controller.abort()
  }, [taskId, t])

  const task = detail?.task ?? null
  const spec = useMemo(() => {
    if (!task) return null
    return parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole)
  }, [task])

  const resultContent = useMemo(() => {
    if (!task) return ''
    if (task.resultMd && task.resultMd.trim().length > 0) return task.resultMd.trim()
    const firstArtifactContent = detail?.artifacts.find((a) => a.content && a.content.trim().length > 0)?.content
    return firstArtifactContent?.trim() ?? ''
  }, [task, detail])

  const latestBlocker = useMemo(() => {
    if (!detail) return null
    const blockers = detail.messages.filter((m) => m.kind === 'blocker')
    return blockers[blockers.length - 1] ?? null
  }, [detail])

  async function reloadTask(id: string): Promise<void> {
    const refreshed = await api.task(id)
    setDetail(refreshed)
    onTaskUpdated?.()
  }

  async function handleReview(decision: 'approve' | 'request_changes'): Promise<void> {
    if (!task || !canManage || busyAction) return
    setBusyAction(decision)
    setError(null)
    setNotice(null)
    try {
      await api.reviewTask(task.id, {
        decision,
        ...(reviewNote.trim() ? { note: reviewNote.trim() } : {}),
      })
      setReviewNote('')
      setNotice(t('chat.taskModal.reviewSaved'))
      await reloadTask(task.id)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorStep'))
    } finally {
      setBusyAction(null)
    }
  }

  async function handleUnblock(): Promise<void> {
    if (!task || !canManage || !unblockAnswer.trim() || busyAction) return
    setBusyAction('unblock')
    setError(null)
    setNotice(null)
    try {
      await api.respondTask(task.id, {
        answer: unblockAnswer.trim(),
        resumeDownstream: true,
      })
      setUnblockAnswer('')
      setNotice(t('chat.taskModal.unblockSaved'))
      await reloadTask(task.id)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorStep'))
    } finally {
      setBusyAction(null)
    }
  }

  async function handleDeliverableAction(action: DeliverableActionId): Promise<void> {
    if (!task || !spec) return
    const md = resultContent || task.briefMd || task.title
    setError(null)
    setNotice(null)

    if (action === 'export_report') {
      downloadMarkdownFile(task.title, md)
      return
    }
    if (action === 'print_pdf') {
      printMarkdownReport(task.title, md)
      return
    }
    if (action === 'wordpress_draft') {
      saveWordpressHandoff(companyId, {
        resource: 'posts',
        title: task.title,
        content: md,
        sourceLabel: task.title,
      })
      onClose()
      navigateTo('/wordpress')
      onNavigate?.('wordpress')
      return
    }
    if (action === 'content_schedule') {
      onClose()
      navigateTo('/noi-dung')
      onNavigate?.('noi-dung')
      return
    }
    if (action === 'social_publish') {
      onClose()
      navigateTo('/trinh-duyet-xa-hoi')
      onNavigate?.('trinh-duyet-xa-hoi')
      return
    }
    if (action === 'open_wordpress') {
      onClose()
      navigateTo('/wordpress')
      onNavigate?.('wordpress')
      return
    }
    if (action === 'open_campaign_loop') {
      onClose()
      navigateTo('/campaign-loop')
      onNavigate?.('campaign-loop')
      return
    }
    if (action === 'save_kb') {
      if (!canManage || busyAction) return
      setBusyAction('save_kb')
      try {
        const slug = slugifyFilename(task.title)
        await api.upsertKnowledge(companyId, {
          path: `90-ket-qua/${slug}.md`,
          title: task.title,
          category: '90-ket-qua',
          tags: ['deliverable', spec.type],
          content: md,
        })
        setNotice(t('chat.inlineResult.savedKb'))
      } catch (cause) {
        setError(cause instanceof ApiError ? cause.message : t('chat.inlineResult.saveKbError'))
      } finally {
        setBusyAction(null)
      }
      return
    }
    if (action === 'save_idea') {
      if (!canManage || busyAction) return
      setBusyAction('save_idea')
      try {
        await api.ideasCreate(companyId, {
          title: task.title.slice(0, 120),
          category: spec.type === 'content_post' ? 'content' : spec.type === 'market_research' ? 'growth_channel' : 'product_offer',
          summary: md.slice(0, 1800),
          rationale: spec.expectedOutput,
          impact: 'high',
          effort: 'medium',
          generatedByRole: task.assigneeRole ?? 'marketing-leader',
        })
        setNotice(t('chat.saveIdeaSaved'))
      } catch (cause) {
        setError(cause instanceof ApiError ? cause.message : t('chat.saveIdeaError'))
      } finally {
        setBusyAction(null)
      }
    }
  }

  async function handleCopy(): Promise<void> {
    if (!resultContent) return
    const ok = await copyTextToClipboard(resultContent)
    if (ok) setNotice(t('chat.inlineResult.copied'))
  }

  async function handleRunNow(): Promise<void> {
    if (!task || !canManage || busyAction) return
    setBusyAction('run_now')
    setError(null)
    setNotice(null)
    try {
      await api.runTask(task.id)
      setNotice(t('chat.taskModal.runQueued'))
      await reloadTask(task.id)
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.errorStep'))
    } finally {
      setBusyAction(null)
    }
  }

  function renderActionButton(action: DeliverableActionId): ReactNode {
    if ((action === 'save_kb' || action === 'save_idea') && !canManage) return null
    const labelMap: Readonly<Record<DeliverableActionId, MessageKey>> = {
      wordpress_draft: 'chat.inlineResult.pushWordpress',
      content_schedule: 'chat.inlineResult.openContentSchedule',
      social_publish: 'chat.inlineResult.openSocialPublish',
      open_wordpress: 'chat.inlineResult.openWordpress',
      open_campaign_loop: 'chat.inlineResult.openCampaignLoop',
      save_idea: 'chat.inlineResult.saveIdea',
      export_report: 'chat.taskModal.downloadMd',
      print_pdf: 'chat.taskModal.printPdf',
      save_kb: 'chat.inlineResult.saveKb',
    }
    const isPrimary = action === 'wordpress_draft' || action === 'export_report'
    return (
      <Button
        key={action}
        small
        variant={isPrimary ? 'primary' : 'secondary'}
        loading={busyAction === action}
        disabled={busyAction !== null && busyAction !== action}
        onClick={() => void handleDeliverableAction(action)}
      >
        {t(labelMap[action])}
      </Button>
    )
  }

  const statusKey = task ? TASK_STATUS_LABEL_KEY[task.status] : undefined
  const statusTone = task ? (TASK_STATUS_TONE[task.status] ?? 'muted') : 'muted'

  return (
    <Dialog
      open={taskId !== null}
      title={task ? task.title : t('chat.taskModal.title')}
      onClose={onClose}
      wide
      footer={
        task ? (
          <div className="task-modal__footer">
            <Button
              small
              variant="secondary"
              onClick={() => {
                onClose()
                navigateTo(`/cong-viec?task=${encodeURIComponent(task.id)}`)
                onNavigate?.('cong-viec')
              }}
            >
              {t('chat.taskModal.openInBoard')}
            </Button>
            <Button small variant="secondary" onClick={onClose}>
              {t('common.close')}
            </Button>
          </div>
        ) : (
          <Button small variant="secondary" onClick={onClose}>
            {t('common.close')}
          </Button>
        )
      }
    >
      <div className="task-modal">
        {loading ? <LoadingSpinner label={t('chat.taskModal.loading')} /> : null}
        {error ? <Alert tone="error">{error}</Alert> : null}
        {notice ? <Alert tone="success">{notice}</Alert> : null}

        {task && spec ? (
          <>
            <div className="task-modal__meta">
              <Badge tone="primary">
                {DELIVERABLE_ICON[spec.type]} {t(DELIVERABLE_LABEL_KEY[spec.type])}
              </Badge>
              <Badge tone={statusTone}>{statusKey ? t(statusKey) : task.status}</Badge>
              <span className="task-modal__meta-item">
                {t('chat.taskModal.assignee')}: <strong>{task.assigneeName ?? task.assigneeRole ?? 'Agent'}</strong>
              </span>
              <span className="task-modal__meta-item">{formatDateTime(task.updatedAt)}</span>
            </div>

            {spec.expectedOutput && spec.expectedOutput !== task.title ? (
              <div className="task-modal__expected">
                <strong>{t('chat.taskModal.expectedOutput')}:</strong> {spec.expectedOutput}
              </div>
            ) : null}

            {/* Inline Unblock panel for blocked tasks */}
            {task.status === 'blocked' && canManage ? (
              <div className="task-modal__action-box task-modal__action-box--blocked">
                <div className="task-modal__section-title">{t('chat.taskModal.blockedHeading')}</div>
                {latestBlocker ? (
                  <div className="task-modal__blocker-msg">
                    <Markdown>{latestBlocker.contentMd}</Markdown>
                  </div>
                ) : null}
                <TextAreaInput
                  value={unblockAnswer}
                  onChange={setUnblockAnswer}
                  rows={3}
                  placeholder={t('chat.taskModal.blockedPlaceholder')}
                />
                <div className="hang">
                  <Button
                    small
                    loading={busyAction === 'unblock'}
                    disabled={!unblockAnswer.trim() || (busyAction !== null && busyAction !== 'unblock')}
                    onClick={() => void handleUnblock()}
                  >
                    {t('chat.taskModal.unblockSubmit')}
                  </Button>
                </div>
              </div>
            ) : null}

            {/* Inline Review bar for tasks awaiting approval */}
            {task.status === 'review' && canManage ? (
              <div className="task-modal__action-box task-modal__action-box--review">
                <div className="task-modal__section-title">{t('chat.taskModal.reviewHeading')}</div>
                <TextAreaInput
                  value={reviewNote}
                  onChange={setReviewNote}
                  rows={2}
                  placeholder={t('chat.taskModal.reviewNotePlaceholder')}
                />
                <div className="hang">
                  <Button
                    small
                    loading={busyAction === 'approve'}
                    disabled={busyAction !== null && busyAction !== 'approve'}
                    onClick={() => void handleReview('approve')}
                  >
                    {t('chat.taskModal.approve')}
                  </Button>
                  <Button
                    small
                    variant="secondary"
                    loading={busyAction === 'request_changes'}
                    disabled={busyAction !== null && busyAction !== 'request_changes'}
                    onClick={() => void handleReview('request_changes')}
                  >
                    {t('chat.taskModal.requestChanges')}
                  </Button>
                </div>
              </div>
            ) : null}

            {/* Context-aware Next-Step Action Bar */}
            {resultContent ? (
              <div className="task-modal__next-bar">
                <div className="task-modal__section-title">{t('chat.taskModal.nextActionsHeading')}</div>
                <div className="task-modal__next-actions">
                  {spec.suggestedActions.map((action) => renderActionButton(action))}
                  <Button small variant="secondary" onClick={() => void handleCopy()}>
                    {t('chat.taskModal.copyMd')}
                  </Button>
                </div>
              </div>
            ) : null}

            {/* Primary Deliverable Output */}
            <section className="task-modal__section">
              <h3 className="task-modal__section-title">{t('chat.taskModal.resultHeading')}</h3>
              {resultContent ? (
                <div className="task-modal__result-body">
                  <Markdown>{resultContent}</Markdown>
                </div>
              ) : (
                <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                  {task.status === 'assigned' || task.status === 'draft' ? (
                    <Alert tone="warning">
                      <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
                        <span>{t('chat.taskModal.notRunHint')}</span>
                        {canManage ? (
                          <Button
                            small
                            loading={busyAction === 'run_now'}
                            disabled={busyAction !== null && busyAction !== 'run_now'}
                            onClick={() => void handleRunNow()}
                          >
                            {t('chat.taskModal.runNow')}
                          </Button>
                        ) : null}
                      </div>
                    </Alert>
                  ) : (
                    <p className="task-modal__empty">{t('chat.taskModal.emptyResult')}</p>
                  )}
                  {task.briefMd && task.briefMd.trim().length > 0 ? (
                    <div className="task-modal__brief-box">
                      <div className="task-modal__section-title">{t('chat.taskModal.briefHeading')}</div>
                      <Markdown>{task.briefMd}</Markdown>
                    </div>
                  ) : null}
                </div>
              )}
            </section>

            {/* Attached Artifacts */}
            {detail && detail.artifacts.length > 0 ? (
              <section className="task-modal__section">
                <h3 className="task-modal__section-title">
                  {t('chat.taskModal.artifactsHeading', { count: detail.artifacts.length })}
                </h3>
                <div className="task-modal__list">
                  {detail.artifacts.map((art) => (
                    <details key={art.id} className="task-modal__artifact">
                      <summary>
                        <span>{art.name}</span>
                        <Badge tone="muted">{art.kind}</Badge>
                      </summary>
                      {art.content ? (
                        <div className="task-modal__artifact-body">
                          <Markdown>{art.content}</Markdown>
                        </div>
                      ) : null}
                    </details>
                  ))}
                </div>
              </section>
            ) : null}

            {/* Inter-agent Messages */}
            {detail && detail.messages.length > 0 ? (
              <section className="task-modal__section">
                <h3 className="task-modal__section-title">
                  {t('chat.taskModal.messagesHeading', { count: detail.messages.length })}
                </h3>
                <div className="task-modal__list">
                  {detail.messages.map((msg) => (
                    <div key={msg.id} className="task-modal__msg">
                      <div className="task-modal__msg-head">
                        <strong>
                          {msg.fromAgent} → {msg.toAgent}
                        </strong>
                        <span>
                          {msg.kind} · {formatDateTime(msg.createdAt)}
                        </span>
                      </div>
                      <Markdown>{msg.contentMd}</Markdown>
                    </div>
                  ))}
                </div>
              </section>
            ) : null}
          </>
        ) : null}
      </div>
    </Dialog>
  )
}
