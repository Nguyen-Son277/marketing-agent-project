import { afterEach, beforeEach, expect, it } from 'vitest'
import { zipSync, strToU8 } from 'fflate'
import { createRoutesTestContext, tenant, addMember, configureCompanyModel, type RoutesTestContext } from './helpers/routes-helpers.ts'
import { setAgentRuntimeOverrides } from '../src/services/agent-services.ts'

let ctx: RoutesTestContext
let headers: Record<string, string>
let id: string
beforeEach(async () => {
  ctx = await createRoutesTestContext()
  const owner = await tenant(ctx, 'skill-owner@example.com', 'Studio')
  headers = owner.ownerCookie
  id = owner.company.id
})
afterEach(async () => { await ctx.close() })
const call = (method: string, path: string, body?: unknown, auth = headers) => ctx.client.request(method, `/api/companies/${id}/skills${path}`, { headers: auth, body })
const draft = { title: 'Test', category: 'seo', description: 'desc', bodyMd: 'unique custom instructions', files: [] }
it('keeps unpublished changes private, validates revisions and isolates company overrides', async () => {
  const other = await tenant(ctx, 'other-skills@example.com', 'Other')
  const viewer = await addMember(ctx, id, 'viewer-skills@example.com', 'viewer')
  const agent = (company = id) => ctx.repos.team.resolveAgent(company, 'marketing-leader').skills[0]!
  const base = agent()
  const path = '/' + base.name
  expect((await call('GET', path, undefined, other.ownerCookie)).status).toBe(404)
  expect((await call('PATCH', path, { draft, revision: 0 }, viewer.cookie)).status).toBe(403)
  expect((await call('PATCH', path, { draft, revision: 0 })).status).toBe(200)
  expect((await call('PATCH', path, { draft, revision: 0 })).status).toBe(409)
  expect((await call('GET', path, undefined, viewer.cookie)).body).not.toContain(draft.bodyMd)
  expect(agent().bodyMd).toBe(base.bodyMd)
  expect((await call('POST', path + '/publish', { revision: 1, major: false, note: 'release' })).status).toBe(200)
  expect(agent().bodyMd).toBe(draft.bodyMd)
  expect(agent(other.company.id).bodyMd).toBe(base.bodyMd)
  expect((await call('POST', path + '/restore', { revision: 2, version: '1.0' })).status).toBe(200)
  expect((await call('PATCH', path, { revision: 3, action: 'default' })).status).toBe(200)
  expect(agent().bodyMd).toBe(base.bodyMd)
})
it('imports multiple packages with references and only assigns published skills', async () => {
  const zip = zipSync({ 'a/SKILL.md': strToU8('---\nname: custom-test\n---\n# Method'), 'a/docs/how.md': strToU8('Example'), 'b/SKILL.md': strToU8('Second') })
  const files = [{ path: 'skills.zip', data: Buffer.from(zip).toString('base64') }]
  const preview = await call('POST', '/import/preview', { files })
  expect(preview.json()).toHaveLength(2)
  expect(preview.body).toContain('docs/how.md')
  const selection = [{ path: 'a/SKILL.md', name: 'custom-test' }]
  expect((await call('POST', '/import', { files, selection })).status).toBe(201)
  expect((await call('POST', '/import', { files, selection })).status).toBe(409)
  const roles = ['marketing-leader']
  expect((await call('PUT', '/custom-test/agents', { roles, revision: 1 })).status).toBe(409)
  expect((await call('POST', '/custom-test/publish', { revision: 1, major: false, note: '' })).status).toBe(200)
  expect((await call('PUT', '/custom-test/agents', { roles, revision: 2 })).status).toBe(200)
  const skill = ctx.repos.team.resolveAgent(id, roles[0]!).skills.find(s => s.name === 'custom-test')
  expect(skill?.references?.[0]?.content).toBe('Example')
  expect((await call('POST', '/import/preview', { files: [{ path: '../SKILL.md', data: 'YWJj' }] })).status).toBe(400)
})
it('streams a draft with read-only tools and records results without publishing', async () => {
  configureCompanyModel(ctx, id)
  let tools: string[] = []
  setAgentRuntimeOverrides(ctx.repos, { adapter: { async *chat(input) {
    tools = input.tools?.map(t => t.name) ?? []
    yield { type: 'text', text: 'test-output' }
    yield { type: 'done', finishReason: 'stop', usage: { promptTokens: 22, completionTokens: 7, cachedTokens: 0 } }
  } } })
  expect((await call('POST', '', { name: 'review', draft })).status).toBe(201)
  const body = { revision: 1, role: 'marketing-leader', knowledge: true, prompt: 'test', version: 'draft' }
  const run = await call('POST', '/review/test-runs', body)
  expect(run.body).toContain('test-output')
  expect(tools.sort()).toEqual(['kb_read', 'kb_search'])
  expect(run.body).toContain('"tokens":29')
  expect((await call('GET', '/review/test-runs')).body).toContain('test-output')
  expect(ctx.repos.team.companySkills(id).some(s => s.name === 'review')).toBe(false)
})

it('rejects tests over budget before opening a stream and denies viewer access to history', async () => {
  const { modelPk, providerId } = configureCompanyModel(ctx, id)
  const viewer = await addMember(ctx, id, 'view-skill-history@example.com', 'viewer')
  const agent = ctx.repos.team.resolveAgent(id, 'marketing-leader')
  const runId = ctx.repos.accounting.startRun({ companyId: id, agentDefId: agent.agentDef.id, modelId: modelPk, providerId })
  ctx.repos.accounting.finishRun(runId, { status: 'succeeded', tokensIn: 30, tokensOut: 10, costUsd: 100, latencyMs: 150, steps: 1 })
  const endpoint = '/' + agent.skills[0]!.name + '/test-runs'
  expect((await call('GET', endpoint, undefined, viewer.cookie)).status).toBe(403)
  const body = { revision: 0, role: agent.role, knowledge: false, prompt: 'test', version: 'default' }
  expect((await call('POST', endpoint, body)).status).toBe(429)
  expect((await call('GET', endpoint)).json()).toEqual([])
})
