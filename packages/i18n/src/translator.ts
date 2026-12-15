/**
 * Shared i18n runtime wrapping `i18next` for both server and browser callers.
 *
 * Constrains translation keys to the literal union derived from the catalog so
 * missing or misspelled keys fail TypeScript compilation, while delegating
 * interpolation and pluralization to `i18next`.
 */
import i18next, { type i18n as I18nInstance } from 'i18next'
import { en } from './catalogs/en.ts'
import { vi, type Catalog } from './catalogs/vi.ts'
import { DEFAULT_LOCALE, FALLBACK_LOCALE, LOCALES, isLocale, type Locale } from './locale.ts'

/** Union of all valid catalog message keys, derived from the base `vi` catalog. */
export type MessageKey = keyof typeof vi

/** Interpolation parameter values accepted by `i18next`. */
export type MessageParams = Record<string, string | number>

/** Strongly typed translation function bound to a specific locale. */
export type Translate = (key: MessageKey, params?: MessageParams) => string

/**
 * Compile-time completeness check ensuring the English catalog defines every
 * key required by {@link Catalog} with no missing entries.
 */
const _enComplete: Catalog = en
void _enComplete

let instance: I18nInstance | undefined

/**
 * Lazily initialize the shared process-wide `i18next` instance.
 *
 * Callers obtain locale-pinned translators via `getFixedT` so concurrent HTTP
 * requests in different languages never race on global language state.
 */
function ensureInstance(): I18nInstance {
  if (instance) return instance
  instance = i18next.createInstance()
  void instance.init({
    // Always rely on explicit caller-supplied locales rather than host environment detection.
    lng: DEFAULT_LOCALE,
    fallbackLng: FALLBACK_LOCALE,
    supportedLngs: [...LOCALES],
    resources: {
      vi: { translation: vi },
      en: { translation: en },
    },
    interpolation: {
      // Disable HTML escaping: strings are rendered safely by React or returned as JSON.
      escapeValue: false,
    },
    returnNull: false,
    saveMissing: false,
  })
  return instance
}

/** Return a concurrency-safe translation function pinned to `locale`. */
export function translator(locale: Locale): Translate {
  const fixed = ensureInstance().getFixedT(locale)
  return (key, params) => {
    const value = params ? fixed(key, params) : fixed(key)
    return typeof value === 'string' ? value : String(value)
  }
}

/** Default-locale translation helper for contexts without a request locale (tests, logs). */
export const t: Translate = (key, params) => translator(DEFAULT_LOCALE)(key, params)

/** Switch the global `i18next` instance language (for tests only). */
export async function setGlobalLocaleForTest(locale: Locale): Promise<void> {
  await ensureInstance().changeLanguage(locale)
}

/**
 * Verify that every supported locale provides a non-empty translation for every
 * catalog key, returning any missing `{ locale, key }` entries.
 */
export function findMissingTranslations(): { locale: Locale; key: MessageKey }[] {
  const catalogs: Record<Locale, Partial<Record<MessageKey, string>>> = { vi, en }
  const keys = Object.keys(vi) as MessageKey[]
  const missing: { locale: Locale; key: MessageKey }[] = []
  for (const locale of LOCALES) {
    const catalog = catalogs[locale]
    for (const key of keys) {
      const value = catalog[key]
      if (typeof value !== 'string' || value.trim().length === 0) missing.push({ locale, key })
    }
  }
  return missing
}

export { vi, en }
export { isLocale }
export type { Locale, Catalog }
