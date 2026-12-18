import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { useI18n } from '../lib/i18n.tsx'
import type { WebToast } from '../lib/notification-toasts.ts'

type ToastTone = 'info' | 'success' | 'warning' | 'error'

function resolveToastTone(toast: WebToast): ToastTone {
  if ('count' in toast) return 'info'
  if ('severity' in toast) return toast.severity
  return toast.status
}

/** Tone-matched crisp vector icon for floating notification toasts. */
function ToastToneIcon({ tone, summary }: { tone: ToastTone; summary: boolean }): ReactNode {
  if (summary) {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <polygon points="12 2 2 7 12 12 22 7 12 2" />
        <polyline points="2 12 12 17 22 12" />
        <polyline points="2 17 12 22 22 17" />
      </svg>
    )
  }
  if (tone === 'success') {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M20 6 9 17l-5-5" />
      </svg>
    )
  }
  if (tone === 'warning') {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0Z" />
        <line x1="12" y1="9" x2="12" y2="13" />
        <line x1="12" y1="17" x2="12.01" y2="17" />
      </svg>
    )
  }
  if (tone === 'error') {
    return (
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="10" />
        <line x1="15" y1="9" x2="9" y2="15" />
        <line x1="9" y1="9" x2="15" y2="15" />
      </svg>
    )
  }
  return (
    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9" />
      <path d="M10 21h4" />
    </svg>
  )
}

/** Manual popover puts the host above native dialogs without stealing form focus. */
export function SettingsToastView({
  toast,
  dismiss,
  view,
  queuedCount = 0,
  exiting = false,
  paused = false,
  durationMs = 8000,
  onPauseChange,
}: {
  toast: WebToast
  dismiss: () => void
  view: () => void
  queuedCount?: number
  exiting?: boolean
  paused?: boolean
  durationMs?: number
  onPauseChange?: (paused: boolean) => void
}): ReactNode {
  const { t } = useI18n()
  const ref = useRef<HTMLDivElement>(null)
  const [container, setContainer] = useState<HTMLElement>(() => document.body)

  useEffect(() => {
    let current: HTMLElement = document.body
    const sync = (records: MutationRecord[] = []) => {
      const opened = records.filter((record) => record.type === 'attributes' && record.target instanceof HTMLDialogElement && record.target.open)
      const latest = opened[opened.length - 1]?.target
      const dialogs = document.querySelectorAll<HTMLDialogElement>('dialog[open]')
      if (latest instanceof HTMLDialogElement) current = latest
      else if (!(current instanceof HTMLDialogElement) || !current.isConnected || !current.open) current = dialogs[dialogs.length - 1] ?? document.body
      setContainer(current)
    }
    sync()
    const observer = new MutationObserver(sync)
    observer.observe(document.body, { attributes: true, attributeFilter: ['open'], childList: true, subtree: true })
    return () => observer.disconnect()
  }, [])

  useEffect(() => {
    const node = ref.current
    try { node?.showPopover?.() } catch { /* Older browsers still render the portal. */ }
    return () => { try { node?.hidePopover?.() } catch { /* Portal target may have unmounted. */ } }
  }, [toast.id, container])

  const tone = resolveToastTone(toast)
  const isSummary = 'count' in toast
  const isAlert = ('severity' in toast && toast.severity === 'error') || ('status' in toast && toast.status === 'error')
  const eyebrow = isSummary
    ? t('notifications.title')
    : 'severity' in toast
      ? t(`notifications.severity.${toast.severity}`)
      : t(`notifications.severity.${toast.status}`)

  const toastClasses = [
    'notification-toast',
    `notification-toast--${tone}`,
    exiting ? 'notification-toast--exiting' : '',
    paused ? 'notification-toast--paused' : '',
    queuedCount > 0 ? 'notification-toast--stacked' : '',
  ]
    .filter(Boolean)
    .join(' ')

  return createPortal(
    <div
      key={toast.id}
      ref={ref}
      popover="manual"
      className={toastClasses}
      style={{ '--toast-duration': `${durationMs}ms` } as CSSProperties}
      onMouseEnter={() => onPauseChange?.(true)}
      onMouseLeave={() => onPauseChange?.(false)}
      onFocus={() => onPauseChange?.(true)}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget as Node | null)) onPauseChange?.(false)
      }}
    >
      <span className="notification-toast__accent" aria-hidden="true" />
      <div className={`notification-toast__icon notification-toast__icon--${tone}`} aria-hidden="true">
        <ToastToneIcon tone={tone} summary={isSummary} />
      </div>

      <div className="notification-toast__body" role={isAlert ? 'alert' : 'status'}>
        <div className="notification-toast__header">
          <span className={`notification-toast__eyebrow notification-toast__eyebrow--${tone}`}>{eyebrow}</span>
          {queuedCount > 0 ? (
            <span className="notification-toast__queue">{t('notifications.queuedMore', { count: queuedCount })}</span>
          ) : null}
        </div>

        {isSummary ? (
          <>
            <strong className="notification-toast__title">{t('notifications.moreReceived', { count: toast.count })}</strong>
            <p className="notification-toast__text">{t('notifications.moreReceivedHelp')}</p>
          </>
        ) : 'title' in toast ? (
          <>
            <strong className="notification-toast__title">{toast.title}</strong>
            {toast.body ? <p className="notification-toast__text">{toast.body}</p> : null}
          </>
        ) : (
          <strong className="notification-toast__title">
            {t(`notifications.settings.${toast.status}`, { operation: t(`notifications.operation.${toast.operation}`) })}
          </strong>
        )}

        <div className="notification-toast__actions">
          <button type="button" className="notification-toast__action" onClick={view}>
            <span>{t('notifications.viewInbox')}</span>
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
              <path d="M5 12h14M13 5l7 7-7 7" />
            </svg>
          </button>
        </div>
      </div>

      <button type="button" className="notification-toast__close" onClick={dismiss} aria-label={t('common.close')}>
        <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
          <path d="M18 6 6 18M6 6l12 12" />
        </svg>
      </button>

      <div className="notification-toast__progress" aria-hidden="true">
        <div className="notification-toast__progress-fill" />
      </div>
    </div>,
    container,
  )
}
