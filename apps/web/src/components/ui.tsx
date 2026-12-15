/**
 * Shared UI primitives.
 *
 * We intentionally avoid an external UI component library: the set of required
 * primitives is small (buttons, inputs, cards, badges, alerts), and every added
 * library increases maintenance overhead for self-hosted deployments. Each
 * component here owns a single visual responsibility and remains stateless so
 * screens can compose them freely.
 */
import { useEffect, useId, useState, type ChangeEvent, type ReactNode, type RefObject } from 'react'
import { useI18n } from '../lib/i18n.tsx'

/**
 * Outer page container wrapping a screen.
 *
 * `fullHeight` is used for screens that must occupy the remaining viewport
 * height (such as the chat screen): it adds the `the--cao-day` class so inner
 * content scrolls independently while keeping the composer pinned in view.
 */
export function PageContainer({
  children,
  wide = false,
  fullHeight = false,
}: {
  children: ReactNode
  wide?: boolean
  fullHeight?: boolean
}): ReactNode {
  const className = ['the', wide ? 'the--rong' : '', fullHeight ? 'the--cao-day' : ''].filter(Boolean).join(' ')
  return <div className={className}>{children}</div>
}

/** Top-level screen heading with an optional subtitle description. */
export function PageHeader({ children, description }: { children: ReactNode; description?: ReactNode }): ReactNode {
  return (
    <>
      <h1 className="the__tieu-de">{children}</h1>
      {description ? <p className="the__mo-ta">{description}</p> : null}
    </>
  )
}

/** Surface container with an optional header title, subtitle, and trailing action. */
export function Card({
  children,
  title,
  subtitle,
  action,
}: {
  children?: ReactNode
  title?: ReactNode
  subtitle?: ReactNode
  action?: ReactNode
}): ReactNode {
  return (
    <section className="card">
      {(title || action) && (
        <header className="hang" style={{ justifyContent: 'space-between', marginBottom: subtitle ? 0 : 12 }}>
          <div>
            {title ? <h2 className="card__tieu-de">{title}</h2> : null}
            {subtitle ? <p className="card__phu">{subtitle}</p> : null}
          </div>
          {action}
        </header>
      )}
      {children}
    </section>
  )
}

/** Visual variants supported by {@link Button}. */
export type ButtonVariant = 'primary' | 'secondary' | 'danger'

/** Standard action button supporting loading, size, width, and ARIA attributes. */
export function Button({
  children,
  onClick,
  disabled,
  loading,
  variant = 'primary',
  small = false,
  fullWidth = false,
  type = 'button',
  title,
  buttonRef,
  ariaExpanded,
  ariaHasPopup,
  ariaControls,
  ariaLabel,
  className,
}: {
  children: ReactNode
  onClick?: () => void
  disabled?: boolean
  loading?: boolean
  variant?: ButtonVariant
  small?: boolean
  fullWidth?: boolean
  type?: 'button' | 'submit'
  title?: string
  /**
   * Ref to the underlying `<button>` element.
   *
   * Buttons that open floating surfaces (popovers, menus) need to exclude
   * themselves when handling outside clicks without wrapping the button in an
   * extra `div`.
   */
  buttonRef?: RefObject<HTMLButtonElement | null>
  ariaExpanded?: boolean
  ariaHasPopup?: boolean
  ariaControls?: string
  ariaLabel?: string
  className?: string
}): ReactNode {
  const classes = [
    'btn',
    variant === 'secondary' ? 'btn--phu' : variant === 'danger' ? 'btn--nguy-hiem' : '',
    small ? 'btn--nho' : '',
    fullWidth ? 'btn--rong' : '',
    className ?? '',
  ]
    .filter(Boolean)
    .join(' ')
  return (
    <button
      ref={buttonRef}
      className={classes}
      onClick={onClick}
      disabled={disabled || loading}
      type={type}
      title={title}
      // Only attach ARIA attributes when explicitly supplied so regular buttons
      // do not emit redundant attributes for screen readers.
      {...(ariaLabel === undefined ? {} : { 'aria-label': ariaLabel })}
      {...(ariaExpanded === undefined ? {} : { 'aria-expanded': ariaExpanded })}
      {...(ariaHasPopup ? { 'aria-haspopup': true as const } : {})}
      {...(ariaControls ? { 'aria-controls': ariaControls } : {})}
    >
      {loading ? <span className="dang-tai" aria-hidden /> : null}
      {children}
    </button>
  )
}

/** Labeled form field wrapper with optional helper hint text. */
export function FormField({
  label,
  children,
  hint,
}: {
  label: ReactNode
  children: ReactNode
  hint?: ReactNode
}): ReactNode {
  return (
    <div className="truong">
      <label className="nhan">{label}</label>
      {children}
      {hint ? <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>{hint}</div> : null}
    </div>
  )
}

