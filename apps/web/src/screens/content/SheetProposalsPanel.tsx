/**
 * Shared approval-gated Google Sheet edit proposal reviewer.
 *
 * Rendered both in the SEO Content Plan (`/noi-dung`) and inside a review modal
 * on Leader Chat (`/trao-doi`). Displays Before -> After cell diffs or appended
 * row tables, handles OAuth readiness warnings, live-sheet conflict overrides,
 * automatic snapshot refreshes on apply, and single-click rollback.
 */
import { useMemo, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type {
  ContentBook,
  SheetAppendRowView,
  SheetCellChangeView,
  SheetProposalConflict,
  SheetProposalStatus,
  SheetProposalView,
} from '@marketing-agent/shared'
import { api, ApiError } from '../../lib/api.ts'
import { useI18n } from '../../lib/i18n.tsx'
import { handleAppLinkClick } from '../../lib/router.ts'
import { Alert, Badge, Button, type BadgeTone } from '../../components/ui.tsx'

const STATUS_TONE: Readonly<Record<SheetProposalStatus, BadgeTone>> = {
  pending: 'warning',
  applying: 'primary',
  applied: 'success',
  rejected: 'muted',
  failed: 'error',
  rolled_back: 'muted',
}

const STATUS_KEY: Readonly<Record<SheetProposalStatus, MessageKey>> = {
  pending: 'content.proposals.status.pending',
  applying: 'content.proposals.status.applying',
  applied: 'content.proposals.status.applied',
  rejected: 'content.proposals.status.rejected',
  failed: 'content.proposals.status.failed',
  rolled_back: 'content.proposals.status.rolled_back',
}

function parseConflicts(details: unknown): SheetProposalConflict[] {
  if (!details || typeof details !== 'object') return []
  const raw = (details as { conflicts?: unknown }).conflicts
  if (!Array.isArray(raw)) return []
  return raw.filter(
    (item): item is SheetProposalConflict =>
      Boolean(item) &&
      typeof item === 'object' &&
      typeof (item as SheetProposalConflict).a1Cell === 'string' &&
      typeof (item as SheetProposalConflict).column === 'string',
  )
}

export interface SheetProposalsPanelProps {
  readonly companyId: string
  readonly proposals: readonly SheetProposalView[]
  readonly canManage: boolean
  readonly oauthConnected?: boolean
  readonly highlightProposalId?: string | null
  readonly onProposalsChanged: () => void
  readonly onWorkbookUpdated?: (workbook: ContentBook) => void
  readonly compact?: boolean
}

/** Interactive review panel for pending and historical AI Google Sheet edit proposals. */
export function SheetProposalsPanel({
  companyId,
  proposals,
  canManage,
  oauthConnected = true,
  highlightProposalId = null,
  onProposalsChanged,
  onWorkbookUpdated,
  compact = false,
}: SheetProposalsPanelProps): ReactNode {
  const { t, formatDateTime, translateError } = useI18n()
  const [tab, setTab] = useState<'pending' | 'history'>('pending')
  const [busyId, setBusyId] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [conflictsById, setConflictsById] = useState<Record<string, SheetProposalConflict[]>>({})

  const pendingItems = useMemo(
    () => proposals.filter((p) => p.status === 'pending' || p.status === 'failed' || p.status === 'applying'),
    [proposals],
  )
  const historyItems = useMemo(
    () => proposals.filter((p) => p.status === 'applied' || p.status === 'rejected' || p.status === 'rolled_back'),
    [proposals],
  )
  const activeList = tab === 'pending' ? pendingItems : historyItems

  async function handleApprove(proposal: SheetProposalView, force = false): Promise<void> {
    if (!canManage || busyId) return
    setBusyId(proposal.id)
    setError(null)
    setNotice(null)
    try {
      const res = await api.approveContentProposal(companyId, proposal.id, { force })
      setConflictsById((prev) => {
        if (!(proposal.id in prev)) return prev
        const next = { ...prev }
        delete next[proposal.id]
        return next
      })
      if (res.workbook && onWorkbookUpdated) {
        onWorkbookUpdated(res.workbook)
      }
      setNotice(
        res.refreshWarning
          ? t('content.proposals.appliedPartialNotice', { warning: res.refreshWarning })
          : t('content.proposals.appliedNotice'),
      )
      onProposalsChanged()
    } catch (cause) {
      if (cause instanceof ApiError) {
        const conflicts = parseConflicts(cause.details)
        if (conflicts.length > 0) {
          setConflictsById((prev) => ({ ...prev, [proposal.id]: conflicts }))
        }
      }
      setError(translateError(cause))
    } finally {
      setBusyId(null)
    }
  }

  async function handleReject(proposal: SheetProposalView): Promise<void> {
    if (!canManage || busyId) return
    const note = window.prompt(t('content.proposals.rejectPrompt'))
    if (note === null) return
    setBusyId(proposal.id)
    setError(null)
    setNotice(null)
    try {
      await api.rejectContentProposal(companyId, proposal.id, note.trim() || undefined)
      setNotice(t('content.proposals.rejectedNotice'))
      onProposalsChanged()
    } catch (cause) {
      setError(translateError(cause))
    } finally {
      setBusyId(null)
    }
  }

  async function handleRollback(proposal: SheetProposalView): Promise<void> {
    if (!canManage || busyId) return
    if (!window.confirm(t('content.proposals.rollbackConfirm'))) return
    setBusyId(proposal.id)
    setError(null)
    setNotice(null)
    try {
      const res = await api.rollbackContentProposal(companyId, proposal.id)
      if (res.workbook && onWorkbookUpdated) {
        onWorkbookUpdated(res.workbook)
      }
      setNotice(t('content.proposals.rolledBackNotice'))
      onProposalsChanged()
    } catch (cause) {
      setError(translateError(cause))
    } finally {
      setBusyId(null)
    }
  }

  return (
    <section
      className={compact ? 'sp-panel sp-panel--compact' : 'sp-panel'}
      aria-label={t('content.proposals.title')}
    >
      <div className="sp-panel__head">
        <div>
          <h3 className="sp-panel__title">📝 {t('content.proposals.title')}</h3>
          {!compact ? <p className="sp-panel__subtitle">{t('content.proposals.subtitle')}</p> : null}
        </div>
        <div className="ct-segment" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'pending'}
            aria-pressed={tab === 'pending'}
            onClick={() => setTab('pending')}
          >
            {t('content.proposals.pendingTab', { count: pendingItems.length })}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={tab === 'history'}
            aria-pressed={tab === 'history'}
            onClick={() => setTab('history')}
          >
            {t('content.proposals.historyTab', { count: historyItems.length })}
          </button>
        </div>
      </div>

      {!oauthConnected && pendingItems.length > 0 ? (
        <Alert tone="warning">
          <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
            <span>{t('content.proposals.oauthNeededBanner')}</span>
            <a
              href="/cai-dat?tab=integrations"
              onClick={handleAppLinkClick('/cai-dat?tab=integrations')}
            >
              {t('content.connectOauth')}
            </a>
          </div>
        </Alert>
      ) : null}

      {!canManage && pendingItems.length > 0 ? (
        <Alert tone="info">{t('content.proposals.readOnlyHint')}</Alert>
      ) : null}

      {error ? <Alert tone="error">{error}</Alert> : null}
      {notice ? <Alert tone="success">{notice}</Alert> : null}

      {activeList.length === 0 ? (
        <p className="sp-panel__empty">
          {tab === 'pending' ? t('content.proposals.emptyPending') : t('content.proposals.emptyHistory')}
        </p>
      ) : (
        <div className="sp-list">
          {activeList.map((proposal) => {
            const isHighlighted = highlightProposalId === proposal.id
            const conflicts = conflictsById[proposal.id] ?? []
            const isUpdate = proposal.operation === 'update_cells'
            const cellChanges = isUpdate ? (proposal.changes as readonly SheetCellChangeView[]) : []
            const appendRows = !isUpdate ? (proposal.changes as readonly SheetAppendRowView[]) : []
            const canApprove = canManage && (proposal.status === 'pending' || proposal.status === 'failed')
            const canRollback = canManage && proposal.status === 'applied' && isUpdate

            return (
              <article
                key={proposal.id}
                className={`sp-card${isHighlighted ? ' sp-card--highlight' : ''}`}
              >
                <header className="sp-card__head">
                  <div className="sp-card__badges">
                    <Badge tone={STATUS_TONE[proposal.status]}>
                      {t(STATUS_KEY[proposal.status])}
                    </Badge>
                    <Badge tone="primary">
                      {isUpdate
                        ? t('content.proposals.opUpdateCells', { count: cellChanges.length })
                        : t('content.proposals.opAppendRow', { count: appendRows.length })}
                    </Badge>
                    {proposal.website ? (
                      <span className="sp-card__meta">
                        <strong>{proposal.website}</strong> · {proposal.tabName}
                      </span>
                    ) : (
                      <span className="sp-card__meta">{proposal.tabName}</span>
                    )}
                  </div>
                  <span className="sp-card__meta">
                    {t('content.proposals.proposedBy', { role: proposal.proposedByRole })} ·{' '}
                    {formatDateTime(proposal.createdAt)}
                  </span>
                </header>

                <h4 className="sp-card__summary">{proposal.summary}</h4>
                {proposal.reason ? (
                  <p className="sp-card__reason">
                    <strong>{t('content.proposals.reasonLabel')}:</strong> {proposal.reason}
                  </p>
                ) : null}

                {proposal.errorMessage ? (
                  <Alert tone="error">{proposal.errorMessage}</Alert>
                ) : null}

                {proposal.rejectionNote ? (
                  <p className="sp-card__reason">
                    <strong>{t('content.proposals.rejectionNoteLabel')}:</strong> {proposal.rejectionNote}
                  </p>
                ) : null}

                {conflicts.length > 0 ? (
                  <Alert tone="warning">
                    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
                      <strong>{t('content.proposals.conflictTitle')}</strong>
                      <ul style={{ margin: 0, paddingLeft: 18 }}>
                        {conflicts.map((c) => (
                          <li key={c.a1Cell}>
                            {t('content.proposals.conflictRow', {
                              cell: c.a1Cell,
                              column: c.column,
                              expected: c.expectedBefore || t('content.proposals.emptyCell'),
                              live: c.liveValue || t('content.proposals.emptyCell'),
                            })}
                          </li>
                        ))}
                      </ul>
                    </div>
                  </Alert>
                ) : null}

                {isUpdate ? (
                  <div className="sp-diff-wrap">
                    <table className="sp-diff-table">
                      <thead>
                        <tr>
                          <th>{t('content.proposals.colCell')}</th>
                          <th>{t('content.proposals.colColumn')}</th>
                          <th>{t('content.proposals.colBefore')}</th>
                          <th>{t('content.proposals.colAfter')}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {cellChanges.map((change) => (
                          <tr key={change.a1Cell}>
                            <td>
                              <code>{change.a1Cell}</code>
                              {change.postId ? (
                                <span className="sp-post-id"> ({change.postId})</span>
                              ) : null}
                            </td>
                            <td>{change.column}</td>
                            <td className="sp-diff-before">
                              {change.beforeValue || <em>{t('content.proposals.emptyCell')}</em>}
                            </td>
                            <td className="sp-diff-after">
                              {change.afterValue || <em>{t('content.proposals.emptyCell')}</em>}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                ) : (
                  <div className="sp-diff-wrap">
                    <table className="sp-diff-table">
                      <thead>
                        <tr>
                          <th>#</th>
                          {Object.keys(appendRows[0]?.valuesByColumn ?? {}).map((col) => (
                            <th key={col}>{col}</th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {appendRows.map((row, idx) => (
                          <tr key={idx}>
                            <td>+{idx + 1}</td>
                            {Object.keys(appendRows[0]?.valuesByColumn ?? {}).map((col) => (
                              <td key={col} className="sp-diff-after">
                                {row.valuesByColumn[col] || <em>{t('content.proposals.emptyCell')}</em>}
                              </td>
                            ))}
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}

                {canApprove || canRollback ? (
                  <footer className="sp-card__actions">
                    {canApprove ? (
                      <>
                        {conflicts.length > 0 ? (
                          <Button
                            small
                            variant="danger"
                            loading={busyId === proposal.id}
                            disabled={busyId !== null && busyId !== proposal.id}
                            onClick={() => void handleApprove(proposal, true)}
                          >
                            {t('content.proposals.forceApprove')}
                          </Button>
                        ) : (
                          <Button
                            small
                            loading={busyId === proposal.id}
                            disabled={busyId !== null && busyId !== proposal.id}
                            onClick={() => void handleApprove(proposal, false)}
                          >
                            {t('content.proposals.approve')}
                          </Button>
                        )}
                        <Button
                          small
                          variant="secondary"
                          disabled={busyId !== null}
                          onClick={() => void handleReject(proposal)}
                        >
                          {t('content.proposals.reject')}
                        </Button>
                      </>
                    ) : null}
                    {canRollback ? (
                      <Button
                        small
                        variant="secondary"
                        loading={busyId === proposal.id}
                        disabled={busyId !== null && busyId !== proposal.id}
                        onClick={() => void handleRollback(proposal)}
                      >
                        {t('content.proposals.rollback')}
                      </Button>
                    ) : null}
                  </footer>
                ) : null}
              </article>
            )
          })}
        </div>
      )}
    </section>
  )
}
