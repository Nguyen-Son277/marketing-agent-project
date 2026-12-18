/**
 * Shared modal dialog components.
 *
 * Uses the native HTML `<dialog>` element with `showModal()` instead of a custom
 * overlay so focus trapping via `Tab`, dismissal via `Esc`, backdrop inertness,
 * and screen-reader dialog semantics work consistently across browsers.
 *
 * Always check `dialog.open` before calling `showModal()`, because calling it
 * on an already-open dialog throws a runtime exception.
 */
import { useEffect, useId, useRef, type ReactNode } from 'react'
import { useI18n } from '../lib/i18n.tsx'
import { Button } from './ui.tsx'

/** Accessible modal dialog built on the native `<dialog>` element. */
export function Dialog({
  open,
  title,
  onClose,
  children,
  footer,
  wide = false,
  dialogClassName,
}: {
  open: boolean
  title: string
  /** Invoked whenever the dialog closes via close button, `Esc`, or backdrop click. */
  onClose: () => void
  children: ReactNode
  /** Optional sticky footer region, typically containing action buttons. */
  footer?: ReactNode
  /** Expands dialog width for wider tables or long lists. */
  wide?: boolean
  /** Optional modifier class appended to the `<dialog>` element (e.g. drawer layout). */
  dialogClassName?: string
}): ReactNode {
  const { t } = useI18n()
  const ref = useRef<HTMLDialogElement>(null)
  const titleId = useId()

  useEffect(() => {
    const dialog = ref.current
    if (!dialog) return
    // Guard with `dialog.open`: calling `showModal()` when already open throws.
    if (open && !dialog.open) dialog.showModal()
    else if (!open && dialog.open) dialog.close()
  }, [open])

  /**
   * Lock background page scrolling while the dialog is open.
   *
   * Native `<dialog>` blocks pointer/keyboard interaction behind the backdrop
   * but does not prevent wheel scrolling of `document.body`.
   */
  useEffect(() => {
    if (!open) return
    const previousOverflow = document.body.style.overflow
    document.body.style.overflow = 'hidden'
    return () => {
      document.body.style.overflow = previousOverflow
    }
  }, [open])

  const classes = [wide ? 'ht ht--rong' : 'ht', dialogClassName].filter(Boolean).join(' ')

  return (
    <dialog
      ref={ref}
      className={classes}
      aria-labelledby={titleId}
      // Native `close` fires for `Esc`, close button, and backdrop clicks alike.
      onClose={onClose}
      // Clicking directly on the `<dialog>` element means clicking the backdrop.
      onClick={(event) => {
        if (event.target === ref.current) ref.current?.close()
      }}
    >
      <div className="ht__hop">
        <header className="ht__dau">
          <h2 className="ht__tieu-de" id={titleId}>
            {title}
          </h2>
          <button
            type="button"
            className="ht__dong"
            onClick={() => ref.current?.close()}
            aria-label={t('common.close')}
            title={t('common.close')}
          >
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" aria-hidden="true">
              <path d="M18 6 6 18M6 6l12 12" />
            </svg>
          </button>
        </header>

        <div className="ht__than">{children}</div>

        {footer ? <footer className="ht__chan">{footer}</footer> : null}
      </div>
    </dialog>
  )
}

/**
 * Confirmation dialog for destructive or irreversible user actions.
 *
 * Replaces `window.confirm` so confirmations stay themed, properly localized,
 * and non-blocking for background work in the browser tab.
 */
export function ConfirmDialog({
  open,
  title,
  description,
  confirmLabel,
  danger = true,
  busy = false,
  onConfirm,
  onCancel,
}: {
  open: boolean
  title: string
  description: string
  confirmLabel: string
  danger?: boolean
  busy?: boolean
  onConfirm: () => void
  onCancel: () => void
}): ReactNode {
  const { t } = useI18n()
  return (
    <Dialog
      open={open}
      title={title}
      onClose={onCancel}
      footer={
        <>
          <Button variant="secondary" small onClick={onCancel} disabled={busy}>
            {t('common.cancel')}
          </Button>
          <Button variant={danger ? 'danger' : 'primary'} small onClick={onConfirm} loading={busy}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      <p style={{ margin: 0, fontSize: 14, lineHeight: 1.55 }}>{description}</p>
    </Dialog>
  )
}
