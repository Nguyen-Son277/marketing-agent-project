/**
 * Pure Hub-and-Spoke layout, Bezier path geometry, live flow edge derivation,
 * and viewport fitting for the n8n-style AI Office workflow canvas.
 */
import type { AgentOfficeState, OfficeInteraction, WorkflowActiveRun } from '@marketing-agent/shared'

/** Dimensions for workflow node cards (centered on their coordinate). */
export const OFFICE_WORKFLOW_NODE_SIZE = {
  hubWidth: 236,
  hubHeight: 68,
  nodeWidth: 224,
  nodeHeight: 64,
} as const

export const OFFICE_WORKFLOW_MIN_ZOOM = 0.45
export const OFFICE_WORKFLOW_MAX_ZOOM = 2.0
export const LEADER_ROLE = 'marketing-leader'

/** 2D canvas coordinate (center of a node card). */
export interface WorkflowNodePoint {
  readonly x: number
  readonly y: number
}

/** Pan/zoom viewport transform in container pixel coordinates. */
export interface OfficeWorkflowViewport {
  readonly x: number
  readonly y: number
  readonly scale: number
}

/** Visual classification of a rendered workflow connection edge. */
export type OfficeFlowEdgeKind = 'topology' | 'working' | 'request' | 'reply' | 'blocker' | 'handoff'

/** Computed SVG edge descriptor with Bezier path and label midpoint. */
export interface OfficeFlowEdge {
  readonly id: string
  readonly from: string
  readonly to: string
  readonly kind: OfficeFlowEdgeKind
  readonly active: boolean
  readonly isPeer: boolean
  readonly path: string
  readonly labelX: number
  readonly labelY: number
  readonly createdAt?: string
  readonly taskId?: string | null
}

/** Zero-latency live telemetry aggregated per agent role. */
export interface OfficeRoleTelemetry {
  readonly thinking: boolean
  readonly activeTools: readonly string[]
  readonly model?: string
  readonly lastPingAt?: number
  readonly updatedAt: number
}

/** Balanced Hub-and-Spoke default coordinates around `marketing-leader` at (0, 0). */
const DEFAULT_ROLE_COORDINATES: Readonly<Record<string, WorkflowNodePoint>> = {
  'marketing-leader': { x: 0, y: 0 },
  // Top arc — Strategy & Analytics
  'market-research': { x: -195, y: -245 },
  analytics: { x: 195, y: -245 },
  // Left wing — Content, SEO & Web
  'seo-technical': { x: -425, y: -115 },
  'content-writer': { x: -455, y: 12 },
  'web-technical': { x: -425, y: 138 },
  // Right wing — Distribution & Paid Channels
  'social-media': { x: 425, y: -115 },
  'paid-media': { x: 455, y: 12 },
  'email-crm': { x: 425, y: 138 },
  // Bottom arc — Creative & Community
  'design-video': { x: -195, y: 245 },
  'community-care': { x: 195, y: 245 },
}

/** Returns width & height of the card for `role`. */
export function getWorkflowNodeDimensions(role: string): { width: number; height: number } {
  if (role === LEADER_ROLE) {
    return { width: OFFICE_WORKFLOW_NODE_SIZE.hubWidth, height: OFFICE_WORKFLOW_NODE_SIZE.hubHeight }
  }
  return { width: OFFICE_WORKFLOW_NODE_SIZE.nodeWidth, height: OFFICE_WORKFLOW_NODE_SIZE.nodeHeight }
}

/**
 * Computes default non-overlapping Hub-and-Spoke node centers for all agents.
 * Always places `marketing-leader` at `(0, 0)` and arranges specialists around it.
 */
export function computeDefaultHubSpokePositions(
  agents: readonly Pick<AgentOfficeState, 'role'>[],
): Record<string, WorkflowNodePoint> {
  const positions: Record<string, WorkflowNodePoint> = {}
  const unknownRoles: string[] = []

  for (const agent of agents) {
    const preset = DEFAULT_ROLE_COORDINATES[agent.role]
    if (preset) {
      positions[agent.role] = { x: preset.x, y: preset.y }
    } else {
      unknownRoles.push(agent.role)
    }
  }

  // Fallback radial ring for any future custom roles beyond the 11 canonical specialists.
  const count = unknownRoles.length
  for (let i = 0; i < count; i++) {
    const angle = (Math.PI * 2 * i) / Math.max(count, 1) - Math.PI / 2
    positions[unknownRoles[i]!] = {
      x: Math.round(Math.cos(angle) * 580),
      y: Math.round(Math.sin(angle) * 340),
    }
  }
  return positions
}

/**
 * Builds an organic cubic Bezier SVG path between two node cards, choosing the closest
 * horizontal or vertical handle edges dynamically as nodes are dragged.
 */
