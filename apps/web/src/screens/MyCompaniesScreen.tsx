/**
 * "My Companies" screen: list, create, rename, and switch between company
 * workspaces belonging to the current account.
 */
import { useState, type ReactNode } from 'react'
import type { CompanySummary } from '@marketing-agent/shared'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { CreateCompanyForm } from '../components/CreateCompanyForm.tsx'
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
  TextInput,
} from '../components/ui.tsx'

/**
 * Roles allowed to rename a company, mirroring server-side `requireManage`.
 * Hiding the rename button avoids inviting users to trigger guaranteed 403 errors.
 */
function canRenameCompany(role: CompanySummary['role']): boolean {
  return role === 'owner' || role === 'admin'
}

/** Workspace directory screen for managing and switching user companies. */
export function MyCompaniesScreen(): ReactNode {
  const { companies, companyId, company, selectCompany, renameCompany, loading, refresh } = useSession()
  const { t, translateError } = useI18n()

  /** Non-null ID identifies the company row currently open for inline renaming. */
  const [editingId, setEditingId] = useState<string | null>(null)
  const [nextName, setNextName] = useState('')
  const [saving, setSaving] = useState(false)
  const [renameError, setRenameError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  function openRename(id: string, currentName: string): void {
    setEditingId(id)
    setNextName(currentName)
    setRenameError(null)
    setNotice(null)
  }

  function closeRename(): void {
    setEditingId(null)
    setNextName('')
    setRenameError(null)
  }

  async function saveRename(id: string): Promise<void> {
    const trimmed = nextName.trim()
    // Validate client-side for immediate feedback without an unnecessary round-trip.
    if (trimmed.length === 0) {
      setRenameError(t('companies.needName'))
      return
    }
    setSaving(true)
    setRenameError(null)
    try {
      await renameCompany(id, trimmed)
      setNotice(t('companies.renamed'))
      closeRename()
    } catch (cause) {
      setRenameError(translateError(cause))
    } finally {
      setSaving(false)
    }
  }

  if (loading) {
    return (
      <PageContainer>
        <PageHeader>{t('companies.title')}</PageHeader>
        <LoadingSpinner label={t('companies.loading')} />
      </PageContainer>
    )
  }

  const createCompanySection = (
    <Card title={t('companies.createTitle')} subtitle={t('companies.createHint')}>
      <CreateCompanyForm onSuccess={() => setNotice(t('companies.created'))} />
    </Card>
  )

  if (companies.length === 0) {
    return (
      <PageContainer wide>
        <PageHeader description={t('companies.subtitle')}>{t('companies.title')}</PageHeader>
        <EmptyState>{t('companies.empty')}</EmptyState>
        {createCompanySection}
      </PageContainer>
    )
  }

  if (!company) {
    return (
      <PageContainer>
        <PageHeader>{t('companies.title')}</PageHeader>
        <Alert tone="error">{t('companies.errorLoad')}</Alert>
        <div style={{ marginTop: 12 }}>
          <Button variant="secondary" onClick={() => void refresh()}>
            {t('common.retry')}
          </Button>
        </div>
      </PageContainer>
    )
  }

  return (
    <PageContainer wide>
      <PageHeader description={t('companies.subtitle')}>{t('companies.title')}</PageHeader>

      {notice ? (
        <div style={{ marginBottom: 16 }}>
          <Alert tone="success">{notice}</Alert>
        </div>
      ) : null}

      <Card title={t('companies.yours')}>
        <div className="cot" style={{ gap: 0 }}>
          {companies.map((item) => {
            const isActive = item.id === companyId
            const canRename = canRenameCompany(item.role)
            const isEditing = editingId === item.id
            return (
              <div key={item.id} className={isActive ? 'cty-the cty-the--dang-dung' : 'cty-the'}>
                <div className="hang" style={{ justifyContent: 'space-between', alignItems: 'flex-start' }}>
                  <div>
                    <div className="hang" style={{ gap: 8 }}>
                      <strong>{item.name}</strong>
                      {isActive ? <Badge tone="primary">{t('companies.current')}</Badge> : null}
                    </div>
                    <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 4 }}>
                      {t('companies.pathLabel')}: <span className="so">{item.slug}</span>
                    </div>
                    <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {t('companies.roleLabel', { role: item.role })}
                    </div>
                  </div>
                  {isEditing ? null : (
                    <div className="hang" style={{ gap: 6 }}>
                      <Button variant="secondary" small disabled={isActive} onClick={() => selectCompany(item.id)}>
                        {t('companies.switch')}
                      </Button>
                      {canRename ? (
                        <Button variant="secondary" small onClick={() => openRename(item.id, item.name)}>
                          {t('companies.rename')}
                        </Button>
                      ) : null}
                    </div>
                  )}
                </div>

                {isEditing ? (
                  <div className="cot cty-dong-sua" style={{ gap: 8 }}>
                    <div style={{ fontWeight: 600 }}>{t('companies.renameTitle')}</div>
                    <FormField label={t('companies.name')}>
                      <TextInput value={nextName} onChange={setNextName} autoFocus />
                    </FormField>
                    {/* Clarify upfront that renaming does not change the knowledge directory slug. */}
                    <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {t('companies.renameSlugNote', { slug: item.slug })}
                    </div>
                    {renameError ? (
                      <div role="alert" style={{ color: 'var(--mau-loi)', fontSize: 13 }}>
                        {renameError}
                      </div>
                    ) : null}
                    <div className="hang">
                      <Button
                        small
                        loading={saving}
                        disabled={nextName.trim().length === 0}
                        onClick={() => void saveRename(item.id)}
                      >
                        {saving ? t('companies.renaming') : t('companies.renameSave')}
                      </Button>
                      <Button variant="secondary" small onClick={closeRename}>
                        {t('companies.renameCancel')}
                      </Button>
                    </div>
                  </div>
                ) : null}

                {/* Explain permission restriction once on the active card to avoid repeating noise. */}
                {!canRename && isActive ? (
                  <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)', marginTop: 8 }}>
                    {t('companies.renameNotAllowed')}
                  </div>
                ) : null}
              </div>
            )
          })}
        </div>
      </Card>

      {createCompanySection}
    </PageContainer>
  )
}
