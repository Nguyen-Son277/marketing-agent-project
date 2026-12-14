import { z } from 'zod'
import { conflict, newId, notFound, nowIso, parseOrThrow, skillCode, skillDraft, validation, type SkillTrial, type SkillVersion } from '@marketing-agent/shared'
import { createRuntimeDeps, runAgent } from '@marketing-agent/agent-runtime'
import { CostMeter } from '@marketing-agent/llm'
import type { AppContext } from '../context.ts'
import { readAuth, requireManage, requireMembership, requireTenancyState } from '../http/middleware.ts'
import { readJsonBody, type RequestContext, type Router } from '../http/router.ts'
import { library } from '../services/skill-library.ts'
import { attachment, importPackages, unpack } from '../services/skill-import.ts'
import { readLimitsView } from '../services/company-settings.ts'
import { createKbTools } from '@marketing-agent/kb'
import { runtimeOptions, embeddingFor } from '../services/agent-services.ts'

const root = '/api/companies/:companyId/skills'
const item = root + '/:name'
const revision = z.number().int().nonnegative()
const draft = z.object({ name: skillCode, draft: skillDraft })
const uploadBody = (r: RequestContext) => readJsonBody(r.req, 15 * 1024 * 1024)

export function registerSkills(router: Router, ctx: AppContext) {
  const { repos } = ctx
  const { db } = repos
  const read = [requireMembership(repos)]
  const write = [...read, requireManage]
  function scope(r: RequestContext) {
    const { companyId, role } = requireTenancyState(r)
    const user = readAuth(r)!.user
    const name = r.params.name ?? ''
    const audit = (action: string, target = name) => repos.accounting.audit({ companyId, userId: user.id, action: 'skill.' + action, target, payload: {} })
    return { companyId, name, user, audit, ...library(repos, companyId, role === 'owner' || role === 'admin') }
  }
  function store(company: string, asset: Awaited<ReturnType<typeof attachment>>) {
    db.run('INSERT OR IGNORE INTO skill_files(company_id,hash,data,content,mime) VALUES(?,?,?,?,?)',
      [company, asset.file.hash, asset.data, asset.content, asset.mime])
  }
  router.get(root, r => r.json(200, scope(r).list()), read)
  router.get(item, r => r.json(200, scope(r).detail(r.params.name!)), read)
  router.get(item + '/versions', r => r.json(200, scope(r).detail(r.params.name!).versions), write)
  router.post(root, async r => {
    const data = parseOrThrow(draft, await r.body())
    const api = scope(r)
    r.json(201, db.tx(() => {
      const saved = api.save(data.name, data.draft)
      api.audit('create', data.name)
      return saved
    }))
  }, write)
  router.post(root + '/import/preview', async r => {
    const body = parseOrThrow(z.object({ files: z.unknown() }), await uploadBody(r))
    const bundles = await importPackages(body.files)
    r.json(200, bundles.map(({ path, name, draft }) => ({ path, name, draft })))
  }, write)
  router.post(root + '/import', async r => {
    const body = parseOrThrow(z.object({ files: z.unknown(), selection: z.array(z.object({ path: z.string(), name: skillCode, revision: revision.optional() })).min(1).max(100) }), await uploadBody(r))
    const bundles = await importPackages(body.files)
    const api = scope(r)
    r.json(201, db.tx(() => body.selection.map(choice => {
      const bundle = bundles.find(b => b.path === choice.path)
      if (!bundle) throw validation('Thiếu SKILL.md')
      for (const asset of bundle.assets) store(api.companyId, asset)
      api.audit('import', choice.name)
      return api.save(choice.name, bundle.draft, choice.revision).name
    })))
  }, write)
  router.post(item + '/files', async r => {
    const entries = unpack([await uploadBody(r)])
    if (entries.size !== 1) throw validation('Chọn một tệp')
    const [path, bytes] = [...entries][0]!
    const asset = await attachment(path, bytes)
    const api = scope(r)
    api.detail(api.name)
    store(api.companyId, asset)
    api.audit('upload')
    r.json(200, asset.file)
  }, write)
  router.get(item + '/files/:hash', r => {
    const api = scope(r)
    const skill = api.detail(api.name)
    const hash = r.params.hash!
    if (![skill.content, ...skill.versions].some(v => v.files.some(f => f.hash === hash))) throw notFound('Tệp không tồn tại')
    r.json(200, db.get('SELECT content,data,mime FROM skill_files WHERE company_id=? AND hash=?', [api.companyId, hash]))
  }, write)
  router.patch(item, async r => {
    const input = parseOrThrow(z.object({ revision, draft: skillDraft.optional(), action: z.enum(['archive', 'default']).optional() }), await r.body())
    const api = scope(r)
    const { name } = api
    r.json(200, db.tx(() => {
      const skill = api.detail(name)
      api.audit(input.action ?? 'edit')
      if (input.draft) return api.save(name, input.draft, input.revision)
      if (!input.action || skill.builtin !== (input.action === 'default')) throw validation('Thao tác không hợp lệ')
      if (!skill.builtin) api.assign(name, [])
      api.write(name, input.revision, { draft: skill.builtin ? null : JSON.stringify(skill.content), published: null, archived: Number(!skill.builtin) })
      return api.detail(name)
    }))
  }, write)
  router.post(item + '/publish', async r => {
    const input = parseOrThrow(z.object({ revision, major: z.boolean(), note: z.string().max(2000) }), await r.body())
    const api = scope(r)
    const { name } = api
    r.json(200, db.tx(() => {
      const skill = api.detail(name)
      if (!skill.draft || !skill.content.bodyMd.trim() || skill.archived) throw validation('Cần bản nháp có nội dung')
      const [major = 0, minor = 0] = skill.versions[0]?.version.split('.').map(Number) ?? []
      const version = !major || input.major ? `${major + 1}.0` : `${major}.${minor + 1}`
      const snapshot: SkillVersion = { ...skill.content, version, author: api.user.name, note: input.note, date: nowIso() }
      api.write(name, input.revision, { published: version, draft: null })
      db.run('INSERT INTO skill_versions(company_id,name,version,snapshot) VALUES(?,?,?,?)', [api.companyId, name, version, JSON.stringify(snapshot)])
      api.audit('publish', name + '@' + version)
      return api.detail(name)
    }))
  }, write)
  router.post(item + '/restore', async r => {
    const input = parseOrThrow(z.object({ revision, version: z.string() }), await r.body())
    const api = scope(r)
    const snapshot = api.detail(api.name).versions.find(v => v.version === input.version)
    if (!snapshot) throw notFound('Không tìm thấy phiên bản')
    r.json(200, db.tx(() => {
      api.audit('restore')
      return api.save(api.name, skillDraft.parse(snapshot), input.revision)
    }))
  }, write)
  router.put(item + '/agents', async r => {
    const input = parseOrThrow(z.object({ roles: z.array(z.string()).max(100), revision }), await r.body())
    const api = scope(r)
    const skill = api.detail(api.name)
    if (!skill.version && !skill.builtin) throw conflict('Cần phát hành trước khi gán')
    r.json(200, db.tx(() => {
      api.write(api.name, input.revision, {})
      api.assign(api.name, input.roles)
      api.audit('assign')
      return api.detail(api.name)
    }))
  }, write)
  const trials = item + '/test-runs'
  router.get(trials, r => {
    const { companyId, name } = scope(r)
    r.json(200, db.all<{trial: string}>('SELECT trial FROM skill_test_runs WHERE company_id=? AND name=? ORDER BY rowid DESC LIMIT 50', [companyId, name]).map(row => JSON.parse(row.trial)))
  }, write)
  router.patch(trials + '/:id', async r => {
    const data = parseOrThrow(z.object({ rating: z.enum(['pass', 'fail']), comment: z.string().max(4000) }), await r.body())
    const { companyId, name, audit } = scope(r)
    const row = db.get<{trial: string}>('SELECT trial FROM skill_test_runs WHERE company_id=? AND name=? AND id=?', [companyId, name, r.params.id!])
    if (!row) throw notFound('Không tìm thấy lần thử')
    const trial = { ...JSON.parse(row.trial), ...data }
    db.run('UPDATE skill_test_runs SET trial=? WHERE id=? AND company_id=?', [JSON.stringify(trial), r.params.id!, companyId])
    audit('review')
    r.json(200, trial)
  }, write)
  router.post(trials, async r => {
    const input = parseOrThrow(z.object({ role: z.string(), knowledge: z.boolean(), prompt: z.string().trim().min(1).max(32000), version: z.string(), revision }), await r.body())
    const api = scope(r)
    const { companyId, name, user } = api
    const skill = api.detail(name)
    if (input.revision !== skill.revision) throw conflict('Kỹ năng đã thay đổi')
    const content = input.version === 'draft' && skill.draft ? skill.content : input.version === 'default' ? skill.original : skill.versions.find(v => v.version === input.version)
    if (!content?.bodyMd.trim()) throw validation('Thiếu phiên bản hoặc nội dung')
    const agent = repos.team.resolveAgent(companyId, input.role)
    const kb = input.knowledge ? createKbTools({ repos, embeddingProvider: await embeddingFor(ctx) }) : []
    const sources = new Set<string>()
    const tools = kb.filter(t => agent.toolNames.includes(t.name) && ['kb_read', 'kb_search'].includes(t.name)).map(tool => ({
      ...tool, handler: async (...args: Parameters<typeof tool.handler>) => {
        const result = await tool.handler(...args)
        if (!result.isError) sources.add(tool.name + ' · ' + result.content.slice(0, 600))
        return result
      },
    }))
    const budget = readLimitsView(repos, companyId)
    new CostMeter(repos.accounting).checkBudget(companyId, budget)
    const controller = new AbortController()
    const stream = r.sse()
    stream.onClose(() => controller.abort())
    const start = Date.now()
    try {
      const result = await runAgent({
        agent: { ...agent, skills: [repos.team.skillRecord(companyId, name, content)], toolNames: tools.map(t => t.name), knowledgeWrite: [], knowledgeRead: tools.length ? agent.knowledgeRead : [] },
        tools, budget, maxSteps: budget.maxStepsPerRun, signal: controller.signal,
        context: { companyId, agentRole: agent.role, agentDefId: agent.agentDef.id, actorUserId: user.id, taskId: null, conversationId: null, log() {} },
        messages: [{ role: 'user', content: input.prompt }], onText: text => stream.send('delta', { text }),
      }, { ...createRuntimeDeps(repos), ...runtimeOptions(repos) })
      for (const call of result.toolCalls) if (call.name === 'skill_read' && call.ok) sources.add(call.argumentsJson)
      const trial: SkillTrial = { ...input, id: newId(), version: input.version === 'draft' ? 'draft #' + skill.revision : input.version,
        date: nowIso(), result: result.output, status: result.status, sources: [...sources], model: result.modelId ? repos.llm.findModel(result.modelId)?.label ?? result.modelId : '',
        cost: result.usage.costUsd, tokens: result.usage.tokensIn + result.usage.tokensOut, duration: Date.now() - start, rating: '', comment: '' }
      db.run('INSERT INTO skill_test_runs(company_id,name,id,trial) VALUES(?,?,?,?)', [companyId, name, trial.id, JSON.stringify(trial)])
      api.audit('test')
      stream.send('result', trial)
    } catch { stream.send('failed', { message: 'Không thể chạy thử. Kiểm tra model, hạn mức và quyền công cụ.' }) }
    finally { stream.end() }
  }, write)
}
