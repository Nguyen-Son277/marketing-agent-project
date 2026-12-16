/**
 * Mandatory initial password change screen; server enforces the same gate
 * before allowing access to workspace APIs.
 */
import { useState, type ReactNode } from 'react'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { api } from '../lib/api.ts'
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
  const [confirm, setConfirm] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function handleSave(): Promise<void> {
    setError(null)
    if (next.length < 10) {
      setError(t('auth.passwordTooShort'))
      return
    }
    if (next !== confirm) {
      setError(t('auth.passwordMismatch'))
      return
    }
    setBusy(true)
    try {
      const me = await api.changePassword(current, next)
      setCurrent('')
      setNext('')
      setConfirm('')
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
        <h1>{t('auth.changePassword')}</h1>
        <p>{t('auth.passwordNote')}</p>
        <form
          onSubmit={(event) => {
            event.preventDefault()
            void handleSave()
          }}
        >
          <FormField label={t('auth.currentPassword')}>
            <TextInput type="password" value={current} onChange={setCurrent} disabled={busy} autoFocus />
          </FormField>
          <FormField label={t('auth.newPassword')}>
            <TextInput type="password" value={next} onChange={setNext} disabled={busy} />
          </FormField>
          <FormField label={t('auth.confirmPassword')}>
            <TextInput type="password" value={confirm} onChange={setConfirm} disabled={busy} />
          </FormField>
          {error ? <Alert tone="error">{error}</Alert> : null}
          <div className="hang" style={{ marginTop: 12 }}>
            <Button type="submit" loading={busy}>{t('common.save')}</Button>
            <Button variant="secondary" onClick={() => void signOut()}>{t('nav.signOut')}</Button>
          </div>
        </form>
      </div>
    </div>
  )
}
