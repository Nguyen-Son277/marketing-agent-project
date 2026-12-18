/**
 * Interactive n8n / Hub-and-Spoke live workflow canvas inside the AI Office.
 *
 * Places the Marketing Leader at the central hub with all 10 specialist agents
 * connected by smooth Bezier curves, surfaces zero-latency SSE tool/model/Q&A
 * activity pulses, supports dragging nodes, canvas panning, cursor-centered
 * zooming, and opens existing desk details or quick dispatch drawers on click.
 */
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type PointerEvent as ReactPointerEvent,
  type ReactNode,
  type WheelEvent as ReactWheelEvent,
} from 'react'
import type {
  AgentOfficeState,
  OfficeInteraction,
  OfficeRoom,
  WorkflowActiveRun,
} from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'
import type { OfficeLiveTelemetryEvent } from '../../lib/useOfficeRealtime.ts'
import { DEFAULT_ROLE_ICON, ROLE_ICONS } from './office-roles.ts'
import {
  clearWorkflowNodePositions,
  computeDefaultHubSpokePositions,
  deriveLiveFlowEdges,
  fitWorkflowViewport,
  getWorkflowNodeDimensions,
  LEADER_ROLE,
  loadWorkflowNodePositions,
  OFFICE_WORKFLOW_MAX_ZOOM,
  OFFICE_WORKFLOW_MIN_ZOOM,
  saveWorkflowNodePositions,
  type OfficeFlowEdge,
  type OfficeRoleTelemetry,
  type OfficeWorkflowViewport,
  type WorkflowNodePoint,
} from './office-workflow-graph.ts'
import './office-workflow.css'

const THEME_STORAGE_KEY = 'ma_office_wf_theme'

export interface OfficeWorkflowCanvasProps {
  readonly companyId: string
  readonly agents: readonly AgentOfficeState[]
  readonly rooms: readonly OfficeRoom[]
  readonly interactions: readonly OfficeInteraction[]
  readonly activeRuns: readonly WorkflowActiveRun[]
  readonly liveTelemetry: Readonly<Record<string, OfficeRoleTelemetry>>
  readonly liveFeed: readonly OfficeLiveTelemetryEvent[]
  readonly dimmedRoles: readonly string[]
  readonly selectedRole: string | null
  readonly reducedMotion: boolean
  readonly focusRoleTrigger?: { readonly role: string; readonly seq: number } | null
  readonly onSelectAgent: (role: string) => void
  readonly onDispatchAgent: (role: string) => void
  readonly onOpenBlockedTask?: (taskId: string) => void
  readonly onInspectTask?: (taskId: string) => void
}

type DragState =
  | {
      readonly kind: 'pan'
      readonly pointerId: number
      readonly startX: number
      readonly startY: number
      readonly origin: OfficeWorkflowViewport
    }
  | {
      readonly kind: 'node'
      readonly role: string
      readonly pointerId: number
      readonly startX: number
      readonly startY: number
      readonly origin: WorkflowNodePoint
      moved: boolean
    }

function readInitialCanvasDark(): boolean {
  if (typeof window === 'undefined' || !window.localStorage) return true
  const saved = window.localStorage.getItem(THEME_STORAGE_KEY)
  return saved === 'light' ? false : true
}

