/**
 * Mandatory initial password change screen; server enforces the same gate
 * before allowing access to employee or workspace APIs.
 */
import { useState, type ReactNode } from 'react'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { workforceApi } from '../lib/workforce-api.ts'
import { Alert, Button, FormField, TextInput } from '../components/ui.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'

/** Prompts users with `mustChangePassword` to set a new password before continuing. */
export function ChangePasswordScreen(): ReactNode {
  const { signIn, signOut } = useSession()
  const { t, translateError } = useI18n()
  const [current, setCurrent] = useState('')
  const [next, setNext] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function handleSave(): Promise<void> {
    setBusy(true)
    setError(null)
    try {
      const me = await workforceApi.changePassword(current, next)
      setCurrent('')
      setNext('')
      signIn(me.user, me.companies)
    } catch (cause) {
      setError(translateError(cause))
    } finally {
      setBusy(false)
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
        <h1>{t('wf.changePassword')}</h1>
        <p>{t('wf.passwordNote')}</p>
        <FormField label={t('wf.currentPassword')}>
          <TextInput type="password" value={current} onChange={setCurrent} disabled={busy} />
        </FormField>
        <FormField label={t('wf.newPassword')}>
          <TextInput type="password" value={next} onChange={setNext} disabled={busy} />
        </FormField>
        {error ? <Alert tone="error">{error}</Alert> : null}
        <div className="hang">
          <Button onClick={() => void handleSave()} loading={busy}>{t('common.save')}</Button>
          <Button variant="secondary" onClick={() => void signOut()}>{t('nav.signOut')}</Button>
        </div>
      </div>
    </div>
  )
}
