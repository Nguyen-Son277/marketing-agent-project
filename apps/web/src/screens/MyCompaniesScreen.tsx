/**
 * "My Companies" screen: list, create, rename, and switch between company
 * workspaces belonging to the current account.
 */
import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import type { CompanyMemberView, CompanyRole, CompanySummary } from '@marketing-agent/shared'
import { api } from '../lib/api.ts'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { CreateCompanyForm } from '../components/CreateCompanyForm.tsx'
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
  TextInput,
} from '../components/ui.tsx'

const MEMBER_ROLE_LABEL_KEY: Readonly<Record<CompanyRole, MessageKey>> = {
  owner: 'companies.members.role.owner',
  admin: 'companies.members.role.admin',
  member: 'companies.members.role.member',
  viewer: 'companies.members.role.viewer',
}

/**
 * Roles allowed to rename a company, mirroring server-side `requireManage`.
 * Hiding the rename button avoids inviting users to trigger guaranteed 403 errors.
 */
function canRenameCompany(role: CompanySummary['role']): boolean {
  return role === 'owner' || role === 'admin'
}

/** Workspace directory screen for managing and switching user companies. */
export function MyCompaniesScreen(): ReactNode {
  const { user, companies, companyId, company, selectCompany, renameCompany, loading, refresh } = useSession()
  const { t, translateError, formatDateTime } = useI18n()

  /** Non-null ID identifies the company row currently open for inline renaming. */
  const [editingId, setEditingId] = useState<string | null>(null)
  const [nextName, setNextName] = useState('')
  const [saving, setSaving] = useState(false)
  const [renameError, setRenameError] = useState<string | null>(null)
  const [notice, setNotice] = useState<string | null>(null)

  const [members, setMembers] = useState<readonly CompanyMemberView[]>([])
  const [membersLoading, setMembersLoading] = useState(false)
  const [membersError, setMembersError] = useState<string | null>(null)
  const [memberNotice, setMemberNotice] = useState<string | null>(null)
  const [inviteEmail, setInviteEmail] = useState('')
  const [inviteRole, setInviteRole] = useState<CompanyRole>('member')
  const [addingMember, setAddingMember] = useState(false)
  const [updatingMemberId, setUpdatingMemberId] = useState<string | null>(null)
  const [removingMember, setRemovingMember] = useState<CompanyMemberView | null>(null)
  const [removingBusy, setRemovingBusy] = useState(false)

  const loadMembers = useCallback(async (targetCompanyId: string) => {
    setMembersLoading(true)
    setMembersError(null)
    try {
      const res = await api.listMembers(targetCompanyId)
      setMembers(res.members)
    } catch (cause) {
      setMembersError(translateError(cause))
    } finally {
      setMembersLoading(false)
    }
  }, [translateError])

  useEffect(() => {
    if (!companyId) return
    setMemberNotice(null)
    setMembersError(null)
    void loadMembers(companyId)
  }, [companyId, loadMembers])

  async function handleAddMember(event: FormEvent): Promise<void> {
    event.preventDefault()
    if (!companyId) return
    const trimmed = inviteEmail.trim()
    if (trimmed.length === 0) {
      setMembersError(t('companies.members.needEmail'))
      return
    }
    setAddingMember(true)
    setMembersError(null)
    setMemberNotice(null)
    try {
      const res = await api.addMember(companyId, { email: trimmed, role: inviteRole })
      setMembers(res.members)
      setInviteEmail('')
      setInviteRole('member')
      setMemberNotice(t('companies.members.added'))
    } catch (cause) {
      setMembersError(translateError(cause))
    } finally {
      setAddingMember(false)
    }
  }

  async function handleChangeMemberRole(member: CompanyMemberView, role: CompanyRole): Promise<void> {
    if (!companyId || member.role === role) return
    setUpdatingMemberId(member.userId)
    setMembersError(null)
    setMemberNotice(null)
    try {
      const res = await api.updateMemberRole(companyId, member.userId, role)
      setMembers(res.members)
      setMemberNotice(t('companies.members.roleUpdated'))
    } catch (cause) {
      setMembersError(translateError(cause))
    } finally {
      setUpdatingMemberId(null)
    }
  }

  async function handleConfirmRemoveMember(): Promise<void> {
    if (!companyId || !removingMember) return
    setRemovingBusy(true)
    setMembersError(null)
    setMemberNotice(null)
    try {
      const res = await api.removeMember(companyId, removingMember.userId)
      setMembers(res.members)
      setRemovingMember(null)
      setMemberNotice(t('companies.members.removed'))
    } catch (cause) {
      setMembersError(translateError(cause))
      setRemovingMember(null)
    } finally {
      setRemovingBusy(false)
    }
  }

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

      <Card
        title={t('companies.members.title')}
        subtitle={t('companies.members.subtitle')}
        action={<Badge tone="primary">{company.name}</Badge>}
      >
        {memberNotice ? (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="success">{memberNotice}</Alert>
          </div>
        ) : null}
        {membersError ? (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="error">{membersError}</Alert>
          </div>
        ) : null}

        {canRenameCompany(company.role) ? (
          <form onSubmit={(event) => void handleAddMember(event)} className="cot" style={{ gap: 10, marginBottom: 16 }}>
            <div style={{ fontWeight: 600, fontSize: 14 }}>{t('companies.members.addTitle')}</div>
            <div className="luoi luoi--3" style={{ alignItems: 'end' }}>
              <FormField label={t('companies.members.emailLabel')}>
                <TextInput
                  type="email"
                  value={inviteEmail}
                  onChange={setInviteEmail}
                  placeholder={t('companies.members.emailPlaceholder')}
                  disabled={addingMember}
                />
              </FormField>
              <FormField label={t('companies.members.roleLabel')}>
                <SelectInput
                  value={inviteRole}
                  onChange={(value) => setInviteRole(value as CompanyRole)}
                  disabled={addingMember}
                  options={(company.role === 'owner'
                    ? (['owner', 'admin', 'member', 'viewer'] as const)
                    : (['admin', 'member', 'viewer'] as const)
                  ).map((role) => ({ value: role, label: t(MEMBER_ROLE_LABEL_KEY[role]) }))}
                />
              </FormField>
              <div>
                <Button type="submit" loading={addingMember}>
                  {addingMember ? t('companies.members.adding') : t('companies.members.addSubmit')}
                </Button>
              </div>
            </div>
          </form>
        ) : (
          <div style={{ marginBottom: 12 }}>
            <Alert tone="info">{t('companies.members.readOnlyHint')}</Alert>
          </div>
        )}

        {membersLoading && members.length === 0 ? (
          <LoadingSpinner label={t('common.loading')} />
        ) : members.length === 0 ? (
          <EmptyState>{t('companies.members.empty')}</EmptyState>
        ) : (
          <table className="bang">
            <thead>
              <tr>
                <th>{t('common.name')}</th>
                <th>{t('auth.email')}</th>
                <th>{t('companies.members.roleLabel')}</th>
                <th>{t('common.createdAt')}</th>
                {canRenameCompany(company.role) ? <th>{t('common.actions')}</th> : null}
              </tr>
            </thead>
            <tbody>
              {members.map((member) => {
                const isSelf = member.userId === user?.id
                const canEditThisMember =
                  canRenameCompany(company.role) &&
                  (company.role === 'owner' || member.role !== 'owner')
                const roleOptions: readonly CompanyRole[] =
                  company.role === 'owner'
                    ? ['owner', 'admin', 'member', 'viewer']
                    : ['admin', 'member', 'viewer']
                return (
                  <tr key={member.id}>
                    <td>
                      <div className="hang" style={{ gap: 6, alignItems: 'center' }}>
                        <strong>{member.name}</strong>
                        {isSelf ? <Badge tone="primary">{t('companies.members.you')}</Badge> : null}
                      </div>
                    </td>
                    <td>{member.email}</td>
                    <td>
                      {canEditThisMember ? (
                        <SelectInput
                          value={member.role}
                          disabled={updatingMemberId === member.userId}
                          ariaLabel={t('companies.members.roleLabel')}
                          onChange={(value) => void handleChangeMemberRole(member, value as CompanyRole)}
                          options={roleOptions.map((role) => ({
                            value: role,
                            label: t(MEMBER_ROLE_LABEL_KEY[role]),
                          }))}
                        />
                      ) : (
                        <Badge tone="muted">{t(MEMBER_ROLE_LABEL_KEY[member.role])}</Badge>
                      )}
                    </td>
                    <td className="so" style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                      {formatDateTime(member.createdAt)}
                    </td>
                    {canRenameCompany(company.role) ? (
                      <td>
                        {canEditThisMember ? (
                          <Button
                            variant="danger"
                            small
                            disabled={updatingMemberId === member.userId}
                            onClick={() => setRemovingMember(member)}
                          >
                            {t('companies.members.removeButton')}
                          </Button>
                        ) : null}
                      </td>
                    ) : null}
                  </tr>
                )
              })}
            </tbody>
          </table>
        )}
      </Card>

      {createCompanySection}

      <ConfirmDialog
        open={removingMember !== null}
        title={t('companies.members.removeConfirmTitle')}
        description={
          removingMember
            ? t('companies.members.removeConfirm', {
                name: removingMember.name,
                email: removingMember.email,
              })
            : ''
        }
        confirmLabel={t('companies.members.removeButton')}
        busy={removingBusy}
        onConfirm={() => void handleConfirmRemoveMember()}
        onCancel={() => {
          if (!removingBusy) setRemovingMember(null)
        }}
      />
    </PageContainer>
  )
}
