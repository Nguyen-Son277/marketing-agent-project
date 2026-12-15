import { useState } from 'react'
import type { EntrySeoAudit } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import { dayKey, type Entry } from './model.ts'
import { Actions } from './Panels.tsx'
import { SeoBadge } from './SopPanels.tsx'

type ViewProps = {
  items: Entry[]
  open: (item: Entry) => void
  audits?: Map<string, EntrySeoAudit>
}
function Due({ item }: { item: Entry }) {
  const { t, formatDate } = useI18n()
  if (!item.day) return <>{item.date || '—'}</>
  const today = new Date()
  const date = new Date(item.day + 'T12:00:00')
  const late = item.day < dayKey(today)
  today.setDate(today.getDate() + 7)
  const warning = item.group !== 'published' && item.day <= dayKey(today)
  return (
    <span className={warning ? (late ? 'ct-late' : 'ct-soon') : ''}>
      {formatDate(date)}
      {warning && <small>{late ? t('content.late') : t('content.soon')}</small>}
    </span>
  )
}
function Title({ item, open }: { item: Entry; open: ViewProps['open'] }) {
  const { t } = useI18n()
  return (
    <button className="ct-title" onClick={() => open(item)} title={t('content.details')}>
      <small>
        {[t(`content.${item.book.source.kind}`), item.id, item.category]
          .filter(Boolean)
          .join(' · ')}
      </small>
      {item.title || item.url || item.id}
    </button>
  )
}
function Status({ item }: { item: Entry }) {
  const { t } = useI18n()
  return (
    <span className={`ct-badge ct-${item.group}`}>
      {item.status || item.stage || t(`content.${item.group}`)}
    </span>
  )
}
export function ListView({ items, open, audits }: ViewProps) {
  const { t } = useI18n()
  const [limit, setLimit] = useState(50)
  return (
    <>
      <div className="ct-list">
        <div className="ct-head">
          {(['title', 'status', 'owner', 'date', 'actions'] as const).map((f) => (
            <span key={f}>{t(`content.${f}`)}</span>
          ))}
        </div>
        {items.slice(0, limit).map((item) => (
          <article key={item.key}>
            <Title item={item} open={open} />
            <div>
              <div className="ct-row">
                <Status item={item} />
                <SeoBadge audit={audits?.get(item.key)} />
              </div>
              {item.stage && item.status && <small>{item.stage}</small>}
            </div>
            <span>{item.owner || '—'}</span>
            <div>
              <Due item={item} />
            </div>
            <Actions item={item} />
          </article>
        ))}
      </div>
      {limit < items.length && (
        <button onClick={() => setLimit(limit + 50)}>{t('content.next')}</button>
      )}
    </>
  )
}
export function Board({ items, open, audits }: ViewProps) {
  const { t } = useI18n()
  const groups = new Map<string, Entry[]>()
  for (const item of items) {
    const stage = item.stage || t(`content.${item.group}`)
    if (!groups.has(stage)) groups.set(stage, [])
    groups.get(stage)!.push(item)
  }
  return (
    <div className="ct-board">
      {Array.from(groups, ([stage, rows]) => (
        <section key={stage}>
          <h3>
            {stage} · {rows.length}
          </h3>
          {rows.map((item) => (
            <article key={item.key}>
              <Title item={item} open={open} />
              <div className="ct-row">
                <Status item={item} />
                <SeoBadge audit={audits?.get(item.key)} />
              </div>
              <div className="ct-split">
                <span>{item.owner}</span>
                <Due item={item} />
              </div>
              <Actions item={item} />
            </article>
          ))}
        </section>
      ))}
    </div>
  )
}
export function Calendar({ items, open }: ViewProps) {
  const { t, locale } = useI18n()
  const today = new Date()
  const [month, setMonth] = useState(() => new Date(today.getFullYear(), today.getMonth(), 1))
  const year = month.getFullYear(),
    m = month.getMonth()
  const offset = (month.getDay() + 6) % 7
  const count = new Date(year, m + 1, 0).getDate()
  const label = new Intl.DateTimeFormat(locale, { weekday: 'short' })
  const dates = new Map<string, Entry[]>()
  for (const item of items) {
    if (!dates.has(item.day)) dates.set(item.day, [])
    dates.get(item.day)!.push(item)
  }
  return (
    <section className="ct-calendar">
      <div className="ct-split">
        <h3>{month.toLocaleDateString(locale, { month: 'long', year: 'numeric' })}</h3>
        <div className="ct-row">
          <button aria-label={t('content.prev')} onClick={() => setMonth(new Date(year, m - 1, 1))}>
            ‹
          </button>
          <button onClick={() => setMonth(new Date(today.getFullYear(), today.getMonth(), 1))}>
            {t('content.today')}
          </button>
          <button aria-label={t('content.next')} onClick={() => setMonth(new Date(year, m + 1, 1))}>
            ›
          </button>
        </div>
      </div>
      <div className="ct-grid">
        {Array.from({ length: 7 }, (_, i) => (
          <strong key={i}>{label.format(new Date(2026, 0, 5 + i))}</strong>
        ))}
        {Array.from({ length: count }, (_, i) => {
          const date = new Date(year, m, i + 1)
          const key = dayKey(date)
          const rows = dates.get(key) ?? []
          return (
            <div
              key={key}
              style={i === 0 ? { gridColumnStart: offset + 1 } : undefined}
              className={key === dayKey(today) ? 'ct-today' : ''}
            >
              <time dateTime={key}>{i + 1}</time>
              {rows.map((item) => (
                <button
                  key={item.key}
                  onClick={() => open(item)}
                  className={
                    item.group === 'published'
                      ? 'ct-published'
                      : key < dayKey(today)
                        ? 'ct-overdue'
                        : 'ct-review'
                  }
                >
                  {item.title || item.id}
                </button>
              ))}
            </div>
          )
        })}
      </div>
      {dates.has('') && (
        <details>
          <summary>
            {t('content.undated')} · {dates.get('')!.length}
          </summary>
          {dates.get('')!.map((item) => (
            <Title key={item.key} item={item} open={open} />
          ))}
        </details>
      )}
    </section>
  )
}
