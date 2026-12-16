/**
 * Interactive option card for Leader clarification questions inside chat.
 *
 * Extracted from the chat screen so each message owns isolated selection state
 * via its React `key`. Question prompts and option labels come directly from
 * the server in the conversation's language so history stays faithful even if
 * the user later switches UI locale.
 */
import { useId, useMemo, useState, type KeyboardEvent, type ReactNode } from 'react'
import type {
  ClarificationAnswer,
  ClarificationQuestion,
  ClarificationRequest,
} from '@marketing-agent/shared'
import { useI18n } from '../lib/i18n.tsx'
import { Button } from './ui.tsx'

/** User selections for a single clarification question, keyed by `field`. */
interface QuestionSelection {
  optionIds: string[]
  custom: string
}

type SelectionMap = Record<string, QuestionSelection>

/** Shared empty selection; always spread before updating. */
const EMPTY_SELECTION: QuestionSelection = { optionIds: [], custom: '' }

/** Renders a Leader clarification questionnaire or a read-only summary once submitted. */
export function ClarificationCard({
  clarify,
  disabled = false,
  dismissed = false,
  submittedAnswers,
  onSubmit,
  onSkip,
}: {
  clarify: ClarificationRequest
  disabled?: boolean
  dismissed?: boolean
  submittedAnswers?: ClarificationAnswer[]
  onSubmit: (answers: ClarificationAnswer[]) => void
  onSkip: () => void
}): ReactNode {
  const { t } = useI18n()
  // Use `useId` so multiple cards asking about the same brief field never share
  // radio button group `name` attributes across chat history.
  const cardId = useId()
  const [selections, setSelections] = useState<SelectionMap>({})

  const isSubmitted = submittedAnswers !== undefined && submittedAnswers.length > 0

  const answersByField = useMemo(() => {
    const map = new Map<string, ClarificationAnswer>()
    for (const answer of submittedAnswers ?? []) map.set(answer.field, answer)
    return map
  }, [submittedAnswers])

  function toggleOption(question: ClarificationQuestion, optionId: string): void {
    setSelections((previous) => {
      const current = previous[question.field] ?? EMPTY_SELECTION
      const isSelected = current.optionIds.includes(optionId)
      let optionIds: string[]
      if (question.inputMode === 'multi') {
        if (isSelected) {
          optionIds = current.optionIds.filter((id) => id !== optionId)
        } else {
          const pickedOption = question.options.find((opt) => opt.id === optionId)
          if (pickedOption?.exclusive) {
            // Selecting an exclusive option clears all other choices for this question.
            optionIds = [optionId]
          } else {
            const exclusiveIds = new Set(question.options.filter((opt) => opt.exclusive).map((opt) => opt.id))
            optionIds = [...current.optionIds.filter((id) => !exclusiveIds.has(id)), optionId]
          }
        }
      } else {
        optionIds = [optionId]
      }
      return { ...previous, [question.field]: { ...current, optionIds } }
    })
  }

  function updateCustomText(field: string, value: string): void {
    setSelections((previous) => ({ ...previous, [field]: { ...(previous[field] ?? EMPTY_SELECTION), custom: value } }))
  }

  // Submitting requires at least one answered question so users are never
  // blocked on optional questions where they have no preference.
  const canSubmit = useMemo(
    () =>
      clarify.questions.some((question) => {
        const selection = selections[question.field]
        return selection !== undefined && (selection.optionIds.length > 0 || selection.custom.trim().length > 0)
      }),
    [clarify.questions, selections],
  )

  function handleSubmit(): void {
    if (!canSubmit || disabled) return
    const answers: ClarificationAnswer[] = []
    for (const question of clarify.questions) {
      const selection = selections[question.field]
      if (selection === undefined) continue
      const custom = selection.custom.trim()
      // Omit unanswered questions from the payload rather than sending empty arrays.
      if (selection.optionIds.length === 0 && custom.length === 0) continue
      answers.push(
        custom.length > 0
          ? { field: question.field, optionIds: [...selection.optionIds], custom }
          : { field: question.field, optionIds: [...selection.optionIds] },
      )
    }
    onSubmit(answers)
  }

  function handleTextareaKeyDown(event: KeyboardEvent<HTMLTextAreaElement>): void {
    // Only Ctrl/Cmd+Enter submits; plain Enter inserts a newline for multi-line notes.
    if ((event.ctrlKey || event.metaKey) && event.key === 'Enter') {
      event.preventDefault()
      handleSubmit()
    }
  }

  // Once answered, render a read-only summary so history stays legible and
  // prevents accidental duplicate submissions.
  if (isSubmitted) {
    return (
      <section className="hoi hoi--xong">
        <div className="hoi__dau">
          <div className="hoi__tieu-de">{t('chat.answersSent')}</div>
        </div>
        {clarify.questions.map((question) => {
          const answer = answersByField.get(question.field)
          const labels = (answer?.optionIds ?? [])
            .map((id) => question.options.find((option) => option.id === id)?.label)
            .filter((value): value is string => value !== undefined)
          return (
            <div key={question.field} className="hoi__chon-lai">
              <strong>{question.question}</strong>
              {labels.length > 0 ? <div>{labels.join(', ')}</div> : null}
              {answer?.custom ? <div>{answer.custom}</div> : null}
            </div>
          )
        })}
      </section>
    )
  }

  if (dismissed && !isSubmitted) {
    return (
      <section className="hoi hoi--xong">
        <div className="hoi__dau">
          <div className="hoi__tieu-de">{t('chat.cardDismissed')}</div>
        </div>
      </section>
    )
  }

  return (
    <section className="hoi" style={disabled ? { opacity: 0.65 } : undefined}>
      <div className="hoi__dau">
        <div className="hoi__tieu-de">{clarify.intro}</div>
        <div className="hoi__dem">{t('chat.questionCount', { count: clarify.questions.length })}</div>
      </div>

      {clarify.questions.map((question) => (
        <fieldset className="hoi__cau" key={question.field} disabled={disabled}>
          {/* Use `fieldset` + `legend` so screen readers preserve question-to-option grouping. */}
          <legend className="hoi__cau-tieu-de">{question.question}</legend>
          {question.helper ? <div className="hoi__cau-goi-y">{question.helper}</div> : null}

          {question.options.map((option) => {
            const isSelected = (selections[question.field]?.optionIds ?? []).includes(option.id)
            return (
              <label key={option.id} className={isSelected ? 'hoi__pa is-chon' : 'hoi__pa'}>
                <input
                  type={question.inputMode === 'multi' ? 'checkbox' : 'radio'}
                  name={`${cardId}-${question.field}`}
                  checked={isSelected}
                  onChange={() => toggleOption(question, option.id)}
                />
                <span className="hoi__pa-than">
                  <span className="hoi__pa-nhan" style={{ display: 'block' }}>
                    {option.label}
                    {option.exclusive ? <span className="hoi__pa-nhan-phu">{t('chat.exclusiveTag')}</span> : null}
                  </span>
                  {option.hint ? (
                    <span className="hoi__pa-goi-y" style={{ display: 'block' }}>
                      {option.hint}
                    </span>
                  ) : null}
                </span>
              </label>
            )
          })}

          {question.allowCustom ? (
            <div className="hoi__khac">
              <label className="hoi__khac-nhan" htmlFor={`${cardId}-${question.field}-khac`}>
                {t('clarify.customLabel')}
              </label>
              <textarea
                id={`${cardId}-${question.field}-khac`}
                value={selections[question.field]?.custom ?? ''}
                placeholder={t('clarify.customPlaceholder')}
                aria-describedby={`${cardId}-${question.field}-goiy`}
                onChange={(event) => updateCustomText(question.field, event.target.value)}
                onKeyDown={handleTextareaKeyDown}
              />
              <div className="hoi__khac-nhan" id={`${cardId}-${question.field}-goiy`}>
                {t('clarify.customHint')}
              </div>
            </div>
          ) : null}
        </fieldset>
      ))}

      <div className="hoi__nut">
        <Button onClick={handleSubmit} disabled={!canSubmit || disabled}>
          {t('chat.sendAnswers')}
        </Button>
        <Button variant="secondary" onClick={onSkip} disabled={disabled}>
          {t('chat.skipAnswers')}
        </Button>
        {!canSubmit ? <span className="hoi__xong">{t('chat.answersRequired')}</span> : null}
      </div>
    </section>
  )
}
