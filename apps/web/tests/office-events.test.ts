import { describe, expect, it } from 'vitest'
import { parseOfficeInteractionEvent } from '../src/lib/office-events.ts'
const payload = { messageId: 'm', from: 'content-writer', to: 'analytics', kind: 'request', createdAt: '2026-10-29T04:00:00.000Z', taskId: null }
const wire = (companyId = 'a', fields = payload, type = 'agent.message') => JSON.stringify({ type, companyId, payload: fields })
describe('office interaction event validation', () => {
  it('accepts only persisted metadata for the current company', () => expect(parseOfficeInteractionEvent(wire(), 'a')).toEqual(payload))
  it('rejects another company and unscoped events', () => {
    expect(parseOfficeInteractionEvent(wire('b'), 'a')).toBeNull()
    expect(parseOfficeInteractionEvent(JSON.stringify({ type: 'agent.message', payload }), 'a')).toBeNull()
  })
  it('ignores invalid JSON, unknown endpoints, missing identity and task-only events', () => {
    expect(parseOfficeInteractionEvent('bad', 'a')).toBeNull()
    expect(parseOfficeInteractionEvent(wire('a', { ...payload, from: 'unknown' }), 'a')).toBeNull()
    expect(parseOfficeInteractionEvent(wire('a', { ...payload, messageId: '' }), 'a')).toBeNull()
    expect(parseOfficeInteractionEvent(wire('a', payload, 'task.updated'), 'a')).toBeNull()
  })
  it('strips unexpected message bodies', () => expect(parseOfficeInteractionEvent(JSON.stringify({ type: 'agent.message', companyId: 'a', payload: { ...payload, contentMd: 'private' } }), 'a')).not.toHaveProperty('contentMd'))
})
