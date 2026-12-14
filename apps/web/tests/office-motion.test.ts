import { describe, expect, it } from 'vitest'
import { OFFICE_ROOMS, OFFICE_PERSONA_NAMES, type AgentOfficeState, type OfficeInteraction } from '@marketing-agent/shared'
import { arrangeOfficeRooms, getOfficeHome, getOfficePath, OfficeMotionController } from '../src/components/office/office-motion.ts'
const rooms = arrangeOfficeRooms(OFFICE_ROOMS)
const now = Date.parse('2026-10-29T04:00:00.000Z')
const agents = rooms.map(room => ({ role: room.role, enabled: true, status: 'idle', personaName: OFFICE_PERSONA_NAMES[room.role] })) as AgentOfficeState[]
function message(id: string, from = 'content-writer', to = 'analytics', at = now): OfficeInteraction { return { messageId: id, createdAt: new Date(at).toISOString(), from, to, kind: 'request', taskId: null } }
function controller() { const motion = new OfficeMotionController(); motion.baseline([]); return motion }
describe('office motion scheduler', () => {
  it('does not animate initial history; preserves one actor per role', () => {
    const motion = new OfficeMotionController(); motion.ingest([message('old')], now)
    const frame = motion.frame(now, agents, rooms)
    expect(frame.meetings).toHaveLength(0); expect(Object.keys(frame.poses)).toHaveLength(11)
  })
  it('starts a real exchange, walks to the recipient, talks and returns home', () => {
    const motion = controller(); motion.ingest([message('one')], now)
    expect(motion.frame(now, agents, rooms).poses['content-writer']?.mode).toBe('walking')
    expect(motion.frame(now + 6100, agents, rooms).poses['content-writer']?.mode).toBe('talking')
    expect(motion.frame(now + 9200, agents, rooms).poses['content-writer']?.mode).toBe('walking')
    expect(motion.frame(now + 16000, agents, rooms).poses['content-writer']?.position).toEqual(getOfficeHome(rooms.find(r => r.role === 'content-writer')!))
  })
  it('deduplicates SSE/poll snapshots without resetting a journey', () => {
    const motion = controller(); motion.ingest([message('one')], now); motion.frame(now, agents, rooms)
    motion.ingest([message('one')], now + 1000)
    const frame = motion.frame(now + 2000, agents, rooms)
    expect(frame.meetings).toHaveLength(1); expect(frame.poses['content-writer']?.position).not.toEqual(getOfficeHome(rooms.find(r => r.role === 'content-writer')!))
  })
  it('reserves both actors and permits independent pairs', () => {
    const motion = controller(); motion.ingest([message('a'), message('b', 'analytics', 'marketing-leader'), message('c', 'social-media', 'paid-media')], now)
    expect(motion.frame(now, agents, rooms).meetings).toHaveLength(2)
    expect(motion.frame(now + 16000, agents, rooms).meetings.map(m => m.messageId)).toEqual(['b'])
  })
  it('merges correlated fast replies into the same visit', () => {
    const motion = controller(); motion.ingest([message('request')], now); motion.frame(now, agents, rooms)
    motion.ingest([{ ...message('reply', 'analytics', 'content-writer'), kind: 'reply', replyToMessageId: 'request' }], now + 100)
    expect(motion.frame(now + 200, agents, rooms).meetings.map(m => m.messageId)).toEqual(['reply'])
  })
  it('ignores stale, self, unknown and offline interactions', () => {
    const motion = controller(); motion.ingest([message('stale', undefined, undefined, now - 31000), message('self', 'analytics', 'analytics'), message('unknown', 'missing'), message('disabled')], now)
    const offline = agents.map(a => a.role === 'analytics' ? { ...a, status: 'offline' as const } : a)
    expect(motion.frame(now, offline, rooms).meetings).toHaveLength(0)
  })
  it('reduced motion shows a meeting but keeps people at home', () => {
    const motion = controller(); motion.ingest([message('one')], now)
    const frame = motion.frame(now, agents, rooms, true)
    expect(frame.meetings).toHaveLength(1); expect(frame.poses['content-writer']?.mode).toBe('idle')
  })
  it('bounds pending work and expires it instead of replaying an old backlog', () => {
    const motion = controller()
    motion.ingest(Array.from({ length: 40 }, (_, i) => message(`queued-${String(i).padStart(2, '0')}`)), now)
    expect(motion.frame(now, agents, rooms).meetings[0]?.messageId).toBe('queued-20')
    expect(motion.frame(now + 31000, agents, rooms).meetings).toHaveLength(0)
    expect(motion.active).toBe(false)
  })
  it('routes each pair only through clear lanes and their own desk approaches', () => {
    for (const from of rooms) for (const to of rooms) {
      if (from.role === to.role) continue
      const path = getOfficePath(from, to)
      for (let i = 1; i < path.length; i++) for (let step = 0; step <= 10; step++) {
        const a = path[i - 1]!, b = path[i]!, x = a[0] + (b[0] - a[0]) * step / 10, z = a[2] + (b[2] - a[2]) * step / 10
        for (const room of rooms.filter(r => r.role !== from.role && r.role !== to.role)) expect(x > room.gridX / 100 && x < (room.gridX + room.width) / 100 && z > room.gridY / 100 && z < (room.gridY + room.height) / 100).toBe(false)
      }
    }
  })
})
