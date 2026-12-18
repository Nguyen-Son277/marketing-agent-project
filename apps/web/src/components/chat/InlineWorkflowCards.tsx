/**
 * Interactive inline workflow cards rendered directly inside the Leader chat stream:
 *  - {@link InlinePlanCard}: displays every planned task + deliverable type badge with
 *    direct "Run Plan Now" and "Continue Discussing / Edit Plan" buttons.
 *  - {@link InlineExecutionCard}: displays real-time progress bar and per-task live
 *    agent/tool activity streamed over SSE while the AI team executes.
 *  - {@link InlineDeliverablesCard}: summarizes every completed deliverable with preview
 *    snippets, "View Full Result" triggers, and context-aware next-step action buttons
 *    (export `.md`, print/PDF, save to KB, WordPress draft, schedule, CampaignLoop, ideas).
 */
import { useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import {
  parseDeliverableSpec,
  type DeliverableActionId,
  type TaskView,
} from '@marketing-agent/shared'
import { api, ApiError } from '../../lib/api.ts'
import {
  buildCombinedDeliverablesMarkdown,
  copyTextToClipboard,
  downloadMarkdownFile,
  printMarkdownReport,
  slugifyFilename,
} from '../../lib/export-report.ts'
import { saveWordpressHandoff } from '../../lib/handoff.ts'
import { useI18n } from '../../lib/i18n.tsx'
import { navigateTo } from '../../lib/router.ts'
import type { RouteId } from '../../Shell.tsx'
import { DELIVERABLE_ICON, DELIVERABLE_LABEL_KEY } from '../TaskResultModal.tsx'
import { Alert, Badge, Button } from '../ui.tsx'

/** Live per-task or per-role telemetry frame tracked from conversation SSE events. */
export interface LiveTaskActivity {
  readonly tool?: string
  readonly thinking?: boolean
  readonly role?: string
}

const STATUS_BADGE_TONE: Readonly<Record<string, 'muted' | 'success' | 'warning' | 'error'>> = {
  done: 'success',
  in_progress: 'warning',
  blocked: 'error',
  failed: 'error',
  review: 'warning',
  assigned: 'muted',
  draft: 'muted',
  cancelled: 'muted',
}

const STATUS_LABEL_KEY: Readonly<Record<string, MessageKey>> = {
  draft: 'taskStatus.draft',
  assigned: 'taskStatus.assigned',
  in_progress: 'taskStatus.in_progress',
  blocked: 'taskStatus.blocked',
  review: 'taskStatus.review',
  done: 'taskStatus.done',
  failed: 'taskStatus.failed',
  cancelled: 'taskStatus.cancelled',
}

function summarizeMarkdownSnippet(markdown: string | null | undefined, maxLen = 190): string {
  if (!markdown) return ''
  const cleaned = markdown
    .replace(/```[\s\S]*?```/g, ' ')
    .replace(/^#+\s*/gm, '')
    .replace(/[*_`>|]/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
  if (cleaned.length <= maxLen) return cleaned
  return `${cleaned.slice(0, maxLen).trimEnd()}…`
}

/* --------------------------------------------------------- InlinePlanCard */

export interface InlinePlanCardProps {
  readonly tasks: readonly TaskView[]
  readonly canManage: boolean
  readonly isExecuting: boolean
  readonly runningStep: 'plan' | 'run' | 'report' | null
  readonly onRunPlan: () => void
  readonly onContinueEdit: () => void
  readonly onReplan: () => void
  readonly onInspectTask: (taskId: string) => void
}

/** Interactive plan review card shown inline when the Leader generates a plan. */
export function InlinePlanCard({
  tasks,
  canManage,
  isExecuting,
  runningStep,
  onRunPlan,
  onContinueEdit,
  onReplan,
  onInspectTask,
}: InlinePlanCardProps): ReactNode {
  const { t } = useI18n()
  if (tasks.length === 0) return null

  const titleById = new Map(tasks.map((task) => [task.id, task.title]))
  const hasUnstarted = tasks.some((task) => task.status === 'assigned' || task.status === 'draft')
  const anyStarted = tasks.some((task) => task.status !== 'assigned' && task.status !== 'draft')

  return (
    <section className="wf-card wf-card--plan" aria-label={t('chat.inlinePlan.title', { count: tasks.length })}>
      <header className="wf-card__head">
        <div>
          <h3 className="wf-card__title">🗂️ {t('chat.inlinePlan.title', { count: tasks.length })}</h3>
          <p className="wf-card__subtitle">{t('chat.inlinePlan.subtitle')}</p>
        </div>
      </header>

      <ol className="wf-plan-list">
        {tasks.map((task, idx) => {
          const spec = parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole)
          const depTitles = task.dependsOn.map((id) => titleById.get(id) ?? id)
          const statusKey = STATUS_LABEL_KEY[task.status]
          const canInspect = task.status !== 'assigned' && task.status !== 'draft'
          return (
            <li key={task.id} className="wf-plan-item">
              <div className="wf-plan-item__top">
                <span className="wf-plan-item__index">{idx + 1}</span>
                <div className="wf-plan-item__main">
                  <div className="wf-plan-item__title-row">
                    <strong className="wf-plan-item__title">{task.title}</strong>
                    <Badge tone="primary">
                      {DELIVERABLE_ICON[spec.type]} {t(DELIVERABLE_LABEL_KEY[spec.type])}
                    </Badge>
                    {anyStarted ? (
                      <Badge tone={STATUS_BADGE_TONE[task.status] ?? 'muted'}>
                        {statusKey ? t(statusKey) : task.status}
                      </Badge>
                    ) : null}
                  </div>
                  <div className="wf-plan-item__meta">
                    <span>👤 {task.assigneeName ?? task.assigneeRole ?? 'Agent'}</span>
                    {depTitles.length > 0 ? (
                      <span>· {t('chat.inlinePlan.dependsOn', { deps: depTitles.join(', ') })}</span>
                    ) : null}
                  </div>
                  {spec.expectedOutput && spec.expectedOutput !== task.title ? (
                    <div className="wf-plan-item__output">
                      {t('chat.inlinePlan.expectedOutput', { output: spec.expectedOutput })}
                    </div>
                  ) : null}
                </div>
                {canInspect ? (
                  <Button small variant="secondary" onClick={() => onInspectTask(task.id)}>
                    {t('chat.inlineResult.viewFull')}
                  </Button>
                ) : null}
              </div>
            </li>
          )
        })}
      </ol>

      {canManage ? (
        <footer className="wf-card__actions">
          {hasUnstarted && !isExecuting ? (
            <>
              <Button
                small
                loading={runningStep === 'run'}
                disabled={runningStep !== null}
                onClick={onRunPlan}
              >
                {t('chat.inlinePlan.runNow')}
              </Button>
              <Button small variant="secondary" disabled={runningStep !== null} onClick={onContinueEdit}>
                {t('chat.inlinePlan.continueEdit')}
              </Button>
              <Button
                small
                variant="secondary"
                loading={runningStep === 'plan'}
                disabled={runningStep !== null}
                onClick={onReplan}
              >
                {t('chat.inlinePlan.replan')}
              </Button>
            </>
          ) : (
            <span className="wf-card__note">{t('chat.inlinePlan.alreadyStarted')}</span>
          )}
        </footer>
      ) : null}
    </section>
  )
}

/* ---------------------------------------------------- InlineExecutionCard */

export interface InlineExecutionCardProps {
  readonly tasks: readonly TaskView[]
  readonly taskActivity: Readonly<Record<string, LiveTaskActivity>>
  readonly roleActivity: Readonly<Record<string, LiveTaskActivity>>
  readonly onInspectTask: (taskId: string) => void
  readonly onOpenOffice?: () => void
}

/** Live execution progress card showing percentage bar and per-task specialist status. */
export function InlineExecutionCard({
  tasks,
  taskActivity,
  roleActivity,
  onInspectTask,
  onOpenOffice,
}: InlineExecutionCardProps): ReactNode {
  const { t } = useI18n()
  const total = tasks.length
  const completed = tasks.filter(
    (task) => task.status === 'done' || task.status === 'review' || task.status === 'failed' || task.status === 'cancelled',
  ).length
  const percent = total > 0 ? Math.round((completed / total) * 100) : 0

  return (
    <section className="wf-card wf-card--exec" aria-live="polite" aria-label={t('chat.inlineExec.title')}>
      <header className="wf-card__head">
        <div>
          <h3 className="wf-card__title">
            <span className="wf-exec-pulse" aria-hidden="true" />
            {t('chat.inlineExec.title')}
          </h3>
          <p className="wf-card__subtitle">
            {t('chat.inlineExec.progress', { done: completed, total, percent })}
          </p>
        </div>
        {onOpenOffice ? (
          <Button small variant="secondary" onClick={onOpenOffice}>
            {t('chat.inlineExec.openOffice')}
          </Button>
        ) : null}
      </header>

      <div className="wf-progress" role="progressbar" aria-valuenow={percent} aria-valuemin={0} aria-valuemax={100}>
        <div className="wf-progress__bar" style={{ width: `${Math.max(percent, total > 0 ? 6 : 15)}%` }} />
      </div>

      <ul className="wf-exec-list">
        {tasks.map((task) => {
          const spec = parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole)
          const live = taskActivity[task.id] ?? (task.assigneeRole ? roleActivity[task.assigneeRole] : undefined)
          const isRunning = task.status === 'in_progress'
          const isDone = task.status === 'done' || task.status === 'review'
          const isBlocked = task.status === 'blocked'
          const isFailed = task.status === 'failed'
          const statusIcon = isDone ? '✅' : isRunning ? '⚡' : isBlocked ? '⚠️' : isFailed ? '❌' : '⏳'
          const statusKey = STATUS_LABEL_KEY[task.status]

          const liveHint = isRunning
            ? live?.tool
              ? t('chat.inlineExec.callingTool', { tool: live.tool })
              : t('chat.inlineExec.thinking')
            : null

          return (
            <li
              key={task.id}
              className={`wf-exec-item${isRunning ? ' wf-exec-item--running' : ''}${isBlocked ? ' wf-exec-item--blocked' : ''}`}
            >
              <span className="wf-exec-item__icon" aria-hidden="true">
                {statusIcon}
              </span>
              <div className="wf-exec-item__main">
                <div className="wf-exec-item__title-row">
                  <strong className="wf-exec-item__title">{task.title}</strong>
                  <Badge tone="muted">
                    {DELIVERABLE_ICON[spec.type]} {t(DELIVERABLE_LABEL_KEY[spec.type])}
                  </Badge>
                  <Badge tone={STATUS_BADGE_TONE[task.status] ?? 'muted'}>
                    {statusKey ? t(statusKey) : task.status}
                  </Badge>
                </div>
                <div className="wf-exec-item__meta">
                  <span>👤 {task.assigneeName ?? task.assigneeRole ?? 'Agent'}</span>
                  {liveHint ? <span className="wf-exec-item__live-pill">· {liveHint}</span> : null}
                </div>
              </div>
              {isDone ? (
                <Button small variant="secondary" onClick={() => onInspectTask(task.id)}>
                  {t('chat.inlineResult.viewFull')}
                </Button>
              ) : isBlocked ? (
                <Button small onClick={() => onInspectTask(task.id)}>
                  {t('chat.inlineResult.unblock')}
                </Button>
              ) : null}
            </li>
          )
        })}
      </ul>
    </section>
  )
}

/* ------------------------------------------------- InlineDeliverablesCard */

export interface InlineDeliverablesCardProps {
  readonly companyId: string
  readonly conversationTitle: string
  readonly tasks: readonly TaskView[]
  readonly hasFinalReport: boolean
  readonly finalReportMarkdown?: string | null
  readonly canManage: boolean
  readonly runningStep: 'plan' | 'run' | 'report' | null
  readonly onInspectTask: (taskId: string) => void
  readonly onRunPlan?: () => void
  readonly onGenerateReport: () => void
  readonly onViewFinalReport?: () => void
  readonly onRequestRevision: () => void
  readonly onNavigate?: (route: RouteId) => void
}

/** Result summary & context-aware next-step hub rendered once execution completes. */
export function InlineDeliverablesCard({
  companyId,
  conversationTitle,
  tasks,
  hasFinalReport,
  finalReportMarkdown,
  canManage,
  runningStep,
  onInspectTask,
  onRunPlan,
  onGenerateReport,
  onViewFinalReport,
  onRequestRevision,
  onNavigate,
}: InlineDeliverablesCardProps): ReactNode {
  const { t } = useI18n()
  const [busyAction, setBusyAction] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  if (tasks.length === 0) return null

  const doneCount = tasks.filter((task) => task.status === 'done' || task.status === 'review').length
  const unstartedCount = tasks.filter((task) => task.status === 'assigned' || task.status === 'draft').length
  const blockedCount = tasks.filter((task) => task.status === 'blocked').length
  const failedCount = tasks.filter((task) => task.status === 'failed').length
  const hasAnyExecutedTask = tasks.some(
    (task) =>
      (task.status !== 'assigned' && task.status !== 'draft') ||
      Boolean(task.resultMd && task.resultMd.trim().length > 0),
  )

  const specs = tasks.map((task) => ({
    task,
    spec: parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole),
  }))

  const combinedActions = new Set<DeliverableActionId>()
  for (const { spec } of specs) {
    for (const action of spec.suggestedActions) combinedActions.add(action)
  }

  const firstContentTask = specs.find(
    (entry) => entry.spec.type === 'content_post' && entry.task.resultMd && entry.task.resultMd.trim().length > 0,
  )?.task

  const combinedMarkdown =
    finalReportMarkdown && finalReportMarkdown.trim().length > 0
      ? finalReportMarkdown.trim()
      : buildCombinedDeliverablesMarkdown(conversationTitle, tasks)

  async function handleSaveKb(): Promise<void> {
    if (!canManage || busyAction) return
    setBusyAction('save_kb')
    setError(null)
    setNotice(null)
    try {
      const slug = slugifyFilename(conversationTitle)
      await api.upsertKnowledge(companyId, {
        path: `90-ket-qua/${slug}.md`,
        title: conversationTitle,
        category: '90-ket-qua',
        tags: ['campaign-result', ...new Set(specs.map((s) => s.spec.type))],
        content: combinedMarkdown,
      })
      setNotice(t('chat.inlineResult.savedKb'))
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.inlineResult.saveKbError'))
    } finally {
      setBusyAction(null)
    }
  }

  async function handleSaveIdea(): Promise<void> {
    if (!canManage || busyAction) return
    setBusyAction('save_idea')
    setError(null)
    setNotice(null)
    try {
      await api.ideasCreate(companyId, {
        title: conversationTitle.slice(0, 120),
        category: specs.some((s) => s.spec.type === 'content_post') ? 'content' : 'growth_channel',
        summary: combinedMarkdown.slice(0, 1800),
        rationale: t('chat.inlineResult.summary', { done: doneCount, total: tasks.length }),
        impact: 'high',
        effort: 'medium',
        generatedByRole: 'marketing-leader',
      })
      setNotice(t('chat.saveIdeaSaved'))
    } catch (cause) {
      setError(cause instanceof ApiError ? cause.message : t('chat.saveIdeaError'))
    } finally {
      setBusyAction(null)
    }
  }

  async function handleCopyAll(): Promise<void> {
    const ok = await copyTextToClipboard(combinedMarkdown)
    if (ok) setNotice(t('chat.inlineResult.copied'))
  }

  function handlePushWordpress(): void {
    const target = firstContentTask ?? tasks.find((task) => task.resultMd?.trim())
    saveWordpressHandoff(companyId, {
      resource: 'posts',
      title: target?.title ?? conversationTitle,
      content: target?.resultMd?.trim() || combinedMarkdown,
      sourceLabel: conversationTitle,
    })
    navigateTo('/wordpress')
    onNavigate?.('wordpress')
  }

  return (
    <section className="wf-card wf-card--results" aria-label={t('chat.inlineResult.title')}>
      <header className="wf-card__head">
        <div>
          <h3 className="wf-card__title">📦 {t('chat.inlineResult.title')}</h3>
          <p className="wf-card__subtitle">
            {blockedCount > 0 || failedCount > 0
              ? t('chat.inlineResult.summaryWithIssues', {
                  done: doneCount,
                  total: tasks.length,
                  blocked: blockedCount,
                  failed: failedCount,
                })
              : unstartedCount > 0
                ? t('chat.inlineResult.summaryWithUnstarted', {
                    done: doneCount,
                    total: tasks.length,
                    unstarted: unstartedCount,
                  })
                : t('chat.inlineResult.summary', { done: doneCount, total: tasks.length })}
          </p>
        </div>
        {hasFinalReport && onViewFinalReport ? (
          <Button small onClick={onViewFinalReport}>
            {t('chat.inlineResult.viewFinalReport')}
          </Button>
        ) : null}
      </header>

      {unstartedCount > 0 ? (
        <Alert tone="warning">
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <span>
              {t('chat.inlineResult.unstartedWarning', {
                unstarted: unstartedCount,
                total: tasks.length,
              })}
            </span>
            {canManage && onRunPlan ? (
              <Button
                small
                loading={runningStep === 'run'}
                disabled={runningStep !== null}
                onClick={onRunPlan}
              >
                {t('chat.inlineResult.runRemaining')}
              </Button>
            ) : null}
          </div>
        </Alert>
      ) : null}

      {error ? <Alert tone="error">{error}</Alert> : null}
      {notice ? <Alert tone="success">{notice}</Alert> : null}

      <div className="wf-deliverables-grid">
        {specs.map(({ task, spec }) => {
          const snippet = summarizeMarkdownSnippet(task.resultMd)
          const statusKey = STATUS_LABEL_KEY[task.status]
          const isBlocked = task.status === 'blocked'
          const isUnstarted = (task.status === 'assigned' || task.status === 'draft') && !snippet
          return (
            <article
              key={task.id}
              className={`wf-deliverable-card${isBlocked ? ' wf-deliverable-card--blocked' : ''}${isUnstarted ? ' wf-deliverable-card--pending' : ''}`}
            >
              <div className="wf-deliverable-card__badges">
                <Badge tone="primary">
                  {DELIVERABLE_ICON[spec.type]} {t(DELIVERABLE_LABEL_KEY[spec.type])}
                </Badge>
                <Badge tone={STATUS_BADGE_TONE[task.status] ?? 'muted'}>
                  {statusKey ? t(statusKey) : task.status}
                </Badge>
              </div>
              <h4 className="wf-deliverable-card__title">{task.title}</h4>
              <div className="wf-deliverable-card__owner">👤 {task.assigneeName ?? task.assigneeRole ?? 'Agent'}</div>
              <p className="wf-deliverable-card__snippet">
                {snippet || (isUnstarted ? t('chat.inlineResult.notExecutedYet') : t('chat.inlineResult.noResultYet'))}
              </p>
              <div className="wf-deliverable-card__foot">
                <Button
                  small
                  variant={isBlocked ? 'primary' : 'secondary'}
                  onClick={() => onInspectTask(task.id)}
                >
                  {isBlocked
                    ? t('chat.inlineResult.unblock')
                    : isUnstarted
                      ? t('chat.inlineResult.viewBrief')
                      : t('chat.inlineResult.viewFull')}
                </Button>
              </div>
            </article>
          )
        })}
      </div>

      <footer className="wf-next-hub">
        <div className="wf-next-hub__label">{t('chat.inlineResult.nextActions')}</div>
        <div className="wf-card__actions">
          {hasFinalReport && onViewFinalReport ? (
            <Button small onClick={onViewFinalReport}>
              {t('chat.inlineResult.viewFinalReport')}
            </Button>
          ) : null}

          {!hasFinalReport && canManage ? (
            <Button
              small
              loading={runningStep === 'report'}
              disabled={!hasAnyExecutedTask || runningStep !== null}
              title={hasAnyExecutedTask ? t('chat.reportHint') : t('chat.stepper.cta.reportNeedsRun')}
              onClick={onGenerateReport}
            >
              {t('chat.inlineResult.generateReport')}
            </Button>
          ) : null}

          {combinedActions.has('wordpress_draft') ? (
            <Button small variant={hasFinalReport ? 'primary' : 'secondary'} onClick={handlePushWordpress}>
              {t('chat.inlineResult.pushWordpress')}
            </Button>
          ) : null}

          {combinedActions.has('content_schedule') ? (
            <Button
              small
              variant="secondary"
              onClick={() => {
                navigateTo('/noi-dung')
                onNavigate?.('noi-dung')
              }}
            >
              {t('chat.inlineResult.openContentSchedule')}
            </Button>
          ) : null}

          {combinedActions.has('social_publish') ? (
            <Button
              small
              variant="secondary"
              onClick={() => {
                navigateTo('/trinh-duyet-xa-hoi')
                onNavigate?.('trinh-duyet-xa-hoi')
              }}
            >
              {t('chat.inlineResult.openSocialPublish')}
            </Button>
          ) : null}

          {combinedActions.has('open_campaign_loop') ? (
            <Button
              small
              variant="secondary"
              onClick={() => {
                navigateTo('/campaign-loop')
                onNavigate?.('campaign-loop')
              }}
            >
              {t('chat.inlineResult.openCampaignLoop')}
            </Button>
          ) : null}

          <Button
            small
            variant="secondary"
            onClick={() => downloadMarkdownFile(conversationTitle, combinedMarkdown)}
          >
            {t('chat.inlineResult.downloadAllMd')}
          </Button>

          <Button
            small
            variant="secondary"
            onClick={() => printMarkdownReport(conversationTitle, combinedMarkdown)}
          >
            {t('chat.inlineResult.printPdf')}
          </Button>

          <Button small variant="secondary" onClick={() => void handleCopyAll()}>
            {t('chat.inlineResult.copyMd')}
          </Button>

          {canManage ? (
            <Button
              small
              variant="secondary"
              loading={busyAction === 'save_kb'}
              disabled={busyAction !== null && busyAction !== 'save_kb'}
              onClick={() => void handleSaveKb()}
            >
              {t('chat.inlineResult.saveKb')}
            </Button>
          ) : null}

          {canManage && combinedActions.has('save_idea') ? (
            <Button
              small
              variant="secondary"
              loading={busyAction === 'save_idea'}
              disabled={busyAction !== null && busyAction !== 'save_idea'}
              onClick={() => void handleSaveIdea()}
            >
              {t('chat.inlineResult.saveIdea')}
            </Button>
          ) : null}

          <Button small variant="secondary" onClick={onRequestRevision}>
            {t('chat.inlineResult.requestRevision')}
          </Button>
        </div>
      </footer>
    </section>
  )
}
