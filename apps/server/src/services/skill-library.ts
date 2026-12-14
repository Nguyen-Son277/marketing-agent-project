import type { Repos } from '@marketing-agent/db'
import { conflict, notFound, nowIso, validation, type SkillDetail, type SkillDraft, type SkillLibrary, type SkillVersion } from '@marketing-agent/shared'

interface Row { name: string; revision: number; published: string | null; archived: number; draft: string | null; updated: string }
export function library(repos: Repos, company: string, manage: boolean) {
  const { db, team } = repos
  const presets = team.listAgentDefs().flatMap(def => {
    const preset = team.findPreset(company, def.id)
    return preset ? [{ def, preset, names: team.listPresetSkills(preset.id).map(s => s.skillName) }] : []
  })
  const originals = new Map(team.listSkills().map(s => [s.name, s]))
  const rows = new Map(db.all<Row>('SELECT * FROM company_skills WHERE company_id=?', [company]).map(r => [r.name, r]))
  function detail(name: string): SkillDetail {
    const row = rows.get(name)
    const base = originals.get(name)
    const original = base ? { title: name, description: base.description, category: base.category, bodyMd: base.bodyMd, files: [] } : null
    const versions = db.all<{snapshot: string}>('SELECT snapshot FROM skill_versions WHERE company_id=? AND name=? ORDER BY rowid DESC', [company, name]).map<SkillVersion>(v => JSON.parse(v.snapshot))
    const version = row?.published ?? null
    const draft = manage && row?.draft ? JSON.parse(row.draft) as SkillDraft : null
    const content = draft ?? versions.find(v => v.version === version) ?? original
    if (!content || (!manage && row?.archived)) throw notFound('Không tìm thấy kỹ năng')
    return { name, title: content.title, category: content.category, description: content.description, builtin: !!base,
      draft: !!draft, revision: row?.revision ?? 0, version, updated: row?.updated ?? '', archived: !!row?.archived,
      roles: presets.filter(p => p.names.includes(name)).map(p => p.def.role),
      content: { title: content.title, category: content.category, description: content.description, bodyMd: content.bodyMd, files: manage ? content.files : [] }, versions: manage ? versions : [], original: manage ? original : null }
  }
  function list(): SkillLibrary {
    const names = new Set(originals.keys())
    for (const row of rows.values()) if (manage || (row.published && !row.archived)) names.add(row.name)
    return { manage, skills: [...names].map(name => {
      const { versions, content, original, ...entry } = detail(name)
      return entry
    }), agents: presets.map(({ def, preset }) => {
      const model = preset.enabled ? team.resolveAgent(company, def.role).model : null
      return { role: def.role, label: preset.displayName || def.name, enabled: preset.enabled, model: model?.label ?? '', budget: Math.min(preset.contextBudgetTokens, model?.contextWindow ?? Infinity) }
    }) }
  }
  function write(name: string, revision: number, change: Partial<Pick<Row, 'draft' | 'archived' | 'published'>>) {
    const row = rows.get(name)
    if ((row?.revision ?? 0) !== revision) throw conflict('Kỹ năng đã thay đổi. Vui lòng tải lại.')
    const next = { draft: null, archived: 0, published: null, ...row, ...change, name, updated: nowIso(), revision: revision + 1 }
    db.run(`INSERT INTO company_skills (company_id,name,revision,draft,published,archived,updated) VALUES (?,?,?,?,?,?,?)
      ON CONFLICT(company_id,name) DO UPDATE SET revision=excluded.revision,draft=excluded.draft,published=excluded.published,archived=excluded.archived,updated=excluded.updated`,
    [company, name, next.revision, next.draft, next.published, next.archived, next.updated])
    rows.set(name, next)
  }
  function save(name: string, draft: SkillDraft, revision?: number) {
    if (revision === undefined && (originals.has(name) || rows.has(name))) throw conflict('Mã kỹ năng đã tồn tại')
    if (revision !== undefined) detail(name)
    const paths = new Set<string>()
    let bytes = 0
    for (const { hash, path, size } of draft.files) {
      if (paths.has(path) || !db.get('SELECT 1 FROM skill_files WHERE company_id=? AND hash=?', [company, hash])) throw validation('Tài liệu không hợp lệ hoặc bị trùng')
      const length = db.get<{ bytes: number }>('SELECT length(data) AS bytes FROM skill_files WHERE company_id=? AND hash=?', [company, hash])!.bytes
      bytes += size
      if (length !== Math.ceil(size / 3) * 4 || bytes > 10485760) throw validation('Tài liệu vượt 10 MiB hoặc sai dung lượng')
      paths.add(path)
    }
    write(name, revision ?? 0, { draft: JSON.stringify(draft), archived: 0 })
    return detail(name)
  }
  function assign(name: string, roles: string[]) {
    if (roles.some(role => !presets.some(p => p.def.role === role))) throw validation('Agent không hợp lệ')
    for (const p of presets) {
      if (roles.includes(p.def.role) === p.names.includes(name)) continue
      team.setPresetSkills(p.preset.id, company, roles.includes(p.def.role) ? [...p.names, name] : p.names.filter(n => n !== name))
      p.names = team.listPresetSkills(p.preset.id).map(s => s.skillName)
    }
  }
  return { list, detail, write, save, assign }
}
