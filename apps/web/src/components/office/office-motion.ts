import type { AgentOfficeState, OfficeInteraction, OfficeRoom } from '@marketing-agent/shared'

export type OfficePoint = [number, number, number]
export interface OfficeActorPose {
  position: OfficePoint
  heading: number
  mode: 'idle' | 'working' | 'walking' | 'talking' | 'offline'
  partnerRole?: string
}
export const INTERACTION_TTL_MS = 30_000
export const MAX_PENDING_INTERACTIONS = 20

/** A regular open campus: 1.2-world-unit aisles between low room platforms. */
export function arrangeOfficeRooms(rooms: readonly OfficeRoom[]): OfficeRoom[] {
  const order = ['market-research', 'marketing-leader', 'content-writer', 'seo-technical', 'paid-media', 'social-media', 'email-crm', 'web-technical', 'design-video', 'community-care', 'analytics']
  return rooms.map(room => {
    const index = Math.max(0, order.indexOf(room.role))
    return { ...room, gridX: 100 + index % 3 * 400, gridY: 100 + Math.floor(index / 3) * 300, width: 280, height: 200 }
  })
}
export function getOfficeHome(room: OfficeRoom): OfficePoint {
  return [(room.gridX + room.width / 2) / 100, 0, (room.gridY + room.height / 2) / 100 + 0.3]
}
export function getOfficePath(from: OfficeRoom, to: OfficeRoom): OfficePoint[] {
  const a = getOfficeHome(from)
  const b = getOfficeHome(to)
  const exitA = (from.gridY + from.height) / 100 + 0.5
  const exitB = (to.gridY + to.height) / 100 + 0.5
  // The west spine never intersects a room. Horizontal lanes run below every row.
  const points: OfficePoint[] = [a, [a[0] - 0.85, 0, a[2]], [a[0] - 0.85, 0, exitA], [0.5, 0, exitA], [0.5, 0, exitB], [b[0] + 0.85, 0, exitB], [b[0] + 0.85, 0, b[2]]]
  return points.filter((point, index) => index === 0 || distance(point, points[index - 1]!) > 0.001)
}
function distance(a: OfficePoint, b: OfficePoint): number { return Math.hypot(b[0] - a[0], b[2] - a[2]) }
function heading(a: OfficePoint, b: OfficePoint): number { return Math.atan2(a[0] - b[0], a[2] - b[2]) }
function along(path: readonly OfficePoint[], progress: number): { position: OfficePoint; heading: number } {
  const lengths = path.slice(1).map((point, i) => distance(path[i]!, point))
  let remaining = Math.max(0, Math.min(1, progress)) * lengths.reduce((sum, n) => sum + n, 0)
  for (let i = 0; i < lengths.length; i++) {
    if (remaining <= lengths[i]! || i === lengths.length - 1) {
      const a = path[i]!, b = path[i + 1]!, t = lengths[i]! ? remaining / lengths[i]! : 1
      return { position: [a[0] + (b[0] - a[0]) * t, 0, a[2] + (b[2] - a[2]) * t], heading: heading(a, b) }
    }
    remaining -= lengths[i]!
  }
  return { position: path[0] ?? [0, 0, 0], heading: 0 }
}
interface Visit { message: OfficeInteraction; startedAt: number; path: OfficePoint[]; travelMs: number; reply?: OfficeInteraction }
export interface OfficeMotionFrame { poses: Record<string, OfficeActorPose>; meetings: readonly OfficeInteraction[] }

/** Pure deterministic scheduler. Task refreshes never recreate it; only a company switch does. */
export class OfficeMotionController {
  private readonly seen = new Set<string>()
  private pending: OfficeInteraction[] = []
  private visits: Visit[] = []
  private initialized = false

  get active(): boolean { return this.pending.length > 0 || this.visits.length > 0 }

