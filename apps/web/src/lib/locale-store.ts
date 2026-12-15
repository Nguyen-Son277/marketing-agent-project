/**
 * UI locale persistence accessible outside React components.
 *
 * Kept separate from `i18n.tsx` so `lib/api.ts` can attach `Accept-Language`
 * headers on every HTTP request without introducing a circular dependency.
 * Both modules read and write the single `ma.locale` key in `localStorage`.
 */
import { DEFAULT_LOCALE, isLocale, normalizeLocaleTag, type Locale } from '@marketing-agent/i18n'

const STORAGE_KEY = 'ma.locale'

/** In-memory cache avoiding repeated `localStorage` reads on every request. */
let current: Locale | undefined

/** Resolve effective locale: memory cache -> `localStorage` -> browser languages -> default. */
export function readLocale(): Locale {
  if (current) return current
  try {
    const stored = window.localStorage.getItem(STORAGE_KEY)
    if (stored && isLocale(stored)) {
      current = stored
      return stored
    }
  } catch {
    // Continue when `localStorage` is restricted (e.g., private browsing modes).
  }
  for (const candidate of window.navigator.languages ?? []) {
    const normalized = normalizeLocaleTag(candidate)
    if (normalized) {
      current = normalized
      return normalized
    }
  }
  const single = normalizeLocaleTag(window.navigator.language ?? '')
  current = single ?? DEFAULT_LOCALE
  return current
}

/** Persist the selected locale for both React hooks and non-React callers. */
export function writeLocale(locale: Locale): void {
  current = locale
  try {
    window.localStorage.setItem(STORAGE_KEY, locale)
  } catch {
    // Locale still applies in-memory for the active session.
  }
}

/** Synchronize `<html lang>` whenever the UI locale changes. */
export function applyDocumentLang(locale: Locale): void {
  document.documentElement.lang = locale === 'en' ? 'en' : 'vi'
}
