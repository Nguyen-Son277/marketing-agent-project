/**
 * Locale-aware date, number, and USD currency formatting helpers built on the
 * standard `Intl` APIs so UI components never hardcode a single locale tag.
 */
import { intlTagFor, type Locale } from './locale.ts'

/** Short calendar date formatted according to `locale`. */
export function formatDate(value: Date | string | number, locale: Locale): string {
  const date = toDate(value)
  if (!date) return '—'
  return new Intl.DateTimeFormat(intlTagFor(locale), {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
  }).format(date)
}

/** Calendar date with hours and minutes for activity logs and task metadata. */
export function formatDateTime(value: Date | string | number, locale: Locale): string {
  const date = toDate(value)
  if (!date) return '—'
  return new Intl.DateTimeFormat(intlTagFor(locale), {
    day: '2-digit',
    month: '2-digit',
    year: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  }).format(date)
}

/** Number formatted with locale-specific grouping and decimal separators. */
export function formatNumber(value: number, locale: Locale, options: Intl.NumberFormatOptions = {}): string {
  if (!Number.isFinite(value)) return '—'
  return new Intl.NumberFormat(intlTagFor(locale), options).format(value)
}

/**
 * Format a USD amount using locale-appropriate currency conventions.
 *
 * Always renders in USD because provider costs are billed and stored in USD,
 * avoiding stale hardcoded exchange-rate conversions.
 */
export function formatCurrencyUsd(value: number, locale: Locale): string {
  if (!Number.isFinite(value)) return '—'
  return new Intl.NumberFormat(intlTagFor(locale), {
    style: 'currency',
    currency: 'USD',
    maximumFractionDigits: value < 1 ? 4 : 2,
  }).format(value)
}

/** Parse input into a valid `Date`, returning `undefined` instead of `Invalid Date`. */
function toDate(value: Date | string | number): Date | undefined {
  const date = value instanceof Date ? value : new Date(value)
  return Number.isNaN(date.getTime()) ? undefined : date
}
