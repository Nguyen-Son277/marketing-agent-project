/** Onboarding screen shown when the signed-in user has no active company workspace yet. */
import type { ReactNode } from 'react'
import { useSession } from '../lib/session.tsx'
import { useI18n } from '../lib/i18n.tsx'
import { LocaleSwitcher } from '../components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from '../components/ThemeSwitcher.tsx'
import { Logo } from '../components/Logo.tsx'
import { CreateCompanyForm } from '../components/CreateCompanyForm.tsx'
import { Alert, Button, Card, PageContainer } from '../components/ui.tsx'

/** Prompts users without a selected company to create their first workspace. */
export function SelectCompanyScreen(): ReactNode {
  const { companies, selectCompany, systemProblem, signOut } = useSession()
  const { t } = useI18n()

  return (
    <div className="dang-nhap">
      {/* Keep locale and theme controls accessible before entering Shell. */}
      <div className="dang-nhap__cong-cu">
        <LocaleSwitcher />
        <ThemeSwitcher />
      </div>
      <div style={{ width: '100%', maxWidth: 560 }}>
        <PageContainer>
          <div className="app__brand dang-nhap__logo"><Logo />{t('nav.brand')}</div>
          <h1 className="the__tieu-de">{t('company.chooseTitle')}</h1>
          <p className="the__mo-ta">{t('company.chooseSubtitle')}</p>

          {systemProblem ? (
            <div style={{ marginBottom: 16 }}>
              <Alert tone="warning">{t('company.systemNotReady', { problem: systemProblem })}</Alert>
            </div>
          ) : null}

          {companies.length > 0 ? (
            <Card title={t('company.yours')}>
              <div className="cot">
                {companies.map((company) => (
                  <div key={company.id} className="hang" style={{ justifyContent: 'space-between', alignItems: 'center' }}>
                    <div>
                      <div style={{ fontWeight: 600 }}>{company.name}</div>
                      <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>{company.slug}</div>
                      <div style={{ fontSize: 12, color: 'var(--mau-chu-mo)' }}>
                        {t('company.role', { role: company.role })}
                      </div>
                    </div>
                    <Button small onClick={() => selectCompany(company.id)}>
                      {t('companies.switch')}
                    </Button>
                  </div>
                ))}
              </div>
            </Card>
          ) : null}

          {/* Let the form render its own heading/subtitle to avoid duplicate card titles. */}
          <Card>
            <CreateCompanyForm
              autoFocus
              title={t('company.createTitle')}
              subtitle={t('company.createHint')}
              submitLabel={t('company.createAndStart')}
            />
          </Card>

          <div style={{ marginTop: 16, textAlign: 'center' }}>
            <Button variant="secondary" small onClick={() => void signOut()}>
              {t('nav.signOut')}
            </Button>
          </div>
        </PageContainer>
      </div>
    </div>
  )
}
