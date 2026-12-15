/**
 * Internationalization layer for the web application.
 *
 * Uses `react-i18next` so switching locale immediately re-renders all mounted
 * screens without a page reload. Locale choice lives in `localStorage` rather
 * than on the server so unauthenticated screens (such as login) honor it too.
 */
import { useCallback, useMemo, type ReactNode } from 'react'
import { I18nextProvider, useTranslation } from 'react-i18next'
import i18next, { type i18n as I18nInstance } from 'i18next'
import { initReactI18next } from 'react-i18next'
import {
  DEFAULT_LOCALE,
  LOCALE_CAPABILITIES,
  isLocale,
  vi,
  en,
  type Locale,
  type MessageKey,
  type MessageParams,
} from '@marketing-agent/i18n'
import { applyDocumentLang as applyLang, readLocale, writeLocale } from './locale-store.ts'
import { ApiError } from './api.ts'

export { applyLang as applyDocumentLang }

/** Create and initialize a dedicated i18next instance for the web client. */
export function createWebI18n(): I18nInstance {
  const instance = i18next.createInstance()
  void instance.use(initReactI18next).init({
    lng: readLocale(),
    fallbackLng: DEFAULT_LOCALE,
    resources: { vi: { translation: vi }, en: { translation: en } },
    interpolation: { escapeValue: false },
    returnNull: false,
    // Keep console clean; catalog key parity is enforced by unit tests.
    debug: false,
  })
  return instance
}

/** Provider wrapping the app in the configured i18next instance. */
export function I18nProvider({ instance, children }: { instance: I18nInstance; children: ReactNode }) {
  return <I18nextProvider i18n={instance}>{children}</I18nextProvider>
}

/**
 * Typed localization hook enforcing valid catalog {@link MessageKey}s at
 * compile time alongside locale-aware date, number, currency, and error helpers.
 */
export function useI18n(): {
  t: (key: MessageKey, params?: MessageParams) => string
  locale: Locale
  setLocale: (locale: Locale) => void
  translateError: (error: unknown) => string
  formatDate: (value: Date | string | number) => string
  formatDateTime: (value: Date | string | number) => string
  formatNumber: (value: number, options?: Intl.NumberFormatOptions) => string
  formatCurrencyUsd: (value: number) => string
} {
  const { t: rawT, i18n: instance } = useTranslation()
  const locale = (isLocale(instance.language) ? instance.language : DEFAULT_LOCALE) as Locale

  const setLocale = useCallback(
    (next: Locale) => {
      void instance.changeLanguage(next)
      // Persist via `locale-store` so `lib/api.ts` sends the updated `Accept-Language` header immediately.
      applyLang(next)
      writeLocale(next)
    },
    [instance],
  )

  return useMemo(() => {
    const tag = LOCALE_CAPABILITIES[locale].intlTag
    return {
      t: (key, params) => {
        const value = params ? rawT(key, params) : rawT(key)
        return typeof value === 'string' ? value : String(value)
      },
      locale,
      setLocale,
      /**
       * Translate an arbitrary error into a user-facing message for the active locale.
       *
       * Prefers `ApiError.messageKey` so error messages update even if the user
       * switches UI language after the request fails, then falls back to backend
       * message text or a generic error string.
       */
      translateError: (error) => {
        const key = error instanceof ApiError ? error.messageKey : undefined
        if (key) {
          const params = error instanceof ApiError ? error.messageParams : undefined
          const translated = params ? rawT(key as never, params) : rawT(key as never)
          if (typeof translated === 'string' && translated !== key) return translated
        }
        if (error instanceof ApiError && error.fallbackMessage.trim().length > 0) {
          return error.fallbackMessage
        }
        if (error instanceof Error && error.message.trim().length > 0) return error.message
        return rawT('common.unexpectedError')
      },
      formatDate: (value) => {
        const date = value instanceof Date ? value : new Date(value)
        if (Number.isNaN(date.getTime())) return '—'
        return new Intl.DateTimeFormat(tag, { day: '2-digit', month: '2-digit', year: 'numeric' }).format(date)
      },
      formatDateTime: (value) => {
        const date = value instanceof Date ? value : new Date(value)
        if (Number.isNaN(date.getTime())) return '—'
        return new Intl.DateTimeFormat(tag, {
          day: '2-digit',
          month: '2-digit',
          year: 'numeric',
          hour: '2-digit',
          minute: '2-digit',
        }).format(date)
      },
      formatNumber: (value, options) => {
        if (!Number.isFinite(value)) return '—'
        return new Intl.NumberFormat(tag, options).format(value)
      },
      formatCurrencyUsd: (value) => {
        if (!Number.isFinite(value)) return '—'
        // Model costs are stored in USD; avoid hardcoding stale FX conversion rates.
        return new Intl.NumberFormat(tag, {
          style: 'currency',
          currency: 'USD',
          maximumFractionDigits: value < 1 ? 4 : 2,
        }).format(value)
      },
    }
  }, [locale, rawT, setLocale])
}
