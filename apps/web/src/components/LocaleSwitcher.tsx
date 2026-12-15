/**
 * Locale switcher control (`vi | en`).
 *
 * Uses a two-option segmented toggle instead of a dropdown so both supported
 * locales remain visible and switching takes a single click.
 */
import { LOCALE_LIST } from '@marketing-agent/i18n'
import { useI18n } from '../lib/i18n.tsx'

/** Segmented button group for switching the active UI locale. */
export function LocaleSwitcher({ compact = false }: { compact?: boolean }) {
  const { locale, setLocale, t } = useI18n()

  return (
    <div className="locale-switcher" role="group" aria-label={t('locale.label')}>
      {LOCALE_LIST.map((capability) => {
        const active = capability.code === locale
        return (
          <button
            key={capability.code}
            type="button"
            className={`locale-switcher__option${active ? ' is-active' : ''}`}
            aria-pressed={active}
            title={active ? t('locale.current', { name: capability.name }) : t('locale.switchTo', { name: capability.name })}
            onClick={() => {
              if (!active) setLocale(capability.code)
            }}
          >
            {compact ? capability.label : capability.name}
          </button>
        )
      })}
    </div>
  )
}
