/**
 * Skills library screen — browse, filter, import, create, and edit versioned
 * agent skills for the active company.
 */
import { useEffect, useState } from 'react'
import type { SkillDetail, SkillDraft, SkillLibrary } from '@marketing-agent/shared'
import { request } from '../lib/api.ts'
import { getRouteSearchParams, handleAppLinkClick } from '../lib/router.ts'
import { SkillImport } from '../components/skills/SkillImport.tsx'
import { SkillEditor } from '../components/skills/SkillEditor.tsx'
import { useLabels } from '../components/skills/skill-client.ts'
import '../components/skills/skills.css'

export function Skills({ companyId }: { companyId: string }) {
  const l = useLabels()
  const root = '/api/companies/' + encodeURIComponent(companyId) + '/skills'
  const [library, setLibrary] = useState<SkillLibrary>()
  const [detail, setDetail] = useState<SkillDetail>()
  const [mode, setMode] = useState('list')
  const [error, setError] = useState('')
  const [search, setSearch] = useState('')
  const [category, setCategory] = useState('')
  const [role, setRole] = useState('')
  const [filter, setFilter] = useState('')
  const [name, setName] = useState('')
  const [title, setTitle] = useState('')
  const [copy, setCopy] = useState<SkillDraft>()
  async function show(code?: string) {
    setError('')
    try {
      const data = await request<SkillLibrary>(root)
      setLibrary(data)
      setDetail(code ? await request<SkillDetail>(root + '/' + encodeURIComponent(code)) : undefined)
      setMode('list')
    } catch (e) { setError(String(e)) }
  }
  useEffect(() => { void show(getRouteSearchParams().get('skill') || undefined) }, [root])
  function create(source?: SkillDraft) {
    setCopy(source)
    setTitle(source ? source.title + l(' (bản sao)', ' (copy)') : '')
    setName('')
    setDetail(undefined)
    setMode('new')
  }
  async function saveNew() {
    const sections = l('Mục tiêu|Phạm vi|Đầu vào|Quy trình|Tiêu chuẩn đầu ra|Điều cần tránh|Ví dụ', 'Objective|Scope|Inputs|Steps|Output requirements|Avoid|Example')
    const draft = { category: 'custom', description: '', files: [], bodyMd: sections.split('|').map(v => '## ' + v).join('\n\n'), ...copy, title }
    try {
      const created = await request<SkillDetail>(root, { method: 'POST', body: { name, draft } })
      setError('')
      setMode('list')
      setDetail(created)
    } catch (e) { setError(String(e)) }
  }
  if (!library) return <p role="status">{error || '…'}</p>
  if (detail) return <SkillEditor key={detail.name} root={root} initial={detail} library={library} back={() => void show()} copy={create} />
  const { manage, skills, agents } = library
  const labels = [l('Tất cả', 'All'), l('Mặc định', 'Default'), l('Tùy chỉnh', 'Custom'), l('Bản nháp', 'Draft'), l('Lưu trữ', 'Archived'), l('Đang dùng', 'In use')]
  const counts = [skills, skills.filter(s => s.builtin && !s.version), skills.filter(s => !s.archived && (!s.builtin || s.version)), skills.filter(s => s.draft && !s.archived), skills.filter(s => s.archived), skills.filter(s => s.roles.length)]
  const visible = counts[Number(filter)]!.filter(s => (!category || category === s.category) && (!role || s.roles.includes(role)) && [s.name, s.title, s.description].join(' ').toLowerCase().includes(search.toLowerCase()))
  return <section className="skills">
    <header className="sk-row"><div className="sk-grow"><h1>{l('Quản lý kỹ năng', 'Skill manager')}</h1><small>{l('Xây dựng và kiểm thử hướng dẫn làm việc cho đội AI.', 'Build and test instructions for your AI team.')}</small></div>
      <a href="/doi-agent" onClick={handleAppLinkClick('/doi-agent')} style={{ fontSize: 13, alignSelf: 'center' }}>← {l('Đội agent', 'Agent team')}</a>
      {manage && <><button onClick={() => setMode('import')}>↑ {l('Nhập kỹ năng', 'Import skills')}</button><button className="sk-primary" onClick={() => create()}>＋ {l('Tạo kỹ năng', 'New skill')}</button></>}
    </header>
    {error && <p role="alert">{error}</p>}
    {mode !== 'list' && <button onClick={() => void show()}>← {l('Thư viện', 'Library')}</button>}
    {mode === 'import' && <SkillImport root={root} skills={skills} done={show} />}
    {mode === 'new' && <form className="sk-panel" onSubmit={e => { e.preventDefault(); void saveNew() }}>
      <label>{l('Tên hiển thị', 'Display name')}<input required maxLength={180} value={title} onChange={e => setTitle(e.target.value)} /></label>
      <label>{l('Mã cố định (chữ thường, số, dấu gạch ngang hoặc gạch dưới)', 'Permanent code (lowercase, digits, hyphen or underscore)')}<input required value={name} maxLength={96} pattern="[a-z0-9][a-z0-9_\-]*" placeholder="seo-content" onChange={e => setName(e.target.value)} /></label>
      <button className="sk-primary">{l('Tạo bản nháp', 'Create draft')}</button>
    </form>}
    {mode === 'list' && <>
      <div className="sk-stats">{counts.slice(0, 4).map((rows, i) => <button key={i} aria-pressed={Number(filter) === i} onClick={() => setFilter(String(i))}><span>{labels[i]}</span><b>{rows.length}</b></button>)}</div>
      <div className="sk-row">
        <input className="sk-grow" type="search" value={search} placeholder={l('Tìm theo tên, mã, mô tả…', 'Search by name, code, description…')} onChange={e => setSearch(e.target.value)} />
        <select value={category} onChange={e => setCategory(e.target.value)}><option value="">{l('Mọi danh mục', 'All categories')}</option>{[...new Set(skills.map(s => s.category))].sort().map(c => <option key={c}>{c}</option>)}</select>
        <select value={filter} onChange={e => setFilter(e.target.value)}>{labels.map((v, i) => <option key={v} value={i}>{v}</option>)}</select>
        <select value={role} onChange={e => setRole(e.target.value)}><option value="">{l('Mọi nhân viên', 'All agents')}</option>{agents.map(a => <option value={a.role} key={a.role}>{a.label}</option>)}</select>
      </div>
      <div className="sk-table">{visible.map(s => <button className="sk-item" key={s.name} onClick={() => void show(s.name)}>
        <span><strong>{s.title}</strong> {s.title !== s.name && <code>{s.name}</code>}<small>{s.description}</small></span>
        <span>{s.category}</span><span>{s.version ? 'v' + s.version : s.builtin ? labels[1] : '—'}<small>{s.archived ? labels[4] : s.draft ? labels[3] : s.roles.length ? labels[5] : ''}</small></span>
        <span>{s.roles.length} agent<small>{s.updated && new Date(s.updated).toLocaleDateString()}</small></span><span>›</span>
      </button>)}{!visible.length && <p>{l('Không có kỹ năng phù hợp.', 'No matching skills.')}</p>}</div>
    </>}
  </section>
}
