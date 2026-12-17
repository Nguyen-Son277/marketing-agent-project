/**
 * Customer Email Replies Inbox (IMAP) — read-only mailbox sync, on-demand AI reply analysis,
 * agent handoffs, and confirmation-gated SMTP replies.
 */
import { useCallback, useEffect, useMemo, useState, type ReactNode } from 'react'
import {
  INBOUND_EMAIL_INTENTS,
  INBOUND_EMAIL_SENTIMENTS,
  INBOUND_EMAIL_STATUSES,
  type EmailInboxStatusResponse,
  type InboundEmailDetail,
  type InboundEmailIntent,
  type InboundEmailPriority,
  type InboundEmailSentiment,
  type InboundEmailStatus,
  type InboundEmailView,
} from '@marketing-agent/shared'
import type { MessageKey } from '@marketing-agent/i18n'
import { api, ApiError } from '../lib/api.ts'
import { saveChatPrefill } from '../lib/handoff.ts'
import { useI18n } from '../lib/i18n.tsx'
import { getRouteSearchParams, navigateTo } from '../lib/router.ts'
import { useSession } from '../lib/session.tsx'
import type { RouteId } from '../Shell.tsx'
import { ConfirmDialog } from '../components/Dialog.tsx'
import {
  Alert,
  Badge,
  Button,
  Card,
  EmptyState,
  FormField,
  LoadingSpinner,
  PageContainer,
  PageHeader,
  SelectInput,
  TextAreaInput,
  TextInput,
  type BadgeTone,
} from '../components/ui.tsx'

function sentimentTone(sentiment: InboundEmailSentiment | null): BadgeTone {
  if (sentiment === 'positive') return 'success'
  if (sentiment === 'negative' || sentiment === 'urgent') return 'error'
  return 'muted'
}

function priorityTone(priority: InboundEmailPriority | null): BadgeTone {
  if (priority === 'high') return 'error'
  if (priority === 'medium') return 'warning'
  return 'muted'
}

function statusTone(status: InboundEmailStatus): BadgeTone {
  if (status === 'replied') return 'success'
  if (status === 'new') return 'primary'
  if (status === 'reviewed') return 'warning'
  return 'muted'
}

function defaultReplySubject(orig: string): string {
  const trimmed = orig.trim()
  if (!trimmed) return 'Re: (No subject)'
  return trimmed.toLowerCase().startsWith('re:') ? trimmed : `Re: ${trimmed}`
}

function buildLeaderHandoffPrompt(email: InboundEmailDetail): string {
  const sender = email.fromName ? `${email.fromName} <${email.fromEmail}>` : email.fromEmail
  const parts = [
    `Phân tích và đề xuất phương án xử lý phản hồi email khách hàng (emailId: ${email.id}):`,
    `- Người gửi: ${sender}`,
    `- Tiêu đề: ${email.subject || '(Không có tiêu đề)'}`,
    `- Thời gian nhận: ${email.receivedAt}`,
  ]
  if (email.analysisSummary) {
    parts.push(`- Tóm tắt AI hiện có: ${email.analysisSummary}`)
  }
  parts.push('', 'Nội dung phản hồi của khách hàng:', email.bodyText.slice(0, 2000))
  return parts.join('\n')
}

interface ScopedStatus {
  companyId: string
  data: EmailInboxStatusResponse
}

interface ScopedList {
  companyId: string
  items: readonly InboundEmailView[]
  total: number
}

interface ScopedDetail {
  companyId: string
  data: InboundEmailDetail
}