/** Single-line text or password input with an accessible show/hide toggle for secrets. */
export function TextInput({
  value,
  onChange,
  placeholder,
  type = 'text',
  disabled,
  autoFocus,
  visibilityResetKey,
}: {
  value: string
  onChange: (value: string) => void
  placeholder?: string
  type?: string
  disabled?: boolean
  autoFocus?: boolean
  /** Change this key when opening/closing a mounted form so password reveal resets. */
  visibilityResetKey?: string | number | boolean | null
}): ReactNode {
  const { t } = useI18n()
  const inputId = useId()
  const [revealed, setRevealed] = useState(false)
  const isPassword = type === 'password'
  useEffect(() => { setRevealed(false) }, [type, visibilityResetKey])
  useEffect(() => { if (value.length === 0 || disabled) setRevealed(false) }, [value, disabled])
  const input = (
    <input
      id={inputId}
      className="o-nhap"
      type={isPassword && revealed ? 'text' : type}
      value={value}
      placeholder={placeholder}
      disabled={disabled}
      autoFocus={autoFocus}
      onChange={(event: ChangeEvent<HTMLInputElement>) => onChange(event.target.value)}
    />
  )
  if (!isPassword) return input
  return (
    <div className="o-mat-khau">
      {input}
      <button
        type="button"
        className="o-mat-khau__nut"
        disabled={disabled}
        aria-label={t(revealed ? 'common.hidePassword' : 'common.showPassword')}
        aria-controls={inputId}
        aria-pressed={revealed}
        onClick={() => setRevealed((previous) => !previous)}
      >
        {t(revealed ? 'common.hideSecret' : 'common.showSecret')}
      </button>
    </div>
  )
}

/** Controlled dropdown select input. */
export function SelectInput({
  value,
  onChange,
  options,
  disabled,
  ariaLabel,
}: {
  value: string
  onChange: (value: string) => void
  options: readonly { readonly value: string; readonly label: string }[]
  disabled?: boolean
  ariaLabel?: string
}): ReactNode {
  return (
    <select
      className="o-chon"
      aria-label={ariaLabel}
      value={value}
      disabled={disabled}
      onChange={(event: ChangeEvent<HTMLSelectElement>) => onChange(event.target.value)}
    >
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  )
}

/** Controlled multi-line textarea input. */
export function TextAreaInput({
  value,
  onChange,
  rows,
  placeholder,
  disabled,
}: {
  value: string
  onChange: (value: string) => void
  rows?: number
  placeholder?: string
  disabled?: boolean
}): ReactNode {
  return (
    <textarea
      className="o-van-ban"
      value={value}
      rows={rows}
      placeholder={placeholder}
      disabled={disabled}
      onChange={(event: ChangeEvent<HTMLTextAreaElement>) => onChange(event.target.value)}
    />
  )
}

/** Semantic tones supported by {@link Badge}. */
export type BadgeTone = 'muted' | 'success' | 'warning' | 'error' | 'primary'

const BADGE_CLASS: Readonly<Record<BadgeTone, string>> = {
  muted: 'badge badge--mo',
  success: 'badge badge--thanh-cong',
  warning: 'badge badge--canh-bao',
  error: 'badge badge--loi',
  primary: 'badge',
}

/** Compact inline status badge. */
export function Badge({
  children,
  tone = 'muted',
}: {
  children: ReactNode
  tone?: BadgeTone
}): ReactNode {
  return <span className={BADGE_CLASS[tone]}>{children}</span>
}

/** Semantic tones supported by {@link Alert}. */
export type AlertTone = 'info' | 'error' | 'warning' | 'success'

const ALERT_CLASS: Readonly<Record<AlertTone, string>> = {
  info: 'thong-bao thong-bao--thong-tin',
  error: 'thong-bao thong-bao--loi',
  warning: 'thong-bao thong-bao--canh-bao',
  success: 'thong-bao thong-bao--thanh-cong',
}

/** Inline notification banner for informational, success, warning, or error messages. */
export function Alert({
  children,
  tone = 'info',
}: {
  children: ReactNode
  tone?: AlertTone
}): ReactNode {
  return <div className={ALERT_CLASS[tone]}>{children}</div>
}

/** Centered loading indicator with a localized default label. */
export function LoadingSpinner({ label }: { label?: string }): ReactNode {
  // Default label must come from the i18n catalog so English screens that omit
  // a custom label do not fall back to a hardcoded string.
  const { t } = useI18n()
  return (
    <div className="trong">
      <span className="dang-tai" /> <span style={{ marginLeft: 8 }}>{label ?? t('common.loading')}</span>
    </div>
  )
}

/** Placeholder container rendered when a list or section has no items. */
export function EmptyState({ children }: { children: ReactNode }): ReactNode {
  return <div className="trong">{children}</div>
}

/** Semantic accent tones supported by {@link StatCard}. */
export type StatCardTone = 'success' | 'warning' | 'error'

/** KPI summary card displaying a label, metric value, and optional description. */
export function StatCard({
  label,
  value,
  description,
  tone,
}: {
  label: ReactNode
  value: ReactNode
  description?: ReactNode
  tone?: StatCardTone
}): ReactNode {
  const color =
    tone === 'success'
      ? 'var(--mau-thanh-cong)'
      : tone === 'warning'
        ? 'var(--mau-canh-bao)'
        : tone === 'error'
          ? 'var(--mau-loi)'
          : 'var(--mau-chinh-dam)'
  return (
    <div className="card">
      <div style={{ fontSize: 12, textTransform: 'uppercase', letterSpacing: '0.04em', color: 'var(--mau-chu-mo)' }}>
        {label}
      </div>
      <div className="so" style={{ fontSize: 24, fontWeight: 700, color, marginTop: 2 }}>
        {value}
      </div>
      {description ? <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{description}</div> : null}
    </div>
  )
}
