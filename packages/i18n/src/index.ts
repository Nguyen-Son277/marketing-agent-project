/**
 * Shared internationalization (`vi` / `en`) package for both server and web UI.
 *
 * Intentionally depends on no other internal workspace packages so low-level
 * layers (`db`, `kb`, `llm`) can translate error messages without pulling in
 * domain logic. Only depends on `i18next`.
 */
export {
  LOCALES,
  DEFAULT_LOCALE,
  FALLBACK_LOCALE,
  LOCALE_CAPABILITIES,
  LOCALE_LIST,
  isLocale,
  normalizeLocaleTag,
  intlTagFor,
} from './locale.ts'
export type { Locale, LocaleCapability } from './locale.ts'

export {
  translator,
  t,
  findMissingTranslations,
  setGlobalLocaleForTest,
  vi,
  en,
} from './translator.ts'
export type { MessageKey, MessageParams, Translate, Catalog } from './translator.ts'

export { parseAcceptLanguage, resolveLocale } from './resolve.ts'

/** Locale-aware date, number, and USD currency formatting helpers. */
export { formatDate, formatDateTime, formatNumber, formatCurrencyUsd } from './format.ts'
