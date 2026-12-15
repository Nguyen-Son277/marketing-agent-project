/**
 * Light/dark theme React context provider.
 *
 * Centralizes theme state so every switcher across the application stays
 * synchronized with `<html>` attributes, OS changes, and cross-tab updates.
 */
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from 'react'
import {
  applyDocumentTheme,
  hasStoredTheme,
  onStoredThemeChange,
  onSystemThemeChange,
  readTheme,
  writeTheme,
  type ThemeMode,
} from './theme-store.ts'

/** Active theme state and mutator exposed via {@link useTheme}. */
export interface ThemeState {
  readonly theme: ThemeMode
  /** True while tracking OS preference instead of an explicit user override. */
  readonly followsSystem: boolean
  setTheme(theme: ThemeMode): void
}

const ThemeContext = createContext<ThemeState | undefined>(undefined)

/** Provides reactive light/dark theme state to the application tree. */
export function ThemeProvider({ children }: { children: ReactNode }): ReactNode {
  const [theme, setThemeState] = useState<ThemeMode>(() => readTheme())
  const [followsSystem, setFollowsSystem] = useState<boolean>(() => !hasStoredTheme())

  // Keep `<html data-theme>` synchronized with React state after initial bootstrap.
  useEffect(() => {
    applyDocumentTheme(theme)
  }, [theme])

  const setTheme = useCallback((next: ThemeMode) => {
    writeTheme(next)
    setFollowsSystem(false)
    setThemeState(next)
  }, [])

  useEffect(() => {
    // Apply cross-tab updates immediately without re-writing storage.
    const offStored = onStoredThemeChange((next) => {
      setThemeState(next)
      setFollowsSystem(!hasStoredTheme())
    })
    return offStored
  }, [])

  useEffect(() => {
    // Follow OS theme only until the user picks a theme explicitly.
    if (!followsSystem) return
    return onSystemThemeChange(setThemeState)
  }, [followsSystem])

  const value = useMemo<ThemeState>(
    () => ({ theme, followsSystem, setTheme }),
    [theme, followsSystem, setTheme],
  )

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>
}

/** Read current theme state; must be used inside `<ThemeProvider>`. */
export function useTheme(): ThemeState {
  const context = useContext(ThemeContext)
  if (!context) throw new Error('useTheme must be used inside <ThemeProvider>')
  return context
}
