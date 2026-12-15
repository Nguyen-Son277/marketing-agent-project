/**
 * Supported system locales and metadata.
 *
 * Centralizes every locale capability (default, fallback, switcher labels,
 * HTML `lang`, and `Intl` tag) so adding another language only requires one
 * entry here plus its message catalog.
 */

export const LOCALES = ['vi', 'en'] as const

export type Locale = (typeof LOCALES)[number]

/** Default locale used when no user or browser preference can be resolved. */
export const DEFAULT_LOCALE: Locale = 'vi'

/** Fallback locale used when a translation key is missing in the active locale. */
export const FALLBACK_LOCALE: Locale = 'vi'

export interface LocaleCapability {
  /** ISO 639-1 code persisted in the database and exchanged between client and server. */
  readonly code: Locale
  /** Short switcher button label. */
  readonly label: string
  /** Native full language name used for `aria-label` and settings displays. */
  readonly name: string
  /** Value assigned to `<html lang>`. */
  readonly htmlLang: string
  /** BCP 47 tag passed to `Intl.NumberFormat` and `Intl.DateTimeFormat`. */
  readonly intlTag: string
}

export const LOCALE_CAPABILITIES: Readonly<Record<Locale, LocaleCapability>> = {
  vi: { code: 'vi', label: 'VI', name: 'Tiếng Việt', htmlLang: 'vi', intlTag: 'vi-VN' },
  en: { code: 'en', label: 'EN', name: 'English', htmlLang: 'en', intlTag: 'en-US' },
}

/** Ordered list of locale capabilities for rendering switcher controls. */
export const LOCALE_LIST: readonly LocaleCapability[] = LOCALES.map((code) => LOCALE_CAPABILITIES[code])

/** Type guard verifying whether an arbitrary value is a supported {@link Locale}. */
export function isLocale(value: unknown): value is Locale {
  return typeof value === 'string' && (LOCALES as readonly string[]).includes(value)
}

/**
 * Normalize a language tag (`vi`, `vi-VN`, `en-US`, `en_GB`, etc.) to the
 * closest supported locale, matching full tags first and primary subtags second.
 */
export function normalizeLocaleTag(tag: string): Locale | undefined {
  const trimmed = tag.trim().toLowerCase()
  if (trimmed.length === 0) return undefined

  for (const code of LOCALES) {
    if (trimmed === code) return code
    if (trimmed === LOCALE_CAPABILITIES[code].intlTag.toLowerCase()) return code
  }
  // Extract primary language subtag from hyphenated or underscored tags (e.g., `vi-VN`, `vi_HN`).
  const primary = trimmed.split(/[-_]/)[0] ?? ''
  return isLocale(primary) ? primary : undefined
}

/** Return the `Intl` locale tag corresponding to a supported locale. */
export function intlTagFor(locale: Locale): string {
  return LOCALE_CAPABILITIES[locale].intlTag
}