/** Customer Email Replies Inbox screen (`/hop-thu-email`). */
export function EmailInboxScreen({
  companyId,
  onNavigate,
}: {
  companyId: string
  onNavigate: (route: RouteId) => void
}): ReactNode {
  const { t, formatNumber, formatDateTime } = useI18n()
  const { company } = useSession()
  const canOperate =
    company?.role === 'owner' || company?.role === 'admin' || company?.role === 'member'

  const initialEmailId = useMemo(() => getRouteSearchParams().get('id') ?? '', [])

  const [statusState, setStatusState] = useState<ScopedStatus | null>(null)
  const [loadingStatus, setLoadingStatus] = useState(true)
  const [listState, setListState] = useState<ScopedList | null>(null)
  const [loadingList, setLoadingList] = useState(true)
  const [selectedId, setSelectedId] = useState(initialEmailId)
  const [detailState, setDetailState] = useState<ScopedDetail | null>(null)
  const [loadingDetail, setLoadingDetail] = useState(false)

  // Filters
  const [searchText, setSearchText] = useState('')
  const [statusFilter, setStatusFilter] = useState<'' | InboundEmailStatus>('')
  const [sentimentFilter, setSentimentFilter] = useState<'' | InboundEmailSentiment>('')
  const [intentFilter, setIntentFilter] = useState<'' | InboundEmailIntent>('')
  const [unreadOnly, setUnreadOnly] = useState(false)
  const [hideAutoReply, setHideAutoReply] = useState(true)
  const [reloadTick, setReloadTick] = useState(0)

  // Action states
  const [syncing, setSyncing] = useState(false)
  const [analyzing, setAnalyzing] = useState(false)
  const [updatingState, setUpdatingState] = useState(false)
  const [dispatchingRole, setDispatchingRole] = useState<string | null>(null)
  const [replySubject, setReplySubject] = useState('')
  const [replyBody, setReplyBody] = useState('')
  const [confirmSendOpen, setConfirmSendOpen] = useState(false)
  const [sendingReply, setSendingReply] = useState(false)
  const [copiedDraft, setCopiedDraft] = useState(false)
  const [notice, setNotice] = useState<{ tone: 'success' | 'error' | 'info' | 'warning'; text: string } | null>(null)

  const statusData = statusState?.companyId === companyId ? statusState.data : null
  const items = listState?.companyId === companyId ? listState.items : []
  const selectedEmail =
    detailState && detailState.companyId === companyId && detailState.data.id === selectedId
      ? detailState.data
      : null

  const refreshAll = useCallback(() => setReloadTick((n) => n + 1), [])

  useEffect(() => {
    let cancelled = false
    setLoadingStatus(true)
    api
      .emailInboxStatus(companyId)
      .then((res) => {
        if (!cancelled) setStatusState({ companyId, data: res })
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setNotice({
            tone: 'error',
            text: cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'),
          })
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingStatus(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, reloadTick, t])

  useEffect(() => {
    let cancelled = false
    setLoadingList(true)
    api
      .emailInboxList(companyId, {
        status: statusFilter,
        sentiment: sentimentFilter,
        intent: intentFilter,
        unreadOnly,
        hideAutoReply,
        q: searchText,
        limit: 80,
      })
      .then((res) => {
        if (cancelled) return
        setListState({ companyId, items: res.items, total: res.total })
        setSelectedId((curr) => {
          if (curr && res.items.some((m) => m.id === curr)) return curr
          return res.items[0]?.id ?? ''
        })
      })
      .catch((cause: unknown) => {
        if (!cancelled) {
          setNotice({
            tone: 'error',
            text: cause instanceof ApiError ? cause.message : t('common.cannotConnectServer'),
          })
        }
      })
      .finally(() => {
        if (!cancelled) setLoadingList(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, statusFilter, sentimentFilter, intentFilter, unreadOnly, hideAutoReply, searchText, reloadTick, t])

  useEffect(() => {
    if (!selectedId) {
      setLoadingDetail(false)
      return
    }
    let cancelled = false
    setLoadingDetail(true)
    api
      .emailInboxGet(companyId, selectedId)
      .then((res) => {
        if (cancelled) return
        setDetailState({ companyId, data: res.email })
        setReplySubject(defaultReplySubject(res.email.subject))
        setReplyBody(res.email.suggestedReply ?? '')
        setCopiedDraft(false)
        // Auto-mark as read on open when user can operate.
        if (!res.email.isRead && canOperate) {
          void api
            .emailInboxUpdate(companyId, res.email.id, { isRead: true })
            .then((upd) => {
              if (!cancelled) {
                setDetailState({ companyId, data: upd.email })
                setListState((prev) =>
                  prev && prev.companyId === companyId
                    ? {
                        ...prev,
                        items: prev.items.map((item) =>
                          item.id === upd.email.id ? { ...item, isRead: true } : item,
                        ),
                      }
                    : prev,
                )
              }
            })
            .catch(() => {})
        }
      })
      .catch(() => {
        if (!cancelled) setDetailState(null)
      })
      .finally(() => {
        if (!cancelled) setLoadingDetail(false)
      })
    return () => {
      cancelled = true
    }
  }, [companyId, selectedId, canOperate])

  async function handleSync(): Promise<void> {
    setSyncing(true)
    setNotice(null)
    try {
      const res = await api.emailInboxSync(companyId)
      if (res.errors.length > 0) {
        setNotice({
          tone: 'warning',
          text: t('emailInbox.sync.partialError', {
            count: formatNumber(res.newCount),
            error: res.errors.join(' · '),
          }),
        })
      } else {
        setNotice({
          tone: 'success',
          text: t('emailInbox.sync.done', { count: formatNumber(res.newCount) }),
        })
      }
      refreshAll()
    } catch (cause) {
      setNotice({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setSyncing(false)
    }
  }

  async function handleAnalyze(): Promise<void> {
    if (!selectedEmail) return
    setAnalyzing(true)
    setNotice(null)
    try {
      const res = await api.emailInboxAnalyze(companyId, selectedEmail.id)
      setDetailState({ companyId, data: res.email })
      if (res.email.suggestedReply && !replyBody.trim()) {
        setReplyBody(res.email.suggestedReply)
      }
      refreshAll()
    } catch (cause) {
      setNotice({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setAnalyzing(false)
    }
  }

  async function handleUpdateState(patch: { isRead?: boolean; status?: InboundEmailStatus }): Promise<void> {
    if (!selectedEmail) return
    setUpdatingState(true)
    setNotice(null)
    try {
      const res = await api.emailInboxUpdate(companyId, selectedEmail.id, patch)
      setDetailState({ companyId, data: res.email })
      refreshAll()
    } catch (cause) {
      setNotice({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setUpdatingState(false)
    }
  }

  async function handleDispatch(role: 'community-care' | 'email-crm'): Promise<void> {
    if (!selectedEmail) return
    setDispatchingRole(role)
    setNotice(null)
    try {
      await api.officeDispatch(companyId, {
        assigneeRole: role,
        title: `Email khách hàng: ${selectedEmail.subject || selectedEmail.fromEmail}`.slice(0, 120),
        briefMd: buildLeaderHandoffPrompt(selectedEmail),
        priority: selectedEmail.priority === 'high' ? 1 : 2,
      })
      setNotice({
        tone: 'success',
        text: t('emailInbox.actions.dispatched', { role }),
      })
    } catch (cause) {
      setNotice({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setDispatchingRole(null)
    }
  }

  async function confirmSendReply(): Promise<void> {
    if (!selectedEmail || !replyBody.trim()) return
    setSendingReply(true)
    setNotice(null)
    try {
      const res = await api.emailInboxReply(companyId, selectedEmail.id, {
        subject: replySubject.trim() || undefined,
        body: replyBody.trim(),
      })
      setDetailState({ companyId, data: res.email })
      setConfirmSendOpen(false)
      setNotice({
        tone: 'success',
        text: t('emailInbox.reply.sentSuccess', { to: selectedEmail.fromEmail }),
      })
      refreshAll()
    } catch (cause) {
      setConfirmSendOpen(false)
      setNotice({
        tone: 'error',
        text: cause instanceof Error ? cause.message : t('common.cannotConnectServer'),
      })
    } finally {
      setSendingReply(false)
    }
  }

  function handleCopyDraft(): void {
    const text = replyBody.trim() || selectedEmail?.suggestedReply || ''
    if (!text) return
    void navigator.clipboard?.writeText(text).then(() => {
      setCopiedDraft(true)
      setTimeout(() => setCopiedDraft(false), 2000)
    })
  }

  const latestSyncAt = useMemo(() => {
    if (!statusData || statusData.cursors.length === 0) return null
    return statusData.cursors.find((c) => c.lastSyncedAt)?.lastSyncedAt ?? null
  }, [statusData])

  const latestSyncError = useMemo(() => {
    if (!statusData) return null
    return statusData.cursors.find((c) => c.lastError)?.lastError ?? null
  }, [statusData])

  return (
    <PageContainer wide>
      <PageHeader description={t('emailInbox.subtitle')}>{t('emailInbox.title')}</PageHeader>

      {notice ? (
        <div style={{ marginBottom: 12 }}>
          <Alert tone={notice.tone}>{notice.text}</Alert>
        </div>
      ) : null}

      <Card>
        <div className="email-inbox__topbar">
          <div className="hang" style={{ gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            {statusData?.imapConnected ? (
              <Badge tone="success">{t('emailInbox.status.imapConnected')}</Badge>
            ) : (
              <Badge tone="warning">{t('emailInbox.status.imapDisconnected')}</Badge>
            )}
            {statusData?.smtpConnected ? (
              <Badge tone="primary">{t('emailInbox.status.smtpConnected')}</Badge>
            ) : (
              <Badge tone="muted">{t('emailInbox.status.smtpDisconnected')}</Badge>
            )}
            <span style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
              {latestSyncAt
                ? t('emailInbox.status.lastSynced', { time: formatDateTime(latestSyncAt) })
                : t('emailInbox.status.neverSynced')}
            </span>
          </div>

          <div className="hang" style={{ gap: 8, flexWrap: 'wrap' }}>
            {canOperate && statusData?.imapConnected ? (
              <Button small loading={syncing} onClick={() => void handleSync()}>
                ↻ {syncing ? t('emailInbox.actions.syncing') : t('emailInbox.actions.sync')}
              </Button>
            ) : null}
            <Button
              small
              variant="secondary"
              onClick={() => navigateTo('/cai-dat?tab=integrations')}
            >
              {t('emailInbox.actions.openSettings')}
            </Button>
          </div>
        </div>

        {latestSyncError ? (
          <div style={{ marginTop: 10 }}>
            <Alert tone="error">{latestSyncError}</Alert>
          </div>
        ) : null}

        {statusData ? (
          <div className="email-inbox__kpis">
            <div className="email-inbox__kpi">
              <span>{t('emailInbox.kpi.total')}</span>
              <strong className="so">{formatNumber(statusData.counts.total)}</strong>
            </div>
            <div className="email-inbox__kpi">
              <span>{t('emailInbox.kpi.unread')}</span>
              <strong className="so" style={{ color: 'var(--mau-chinh)' }}>
                {formatNumber(statusData.counts.unread)}
              </strong>
            </div>
            <div className="email-inbox__kpi">
              <span>{t('emailInbox.kpi.new')}</span>
              <strong className="so">{formatNumber(statusData.counts.newCount)}</strong>
            </div>
            <div className="email-inbox__kpi">
              <span>{t('emailInbox.kpi.highPriority')}</span>
              <strong
                className="so"
                style={{
                  color: statusData.counts.highPriority > 0 ? 'var(--mau-loi)' : 'inherit',
                }}
              >
                {formatNumber(statusData.counts.highPriority)}
              </strong>
            </div>
            <div className="email-inbox__kpi">
              <span>{t('emailInbox.kpi.replied')}</span>
              <strong className="so" style={{ color: 'var(--mau-thanh-cong)' }}>
                {formatNumber(statusData.counts.replied)}
              </strong>
            </div>
          </div>
        ) : null}
      </Card>

      {!loadingStatus && statusData && !statusData.imapConnected && items.length === 0 ? (
        <div style={{ marginTop: 16 }}>
          <Card>
            <div className="cot" style={{ gap: 12, alignItems: 'flex-start' }}>
              <p style={{ margin: 0, fontSize: 14, color: 'var(--mau-chu-mo)' }}>
                {t('emailInbox.empty.notConfigured')}
              </p>
              <Button small onClick={() => navigateTo('/cai-dat?tab=integrations')}>
                {t('emailInbox.actions.openSettings')}
              </Button>
            </div>
          </Card>
        </div>
      ) : (
        <div className="email-inbox__workspace">
          {/* Left column: Filters + Message list */}
          <Card>
            <div className="cot" style={{ gap: 10 }}>
              <TextInput
                value={searchText}
                onChange={setSearchText}
                placeholder={t('emailInbox.filter.searchPlaceholder')}
              />

              <div className="email-inbox__filters">
                <SelectInput
                  ariaLabel={t('common.status')}
                  value={statusFilter}
                  onChange={(v) => setStatusFilter(v as '' | InboundEmailStatus)}
                  options={[
                    { value: '', label: t('emailInbox.filter.allStatuses') },
                    ...INBOUND_EMAIL_STATUSES.map((s) => ({
                      value: s,
                      label: t(`emailInbox.status.${s}` as MessageKey),
                    })),
                  ]}
                />
                <SelectInput
                  ariaLabel={t('emailInbox.filter.allSentiments')}
                  value={sentimentFilter}
                  onChange={(v) => setSentimentFilter(v as '' | InboundEmailSentiment)}
                  options={[
                    { value: '', label: t('emailInbox.filter.allSentiments') },
                    ...INBOUND_EMAIL_SENTIMENTS.map((s) => ({
                      value: s,
                      label: t(`emailInbox.sentiment.${s}` as MessageKey),
                    })),
                  ]}
                />
                <SelectInput
                  ariaLabel={t('emailInbox.filter.allIntents')}
                  value={intentFilter}
                  onChange={(v) => setIntentFilter(v as '' | InboundEmailIntent)}
                  options={[
                    { value: '', label: t('emailInbox.filter.allIntents') },
                    ...INBOUND_EMAIL_INTENTS.map((s) => ({
                      value: s,
                      label: t(`emailInbox.intent.${s}` as MessageKey),
                    })),
                  ]}
                />
              </div>

              <div className="hang" style={{ gap: 14, flexWrap: 'wrap', fontSize: 12 }}>
                <label className="hang" style={{ gap: 6, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={unreadOnly}
                    onChange={(e) => setUnreadOnly(e.target.checked)}
                  />
                  <span>{t('emailInbox.filter.unreadOnly')}</span>
                </label>
                <label className="hang" style={{ gap: 6, cursor: 'pointer' }}>
                  <input
                    type="checkbox"
                    checked={hideAutoReply}
                    onChange={(e) => setHideAutoReply(e.target.checked)}
                  />
                  <span>{t('emailInbox.filter.hideAutoReply')}</span>
                </label>
              </div>

              {loadingList && items.length === 0 ? (
                <LoadingSpinner label={t('common.loadingData')} />
              ) : items.length === 0 ? (
                <EmptyState>{t('emailInbox.empty.noMessages')}</EmptyState>
              ) : (
                <div className="email-inbox__list">
                  {items.map((item) => {
                    const active = item.id === selectedId
                    return (
                      <button
                        key={item.id}
                        type="button"
                        className={`email-inbox__item ${active ? 'email-inbox__item--active' : ''} ${!item.isRead ? 'email-inbox__item--unread' : ''}`}
                        onClick={() => setSelectedId(item.id)}
                      >
                        <div className="email-inbox__item-top">
                          <strong className="email-inbox__sender">
                            {!item.isRead ? <span className="email-inbox__dot" aria-hidden="true" /> : null}
                            {item.fromName || item.fromEmail}
                          </strong>
                          <time className="email-inbox__time" dateTime={item.receivedAt}>
                            {formatDateTime(item.receivedAt)}
                          </time>
                        </div>
                        <div className="email-inbox__subject">
                          {item.subject || '(No subject)'}
                        </div>
                        <div className="email-inbox__snippet">
                          {item.analysisSummary || item.snippet}
                        </div>
                        <div className="hang" style={{ gap: 5, flexWrap: 'wrap', marginTop: 6 }}>
                          <Badge tone={statusTone(item.status)}>
                            {t(`emailInbox.status.${item.status}` as MessageKey)}
                          </Badge>
                          {item.sentiment ? (
                            <Badge tone={sentimentTone(item.sentiment)}>
                              {t(`emailInbox.sentiment.${item.sentiment}` as MessageKey)}
                            </Badge>
                          ) : null}
                          {item.intent ? (
                            <Badge tone="muted">
                              {t(`emailInbox.intent.${item.intent}` as MessageKey)}
                            </Badge>
                          ) : null}
                          {item.matchedContactId ? (
                            <Badge tone="primary">{t('emailInbox.badge.campaignContact')}</Badge>
                          ) : null}
                          {item.isAutoReply ? (
                            <Badge tone="muted">{t('emailInbox.badge.autoReply')}</Badge>
                          ) : null}
                          {item.attachments.length > 0 ? (
                            <Badge tone="muted">
                              📎 {t('emailInbox.badge.attachments', { n: formatNumber(item.attachments.length) })}
                            </Badge>
                          ) : null}
                        </div>
                      </button>
                    )
                  })}
                </div>
              )}
            </div>
          </Card>

          {/* Right column: Full Email + AI Analysis + Reply Composer */}
          <Card>
            {loadingDetail && !selectedEmail ? (
              <LoadingSpinner label={t('common.loadingData')} />
            ) : !selectedEmail ? (
              <EmptyState>{t('emailInbox.empty.selectMessage')}</EmptyState>
            ) : (
              <div className="cot" style={{ gap: 16 }}>
                {/* Header & Triage actions */}
                <div className="cot" style={{ gap: 8 }}>
                  <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'flex-start', gap: 10, flexWrap: 'wrap' }}>
                    <h2 style={{ margin: 0, fontSize: 18, overflowWrap: 'anywhere' }}>
                      {selectedEmail.subject || '(No subject)'}
                    </h2>
                    <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                      <Badge tone={statusTone(selectedEmail.status)}>
                        {t(`emailInbox.status.${selectedEmail.status}` as MessageKey)}
                      </Badge>
                      {selectedEmail.priority ? (
                        <Badge tone={priorityTone(selectedEmail.priority)}>
                          {t(`emailInbox.priority.${selectedEmail.priority}` as MessageKey)}
                        </Badge>
                      ) : null}
                    </div>
                  </div>

                  <div className="email-inbox__meta">
                    <div>
                      <strong>{t('emailInbox.detail.from')}:</strong>{' '}
                      {selectedEmail.fromName
                        ? `${selectedEmail.fromName} <${selectedEmail.fromEmail}>`
                        : selectedEmail.fromEmail}
                    </div>
                    {selectedEmail.toEmails.length > 0 ? (
                      <div>
                        <strong>{t('emailInbox.detail.to')}:</strong> {selectedEmail.toEmails.join(', ')}
                      </div>
                    ) : null}
                    <div>
                      <strong>{t('emailInbox.detail.receivedAt')}:</strong>{' '}
                      {formatDateTime(selectedEmail.receivedAt)} ·{' '}
                      <strong>{t('emailInbox.detail.folder')}:</strong> {selectedEmail.folder}
                    </div>
                    {selectedEmail.matchedContactId ? (
                      <div style={{ marginTop: 4 }}>
                        <Badge tone="primary">
                          {t('emailInbox.detail.contactMatched', {
                            name: selectedEmail.matchedContactName || selectedEmail.fromEmail,
                            consent: selectedEmail.matchedContactConsent || 'unknown',
                          })}
                        </Badge>
                      </div>
                    ) : null}
                  </div>

                  {canOperate ? (
                    <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                      <Button
                        small
                        loading={analyzing}
                        onClick={() => void handleAnalyze()}
                      >
                        🤖{' '}
                        {analyzing
                          ? t('emailInbox.actions.analyzing')
                          : selectedEmail.analyzedAt
                            ? t('emailInbox.actions.reanalyze')
                            : t('emailInbox.actions.analyze')}
                      </Button>
                      <Button
                        small
                        variant="secondary"
                        disabled={updatingState}
                        onClick={() => void handleUpdateState({ isRead: !selectedEmail.isRead })}
                      >
                        {selectedEmail.isRead
                          ? t('emailInbox.actions.markUnread')
                          : t('emailInbox.actions.markRead')}
                      </Button>
                      {selectedEmail.status === 'new' ? (
                        <Button
                          small
                          variant="secondary"
                          disabled={updatingState}
                          onClick={() => void handleUpdateState({ status: 'reviewed', isRead: true })}
                        >
                          {t('emailInbox.actions.markReviewed')}
                        </Button>
                      ) : null}
                      {selectedEmail.status !== 'archived' ? (
                        <Button
                          small
                          variant="secondary"
                          disabled={updatingState}
                          onClick={() => void handleUpdateState({ status: 'archived', isRead: true })}
                        >
                          {t('emailInbox.actions.archive')}
                        </Button>
                      ) : (
                        <Button
                          small
                          variant="secondary"
                          disabled={updatingState}
                          onClick={() => void handleUpdateState({ status: 'new' })}
                        >
                          {t('emailInbox.actions.restoreNew')}
                        </Button>
                      )}
                      <Button
                        small
                        variant="secondary"
                        onClick={() => {
                          saveChatPrefill(companyId, buildLeaderHandoffPrompt(selectedEmail))
                          onNavigate('trao-doi')
                        }}
                      >
                        💬 {t('emailInbox.actions.handoffLeader')}
                      </Button>
                      <Button
                        small
                        variant="secondary"
                        loading={dispatchingRole === 'community-care'}
                        onClick={() => void handleDispatch('community-care')}
                      >
                        ⚡ {t('emailInbox.actions.dispatchCare')}
                      </Button>
                      <Button
                        small
                        variant="secondary"
                        loading={dispatchingRole === 'email-crm'}
                        onClick={() => void handleDispatch('email-crm')}
                      >
                        ⚡ {t('emailInbox.actions.dispatchCrm')}
                      </Button>
                    </div>
                  ) : (
                    <p style={{ margin: 0, fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {t('emailInbox.reply.readOnlyHint')}
                    </p>
                  )}
                </div>

                {/* AI Analysis Box */}
                <div className="email-inbox__analysis">
                  <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: 14 }}>🤖 {t('emailInbox.analysis.title')}</strong>
                    <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                      {selectedEmail.sentiment ? (
                        <Badge tone={sentimentTone(selectedEmail.sentiment)}>
                          {t(`emailInbox.sentiment.${selectedEmail.sentiment}` as MessageKey)}
                        </Badge>
                      ) : null}
                      {selectedEmail.intent ? (
                        <Badge tone="primary">
                          {t(`emailInbox.intent.${selectedEmail.intent}` as MessageKey)}
                        </Badge>
                      ) : null}
                      {selectedEmail.priority ? (
                        <Badge tone={priorityTone(selectedEmail.priority)}>
                          {t(`emailInbox.priority.${selectedEmail.priority}` as MessageKey)}
                        </Badge>
                      ) : null}
                    </div>
                  </div>
                  {selectedEmail.analysisSummary ? (
                    <div className="cot" style={{ gap: 8, marginTop: 8 }}>
                      <p style={{ margin: 0, fontSize: 13 }}>
                        <strong>{t('emailInbox.analysis.summary')}:</strong> {selectedEmail.analysisSummary}
                      </p>
                      {selectedEmail.analyzedAt ? (
                        <span style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>
                          {t('emailInbox.analysis.meta', {
                            by: selectedEmail.analyzedBy || 'AI',
                            time: formatDateTime(selectedEmail.analyzedAt),
                          })}
                        </span>
                      ) : null}
                    </div>
                  ) : (
                    <p style={{ margin: '8px 0 0', fontSize: 13, color: 'var(--mau-chu-mo)' }}>
                      {t('emailInbox.analysis.empty')}
                    </p>
                  )}
                </div>

                {/* Attachments metadata */}
                {selectedEmail.attachments.length > 0 ? (
                  <div className="cot" style={{ gap: 6 }}>
                    <strong style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      📎 {t('emailInbox.detail.attachments')}
                    </strong>
                    <div className="hang" style={{ gap: 6, flexWrap: 'wrap' }}>
                      {selectedEmail.attachments.map((att, idx) => (
                        <Badge key={`${att.filename}-${idx}`} tone="muted">
                          {att.filename} ({att.mimeType})
                        </Badge>
                      ))}
                    </div>
                  </div>
                ) : null}

                {/* Plain-text Email Body (no raw HTML rendering) */}
                <div className="cot" style={{ gap: 6 }}>
                  <strong style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                    {t('emailInbox.detail.bodyTitle')}
                  </strong>
                  <pre className="email-inbox__body">
                    {selectedEmail.bodyText || t('emailInbox.detail.emptyBody')}
                  </pre>
                </div>

                {/* Other messages in thread */}
                {selectedEmail.thread.length > 1 ? (
                  <div className="cot" style={{ gap: 8 }}>
                    <strong style={{ fontSize: 13 }}>
                      {t('emailInbox.detail.threadTitle', {
                        n: formatNumber(selectedEmail.thread.length - 1),
                      })}
                    </strong>
                    {selectedEmail.thread
                      .filter((m) => m.id !== selectedEmail.id)
                      .map((m) => (
                        <button
                          key={m.id}
                          type="button"
                          className="email-inbox__thread-item"
                          onClick={() => setSelectedId(m.id)}
                        >
                          <div className="hang" style={{ justifyContent: 'space-between', gap: 8 }}>
                            <strong>{m.fromName || m.fromEmail}</strong>
                            <span style={{ fontSize: 11, color: 'var(--mau-chu-mo)' }}>
                              {formatDateTime(m.receivedAt)}
                            </span>
                          </div>
                          <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{m.snippet}</div>
                        </button>
                      ))}
                  </div>
                ) : null}

                {/* Reply Composer (human-confirmed SMTP send) */}
                <div className="email-inbox__reply">
                  <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 8, flexWrap: 'wrap' }}>
                    <strong style={{ fontSize: 14 }}>✉️ {t('emailInbox.reply.title')}</strong>
                    <div className="hang" style={{ gap: 6 }}>
                      {selectedEmail.suggestedReply ? (
                        <Button
                          small
                          variant="secondary"
                          onClick={() => setReplyBody(selectedEmail.suggestedReply ?? '')}
                        >
                          {t('emailInbox.actions.useSuggestedReply')}
                        </Button>
                      ) : null}
                      <Button small variant="secondary" onClick={handleCopyDraft}>
                        {copiedDraft ? t('common.copied') : t('emailInbox.actions.copyDraft')}
                      </Button>
                    </div>
                  </div>

                  {selectedEmail.repliedAt ? (
                    <div style={{ marginTop: 8 }}>
                      <Alert tone="success">
                        {t('emailInbox.reply.sentBanner', {
                          time: formatDateTime(selectedEmail.repliedAt),
                        })}
                      </Alert>
                    </div>
                  ) : null}

                  {!statusData?.smtpConnected ? (
                    <div style={{ marginTop: 8 }}>
                      <Alert tone="warning">{t('emailInbox.reply.needSmtp')}</Alert>
                    </div>
                  ) : null}

                  <div className="cot" style={{ gap: 10, marginTop: 10 }}>
                    <FormField label={t('emailInbox.reply.subjectLabel')}>
                      <TextInput
                        value={replySubject}
                        onChange={setReplySubject}
                        disabled={!canOperate || sendingReply}
                      />
                    </FormField>
                    <FormField label={t('emailInbox.reply.bodyLabel')}>
                      <TextAreaInput
                        rows={6}
                        value={replyBody}
                        onChange={setReplyBody}
                        disabled={!canOperate || sendingReply}
                        placeholder={t('emailInbox.reply.bodyPlaceholder')}
                      />
                    </FormField>
                    <div className="hang" style={{ justifyContent: 'flex-end', gap: 8 }}>
                      <Button
                        small
                        loading={sendingReply}
                        disabled={!canOperate || !statusData?.smtpConnected || !replyBody.trim()}
                        onClick={() => setConfirmSendOpen(true)}
                      >
                        {sendingReply
                          ? t('emailInbox.actions.sendingReply')
                          : t('emailInbox.actions.sendReply')}
                      </Button>
                    </div>
                  </div>
                </div>
              </div>
            )}
          </Card>
        </div>
      )}

      <ConfirmDialog
        open={confirmSendOpen && selectedEmail !== null}
        title={t('emailInbox.reply.confirmTitle')}
        description={
          selectedEmail
            ? t('emailInbox.reply.confirmBody', {
                to: selectedEmail.fromEmail,
                subject: replySubject || defaultReplySubject(selectedEmail.subject),
              })
            : ''
        }
        confirmLabel={t('emailInbox.actions.sendReply')}
        busy={sendingReply}
        onCancel={() => setConfirmSendOpen(false)}
        onConfirm={() => void confirmSendReply()}
      />
    </PageContainer>
  )
}
