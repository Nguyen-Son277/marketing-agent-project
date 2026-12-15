/**
 * Light/dark theme persistence accessible outside React.
 *
 * Kept separate from `theme.tsx` because `index.html` applies the theme before
 * first paint to avoid a light flash in dark mode. Both the inline script and
 * this module share the same storage key, DOM attribute, and fallback rules:
 * explicit user choice -> OS preference -> light.
 */

export const THEMES = ['light', 'dark'] as const
export type ThemeMode = (typeof THEMES)[number]

/** Must stay in sync with the bootstrap script in `index.html`. */
export const THEME_STORAGE_KEY = 'ma.theme'
export const THEME_ATTRIBUTE = 'data-theme'

/** Type guard checking whether a value is a supported {@link ThemeMode}. */
export function isThemeMode(value: unknown): value is ThemeMode {
  return value === 'light' || value === 'dark'
}

/** Return true when the user has explicitly stored a theme preference. */
export function hasStoredTheme(): boolean {
  try {
    return isThemeMode(window.localStorage.getItem(THEME_STORAGE_KEY))
  } catch {
    // Treat unavailable storage as no explicit preference.
    return false
  }
}

function systemTheme(): ThemeMode {
  try {
    return window.matchMedia?.('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'
  } catch {
    return 'light'
  }
}

/** Resolve effective theme: stored choice -> OS preference -> light. */
export function readTheme(): ThemeMode {
  try {
    const stored = window.localStorage.getItem(THEME_STORAGE_KEY)
    if (isThemeMode(stored)) return stored
  } catch {
    // Fall back to OS preference when storage cannot be read.
  }
  return systemTheme()
}

/** Persist an explicit theme choice. */
export function writeTheme(theme: ThemeMode): void {
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, theme)
  } catch {
    // Theme still applies in-memory for the active session.
  }
}

/**
 * Apply the active theme to `<html>`.
 *
 * Sets both `data-theme` and `colorScheme` so native form controls and
 * scrollbars match the CSS custom property palette.
 */
export function applyDocumentTheme(theme: ThemeMode): void {
  document.documentElement.setAttribute(THEME_ATTRIBUTE, theme)
  document.documentElement.style.colorScheme = theme
}

/** Subscribe to OS color-scheme changes when no manual override is saved. */
export function onSystemThemeChange(listener: (theme: ThemeMode) => void): () => void {
  const query = window.matchMedia?.('(prefers-color-scheme: dark)')
  if (!query) return () => undefined
  const handler = (event: MediaQueryListEvent): void => listener(event.matches ? 'dark' : 'light')
  query.addEventListener('change', handler)
  return () => query.removeEventListener('change', handler)
}

/**
 * Subscribe to theme changes written by other browser tabs.
 *
 * The `storage` event only fires in other tabs, preventing write-back loops.
 */
export function onStoredThemeChange(listener: (theme: ThemeMode) => void): () => void {
  const handler = (event: StorageEvent): void => {
    if (event.key !== THEME_STORAGE_KEY) return
    if (isThemeMode(event.newValue)) listener(event.newValue)
    // A `null` newValue means the key was removed; fall back to OS preference.
    else if (event.newValue === null) listener(systemTheme())
  }
  window.addEventListener('storage', handler)
  return () => window.removeEventListener('storage', handler)
}
