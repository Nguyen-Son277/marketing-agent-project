/**
 * System admin screen dedicated strictly to approving user accounts.
 * Requires no company context and renders no marketing navigation.
 * Preserves the selected account identity inside the confirmation dialog so
 * background refreshes never approve the wrong account.
 */
import { useEffect, useState, type ReactNode } from 'react'
import type { AdminUsersResponse, AdminUserView } from '@marketing-agent/shared'
import { api } from '../lib/api.ts'
import { useI18n } from '../lib/i18n.tsx'
import { useSession } from '../lib/session.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'
import { ConfirmDialog } from '../components/Dialog.tsx'
import { Alert, Button, Card, EmptyState, LoadingSpinner, SelectInput, TextInput } from '../components/ui.tsx'

/** Admin console for reviewing and approving pending user registrations. */
export function AdminApprovalScreen(): ReactNode {
  const { user, signOut } = useSession()
  const { t, translateError, formatDateTime, formatNumber } = useI18n()
  const [status, setStatus] = useState<'pending' | 'approved'>('pending')
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(1)
  const [revision, setRevision] = useState(0)
  const [data, setData] = useState<AdminUsersResponse | null>(null)
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)
  const [selected, setSelected] = useState<AdminUserView | null>(null)
  const [saving, setSaving] = useState(false)

  useEffect(() => {
    let cancelled = false
    setLoading(true)
    setError(null)
    setData(null)
    // Debounce search queries to avoid firing a request on every keystroke and ignore stale responses.
    const timer = window.setTimeout(() => {
      void api.adminUsers({ status, q: search.trim(), page })
        .then((result) => { if (!cancelled) setData(result) })
        .catch((cause) => { if (!cancelled) setError(translateError(cause)) })
        .finally(() => { if (!cancelled) setLoading(false) })
    }, 200)
    return () => { cancelled = true; window.clearTimeout(timer) }
  }, [status, search, page, revision, translateError])

  async function approve(): Promise<void> {
    if (!selected || saving) return
    setSaving(true)
    setError(null)
    try {
      await api.approveUser(selected.id)
      setNotice(t('admin.success', { email: selected.email }))
      setSelected(null)
      setPage(1)
      setRevision((count) => count + 1)
    } catch (cause) {
      setError(translateError(cause))
      setSelected(null)
    } finally {
      setSaving(false)
    }
  }

  return (
    <div className="admin-app">
      <header className="admin-app__header">
        <strong className="app__brand"><Logo />{t('admin.title')}</strong>
        <span className="app__user" title={user?.email}>{user?.email}</span>
        <LocaleSwitcher compact />
        <ThemeSwitcher compact />
        <Button variant="secondary" small onClick={() => void signOut()}>{t('nav.signOut')}</Button>
      </header>
      <main className="admin-app__main">
        <h1 className="the__tieu-de">{t('admin.title')}</h1>
        <p className="the__mo-ta">{t('admin.subtitle')}</p>
        <Card>
          <div className="admin-app__filters">
            <SelectInput
              value={status}
              onChange={(value) => {
                if (value === 'pending' || value === 'approved') {
                  setStatus(value)
                  setPage(1)
                }
              }}
              options={[
                { value: 'pending', label: t('admin.pending') },
                { value: 'approved', label: t('admin.approved') },
              ]}
            />
            <TextInput
              value={search}
              onChange={(value) => {
                setSearch(value)
                setPage(1)
              }}
              placeholder={t('admin.search')}
            />
            <Button variant="secondary" small onClick={() => setRevision((count) => count + 1)} disabled={loading}>
              {t('common.refresh')}
            </Button>
          </div>
          {notice ? <Alert tone="success">{notice}</Alert> : null}
          {error ? <Alert tone="error">{error}</Alert> : null}
          {loading ? <LoadingSpinner /> : null}
          {!loading && data?.users.length === 0 ? <EmptyState>{t('admin.empty')}</EmptyState> : null}
          {data ? (
            <>
              <div className="admin-app__users">
                {data.users.map((account) => (
                  <article key={account.id} className="admin-app__user">
                    <div className="admin-app__identity">
                      <strong>{account.name}</strong>
                      <span>{account.email}</span>
                      <small>{t('admin.registered')}: {formatDateTime(account.createdAt)}</small>
                      {account.approvedAt ? <small>{t('admin.approvedAt')}: {formatDateTime(account.approvedAt)}</small> : null}
                    </div>
                    {account.approvalStatus === 'pending'
                      ? <Button small disabled={saving} onClick={() => setSelected(account)}>{t('admin.approve')}</Button>
                      : <span className="badge badge--thanh-cong">{t('admin.approved')}</span>}
                  </article>
                ))}
              </div>
              <div className="admin-app__pagination">
                <span>{t('admin.total', { n: formatNumber(data.total) })} · {t('admin.page', { n: formatNumber(page) })}</span>
                <Button variant="secondary" small disabled={page === 1 || loading} onClick={() => setPage((current) => current - 1)}>
                  {t('admin.previous')}
                </Button>
                <Button variant="secondary" small disabled={page * data.pageSize >= data.total || loading} onClick={() => setPage((current) => current + 1)}>
                  {t('admin.next')}
                </Button>
              </div>
            </>
          ) : null}
        </Card>
      </main>
      <ConfirmDialog
        open={selected !== null}
        title={t('admin.approve')}
        description={selected ? t('admin.confirm', { email: selected.email }) : ''}
        confirmLabel={t('admin.approve')}
        danger={false}
        busy={saving}
        onConfirm={() => void approve()}
        onCancel={() => { if (!saving) setSelected(null) }}
      />
    </div>
  )
}
