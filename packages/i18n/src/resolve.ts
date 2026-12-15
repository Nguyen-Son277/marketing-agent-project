/**
 * Resolve effective locale from HTTP request inputs.
 *
 * Combines explicit user preference, `Accept-Language` header, and system
 * default in priority order while guaranteeing a valid supported {@link Locale}.
 */
import { DEFAULT_LOCALE, normalizeLocaleTag, type Locale } from './locale.ts'

/**
 * Parse an HTTP `Accept-Language` header sorted by descending quality (`q`)
 * factor (default `1`), ignoring wildcards (`*`), zero-quality rejections
 * (`q=0`), and unsupported or malformed tags.
 */
export function parseAcceptLanguage(header: string | undefined | null): Locale[] {
  if (!header || header.trim().length === 0) return []

  const scored: { locale: Locale; quality: number; order: number }[] = []
  const parts = header.split(',')

  for (let index = 0; index < parts.length; index += 1) {
    const part = parts[index]?.trim() ?? ''
    if (part.length === 0) continue

    const [rawTag, ...parameters] = part.split(';')
    const tag = (rawTag ?? '').trim()
    if (tag.length === 0 || tag === '*') continue

    // `q=0` explicitly rejects the language rather than merely lowering its weight.
    let quality = 1
    for (const parameter of parameters) {
      const match = /^\s*q\s*=\s*([0-9.]+)\s*$/i.exec(parameter)
      if (match?.[1]) {
        const parsed = Number.parseFloat(match[1])
        if (Number.isFinite(parsed)) quality = parsed
      }
    }
    if (quality <= 0) continue

    const locale = normalizeLocaleTag(tag)
    if (locale) scored.push({ locale, quality, order: index })
  }

  // Sort by quality descending; preserve original header order on ties.
  scored.sort((a, b) => (b.quality - a.quality) || (a.order - b.order))

  const seen = new Set<Locale>()
  const result: Locale[] = []
  for (const item of scored) {
    if (seen.has(item.locale)) continue
    seen.add(item.locale)
    result.push(item.locale)
  }
  return result
}

/**
 * Resolve the active locale in strict priority order:
 * explicit user preference -> `Accept-Language` header -> {@link DEFAULT_LOCALE}.
 */
export function resolveLocale(input: {
  /** Explicit locale chosen by the user (e.g., conversation `language` column). */
  readonly preferred?: string | undefined
  /** Raw HTTP `Accept-Language` header value. */
  readonly acceptLanguage?: string | undefined
}): Locale {
  const explicit = input.preferred ? normalizeLocaleTag(input.preferred) : undefined
  if (explicit) return explicit

  const fromHeader = parseAcceptLanguage(input.acceptLanguage)
  if (fromHeader.length > 0 && fromHeader[0]) return fromHeader[0]

  return DEFAULT_LOCALE
}