/** Interactive Hub-and-Spoke real-time workflow canvas for the 11 AI teammates. */
export function OfficeWorkflowCanvas({
  companyId,
  agents,
  rooms,
  interactions,
  activeRuns,
  liveTelemetry,
  liveFeed,
  dimmedRoles,
  selectedRole,
  reducedMotion,
  focusRoleTrigger,
  onSelectAgent,
  onDispatchAgent,
  onOpenBlockedTask,
  onInspectTask,
}: OfficeWorkflowCanvasProps): ReactNode {
  const { t, locale } = useI18n()
  const surfaceRef = useRef<HTMLDivElement>(null)
  const sizeRef = useRef({ width: 1200, height: 680 })
  const dragRef = useRef<DragState | null>(null)
  const fittedRef = useRef(false)

  const [darkCanvas, setDarkCanvas] = useState<boolean>(readInitialCanvasDark)
  const [hoveredRole, setHoveredRole] = useState<string | null>(null)
  const [feedExpanded, setFeedExpanded] = useState(true)
  const [nowMs, setNowMs] = useState(() => Date.now())
  const [viewport, setViewport] = useState<OfficeWorkflowViewport>({ x: 600, y: 340, scale: 0.92 })
  const [customPositions, setCustomPositions] = useState<Record<string, WorkflowNodePoint>>(() =>
    loadWorkflowNodePositions(companyId),
  )

  useEffect(() => {
    setCustomPositions(loadWorkflowNodePositions(companyId))
    fittedRef.current = false
  }, [companyId])

  // Refresh time-based TTL pulses gently every 2 seconds while interactions exist.
  useEffect(() => {
    if (interactions.length === 0) return
    const timer = window.setInterval(() => setNowMs(Date.now()), 2000)
    return () => window.clearInterval(timer)
  }, [interactions.length])

  const defaultPositions = useMemo(() => computeDefaultHubSpokePositions(agents), [agents])
  const positions = useMemo<Record<string, WorkflowNodePoint>>(() => {
    const merged: Record<string, WorkflowNodePoint> = { ...defaultPositions }
    for (const [role, pt] of Object.entries(customPositions)) {
      if (role in merged) merged[role] = pt
    }
    return merged
  }, [defaultPositions, customPositions])

  const fitView = useCallback(
    (targetPositions?: Readonly<Record<string, WorkflowNodePoint>>) => {
      const size = sizeRef.current
      if (size.width <= 0 || size.height <= 0) return
      setViewport(fitWorkflowViewport(targetPositions ?? positions, size))
      fittedRef.current = true
    },
    [positions],
  )

  useEffect(() => {
    const el = surfaceRef.current
    if (!el) return
    const measure = () => {
      sizeRef.current = { width: el.clientWidth, height: el.clientHeight }
      if (!fittedRef.current && Object.keys(positions).length > 0) {
        fitView(positions)
      }
    }
    measure()
    if (typeof ResizeObserver === 'undefined') {
      window.addEventListener('resize', measure)
      return () => window.removeEventListener('resize', measure)
    }
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    return () => observer.disconnect()
  }, [fitView, positions])

  // Center viewport smoothly when a teammate is picked from the bottom dock.
  useEffect(() => {
    if (!focusRoleTrigger) return
    const pt = positions[focusRoleTrigger.role]
    const size = sizeRef.current
    if (!pt || size.width <= 0 || size.height <= 0) return
    setViewport((prev) => {
      const nextScale = Math.max(prev.scale, 1.0)
      return {
        x: Math.round(size.width / 2 - pt.x * nextScale),
        y: Math.round(size.height / 2 - pt.y * nextScale),
        scale: nextScale,
      }
    })
  }, [focusRoleTrigger, positions])

  const roomByRole = useMemo(() => new Map(rooms.map((r) => [r.role as string, r])), [rooms])
  const agentByRole = useMemo(() => new Map(agents.map((a) => [a.role as string, a])), [agents])
  const dimmedSet = useMemo(() => new Set(dimmedRoles), [dimmedRoles])

  const activeRunByRole = useMemo(() => {
    const map = new Map<string, WorkflowActiveRun>()
    for (const run of activeRuns) {
      if (run.agentRole) map.set(run.agentRole, run)
    }
    return map
  }, [activeRuns])

  const edges = useMemo(
    () =>
      deriveLiveFlowEdges({
        agents,
        positions,
        interactions,
        activeRuns,
        liveTelemetry,
        nowMs,
      }),
    [agents, positions, interactions, activeRuns, liveTelemetry, nowMs],
  )

  const handleZoomBy = useCallback((factor: number) => {
    const size = sizeRef.current
    const cx = size.width / 2
    const cy = size.height / 2
    setViewport((prev) => {
      const nextScale = Math.min(
        OFFICE_WORKFLOW_MAX_ZOOM,
        Math.max(OFFICE_WORKFLOW_MIN_ZOOM, Number((prev.scale * factor).toFixed(3))),
      )
      const ratio = nextScale / prev.scale
      return {
        x: Math.round(cx - (cx - prev.x) * ratio),
        y: Math.round(cy - (cy - prev.y) * ratio),
        scale: nextScale,
      }
    })
  }, [])

  const handleWheel = useCallback((event: ReactWheelEvent<HTMLDivElement>) => {
    event.preventDefault()
    const el = surfaceRef.current
    if (!el) return
    const rect = el.getBoundingClientRect()
    const px = event.clientX - rect.left
    const py = event.clientY - rect.top
    const factor = event.deltaY < 0 ? 1.1 : 0.91
    setViewport((prev) => {
      const nextScale = Math.min(
        OFFICE_WORKFLOW_MAX_ZOOM,
        Math.max(OFFICE_WORKFLOW_MIN_ZOOM, Number((prev.scale * factor).toFixed(3))),
      )
      const ratio = nextScale / prev.scale
      return {
        x: Math.round(px - (px - prev.x) * ratio),
        y: Math.round(py - (py - prev.y) * ratio),
        scale: nextScale,
      }
    })
  }, [])

  const handleCanvasPointerDown = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return
      if (event.target instanceof Element && event.target.closest('[data-wf-interactive]')) return
      event.preventDefault()
      event.currentTarget.setPointerCapture(event.pointerId)
      dragRef.current = {
        kind: 'pan',
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        origin: viewport,
      }
    },
    [viewport],
  )

  const handleNodePointerDown = useCallback(
    (role: string, event: ReactPointerEvent<HTMLDivElement>) => {
      if (event.button !== 0) return
      if (event.target instanceof Element && event.target.closest('button[data-wf-action]')) return
      event.stopPropagation()
      const origin = positions[role] ?? { x: 0, y: 0 }
      surfaceRef.current?.setPointerCapture(event.pointerId)
      dragRef.current = {
        kind: 'node',
        role,
        pointerId: event.pointerId,
        startX: event.clientX,
        startY: event.clientY,
        origin,
        moved: false,
      }
    },
    [positions],
  )

  const handlePointerMove = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current
      if (!drag || drag.pointerId !== event.pointerId) return
      const dx = event.clientX - drag.startX
      const dy = event.clientY - drag.startY
      if (drag.kind === 'pan') {
        setViewport({
          ...drag.origin,
          x: Math.round(drag.origin.x + dx),
          y: Math.round(drag.origin.y + dy),
        })
      } else {
        if (!drag.moved && Math.hypot(dx, dy) < 5) return
        drag.moved = true
        const nextPt: WorkflowNodePoint = {
          x: Math.round(drag.origin.x + dx / viewport.scale),
          y: Math.round(drag.origin.y + dy / viewport.scale),
        }
        setCustomPositions((prev) => ({ ...prev, [drag.role]: nextPt }))
      }
    },
    [viewport.scale],
  )

  const handlePointerUp = useCallback(
    (event: ReactPointerEvent<HTMLDivElement>) => {
      const drag = dragRef.current
      if (!drag || drag.pointerId !== event.pointerId) return
      dragRef.current = null
      if (event.currentTarget.hasPointerCapture(event.pointerId)) {
        event.currentTarget.releasePointerCapture(event.pointerId)
      }
      if (drag.kind === 'node') {
        if (drag.moved) {
          setCustomPositions((latest) => {
            saveWorkflowNodePositions(companyId, latest)
            return latest
          })
        } else {
          onSelectAgent(drag.role)
        }
      }
    },
    [companyId, onSelectAgent],
  )

  const handleResetLayout = useCallback(() => {
    clearWorkflowNodePositions(companyId)
    setCustomPositions({})
    fitView(defaultPositions)
  }, [companyId, defaultPositions, fitView])

  const toggleCanvasTheme = useCallback(() => {
    setDarkCanvas((prev) => {
      const next = !prev
      try {
        window.localStorage.setItem(THEME_STORAGE_KEY, next ? 'dark' : 'light')
      } catch {
        // Ignore storage errors.
      }
      return next
    })
  }, [])

  const formatFeedLine = useCallback(
    (ev: OfficeLiveTelemetryEvent): string => {
      const roleName = (r?: string) => {
        if (!r) return 'AI'
        const ag = agentByRole.get(r)
        return ag?.personaName ?? ag?.displayName ?? r
      }
      if (ev.type === 'agent.message' && ev.from && ev.to) {
        const kindLabel = t(`office.exchanges.kind.${ev.kind ?? 'request'}` as never)
        return `${roleName(ev.from)} → ${roleName(ev.to)} · ${kindLabel}`
      }
      if (ev.type === 'tool.started' && ev.toolName) {
        return `${roleName(ev.role)} · ${t('office.workflow.callingTool', { tool: ev.toolName })}`
      }
      if (ev.type === 'model.started' || ev.type === 'leader.thinking') {
        return `${roleName(ev.role)} · ${t('office.workflow.thinking')}`
      }
      if (ev.type === 'task.updated') {
        const statusLabel = ev.status ? t(`office.task.status.${ev.status}` as never) : ''
        return `${ev.taskTitle ?? roleName(ev.role)}${statusLabel ? ` · ${statusLabel}` : ''}`
      }
      if (ev.type === 'office.ping') {
        return `${roleName(ev.role)} · ${t('office.actions.ping')}`
      }
      return `${roleName(ev.role)} · ${ev.type}`
    },
    [agentByRole, t],
  )

  const getEdgeLabel = useCallback(
    (kind: OfficeFlowEdge['kind']): string | null => {
      if (kind === 'topology') return null
      if (kind === 'working') return t('office.workflow.edge.working')
      if (kind === 'request') return t('office.workflow.edge.request')
      if (kind === 'reply') return t('office.workflow.edge.reply')
      if (kind === 'blocker') return t('office.workflow.edge.blocker')
      if (kind === 'handoff') return t('office.workflow.edge.handoff')
      return null
    },
    [t],
  )

  return (
    <div
      ref={surfaceRef}
      className={`office-wf-surface ${darkCanvas ? 'office-wf--dark' : 'office-wf--light'}`}
      role="region"
      aria-label={t('office.workflow.canvasLabel')}
      onWheel={handleWheel}
      onPointerDown={handleCanvasPointerDown}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      onLostPointerCapture={() => {
        dragRef.current = null
      }}
    >
      {/* Subtle panning dot/doodle backdrop matching the reference n8n / 9Router style */}
      <div
        className="office-wf-backdrop"
        aria-hidden="true"
        style={{
          backgroundPosition: `${viewport.x}px ${viewport.y}px`,
          backgroundSize: `${Math.max(24, Math.round(32 * viewport.scale))}px ${Math.max(24, Math.round(32 * viewport.scale))}px`,
        }}
      />

      {/* Transformed infinite canvas world */}
      <div
        className="office-wf-world"
        style={{
          transform: `translate(${viewport.x}px, ${viewport.y}px) scale(${viewport.scale})`,
        }}
      >
        {/* SVG Bezier edges & traveling live signal pulses */}
        <svg className="office-wf-svg" aria-hidden="true" focusable="false">
          <defs>
            <filter id="wf-edge-glow" x="-30%" y="-30%" width="160%" height="160%">
              <feGaussianBlur stdDeviation="2.4" result="blur" />
              <feMerge>
                <feMergeNode in="blur" />
                <feMergeNode in="SourceGraphic" />
              </feMerge>
            </filter>
          </defs>

          {edges.map((edge) => {
            const isRelatedToHover =
              hoveredRole !== null && (edge.from === hoveredRole || edge.to === hoveredRole)
            const isDimmed =
              (dimmedSet.has(edge.from) && dimmedSet.has(edge.to)) ||
              (hoveredRole !== null && !isRelatedToHover && !edge.active)
            const edgeLabel = getEdgeLabel(edge.kind)
            const motionDuration = edge.kind === 'working' ? '2.4s' : '1.6s'

            return (
              <g
                key={edge.id}
                className={`office-wf-edge-group office-wf-edge--${edge.kind}${isRelatedToHover ? ' is-highlighted' : ''}${isDimmed ? ' is-dimmed' : ''}`}
              >
                <path
                  d={edge.path}
                  fill="none"
                  className="office-wf-edge-path"
                  filter={edge.active ? 'url(#wf-edge-glow)' : undefined}
                />
                {edge.active && !reducedMotion ? (
                  <circle r={edge.isPeer ? 4 : 3.5} className="office-wf-edge-dot">
                    <animateMotion dur={motionDuration} repeatCount="indefinite" path={edge.path} />
                  </circle>
                ) : null}
                {edge.active && edgeLabel ? (
                  <g transform={`translate(${edge.labelX}, ${edge.labelY})`}>
                    <rect
                      x={-48}
                      y={-11}
                      width={96}
                      height={22}
                      rx={11}
                      className="office-wf-edge-pill-bg"
                    />
                    <text textAnchor="middle" dominantBaseline="central" className="office-wf-edge-pill-text">
                      {edgeLabel}
                    </text>
                  </g>
                ) : null}
              </g>
            )
          })}
        </svg>

        {/* Interactive Hub & Specialist Agent Nodes */}
        {agents.map((agent) => {
          const pt = positions[agent.role] ?? { x: 0, y: 0 }
          const dim = getWorkflowNodeDimensions(agent.role)
          const room = roomByRole.get(agent.role)
          const isHub = agent.role === LEADER_ROLE
          const run = activeRunByRole.get(agent.role)
          const tel = liveTelemetry[agent.role]
          // Only live SSE telemetry or active run tools count as actively running; never static preset tool grants.
          const activeTool = tel?.activeTools[0] ?? run?.tools[0]?.name
          const isThinking = Boolean(tel?.thinking || run?.modelRequest)
          const isRecentlyPinged = Boolean(tel?.lastPingAt && nowMs - tel.lastPingAt < 4500)
          const effectiveStatus =
            !agent.enabled
              ? 'offline'
              : activeTool || isThinking
                ? 'working'
                : agent.status
          const isSelected = selectedRole === agent.role
          const isDimmed = dimmedSet.has(agent.role)
          const icon = ROLE_ICONS[agent.role] ?? DEFAULT_ROLE_ICON
          const accent = isHub ? '#EA580C' : (room?.themeColor ?? '#3B82F6')

          const taskTitleLabel = agent.currentTaskTitle
          const liveBadgeText = activeTool
            ? taskTitleLabel
              ? `${taskTitleLabel} · ${t('office.workflow.callingTool', { tool: activeTool })}`
              : t('office.workflow.callingTool', { tool: activeTool })
            : isThinking
              ? taskTitleLabel
                ? `${taskTitleLabel} · ${t('office.workflow.thinking')}`
                : t('office.workflow.thinking')
              : effectiveStatus === 'blocked'
                ? taskTitleLabel
                  ? `${t('office.workflow.waitingUser')}: ${taskTitleLabel}`
                  : t('office.workflow.waitingUser')
                : effectiveStatus === 'working' && taskTitleLabel
                  ? taskTitleLabel
                  : effectiveStatus === 'reviewing' && taskTitleLabel
                    ? taskTitleLabel
                    : effectiveStatus === 'idle' && agent.queuedTaskTitle
                      ? t('office.workflow.queuedTask', { title: agent.queuedTaskTitle })
                      : null

          const isQueuedOnly = effectiveStatus === 'idle' && Boolean(agent.queuedTaskTitle)
          const inspectableTaskId = agent.currentTaskId ?? agent.queuedTaskId ?? null

          return (
            <div
              key={agent.role}
              data-wf-interactive
              data-role={agent.role}
              role="button"
              tabIndex={0}
              aria-label={`${agent.displayName} (${t(`office.status.${effectiveStatus}` as never)})`}
              aria-pressed={isSelected}
              className={[
                'office-wf-node',
                isHub ? 'office-wf-node--hub' : '',
                `office-wf-node--${effectiveStatus}`,
                isSelected ? 'is-selected' : '',
                isDimmed ? 'is-dimmed' : '',
                isRecentlyPinged ? 'is-pinged' : '',
              ]
                .filter(Boolean)
                .join(' ')}
              style={{
                width: dim.width,
                minHeight: dim.height,
                left: pt.x - dim.width / 2,
                top: pt.y - dim.height / 2,
                ['--wf-accent' as string]: accent,
              }}
              onPointerDown={(e) => handleNodePointerDown(agent.role, e)}
              onPointerEnter={() => setHoveredRole(agent.role)}
              onPointerLeave={() => setHoveredRole((prev) => (prev === agent.role ? null : prev))}
              onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                  e.preventDefault()
                  onSelectAgent(agent.role)
                }
              }}
            >
              {/* Connection handle dots */}
              <span className="office-wf-port office-wf-port--top" aria-hidden="true" />
              <span className="office-wf-port office-wf-port--bottom" aria-hidden="true" />
              <span className="office-wf-port office-wf-port--left" aria-hidden="true" />
              <span className="office-wf-port office-wf-port--right" aria-hidden="true" />

              <div className="office-wf-node__row">
                <div className="office-wf-node__icon" style={{ background: accent }}>
                  <span>{icon}</span>
                  <span className={`office-wf-node__dot office-wf-node__dot--${effectiveStatus}`} />
                </div>
                <div className="office-wf-node__body">
                  <div className="office-wf-node__title">
                    <span>{agent.displayName}</span>
                  </div>
                  <div className="office-wf-node__sub">
                    <span>{agent.personaName}</span>
                    <span>·</span>
                    <span>{t(`office.status.${effectiveStatus}` as never)}</span>
                  </div>
                </div>
                {agent.enabled ? (
                  <button
                    type="button"
                    data-wf-action
                    className="office-wf-node__quick"
                    title={t('office.workflow.quickDispatch')}
                    aria-label={`${t('office.workflow.quickDispatch')} — ${agent.displayName}`}
                    onClick={(e) => {
                      e.stopPropagation()
                      onDispatchAgent(agent.role)
                    }}
                  >
                    +
                  </button>
                ) : null}
              </div>

              {liveBadgeText ? (
                <div
                  className={`office-wf-node__live office-wf-node__live--${isQueuedOnly ? 'queued' : effectiveStatus}`}
                >
                  <span className="office-wf-node__live-text" title={liveBadgeText}>
                    {liveBadgeText}
                  </span>
                  {effectiveStatus === 'blocked' && agent.currentTaskId && (onOpenBlockedTask || onInspectTask) ? (
                    <button
                      type="button"
                      data-wf-action
                      className="office-wf-node__unblock"
                      onClick={(e) => {
                        e.stopPropagation()
                        if (onOpenBlockedTask) onOpenBlockedTask(agent.currentTaskId!)
                        else onInspectTask?.(agent.currentTaskId!)
                      }}
                    >
                      {t('office.workflow.openBlockedTask')}
                    </button>
                  ) : inspectableTaskId && onInspectTask && !isQueuedOnly ? (
                    <button
                      type="button"
                      data-wf-action
                      className="office-wf-node__inspect"
                      onClick={(e) => {
                        e.stopPropagation()
                        onInspectTask(inspectableTaskId)
                      }}
                    >
                      {t('office.workflow.viewResult')}
                    </button>
                  ) : null}
                </div>
              ) : null}
            </div>
          )
        })}
      </div>

      {/* Bottom-left n8n-style zoom & canvas controls matching the reference screenshot */}
      <div className="office-wf-controls" data-wf-interactive>
        <button
          type="button"
          className="office-wf-ctrl-btn"
          onClick={() => handleZoomBy(1.18)}
          title={t('office.actions.zoomIn')}
          aria-label={t('office.actions.zoomIn')}
        >
          +
        </button>
        <button
          type="button"
          className="office-wf-ctrl-btn"
          onClick={() => handleZoomBy(0.84)}
          title={t('office.actions.zoomOut')}
          aria-label={t('office.actions.zoomOut')}
        >
          −
        </button>
        <button
          type="button"
          className="office-wf-ctrl-btn"
          onClick={() => fitView()}
          title={`${t('office.workflow.fitView')} (${Math.round(viewport.scale * 100)}%)`}
          aria-label={t('office.workflow.fitView')}
        >
          ⛶
        </button>
        <button
          type="button"
          className="office-wf-ctrl-btn"
          onClick={handleResetLayout}
          title={t('office.workflow.resetLayout')}
          aria-label={t('office.workflow.resetLayout')}
        >
          ↺
        </button>
        <button
          type="button"
          className="office-wf-ctrl-btn"
          onClick={toggleCanvasTheme}
          title={t('office.workflow.toggleTheme')}
          aria-label={t('office.workflow.toggleTheme')}
        >
          {darkCanvas ? '☀️' : '🌙'}
        </button>
      </div>

      {/* Collapsible real-time activity feed panel (top-right) */}
      <aside className="office-wf-feed" data-wf-interactive aria-label={t('office.workflow.liveFeed')}>
        <button
          type="button"
          className="office-wf-feed__head"
          onClick={() => setFeedExpanded((v) => !v)}
          aria-expanded={feedExpanded}
        >
          <span className="office-wf-feed__title">
            <span className="office-wf-feed__pulse" />
            {t('office.workflow.liveFeed')}
          </span>
          <span className="office-wf-feed__toggle">{feedExpanded ? '▾' : '▸'}</span>
        </button>
        {feedExpanded ? (
          <div className="office-wf-feed__body">
            <div className="office-wf-legend">
              <span className="office-wf-legend__item office-wf-legend__item--working">
                {t('office.workflow.edge.working')}
              </span>
              <span className="office-wf-legend__item office-wf-legend__item--request">
                {t('office.workflow.edge.request')}
              </span>
              <span className="office-wf-legend__item office-wf-legend__item--reply">
                {t('office.workflow.edge.reply')}
              </span>
              <span className="office-wf-legend__item office-wf-legend__item--blocker">
                {t('office.workflow.edge.blocker')}
              </span>
            </div>
            {liveFeed.length === 0 ? (
              <div className="office-wf-feed__empty">{t('office.workflow.liveFeedEmpty')}</div>
            ) : (
              <ol className="office-wf-feed__list">
                {liveFeed.slice(0, 8).map((ev) => (
                  <li key={ev.id} className="office-wf-feed__item">
                    {ev.taskId && onInspectTask ? (
                      <button
                        type="button"
                        className="office-wf-feed__item-btn"
                        onClick={() => onInspectTask(ev.taskId!)}
                        title={t('office.workflow.viewResult')}
                      >
                        <span className="office-wf-feed__msg">{formatFeedLine(ev)}</span>
                        <span className="office-wf-feed__cta">{t('office.workflow.viewResult')} →</span>
                      </button>
                    ) : (
                      <span className="office-wf-feed__msg">{formatFeedLine(ev)}</span>
                    )}
                    <span className="office-wf-feed__time">
                      {new Date(ev.at).toLocaleTimeString(locale === 'en' ? 'en-US' : 'vi-VN', {
                        hour: '2-digit',
                        minute: '2-digit',
                        second: '2-digit',
                      })}
                    </span>
                  </li>
                ))}
              </ol>
            )}
            <div className="office-wf-feed__hint">{t('office.workflow.dragHint')}</div>
          </div>
        ) : null}
      </aside>
    </div>
  )
}