  baseline(messages: readonly OfficeInteraction[]): void {
    if (this.initialized) return
    this.initialized = true
    for (const message of messages) this.seen.add(message.messageId)
  }
  ingest(messages: readonly OfficeInteraction[], now: number): void {
    if (!this.initialized) { this.baseline(messages); return }
    for (const message of [...messages].sort((a, b) => a.createdAt.localeCompare(b.createdAt) || a.messageId.localeCompare(b.messageId))) {
      if (this.seen.has(message.messageId)) continue
      this.seen.add(message.messageId)
      const at = Date.parse(message.createdAt)
      if (!Number.isFinite(at) || now - at > INTERACTION_TTL_MS || at - now > 5000 || message.from === message.to) continue
      const visit = this.visits.find(v => message.replyToMessageId === v.message.messageId && message.from === v.message.to && message.to === v.message.from)
      if (visit) { visit.reply = message; continue }
      // A correlated reply already queued with its request belongs to the same meeting.
      if (message.replyToMessageId && this.pending.some(p => p.messageId === message.replyToMessageId)) continue
      this.pending.push(message)
    }
    if (this.pending.length > MAX_PENDING_INTERACTIONS) this.pending = this.pending.slice(-MAX_PENDING_INTERACTIONS)
    if (this.seen.size > 2000) {
      const retained = [...this.seen].slice(-1000)
      this.seen.clear(); for (const id of retained) this.seen.add(id)
    }
  }
  frame(now: number, agents: readonly AgentOfficeState[], rooms: readonly OfficeRoom[], reducedMotion = false): OfficeMotionFrame {
    const roomByRole = new Map(rooms.map(room => [room.role, room]))
    const available = new Set(agents.filter(agent => agent.status !== 'offline' && agent.enabled).map(agent => agent.role as string))
    const valid = (message: OfficeInteraction) => available.has(message.from) && available.has(message.to) && roomByRole.has(message.from as OfficeRoom['role']) && roomByRole.has(message.to as OfficeRoom['role'])
    this.visits = this.visits.filter(v => valid(v.message) && now < v.startedAt + v.travelMs * 2 + 3000)
    const reserved = new Set(this.visits.flatMap(v => [v.message.from, v.message.to]))
    this.pending = this.pending.filter(message => now - Date.parse(message.createdAt) <= INTERACTION_TTL_MS && valid(message))
    const waiting: OfficeInteraction[] = []
    for (const message of this.pending) {
      if (reserved.has(message.from) || reserved.has(message.to)) { waiting.push(message); continue }
      const path = getOfficePath(roomByRole.get(message.from as OfficeRoom['role'])!, roomByRole.get(message.to as OfficeRoom['role'])!)
      const length = path.slice(1).reduce((sum, point, index) => sum + distance(path[index]!, point), 0)
      this.visits.push({ message, startedAt: now, path, travelMs: reducedMotion ? 0 : Math.min(6000, Math.max(2000, length / 3 * 1000)) })
      reserved.add(message.from); reserved.add(message.to)
    }
    this.pending = waiting
    const poses: Record<string, OfficeActorPose> = {}
    for (const agent of agents) {
      const room = roomByRole.get(agent.role)
      if (!room) continue
      poses[agent.role] = { position: getOfficeHome(room), heading: 0, mode: agent.status === 'offline' ? 'offline' : agent.status === 'working' || agent.status === 'reviewing' ? 'working' : 'idle' }
    }
    for (const visit of this.visits) {
      const { message, startedAt, travelMs, path } = visit
      const elapsed = now - startedAt
      const target = poses[message.to]!
      if (reducedMotion) { poses[message.from]!.partnerRole = message.to; target.partnerRole = message.from; continue }
      if (elapsed < travelMs) poses[message.from] = { ...along(path, elapsed / travelMs), mode: 'walking', partnerRole: message.to }
      else if (elapsed < travelMs + 3000) {
        const visitor = path[path.length - 1]!
        poses[message.from] = { position: visitor, heading: heading(visitor, target.position), mode: 'talking', partnerRole: message.to }
        target.heading = heading(target.position, visitor); target.mode = 'talking'; target.partnerRole = message.from
      } else poses[message.from] = { ...along([...path].reverse(), (elapsed - travelMs - 3000) / travelMs), mode: 'walking', partnerRole: message.to }
    }
    return { poses, meetings: this.visits.map(v => v.reply ?? v.message) }
  }
}
