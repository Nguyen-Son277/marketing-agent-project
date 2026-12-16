import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { API_ROUTES } from '@marketing-agent/shared'
import { vi_tasks } from '../../../packages/i18n/src/catalogs/vi/tasks.ts'
import { en_tasks } from '../../../packages/i18n/src/catalogs/en/tasks.ts'
import { parseOfficeInteractionEvent } from '../src/lib/office-events.ts'

describe('real inter-agent Q&A and blocked task response UI', () => {
  it('exposes the taskRespond API route contract', () => {
    expect(API_ROUTES.taskRespond('task-123')).toBe('/api/tasks/task-123/respond')
  })

  it('keeps bilingual VI/EN keys aligned for blocked clarification and Q&A message kinds', () => {
    const requiredKeys = [
      'tasks.blockedPromptTitle',
      'tasks.blockedPromptHint',
      'tasks.blockedAnswerPlaceholder',
      'tasks.resumeDownstreamLabel',
      'tasks.sendAnswerAndResume',
      'tasks.answerRequired',
      'tasks.answerQueued',
      'tasks.answerQueuedWithDownstream',
      'tasks.senderUser',
      'tasks.messageKind.request',
      'tasks.messageKind.reply',
      'tasks.messageKind.blocker',
      'tasks.messageKind.handoff',
    ] as const

    for (const key of requiredKeys) {
      expect(vi_tasks[key]).toBeTruthy()
      expect(en_tasks[key]).toBeTruthy()
    }
    expect(Object.keys(vi_tasks).sort()).toEqual(Object.keys(en_tasks).sort())
  })

  it('wires TasksScreen to respondTask, downstream resume toggle, message badges, and live agent.message refresh', () => {
    const src = readFileSync(resolve(import.meta.dirname, '../src/screens/TasksScreen.tsx'), 'utf8')
    expect(src).toContain('api.respondTask')
    expect(src).toContain('resumeDownstream')
    expect(src).toContain("selectedTask.status === 'blocked'")
    expect(src).toContain("parsed.type === 'agent.message'")
    expect(src).toContain('getMessageKindBadge')
    expect(src).toContain('formatMessageParty')
  })

  it('accepts correlated peer request and reply metadata events in office SSE parser without leaking bodies', () => {
    const req = parseOfficeInteractionEvent(
      JSON.stringify({
        type: 'agent.message',
        companyId: 'co-1',
        payload: {
          messageId: 'm-req-1',
          createdAt: '2026-12-16T06:00:00.000Z',
          from: 'content-writer',
          to: 'seo-technical',
          kind: 'request',
          taskId: 'task-1',
        },
      }),
      'co-1',
    )
    expect(req).toEqual({
      messageId: 'm-req-1',
      createdAt: '2026-12-16T06:00:00.000Z',
      from: 'content-writer',
      to: 'seo-technical',
      kind: 'request',
      taskId: 'task-1',
    })

    const reply = parseOfficeInteractionEvent(
      JSON.stringify({
        type: 'agent.message',
        companyId: 'co-1',
        payload: {
          messageId: 'm-rep-1',
          createdAt: '2026-12-16T06:00:02.000Z',
          from: 'seo-technical',
          to: 'content-writer',
          kind: 'reply',
          taskId: 'task-1',
          replyToMessageId: 'm-req-1',
          contentMd: 'must be stripped',
        },
      }),
      'co-1',
    )
    expect(reply).toEqual({
      messageId: 'm-rep-1',
      createdAt: '2026-12-16T06:00:02.000Z',
      from: 'seo-technical',
      to: 'content-writer',
      kind: 'reply',
      taskId: 'task-1',
      replyToMessageId: 'm-req-1',
    })
    expect(reply).not.toHaveProperty('contentMd')
  })
})
