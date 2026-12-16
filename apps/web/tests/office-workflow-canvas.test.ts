import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { AGENT_ROLES, type AgentOfficeState, type OfficeInteraction } from '@marketing-agent/shared'
import { vi_office } from '../../../packages/i18n/src/catalogs/vi/office.ts'
import { en_office } from '../../../packages/i18n/src/catalogs/en/office.ts'
import {
  buildSmoothFlowPath,
  computeDefaultHubSpokePositions,
  deriveLiveFlowEdges,
  fitWorkflowViewport,
  getWorkflowNodeDimensions,
  LEADER_ROLE,
} from '../src/components/office/office-workflow-graph.ts'
import { parseOfficeTelemetryEvent } from '../src/lib/useOfficeRealtime.ts'

function makeAgent(role: (typeof AGENT_ROLES)[number], status: AgentOfficeState['status'] = 'idle'): AgentOfficeState {
  return {
    agentDefId: `def-${role}`,
    role,
    department: role,
    name: role,
    displayName: role,
    personaName: role,
    isLeader: role === LEADER_ROLE,
    enabled: status !== 'offline',
    tier: 'standard',
    modelLabel: 'gpt-4o-mini',
    status,
    currentTaskId: status === 'working' || status === 'blocked' ? `task-${role}` : null,
    currentTaskTitle: status === 'working' ? `Task for ${role}` : null,
    currentActionVi: '',
    currentActionEn: '',
    deskPosition: { x: 0, y: 0, z: 0 },
    stats: { tasksCompletedToday: 0, tokensUsedToday: 0, costUsdToday: 0 },
  }
}

describe('AI Office live n8n-style workflow canvas', () => {
  it('places marketing-leader at (0,0) and arranges all 11 agents without card overlap', () => {
    const agents = AGENT_ROLES.map((role) => makeAgent(role))
    const positions = computeDefaultHubSpokePositions(agents)
    expect(Object.keys(positions)).toHaveLength(11)
    expect(positions[LEADER_ROLE]).toEqual({ x: 0, y: 0 })

    // Verify no two node cards intersect.
    const roles = Object.keys(positions)
    for (let i = 0; i < roles.length; i++) {
      for (let j = i + 1; j < roles.length; j++) {
        const a = roles[i]!
        const b = roles[j]!
        const pa = positions[a]!
        const pb = positions[b]!
        const da = getWorkflowNodeDimensions(a)
        const db = getWorkflowNodeDimensions(b)
        const overlapX = Math.abs(pa.x - pb.x) < (da.width + db.width) / 2
        const overlapY = Math.abs(pa.y - pb.y) < (da.height + db.height) / 2
        expect(overlapX && overlapY, `overlap between ${a} and ${b}`).toBe(false)
      }
    }

    const fit = fitWorkflowViewport(positions, { width: 1280, height: 720 })
    expect(fit.scale).toBeGreaterThanOrEqual(0.45)
    expect(fit.scale).toBeLessThanOrEqual(1.08)
  })

  it('builds valid cubic Bezier SVG paths and derives live working, peer Q&A, and blocker edges', () => {
    const agents = AGENT_ROLES.map((role) =>
      makeAgent(role, role === 'content-writer' ? 'working' : 'idle'),
    )
    const positions = computeDefaultHubSpokePositions(agents)
    const now = Date.parse('2026-12-16T07:00:10.000Z')
    const interactions: OfficeInteraction[] = [
      {
        messageId: 'm-req',
        createdAt: '2026-12-16T07:00:05.000Z',
        from: 'content-writer',
        to: 'seo-technical',
        kind: 'request',
        taskId: 't-1',
      },
      {
        messageId: 'm-rep',
        createdAt: '2026-12-16T07:00:07.000Z',
        from: 'seo-technical',
        to: 'content-writer',
        kind: 'reply',
        taskId: 't-1',
        replyToMessageId: 'm-req',
      },
      {
        messageId: 'm-stale',
        createdAt: '2026-12-16T06:50:00.000Z',
        from: 'paid-media',
        to: 'marketing-leader',
        kind: 'blocker',
        taskId: 't-old',
      },
    ]

    const geom = buildSmoothFlowPath(
      'content-writer',
      positions['content-writer']!,
      'seo-technical',
      positions['seo-technical']!,
      44,
    )
    expect(geom.path).toMatch(/^M .+ C .+, .+, .+$/)

    const edges = deriveLiveFlowEdges({
      agents,
      positions,
      interactions,
      activeRuns: [],
      liveTelemetry: {
        analytics: { thinking: true, activeTools: ['ga4_report'], updatedAt: now },
      },
      nowMs: now,
    })

    // 10 static Hub <-> Specialist spokes + 2 working edges (content-writer, analytics) + 2 fresh peer edges (stale excluded).
    expect(edges.filter((e) => e.kind === 'topology')).toHaveLength(10)
    expect(edges.some((e) => e.kind === 'working' && e.to === 'content-writer')).toBe(true)
    expect(edges.some((e) => e.kind === 'working' && e.to === 'analytics')).toBe(true)
    const peerReq = edges.find((e) => e.kind === 'request' && e.from === 'content-writer' && e.to === 'seo-technical')
    const peerRep = edges.find((e) => e.kind === 'reply' && e.from === 'seo-technical' && e.to === 'content-writer')
    expect(peerReq?.isPeer).toBe(true)
    expect(peerRep?.isPeer).toBe(true)
    expect(peerReq?.path).not.toEqual(peerRep?.path)
    expect(edges.some((e) => e.id === 'interaction:m-stale')).toBe(false)
  })

  it('parses metadata-only SSE telemetry events safely with tenant isolation', () => {
    const toolEv = parseOfficeTelemetryEvent(
      JSON.stringify({
        type: 'tool.started',
        companyId: 'co-1',
        at: '2026-12-16T07:00:00.000Z',
        payload: {
          runId: 'run-1',
          agentRole: 'seo-technical',
          toolName: 'kb_search',
          contentMd: 'must not appear',
        },
      }),
      'co-1',
    )
    expect(toolEv).toMatchObject({
      type: 'tool.started',
      role: 'seo-technical',
      toolName: 'kb_search',
    })
    expect(toolEv).not.toHaveProperty('contentMd')

    // Reject cross-tenant events and unsupported event names.
    expect(
      parseOfficeTelemetryEvent(
        JSON.stringify({ type: 'tool.started', companyId: 'co-2', payload: { role: 'analytics' } }),
        'co-1',
      ),
    ).toBeNull()
    expect(
      parseOfficeTelemetryEvent(
        JSON.stringify({ type: 'unknown.event', companyId: 'co-1', payload: {} }),
        'co-1',
      ),
    ).toBeNull()
  })

  it('keeps bilingual VI/EN office workflow keys aligned and wired into AiOfficeScreen', () => {
    expect(Object.keys(vi_office).sort()).toEqual(Object.keys(en_office).sort())
    expect(vi_office['office.actions.workflowView']).toBe('Luồng trực tiếp')
    expect(en_office['office.actions.workflowView']).toBe('Live Workflow')

    const screen = readFileSync(resolve(import.meta.dirname, '../src/screens/AiOfficeScreen.tsx'), 'utf8')
    const controls = readFileSync(resolve(import.meta.dirname, '../src/components/office/OfficeViewportControls.tsx'), 'utf8')
    expect(screen).toContain('OfficeWorkflowCanvas')
    expect(screen).toContain('activeRuns')
    expect(screen).toContain('onTelemetry')
    expect(controls).toContain("onViewModeChange('workflow')")
  })
})
