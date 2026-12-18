/**
 * Compact 4-step visual workflow stepper for the Leader Chat overview header.
 *
 * Replaces ambiguous multi-button rows with an unmistakable progress track:
 *   1. Confirm Brief -> 2. Review Plan -> 3. AI Team Running -> 4. Results & Next Steps
 * paired with ONE contextually relevant primary CTA for the current stage.
 */
import type { ReactNode } from 'react'
import type { ChatMode, ConversationView, TaskView } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import { Badge, Button } from '../ui.tsx'

export type WorkflowStage = 1 | 2 | 3 | 4

/** Pure stage derivation used by both the UI stepper and unit tests. */
export function deriveWorkflowStage(input: {
  readonly conversation: Pick<ConversationView, 'phase' | 'briefComplete'>
  readonly tasks: readonly Pick<TaskView, 'status'>[]
  readonly isExecuting: boolean
  readonly runningStep: 'plan' | 'run' | 'report' | null
}): WorkflowStage {
  const { conversation, tasks, isExecuting, runningStep } = input
  const hasInProgress = tasks.some((task) => task.status === 'in_progress')
  if (isExecuting || runningStep === 'run' || hasInProgress) return 3

  const hasFinishedAny = tasks.some((task) =>
    task.status === 'done' || task.status === 'review' || task.status === 'blocked' || task.status === 'failed',
  )
  if (
    tasks.length > 0 &&
    (conversation.phase === 'review' ||
      conversation.phase === 'report' ||
      conversation.phase === 'closed' ||
      hasFinishedAny)
  ) {
    return 4
  }

  if (tasks.length > 0 || conversation.phase === 'plan' || conversation.phase === 'assign') {
    return 2
  }

  return 1
}

export interface WorkflowStepperProps {
  readonly conversation: ConversationView
  readonly tasks: readonly TaskView[]
  readonly chatMode: ChatMode
  readonly isExecuting: boolean
  readonly runningStep: 'plan' | 'run' | 'report' | null
  readonly canManage: boolean
  readonly hasFinalReport?: boolean
  readonly onPlan: () => void
  readonly onRun: () => void
  readonly onReport: () => void
  readonly onViewReport?: () => void
  readonly onOpenOffice?: () => void
}

/** Four-step visual progress bar and single stage-aware primary CTA. */
export function WorkflowStepper({
  conversation,
  tasks,
  chatMode,
  isExecuting,
  runningStep,
  canManage,
  hasFinalReport = false,
  onPlan,
  onRun,
  onReport,
  onViewReport,
  onOpenOffice,
}: WorkflowStepperProps): ReactNode {
  const { t } = useI18n()

  if (chatMode === 'brainstorm') {
    return (
      <div className="wf-stepper wf-stepper--brainstorm" aria-label={t('chat.stepper.label')}>
        <Badge tone="primary">{t('chat.brainstormBadge')}</Badge>
        <span className="wf-stepper__brainstorm-note">{t('chat.stepper.brainstormHint')}</span>
      </div>
    )
  }

  const stage = deriveWorkflowStage({ conversation, tasks, isExecuting, runningStep })
  const doneCount = tasks.filter((task) => task.status === 'done' || task.status === 'review').length
  const totalCount = tasks.length
  const hasUnstarted = tasks.some((task) => task.status === 'assigned' || task.status === 'draft')
  const hasAnyExecutedTask = tasks.some(
    (task) =>
      (task.status !== 'assigned' && task.status !== 'draft') ||
      Boolean(task.resultMd && task.resultMd.trim().length > 0),
  )
  const steps: readonly { readonly num: WorkflowStage; readonly label: string }[] = [
    { num: 1, label: t('chat.stepper.step1') },
    { num: 2, label: t('chat.stepper.step2') },
    { num: 3, label: t('chat.stepper.step3') },
    { num: 4, label: t('chat.stepper.step4') },
  ]

  return (
    <div className="wf-stepper" role="region" aria-label={t('chat.stepper.label')}>
      <ol className="wf-stepper__track">
        {steps.map((step) => {
          const isDone = step.num < stage || (step.num === 4 && conversation.phase === 'report')
          const isActive = step.num === stage
          const cls = [
            'wf-stepper__step',
            isDone ? 'wf-stepper__step--done' : '',
            isActive ? 'wf-stepper__step--active' : '',
            isActive && stage === 3 ? 'wf-stepper__step--running' : '',
          ]
            .filter(Boolean)
            .join(' ')
          return (
            <li key={step.num} className={cls} aria-current={isActive ? 'step' : undefined}>
              <span className="wf-stepper__dot" aria-hidden="true">
                {isDone ? '✓' : step.num}
              </span>
              <span className="wf-stepper__label">{step.label}</span>
            </li>
          )
        })}
      </ol>

      {canManage ? (
        <div className="wf-stepper__cta">
          {stage === 1 ? (
            <Button
              small
              loading={runningStep === 'plan'}
              disabled={!conversation.briefComplete || runningStep !== null}
              onClick={onPlan}
              title={conversation.briefComplete ? t('chat.planHint') : t('chat.planNeedsBrief')}
            >
              {t('chat.stepper.cta.plan')}
            </Button>
          ) : null}

          {stage === 2 ? (
            <>
              <Button
                small
                variant="secondary"
                loading={runningStep === 'plan'}
                disabled={!conversation.briefComplete || runningStep !== null}
                onClick={onPlan}
                title={t('chat.planHint')}
              >
                {t('chat.stepper.cta.replan')}
              </Button>
              <Button
                small
                loading={runningStep === 'run'}
                disabled={tasks.length === 0 || runningStep !== null}
                onClick={onRun}
                title={t('chat.runHint')}
              >
                {t('chat.stepper.cta.run')}
              </Button>
            </>
          ) : null}

          {stage === 3 ? (
            <>
              <Badge tone="warning">
                {t('chat.stepper.cta.running')}{' '}
                {totalCount > 0 ? `(${doneCount}/${totalCount})` : ''}
              </Badge>
              {onOpenOffice ? (
                <Button small variant="secondary" onClick={onOpenOffice}>
                  {t('chat.inlineExec.openOffice')}
                </Button>
              ) : null}
            </>
          ) : null}

          {stage === 4 ? (
            <>
              {hasUnstarted ? (
                <Button
                  small
                  variant={!hasAnyExecutedTask ? 'primary' : 'secondary'}
                  loading={runningStep === 'run'}
                  disabled={runningStep !== null}
                  onClick={onRun}
                >
                  {t('chat.stepper.cta.run')}
                </Button>
              ) : null}
              {hasFinalReport && onViewReport ? (
                <Button
                  small
                  variant={hasAnyExecutedTask ? 'primary' : 'secondary'}
                  onClick={onViewReport}
                >
                  {t('chat.stepper.cta.viewReport')}
                </Button>
              ) : null}
              <Button
                small
                variant={hasFinalReport || !hasAnyExecutedTask ? 'secondary' : 'primary'}
                loading={runningStep === 'report'}
                disabled={tasks.length === 0 || !hasAnyExecutedTask || runningStep !== null}
                onClick={onReport}
                title={hasAnyExecutedTask ? t('chat.reportHint') : t('chat.stepper.cta.reportNeedsRun')}
              >
                {hasFinalReport ? t('chat.stepper.cta.regenerateReport') : t('chat.stepper.cta.report')}
              </Button>
            </>
          ) : null}
        </div>
      ) : null}
    </div>
  )
}
