/** Sign-in and account registration screen. */
import { useState, type ReactNode } from 'react'
import { api } from '../lib/api.ts'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'
import { Alert, Button, FormField, TextInput } from '../components/ui.tsx'

/** Authentication gate supporting both email/password login and self-registration. */
export function LoginScreen(): ReactNode {
  const { signIn } = useSession()
  const { t, translateError } = useI18n()
  const [mode, setMode] = useState<'login' | 'register'>('login')
  const [email, setEmail] = useState('')
  const [password, setPassword] = useState('')
  const [displayName, setDisplayName] = useState('')
  const [error, setError] = useState<string | null>(null)
  const [submitting, setSubmitting] = useState(false)

  async function handleSubmit(): Promise<void> {
    setError(null)
    if (email.trim().length === 0 || password.length === 0) {
      setError(t('auth.needCredentials'))
      return
    }
    if (mode === 'register' && password.length < 10) {
      setError(t('auth.passwordTooShort'))
      return
    }
    setSubmitting(true)
    try {
      const result =
        mode === 'register'
          ? await api.register({
              email: email.trim(),
              password,
              name: displayName.trim() || email.split('@')[0] || t('auth.defaultUserName'),
            })
          : await api.login({ email: email.trim(), password })
      signIn(result.user, result.companies)
    } catch (cause) {
      // `translateError` prefers `messageKey` so errors stay aligned with active UI locale.
      setError(translateError(cause))
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <div className="dang-nhap">
      {/* Keep locale and theme controls visible for unauthenticated visitors. */}
      <div className="dang-nhap__cong-cu">
        <LocaleSwitcher />
        <ThemeSwitcher />
      </div>
      <div className="dang-nhap__hop">
        <div className="dang-nhap__logo"><Logo size={56} /></div>
        <h1 className="dang-nhap__tieude">{t('auth.title')}</h1>
        <p className="dang-nhap__phu">{t('auth.subtitle')}</p>
        {mode === 'register' ? <Alert tone="info">{t('approval.registerNote')}</Alert> : null}

        {error ? (
          <div style={{ marginBottom: 16 }}>
            <Alert tone="error">{error}</Alert>
          </div>
        ) : null}

        <form
          onSubmit={(event) => {
            event.preventDefault()
            void handleSubmit()
          }}
        >
          {mode === 'register' ? (
            <FormField label={t('auth.displayName')}>
              <TextInput value={displayName} onChange={setDisplayName} placeholder={t('auth.namePlaceholder')} />
            </FormField>
          ) : null}

          <FormField label={t('auth.email')}>
            <TextInput
              value={email}
              onChange={setEmail}
              type="email"
              placeholder={t('auth.emailPlaceholder')}
              autoFocus
            />
          </FormField>

          <FormField label={t('auth.password')} hint={mode === 'register' ? t('auth.passwordHint') : undefined}>
            <TextInput
              value={password}
              onChange={setPassword}
              type="password"
              visibilityResetKey={mode}
              placeholder="••••••••"
            />
          </FormField>

          <div style={{ marginTop: 20 }}>
            <Button type="submit" loading={submitting} fullWidth>
              {mode === 'register' ? t('auth.register') : t('auth.login')}
            </Button>
          </div>
        </form>

        <div style={{ marginTop: 14, textAlign: 'center', fontSize: 14 }}>
          {mode === 'login' ? (
            <>
              {t('auth.toRegister')}{' '}
              <button
                type="button"
                onClick={() => {
                  setMode('register')
                  setError(null)
                }}
                style={{ border: 0, background: 'none', color: 'var(--mau-chinh)', cursor: 'pointer', font: 'inherit', fontWeight: 600 }}
              >
                {t('auth.register')}
              </button>
            </>
          ) : (
            <>
              {t('auth.toLogin')}{' '}
              <button
                type="button"
                onClick={() => {
                  setMode('login')
                  setError(null)
                }}
                style={{ border: 0, background: 'none', color: 'var(--mau-chinh)', cursor: 'pointer', font: 'inherit', fontWeight: 600 }}
              >
                {t('auth.login')}
              </button>
            </>
          )}
        </div>
      </div>
    </div>
  )
}
