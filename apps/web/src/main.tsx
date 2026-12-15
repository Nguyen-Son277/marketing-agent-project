/** Web application entry point. */
import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { SessionProvider } from './lib/session.tsx'
import { I18nProvider, applyDocumentLang, createWebI18n } from './lib/i18n.tsx'
import { ThemeProvider } from './lib/theme.tsx'
import { App } from './App.tsx'
import './styles.css'

const container = document.getElementById('root')
if (!container) throw new Error('Could not find #root element in index.html')

// Initialize i18n and set `<html lang>` before first render so initial paint matches the user's locale.
const i18n = createWebI18n()
applyDocumentLang(i18n.language === 'en' ? 'en' : 'vi')

createRoot(container).render(
  <StrictMode>
    <I18nProvider instance={i18n}>
      <ThemeProvider>
        <SessionProvider>
          <App />
        </SessionProvider>
      </ThemeProvider>
    </I18nProvider>
  </StrictMode>,
)
