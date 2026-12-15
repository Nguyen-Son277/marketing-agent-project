/**
 * Light | Dark theme segmented switcher.
 *
 * Uses an explicit two-option segmented control matching the adjacent locale
 * switcher so users see the active mode at a glance and switch in one click.
 */
import { useI18n } from '../lib/i18n.tsx'
import { useTheme } from '../lib/theme.tsx'
import { THEMES, type ThemeMode } from '../lib/theme-store.ts'

const THEME_LABELS: Readonly<Record<ThemeMode, 'theme.light' | 'theme.dark'>> = {
  light: 'theme.light',
  dark: 'theme.dark',
}

/** Segmented button group for toggling between light and dark themes. */
export function ThemeSwitcher({ compact = false }: { compact?: boolean }) {
  const { theme, setTheme } = useTheme()
  const { t } = useI18n()

  return (
    <div className={compact ? 'theme-switcher theme-switcher--gon' : 'theme-switcher'} role="group" aria-label={t('theme.label')}>
      {THEMES.map((mode) => {
        const active = mode === theme
        const label = t(THEME_LABELS[mode])
        return (
          <button
            key={mode}
            type="button"
            className={`theme-switcher__option${active ? ' is-active' : ''}`}
            aria-pressed={active}
            title={active ? t('theme.current', { name: label }) : t('theme.switchTo', { name: label })}
            onClick={() => {
              if (!active) setTheme(mode)
            }}
          >
            {/* Decorative icon for quick visual scanning; label stays visible for clarity. */}
            <span aria-hidden>{mode === 'light' ? '\u2600' : '\u263D'}</span>
            {label}
          </button>
        )
      })}
    </div>
  )
}
