import { useCallback, useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react'
import type { NotificationSeverity } from '@marketing-agent/shared'
import { NotificationController, safeNotificationLink, type NotificationPreferences, type NotificationState } from '../lib/notifications.ts'
import { useI18n } from '../lib/i18n.tsx'
import { Dialog } from './Dialog.tsx'
import { SettingsToastView } from './NotificationToast.tsx'
import { registerSettingsNotificationHost } from '../lib/settings-notifications.ts'
import { enqueueToast, notificationToast, type WebToast } from '../lib/notification-toasts.ts'
import { handleAppLinkClick, navigateTo } from '../lib/router.ts'

const TOAST_DURATION_MS = 8000
const TOAST_EXIT_MS = 210

type PanelTab = 'inbox' | 'settings'
type InboxFilter = 'all' | 'unread'

function browserSupported(): boolean { return typeof Notification !== 'undefined' && window.isSecureContext }
function optInKey(userId: string, companyId: string): string { return `ma.notifications:${userId}:${companyId}` }
function readOptIn(key: string): boolean {
  try { return browserSupported() && Notification.permission === 'granted' && localStorage.getItem(key) === 'true' } catch { return false }
}

/** Compact severity glyph rendered alongside each notification item in the drawer. */
function SeverityIcon({ severity }: { severity: NotificationSeverity }): ReactNode {
  if (severity === 'error') {
    return (
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <circle cx="12" cy="12" r="10" />
        <line x1="15" y1="9" x2="9" y2="15" />
        <line x1="9" y1="9" x2="15" y2="15" />
      </svg>
    )
  }
  if (severity === 'warning') {
    return (
      <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
        <path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0Z" />
        <line x1="12" y1="9" x2="12" y2="13" />
        <line x1="12" y1="17" x2="12.01" y2="17" />
      </svg>
    )
  }
  return (
    <svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
      <circle cx="12" cy="12" r="10" />
      <line x1="12" y1="16" x2="12" y2="12" />
      <line x1="12" y1="8" x2="12.01" y2="8" />
    </svg>
  )
}

/** Remounted on company/user changes so no old inbox or pending permission result can leak. */
export function NotificationBell({ companyId, userId }: { companyId: string; userId: string }): ReactNode {
  const { t, locale, formatDateTime, translateError } = useI18n()
  const [open, setOpen] = useState(false)
  const [tab, setTab] = useState<PanelTab>('inbox')
  const [filter, setFilter] = useState<InboxFilter>('all')
  const [toasts, setToasts] = useState<WebToast[]>([])
  const [visible, setVisible] = useState(() => document.visibilityState === 'visible')
  const [toastPaused, setToastPaused] = useState(false)
  const [toastExiting, setToastExiting] = useState(false)
  const [ringing, setRinging] = useState(false)
  const toast = toasts[0]

  const [state, setState] = useState<NotificationState>({ items: [], count: 0, nextCursor: null, preferences: null, loading: true, error: null })
  const key = optInKey(userId, companyId)
  const [browserEnabled, setBrowserEnabled] = useState(() => readOptIn(key))
  const [permission, setPermission] = useState<NotificationPermission | 'unsupported'>(() => browserSupported() ? Notification.permission : 'unsupported')
  const [permissionPending, setPermissionPending] = useState(false)
  const controller = useRef<NotificationController | null>(null)
  const mounted = useRef(false)
  const remainingRef = useRef(TOAST_DURATION_MS)
  const exitTimerRef = useRef<ReturnType<typeof setTimeout> | undefined>(undefined)
  const prevCountRef = useRef(0)

  const dismissToastImmediate = useCallback(() => {
    clearTimeout(exitTimerRef.current)
    exitTimerRef.current = undefined
    setToastExiting(false)
    setToastPaused(false)
    setToasts((queue) => queue.slice(1))
  }, [])

  const dismissToast = useCallback(() => {
    if (exitTimerRef.current) return
    setToastExiting(true)
    exitTimerRef.current = setTimeout(() => {
      exitTimerRef.current = undefined
      setToastExiting(false)
      setToastPaused(false)
      setToasts((queue) => queue.slice(1))
    }, TOAST_EXIT_MS)
  }, [])

  useEffect(() => {
    mounted.current = true
    let active = true
    const desktop = new Set<Notification>()
    const current = new NotificationController(companyId, setState, (item) => {
      if (!browserSupported() || Notification.permission !== 'granted') return
      const notification = new Notification(item.title, { body: item.body, tag: `${companyId}:${item.id}` })
      desktop.add(notification)
      notification.onclose = () => desktop.delete(notification)
      notification.onclick = () => {
        if (!active) { notification.close(); return }
        window.focus()
        const link = safeNotificationLink(item.link)
        if (link) navigateTo(link)
        notification.close()
      }
    }, undefined, (item) => setToasts((queue) => enqueueToast(queue, notificationToast(item))),
    (count) => setToasts((queue) => enqueueToast(queue, { id: `hidden:${Date.now()}`, count })))
    const scope = new AbortController()
    const unregister = registerSettingsNotificationHost({ userId, companyId, signal: scope.signal,
      toast: (event) => setToasts((queue) => enqueueToast(queue, event)), persisted: (item) => current.acceptSelf(item) })
    controller.current = current
    current.setBrowserEnabled(readOptIn(key))
    current.setVisible(document.visibilityState === 'visible')
    current.start()
    const onFocus = () => {
      const nextVisible = document.visibilityState === 'visible'
      setVisible(nextVisible)
      current.setVisible(nextVisible)
      if (nextVisible) void current.refresh()
    }
    window.addEventListener('focus', onFocus)
    window.addEventListener('online', onFocus)
    document.addEventListener('visibilitychange', onFocus)
    return () => {
      mounted.current = false
      active = false
      clearTimeout(exitTimerRef.current)
      unregister()
      scope.abort()
      for (const notification of desktop) notification.close()
      current.stop()
      controller.current = null
      window.removeEventListener('focus', onFocus)
      window.removeEventListener('online', onFocus)
      document.removeEventListener('visibilitychange', onFocus)
    }
  }, [companyId, userId, key])

  useEffect(() => { void controller.current?.refresh() }, [locale])

  // Reset per-toast countdown and animation flags whenever the active toast changes.
  useEffect(() => {
    clearTimeout(exitTimerRef.current)
    exitTimerRef.current = undefined
    remainingRef.current = TOAST_DURATION_MS
    setToastPaused(false)
    setToastExiting(false)
  }, [toast?.id])

  // Pause-aware auto-dismiss timer for the currently visible toast.
  useEffect(() => {
    if (!toast || !visible || toastPaused || toastExiting) return
    const startedAt = Date.now()
    const timer = setTimeout(() => { dismissToast() }, Math.max(0, remainingRef.current))
    return () => {
      clearTimeout(timer)
      remainingRef.current = Math.max(0, remainingRef.current - (Date.now() - startedAt))
    }
  }, [toast?.id, visible, toastPaused, toastExiting, dismissToast])

  // Trigger a brief bell swing micro-animation whenever unread count increases.
  useEffect(() => {
    if (state.count > prevCountRef.current) {
      setRinging(true)
      const ringTimer = setTimeout(() => setRinging(false), 750)
      prevCountRef.current = state.count
      return () => clearTimeout(ringTimer)
    }
    prevCountRef.current = state.count
  }, [state.count])

  async function toggleBrowser(): Promise<void> {
    if (browserEnabled) {
      setBrowserEnabled(false)
      controller.current?.setBrowserEnabled(false)
      try { localStorage.removeItem(key) } catch { /* in-memory opt-in still works */ }
      return
    }
    if (!browserSupported()) return
    setPermissionPending(true)
    try {
      // Only called directly by a click; never request permission in an effect or poll.
      const result = await Notification.requestPermission()
      if (!mounted.current) return
      setPermission(result)
      const enabled = result === 'granted'
      setBrowserEnabled(enabled)
      controller.current?.setBrowserEnabled(enabled)
      if (enabled) { try { localStorage.setItem(key, 'true') } catch { /* in-memory opt-in */ } }
    } catch { if (mounted.current) setPermission('denied') }
    finally { if (mounted.current) setPermissionPending(false) }
  }

  function togglePreference(name: keyof NotificationPreferences): void {
    if (!state.preferences) return
    void controller.current?.savePreferences({ ...state.preferences, [name]: !state.preferences[name] })
  }

  const visibleItems = filter === 'unread' ? state.items.filter((item) => !item.readAt) : state.items

  const bellClasses = [
    'notification-bell',
    open ? 'notification-bell--open' : '',
    state.count > 0 ? 'notification-bell--has-unread' : '',
    ringing ? 'notification-bell--ringing' : '',
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <>
      {toast && visible ? (
        <SettingsToastView
          toast={toast}
          dismiss={dismissToast}
          view={() => {
            dismissToastImmediate()
            setTab('inbox')
            setOpen(true)
            void controller.current?.refresh()
          }}
          queuedCount={Math.max(0, toasts.length - 1)}
          exiting={toastExiting}
          paused={toastPaused}
          durationMs={TOAST_DURATION_MS}
          onPauseChange={setToastPaused}
        />
      ) : null}

      <button
        type="button"
        className={bellClasses}
        aria-label={t('notifications.bell', { count: state.count })}
        aria-haspopup="dialog" aria-expanded={open}
        onClick={() => {
          setTab('inbox')
          setOpen(true)
          void controller.current?.refresh()
        }}
      >
        <svg className="notification-bell__icon" width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
          <path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9" />
          <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
        </svg>
        {state.count > 0 ? (
          <span className="notification-badge" aria-hidden="true">
            {state.count > 99 ? '99+' : state.count}
          </span>
        ) : null}
      </button>

      <Dialog
        open={open}
        title={t('notifications.title')}
        onClose={() => setOpen(false)}
        dialogClassName="ht--notifications"
      >
        <div className="notification-center">
          {/* Segmented top navigation: Inbox vs Preferences */}
          <div className="notification-tabs" role="tablist" aria-label={t('notifications.title')}>
            <button
              type="button"
              role="tab"
              aria-selected={tab === 'inbox'}
              className={tab === 'inbox' ? 'notification-tab notification-tab--active' : 'notification-tab'}
              onClick={() => setTab('inbox')}
            >
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <polyline points="22 12 16 12 14 15 10 15 8 12 2 12" />
                <path d="M5.45 5.11 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.45-6.89A2 2 0 0 0 16.76 4H7.24a2 2 0 0 0-1.79 1.11z" />
              </svg>
              <span>{t('notifications.tab.inbox')}</span>
              {state.count > 0 ? <span className="notification-tab__pill">{state.count > 99 ? '99+' : state.count}</span> : null}
            </button>

            <button
              type="button"
              role="tab"
              aria-selected={tab === 'settings'}
              className={tab === 'settings' ? 'notification-tab notification-tab--active' : 'notification-tab'}
              onClick={() => setTab('settings')}
            >
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <circle cx="12" cy="12" r="3" />
                <path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1Z" />
              </svg>
              <span>{t('notifications.tab.settings')}</span>
            </button>
          </div>

          {state.error ? (
            <div className="thong-bao thong-bao--loi notification-error" role="alert">
              <p className="notification-error__text">{translateError(state.error)}</p>
              <button
                type="button"
                className="btn btn--phu btn--nho"
                disabled={state.loading}
                onClick={() => void controller.current?.refresh()}
              >
                {t('common.retry')}
              </button>
            </div>
          ) : null}

          {tab === 'inbox' ? (
            <div className="notification-panel" key="panel-inbox">
              <div className="notification-toolbar">
                <div className="notification-filters" role="group" aria-label={t('notifications.title')}>
                  <button
                    type="button"
                    className={filter === 'all' ? 'notification-filter notification-filter--active' : 'notification-filter'}
                    aria-pressed={filter === 'all'}
                    onClick={() => setFilter('all')}
                  >
                    {t('notifications.filter.all')}
                  </button>
                  <button
                    type="button"
                    className={filter === 'unread' ? 'notification-filter notification-filter--active' : 'notification-filter'}
                    aria-pressed={filter === 'unread'}
                    onClick={() => setFilter('unread')}
                  >
                    <span>{t('notifications.filter.unread')}</span>
                    {state.count > 0 ? (
                      <span className="notification-filter__count">{state.count > 99 ? '99+' : state.count}</span>
                    ) : null}
                  </button>
                </div>

                <div className="notification-toolbar__right">
                  <span className="notification-unread-status" role="status">
                    {t('notifications.unread', { count: state.count })}
                  </span>
                  <button
                    type="button"
                    className="btn btn--phu btn--nho notification-readall"
                    disabled={state.loading || state.count === 0 || !state.items.length}
                    onClick={() => {
                      const through = state.items.reduce(
                        (latest, item) => (item.createdAt > latest ? item.createdAt : latest),
                        state.items[0]!.createdAt,
                      )
                      void controller.current?.readAll(through)
                    }}
                  >
                    <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                      <path d="M18 6 7 17l-5-5" />
                      <path d="m22 10-7.5 7.5L13 16" />
                    </svg>
                    <span>{t('notifications.readAll')}</span>
                  </button>
                </div>
              </div>

              <section aria-label={t('notifications.title')} aria-busy={state.loading}>
                {state.loading && state.items.length === 0 ? (
                  <div className="notification-skeletons" role="status" aria-label={t('common.loading')}>
                    <span className="notification-sr-only">{t('common.loading')}</span>
                    {[0, 1, 2].map((index) => (
                      <div key={index} className="notification-skeleton">
                        <div className="notification-skeleton__avatar" />
                        <div className="notification-skeleton__lines">
                          <span className="notification-skeleton__line notification-skeleton__line--short" />
                          <span className="notification-skeleton__line notification-skeleton__line--title" />
                          <span className="notification-skeleton__line" />
                        </div>
                      </div>
                    ))}
                  </div>
                ) : null}

                {!state.loading && !state.error && visibleItems.length === 0 ? (
                  <div className="notification-empty">
                    <div className="notification-empty__halo" aria-hidden="true">
                      <svg width="26" height="26" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round">
                        <path d="M18 8a6 6 0 0 0-12 0c0 7-3 7-3 9h18c0-2-3-2-3-9" />
                        <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
                      </svg>
                    </div>
                    <p className="notification-empty__title">
                      {filter === 'unread' && state.items.length > 0
                        ? t('notifications.emptyUnread')
                        : t('notifications.empty')}
                    </p>
                    <p className="notification-empty__hint">{t('notifications.emptyHint')}</p>
                  </div>
                ) : null}

                {visibleItems.length > 0 ? (
                  <ul className="notification-list">
                    {visibleItems.map((item, index) => {
                      const link = safeNotificationLink(item.link)
                      const isUnread = !item.readAt
                      const itemClasses = [
                        'notification-item',
                        `notification-item--${item.severity}`,
                        isUnread ? 'notification-item--unread' : 'notification-item--read',
                      ].join(' ')
                      return (
                        <li
                          key={item.id}
                          className={itemClasses}
                          style={{ '--item-index': Math.min(index, 8) } as CSSProperties}
                        >
                          <div className={`notification-item__icon notification-item__icon--${item.severity}`} aria-hidden="true">
                            <SeverityIcon severity={item.severity} />
                          </div>

                          <div className="notification-item__content">
                            <div className="notification-meta">
                              <span className={`notification-severity notification-severity--${item.severity}`}>
                                {t(`notifications.severity.${item.severity}`)}
                              </span>
                              <time dateTime={item.createdAt}>{formatDateTime(item.createdAt)}</time>
                              <span className={isUnread ? 'notification-state notification-state--unread' : 'notification-state'}>
                                {isUnread ? <span className="notification-dot" aria-hidden="true" /> : null}
                                {t(item.readAt ? 'notifications.read' : 'notifications.notRead')}
                              </span>
                            </div>

                            <h3 className="notification-item__title">{item.title}</h3>
                            {item.body ? <p className="notification-item__body">{item.body}</p> : null}

                            {link || isUnread ? (
                              <div className="notification-actions">
                                {link ? (
                                  <a
                                    href={link}
                                    className="notification-link"
                                    onClick={handleAppLinkClick(link, () => {
                                      if (!item.readAt) void controller.current?.read(item.id)
                                      setOpen(false)
                                    })}
                                  >
                                    <span>{t('notifications.open')}</span>
                                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                                      <path d="M5 12h14M13 5l7 7-7 7" />
                                    </svg>
                                  </a>
                                ) : null}
                                {isUnread ? (
                                  <button
                                    type="button"
                                    className="btn btn--phu btn--nho notification-mark-read"
                                    disabled={state.loading}
                                    onClick={() => void controller.current?.read(item.id)}
                                  >
                                    <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.3" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                                      <path d="M20 6 9 17l-5-5" />
                                    </svg>
                                    <span>{t('notifications.markRead')}</span>
                                  </button>
                                ) : null}
                              </div>
                            ) : null}
                          </div>
                        </li>
                      )
                    })}
                  </ul>
                ) : null}

                {state.nextCursor ? (
                  <button
                    type="button"
                    className="btn btn--phu btn--rong notification-load-more"
                    disabled={state.loading}
                    onClick={() => void controller.current?.loadMore()}
                  >
                    {t('notifications.loadMore')}
                  </button>
                ) : null}
              </section>
            </div>
          ) : (
            <div className="notification-panel notification-settings" key="panel-settings">
              <fieldset className="notification-preferences" disabled={state.loading || !state.preferences}>
                <legend className="notification-section-title">{t('notifications.preferences')}</legend>
                <div className="notification-switch-list">
                  {(['agent', 'actionRequired', 'budget'] as const).map((name) => {
                    const checked = state.preferences?.[name] ?? false
                    return (
                      <label key={name} className="notification-switch">
                        <span className="notification-switch__label">{t(`notifications.preference.${name}`)}</span>
                        <span className="notification-switch__control">
                          <input
                            type="checkbox"
                            className="notification-switch__input"
                            checked={checked}
                            onChange={() => togglePreference(name)}
                          />
                          <span className="notification-switch__track" aria-hidden="true">
                            <span className="notification-switch__thumb" />
                          </span>
                        </span>
                      </label>
                    )
                  })}
                </div>
              </fieldset>

              <section className="notification-browser" aria-label={t('notifications.browser')}>
                <div className="notification-browser__head">
                  <div className="notification-browser__icon" aria-hidden="true">
                    <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round">
                      <rect x="2" y="3" width="20" height="14" rx="2" />
                      <line x1="8" y1="21" x2="16" y2="21" />
                      <line x1="12" y1="17" x2="12" y2="21" />
                    </svg>
                  </div>
                  <div>
                    <h3 className="notification-section-title">{t('notifications.browser')}</h3>
                    <p className="notification-browser__help">{t('notifications.browserHelp')}</p>
                  </div>
                </div>

                <div className="notification-browser__footer">
                  <button
                    type="button"
                    className={browserEnabled ? 'btn btn--phu btn--nho' : 'btn btn--nho'}
                    aria-pressed={browserEnabled}
                    disabled={permissionPending || permission === 'unsupported' || (!browserEnabled && permission === 'denied')}
                    onClick={() => void toggleBrowser()}
                  >
                    {t(browserEnabled ? 'notifications.browserDisable' : 'notifications.browserEnable')}
                  </button>
                </div>

                {permission === 'denied' ? (
                  <p className="notification-browser__note notification-browser__note--warn" role="status">
                    {t('notifications.browserDenied')}
                  </p>
                ) : null}
                {permission === 'unsupported' ? (
                  <p className="notification-browser__note">{t('notifications.browserUnsupported')}</p>
                ) : null}
              </section>
            </div>
          )}
        </div>
      </Dialog>
    </>
  )
}
