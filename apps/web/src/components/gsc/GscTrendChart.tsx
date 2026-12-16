/**
 * Pure SVG dual-metric daily trend chart for Google Search Console Clicks & Impressions.
 *
 * Uses theme CSS variables so it renders legibly in both Light Mode and Dark Mode
 * without adding external charting dependencies.
 */
import { useMemo, useState, type ReactNode } from 'react'
import type { GscDailyPoint } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'

export function GscTrendChart({
  daily,
}: {
  daily: readonly GscDailyPoint[]
}): ReactNode {
  const { t, formatNumber } = useI18n()
  const [hoveredIdx, setHoveredIdx] = useState<number | null>(null)
  const [showImpressions, setShowImpressions] = useState(true)

  const layout = useMemo(() => {
    const width = 760
    const height = 210
    const padL = 44
    const padR = 44
    const padT = 16
    const padB = 30
    const plotW = width - padL - padR
    const plotH = height - padT - padB
    const maxClicks = Math.max(1, ...daily.map((d) => d.clicks))
    const maxImp = Math.max(1, ...daily.map((d) => d.impressions))
    const stepX = daily.length > 1 ? plotW / (daily.length - 1) : 0

    const points = daily.map((d, i) => {
      const x = daily.length > 1 ? padL + i * stepX : padL + plotW / 2
      const yClicks = padT + plotH - (d.clicks / maxClicks) * plotH
      const yImp = padT + plotH - (d.impressions / maxImp) * plotH
      return { x, yClicks, yImp, raw: d }
    })

    const linePath = (coords: { x: number; y: number }[]) =>
      coords.map((pt, idx) => `${idx === 0 ? 'M' : 'L'} ${pt.x.toFixed(1)} ${pt.y.toFixed(1)}`).join(' ')

    const clickPath = linePath(points.map((p) => ({ x: p.x, y: p.yClicks })))
    const clickArea =
      points.length > 0
        ? `${clickPath} L ${points[points.length - 1]!.x.toFixed(1)} ${(padT + plotH).toFixed(1)} L ${points[0]!.x.toFixed(1)} ${(padT + plotH).toFixed(1)} Z`
        : ''
    const impPath = linePath(points.map((p) => ({ x: p.x, y: p.yImp })))

    return { width, height, padL, padR, padT, padB, plotW, plotH, maxClicks, maxImp, points, clickPath, clickArea, impPath }
  }, [daily])

  if (daily.length === 0) {
    return (
      <div
        style={{
          padding: 20,
          borderRadius: 8,
          border: '1px solid var(--mau-vien)',
          background: 'var(--mau-nen-phu)',
          color: 'var(--mau-chu-mo)',
          fontSize: 13,
          textAlign: 'center',
        }}
      >
        {t('gsc.chart.empty')}
      </div>
    )
  }

  const active = hoveredIdx !== null ? layout.points[hoveredIdx] : null
  const labelIndices =
    daily.length <= 6
      ? daily.map((_, i) => i)
      : [0, Math.floor(daily.length / 3), Math.floor((2 * daily.length) / 3), daily.length - 1]

  return (
    <div
      style={{
        padding: 14,
        borderRadius: 10,
        border: '1px solid var(--mau-vien)',
        background: 'var(--mau-be-mat)',
      }}
    >
      <div
        className="hang"
        style={{ justifyContent: 'space-between', alignItems: 'center', marginBottom: 8, flexWrap: 'wrap', gap: 8 }}
      >
        <strong style={{ fontSize: 14 }}>{t('gsc.chart.title')}</strong>
        <div className="hang" style={{ gap: 12, fontSize: 12, alignItems: 'center' }}>
          <span className="hang" style={{ gap: 5 }}>
            <span
              style={{
                width: 10,
                height: 10,
                borderRadius: 2,
                background: 'var(--mau-chinh)',
                display: 'inline-block',
              }}
            />
            {t('gsc.chart.clicks')}
          </span>
          <label className="hang" style={{ gap: 5, cursor: 'pointer' }}>
            <input
              type="checkbox"
              checked={showImpressions}
              onChange={(e) => setShowImpressions(e.target.checked)}
            />
            <span
              style={{
                width: 10,
                height: 10,
                borderRadius: 2,
                background: '#6366f1',
                display: 'inline-block',
              }}
            />
            {t('gsc.chart.impressions')}
          </label>
        </div>
      </div>

      {active ? (
        <div
          className="hang"
          style={{
            gap: 14,
            fontSize: 12,
            marginBottom: 6,
            padding: '6px 10px',
            borderRadius: 6,
            background: 'var(--mau-nen-phu)',
            color: 'var(--mau-chu)',
            flexWrap: 'wrap',
          }}
        >
          <strong>{active.raw.date}</strong>
          <span>
            {t('gsc.chart.clicks')}: <strong className="so">{formatNumber(Math.round(active.raw.clicks))}</strong>
          </span>
          <span>
            {t('gsc.chart.impressions')}:{' '}
            <strong className="so">{formatNumber(Math.round(active.raw.impressions))}</strong>
          </span>
          <span>
            CTR: <strong className="so">{(active.raw.ctr * 100).toFixed(1)}%</strong>
          </span>
          <span>
            {t('gsc.table.position')}: <strong className="so">#{active.raw.position.toFixed(1)}</strong>
          </span>
        </div>
      ) : null}

      <svg
        viewBox={`0 0 ${layout.width} ${layout.height}`}
        style={{ width: '100%', height: 'auto', display: 'block' }}
        role="img"
        aria-label={t('gsc.chart.title')}
        onMouseLeave={() => setHoveredIdx(null)}
      >
        {/* Horizontal gridlines */}
        {[0, 0.5, 1].map((frac) => {
          const y = layout.padT + layout.plotH * (1 - frac)
          return (
            <g key={frac}>
              <line
                x1={layout.padL}
                y1={y}
                x2={layout.width - layout.padR}
                y2={y}
                stroke="var(--mau-vien)"
                strokeDasharray="3 3"
              />
              <text
                x={layout.padL - 6}
                y={y + 4}
                textAnchor="end"
                fontSize="10"
                fill="var(--mau-chu-mo)"
              >
                {formatNumber(Math.round(layout.maxClicks * frac))}
              </text>
              {showImpressions ? (
                <text
                  x={layout.width - layout.padR + 6}
                  y={y + 4}
                  textAnchor="start"
                  fontSize="10"
                  fill="var(--mau-chu-mo)"
                >
                  {formatNumber(Math.round(layout.maxImp * frac))}
                </text>
              ) : null}
            </g>
          )
        })}

        {/* Clicks area & line */}
        {layout.clickArea ? (
          <path d={layout.clickArea} fill="var(--mau-chinh)" opacity="0.12" />
        ) : null}
        {layout.clickPath ? (
          <path d={layout.clickPath} fill="none" stroke="var(--mau-chinh)" strokeWidth="2.4" />
        ) : null}

        {/* Impressions line */}
        {showImpressions && layout.impPath ? (
          <path
            d={layout.impPath}
            fill="none"
            stroke="#6366f1"
            strokeWidth="1.8"
            strokeDasharray="4 3"
          />
        ) : null}

        {/* X-axis labels */}
        {labelIndices.map((idx) => {
          const pt = layout.points[idx]
          if (!pt) return null
          return (
            <text
              key={idx}
              x={pt.x}
              y={layout.height - 8}
              textAnchor="middle"
              fontSize="10"
              fill="var(--mau-chu-mo)"
            >
              {pt.raw.date.slice(5)}
            </text>
          )
        })}

        {/* Hover targets & highlight dot */}
        {layout.points.map((pt, idx) => (
          <g key={pt.raw.date}>
            {hoveredIdx === idx ? (
              <>
                <line
                  x1={pt.x}
                  y1={layout.padT}
                  x2={pt.x}
                  y2={layout.padT + layout.plotH}
                  stroke="var(--mau-chu-mo)"
                  strokeOpacity="0.4"
                />
                <circle cx={pt.x} cy={pt.yClicks} r="4.5" fill="var(--mau-chinh)" />
                {showImpressions ? <circle cx={pt.x} cy={pt.yImp} r="3.5" fill="#6366f1" /> : null}
              </>
            ) : null}
            <rect
              x={pt.x - Math.max(8, layout.plotW / Math.max(1, layout.points.length * 2))}
              y={layout.padT}
              width={Math.max(16, layout.plotW / Math.max(1, layout.points.length))}
              height={layout.plotH}
              fill="transparent"
              onMouseEnter={() => setHoveredIdx(idx)}
            />
          </g>
        ))}
      </svg>
    </div>
  )
}
