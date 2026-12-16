/**
 * Application root component: gates authentication, account approval, password
 * change, company selection, and the main navigation shell.
 */
import type { ReactNode } from 'react'
import { useSession } from './lib/session.tsx'
import { useI18n } from './lib/i18n.tsx'
import { LoadingSpinner } from './components/ui.tsx'
import { Logo } from './components/Logo.tsx'
import { ErrorBoundary } from './components/ErrorBoundary.tsx'
import { LoginScreen } from './screens/LoginScreen.tsx'
import { SelectCompanyScreen } from './screens/SelectCompanyScreen.tsx'
import { Shell } from './Shell.tsx'
import { PendingApprovalScreen } from './screens/PendingApprovalScreen.tsx'
import { AdminApprovalScreen } from './screens/AdminApprovalScreen.tsx'
import { ChangePasswordScreen } from './screens/ChangePasswordScreen.tsx'

function AppContent(): ReactNode {
  const { user, company, ready, loading } = useSession()
  const { t } = useI18n()

  if (!ready || (loading && !user)) {
    return (
      <div className="dang-nhap">
        <div className="dang-nhap__hop">
          <div className="dang-nhap__logo"><Logo size={56} /></div>
          <h1 className="dang-nhap__tieude">{t('auth.title')}</h1>
          <LoadingSpinner label={t('common.sessionChecking')} />
        </div>
      </div>
    )
  }

  if (!user) return <LoginScreen />
  if (user.approvalStatus !== 'approved') return <PendingApprovalScreen />
  if (user.isAdmin) return <AdminApprovalScreen />
  if (user.mustChangePassword) return <ChangePasswordScreen />
  if (!company) return <SelectCompanyScreen />

  return <Shell />
}

/** Root application view routing users to the appropriate gate or workspace. */
export function App(): ReactNode {
  return (
    <ErrorBoundary>
      <AppContent />
    </ErrorBoundary>
  )
}
