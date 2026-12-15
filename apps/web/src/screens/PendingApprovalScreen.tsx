/**
 * Waiting screen for authenticated users whose accounts are pending admin
 * approval; intentionally avoids mounting Shell or calling company APIs.
 */
import { useState, type ReactNode } from 'react'
import { api } from '../lib/api.ts'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'
import { Alert, Button } from '../components/ui.tsx'

/** Gate screen allowing newly registered users to re-check approval status or sign out. */
export function PendingApprovalScreen(): ReactNode {
  const { user, signIn, signOut } = useSession()
  const { t, translateError } = useI18n()
  const [checking, setChecking] = useState(false)
  const [notice, setNotice] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function checkApprovalStatus(): Promise<void> {
    setChecking(true)
    setError(null)
    setNotice(null)
    try {
      const me = await api.me()
      if (me.user.approvalStatus === 'approved') signIn(me.user, me.companies)
      else setNotice(t('approval.stillPending'))
    } catch (cause) {
      setError(translateError(cause))
    } finally {
      setChecking(false)
    }
  }

  return (
    <div className="dang-nhap">
      <div className="dang-nhap__cong-cu">
        <LocaleSwitcher />
        <ThemeSwitcher />
      </div>
      <div className="dang-nhap__hop">
        <div className="dang-nhap__logo"><Logo size={56} /></div>
        <h1 className="dang-nhap__tieude">{t('approval.title')}</h1>
        <p>{t('approval.subtitle', { email: user?.email ?? '' })}</p>
        {error ? <Alert tone="error">{error}</Alert> : null}
        {notice ? <Alert tone="info">{notice}</Alert> : null}
        <div className="hang" style={{ marginTop: 16 }}>
          <Button onClick={() => void checkApprovalStatus()} loading={checking}>{t('approval.check')}</Button>
          <Button variant="secondary" onClick={() => void signOut()}>{t('nav.signOut')}</Button>
        </div>
      </div>
    </div>
  )
}