export function buildSmoothFlowPath(
  fromRole: string,
  from: WorkflowNodePoint,
  toRole: string,
  to: WorkflowNodePoint,
  curveBow = 0,
): { path: string; labelX: number; labelY: number } {
  const fromDim = getWorkflowNodeDimensions(fromRole)
  const toDim = getWorkflowNodeDimensions(toRole)
  const dx = to.x - from.x
  const dy = to.y - from.y

  // Decide whether horizontal (left/right) or vertical (top/bottom) ports give a smoother curve.
  const horizontal = Math.abs(dx) * 0.72 >= Math.abs(dy)
  let x1: number
  let y1: number
  let x2: number
  let y2: number
  let cx1: number
  let cy1: number
  let cx2: number
  let cy2: number

  if (horizontal) {
    const dir = dx >= 0 ? 1 : -1
    x1 = from.x + dir * (fromDim.width / 2)
    y1 = from.y
    x2 = to.x - dir * (toDim.width / 2)
    y2 = to.y
    const span = Math.max(Math.abs(x2 - x1) * 0.48, 56)
    cx1 = x1 + dir * span
    cy1 = y1 + curveBow
    cx2 = x2 - dir * span
    cy2 = y2 + curveBow
  } else {
    const dir = dy >= 0 ? 1 : -1
    x1 = from.x
    y1 = from.y + dir * (fromDim.height / 2)
    x2 = to.x
    y2 = to.y - dir * (toDim.height / 2)
    const span = Math.max(Math.abs(y2 - y1) * 0.48, 48)
    cx1 = x1 + curveBow
    cy1 = y1 + dir * span
    cx2 = x2 + curveBow
    cy2 = y2 - dir * span
  }

  // Exact cubic Bezier midpoint at t = 0.5 for crisp pill placement.
  const labelX = 0.125 * x1 + 0.375 * cx1 + 0.375 * cx2 + 0.125 * x2
  const labelY = 0.125 * y1 + 0.375 * cy1 + 0.375 * cy2 + 0.125 * y2

  const fmt = (n: number) => Math.round(n * 10) / 10
  return {
    path: `M ${fmt(x1)} ${fmt(y1)} C ${fmt(cx1)} ${fmt(cy1)}, ${fmt(cx2)} ${fmt(cy2)}, ${fmt(x2)} ${fmt(y2)}`,
    labelX: fmt(labelX),
    labelY: fmt(labelY),
  }
}

/** Interaction lifetime on the live workflow canvas (30s for fresh pulses). */
export const LIVE_EDGE_TTL_MS = 30_000

/**
 * Derives both the static Hub-and-Spoke topology edges and live animated flow edges
 * (active working spokes, peer `agent_ask` inquiries/replies, and `blocker` escalations).
 */
export function deriveLiveFlowEdges(params: {
  readonly agents: readonly AgentOfficeState[]
  readonly positions: Readonly<Record<string, WorkflowNodePoint>>
  readonly interactions: readonly OfficeInteraction[]
  readonly activeRuns: readonly WorkflowActiveRun[]
  readonly liveTelemetry: Readonly<Record<string, OfficeRoleTelemetry>>
  readonly nowMs: number
}): readonly OfficeFlowEdge[] {
  const { agents, positions, interactions, activeRuns, liveTelemetry, nowMs } = params
  const edges: OfficeFlowEdge[] = []
  const hubPos = positions[LEADER_ROLE]

  const activeRoles = new Set<string>()
  for (const run of activeRuns) {
    if (run.agentRole) activeRoles.add(run.agentRole)
  }
  for (const [role, tel] of Object.entries(liveTelemetry)) {
    if (tel.thinking || tel.activeTools.length > 0) activeRoles.add(role)
  }

  // 1. Base Hub <-> Specialist topology spokes (and active working pulses).
  if (hubPos) {
    for (const agent of agents) {
      if (agent.role === LEADER_ROLE) continue
      const targetPos = positions[agent.role]
      if (!targetPos) continue
      const geom = buildSmoothFlowPath(LEADER_ROLE, hubPos, agent.role, targetPos, 0)
      edges.push({
        id: `topology:${LEADER_ROLE}->${agent.role}`,
        from: LEADER_ROLE,
        to: agent.role,
        kind: 'topology',
        active: false,
        isPeer: false,
        ...geom,
      })

      const isWorking =
        agent.status === 'working' ||
        agent.status === 'reviewing' ||
        activeRoles.has(agent.role)
      if (isWorking) {
        edges.push({
          id: `working:${LEADER_ROLE}->${agent.role}`,
          from: LEADER_ROLE,
          to: agent.role,
          kind: 'working',
          active: true,
          isPeer: false,
          ...geom,
        })
      }
    }
  }

  // 2. Live inter-agent exchange edges (request, reply, blocker, handoff) within TTL.
  const seenDirectional = new Set<string>()
  for (const msg of interactions) {
    if (msg.from === msg.to) continue
    const fromPos = positions[msg.from]
    const toPos = positions[msg.to]
    if (!fromPos || !toPos) continue
    const ts = Date.parse(msg.createdAt)
    if (!Number.isFinite(ts) || nowMs - ts > LIVE_EDGE_TTL_MS || ts - nowMs > 5000) continue

    const dirKey = `${msg.from}->${msg.to}:${msg.kind}`
    if (seenDirectional.has(dirKey)) continue
    seenDirectional.add(dirKey)

    const isPeer = msg.from !== LEADER_ROLE && msg.to !== LEADER_ROLE
    const bow = isPeer ? (msg.kind === 'reply' ? -44 : 44) : msg.kind === 'reply' ? -24 : 24
    const geom = buildSmoothFlowPath(msg.from, fromPos, msg.to, toPos, bow)
    edges.push({
      id: `interaction:${msg.messageId}`,
      from: msg.from,
      to: msg.to,
      kind: msg.kind,
      active: true,
      isPeer,
      createdAt: msg.createdAt,
      taskId: msg.taskId,
      ...geom,
    })
  }

  return edges
}

