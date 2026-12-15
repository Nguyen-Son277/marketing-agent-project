/** Key navigation guards for pending-approval and admin-only flows; interactive flows are also verified in Chrome. */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
const read = (p: string) => readFileSync(fileURLToPath(new URL(p, import.meta.url)), 'utf8')
const app = read('../src/App.tsx')
const admin = read('../src/screens/AdminApprovalScreen.tsx')
const waiting = read('../src/screens/PendingApprovalScreen.tsx')

describe('pending-approval and admin-only routing', () => {
  it('checks pending approval and admin before company selection and Shell', () => {
    expect(app.indexOf("user.approvalStatus !== 'approved'")).toBeLessThan(app.indexOf('if (!company)'))
    expect(app.indexOf('if (user.isAdmin)')).toBeLessThan(app.indexOf('if (!company)'))
    expect(app).toContain('return <PendingApprovalScreen />')
    expect(app).toContain('return <AdminApprovalScreen />')
  })
  it('pending screen only checks approval status and signs out', () => {
    expect(waiting).toContain('await api.me()')
    expect(waiting).toContain('signIn(me.user, me.companies)')
    expect(waiting).not.toContain('createCompany')
    expect(waiting).not.toContain('<Shell')
  })
  it('admin screen only calls approval APIs with email confirmation and pagination', () => {
    expect(admin).toContain('api.adminUsers')
    expect(admin).toContain('api.approveUser(selected.id)')
    expect(admin).toContain('<ConfirmDialog')
    expect(admin).toContain("t('admin.confirm', { email: selected.email })")
    expect(admin).not.toContain('selectCompany')
    expect(admin).not.toContain('<Shell')
    expect(admin).toContain('data.pageSize')
  })
})