/** Computes a viewport centering and fitting all workflow nodes inside `container`. */
export function fitWorkflowViewport(
  positions: Readonly<Record<string, WorkflowNodePoint>>,
  container: { readonly width: number; readonly height: number },
  padding = 72,
): OfficeWorkflowViewport {
  const entries = Object.entries(positions)
  if (entries.length === 0 || container.width <= 0 || container.height <= 0) {
    return { x: container.width / 2, y: container.height / 2, scale: 1 }
  }

  let minX = Infinity
  let maxX = -Infinity
  let minY = Infinity
  let maxY = -Infinity
  for (const [role, pt] of entries) {
    const dim = getWorkflowNodeDimensions(role)
    minX = Math.min(minX, pt.x - dim.width / 2)
    maxX = Math.max(maxX, pt.x + dim.width / 2)
    minY = Math.min(minY, pt.y - dim.height / 2)
    maxY = Math.max(maxY, pt.y + dim.height / 2)
  }

  const graphW = Math.max(maxX - minX, 240)
  const graphH = Math.max(maxY - minY, 180)
  const availW = Math.max(container.width - padding * 2, 160)
  const availH = Math.max(container.height - padding * 2, 160)
  const scale = Math.min(
    1.08,
    Math.max(OFFICE_WORKFLOW_MIN_ZOOM, Math.min(availW / graphW, availH / graphH)),
  )
  const centerX = (minX + maxX) / 2
  const centerY = (minY + maxY) / 2
  return {
    x: Math.round(container.width / 2 - centerX * scale),
    y: Math.round(container.height / 2 - centerY * scale),
    scale: Number(scale.toFixed(3)),
  }
}

const POSITIONS_STORAGE_PREFIX = 'ma_office_wf_pos_v1:'

/** Loads saved custom node offsets for `companyId`, ignoring malformed entries. */
export function loadWorkflowNodePositions(companyId: string): Record<string, WorkflowNodePoint> {
  if (typeof window === 'undefined' || !window.localStorage) return {}
  try {
    const raw = window.localStorage.getItem(`${POSITIONS_STORAGE_PREFIX}${companyId}`)
    if (!raw) return {}
    const parsed = JSON.parse(raw) as Record<string, unknown>
    const out: Record<string, WorkflowNodePoint> = {}
    for (const [role, val] of Object.entries(parsed)) {
      if (typeof val === 'object' && val !== null) {
        const pt = val as { x?: unknown; y?: unknown }
        if (typeof pt.x === 'number' && Number.isFinite(pt.x) && typeof pt.y === 'number' && Number.isFinite(pt.y)) {
          out[role] = { x: Math.round(pt.x), y: Math.round(pt.y) }
        }
      }
    }
    return out
  } catch {
    return {}
  }
}

/** Persists custom node coordinates for `companyId`. */
export function saveWorkflowNodePositions(
  companyId: string,
  positions: Readonly<Record<string, WorkflowNodePoint>>,
): void {
  if (typeof window === 'undefined' || !window.localStorage) return
  try {
    window.localStorage.setItem(`${POSITIONS_STORAGE_PREFIX}${companyId}`, JSON.stringify(positions))
  } catch {
    // Ignore storage quota / private mode errors.
  }
}

/** Clears saved custom node coordinates for `companyId`. */
export function clearWorkflowNodePositions(companyId: string): void {
  if (typeof window === 'undefined' || !window.localStorage) return
  try {
    window.localStorage.removeItem(`${POSITIONS_STORAGE_PREFIX}${companyId}`)
  } catch {
    // Ignore storage errors.
  }
}
