import { useEffect, useRef, useState } from 'react'
import { estimateTokens, skillBodyLimit, type SkillDetail, type SkillDraft, type SkillFile, type SkillLibrary } from '@marketing-agent/shared'
import { request } from '../../lib/api.ts'
import { Markdown } from '../Markdown.tsx'
import { encodeFile, useLabels } from './skill-client.ts'
import { SkillTrials } from './SkillTrials.tsx'

interface Props {
  initial: SkillDetail
  root: string
  library: SkillLibrary
  back: () => void
  copy: (draft: SkillDraft) => void
}
export function SkillEditor({ initial, root, library, back, copy }: Props) {
  const { agents, manage } = library
  const l = useLabels()
  const [skill, setSkill] = useState(initial)
  const [draft, setDraft] = useState(skill.content)
  const [tab, setTab] = useState(1)
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [roles, setRoles] = useState(skill.roles)
  const [publishing, setPublishing] = useState(false)
  const [note, setNote] = useState('')
  const [major, setMajor] = useState(false)
  const [preview, setPreview] = useState<{ data: string; content: string; mime: string; path: string }>()
  const [baseline, setBaseline] = useState('')
  const lock = useRef(false)
  const url = root + '/' + encodeURIComponent(skill.name)
  const dirty = draft !== skill.content
  const pending = roles.slice().sort().join() !== skill.roles.slice().sort().join()
  const affected = agents.filter(a => skill.roles.includes(a.role)).map(a => a.label).join(', ') || '—'
  const tabs = [l('Thông tin', 'Details'), l('Nội dung', 'Instructions'), l('Tài liệu', 'Files'), l('Phiên bản', 'Versions'), l('Chạy thử', 'Test'), 'Agent']
  const change = (patch: Partial<SkillDraft>) => { setError(''); setDraft(prev => ({ ...prev, ...patch })) }
  async function update(path = '', body: object = { draft }, method: 'POST' | 'PATCH' | 'PUT' = path ? 'POST' : 'PATCH') {
    if (lock.current) return
    lock.current = true
    setBusy(true)
    setError('')
    try {
      const next = await request<SkillDetail>(url + path, { method, body: { ...body, revision: skill.revision } })
      setSkill(next)
      setDraft(prev => prev === draft ? next.content : prev)
      if (path === '/agents' || !path && 'action' in body) setRoles(next.roles)
      setPublishing(false)
      setPreview(undefined)
      if (path === '/publish') { setNote(''); setMajor(false); setTab(3) }
      if (path === '/restore') setTab(1)
    } catch (e) { setError(String(e)) }
    finally { lock.current = false; setBusy(false) }
  }
  useEffect(() => {
    if (!dirty || busy || error || !draft.title.trim() || !draft.category.trim()) return
    const timer = setTimeout(() => void update(), 1200)
    return () => clearTimeout(timer)
  }, [dirty, draft, busy, error])
  useEffect(() => {
    if (!dirty && !pending) return
    const warn = (event: BeforeUnloadEvent) => { event.preventDefault(); event.returnValue = '' }
    const leave = (event: Event) => {
      if (!confirm(l('Bỏ thay đổi chưa lưu?', 'Discard unsaved changes?'))) event.preventDefault()
    }
    window.addEventListener('beforeunload', warn)
    window.addEventListener('skill-leave', leave)
    return () => {
      window.removeEventListener('beforeunload', warn)
      window.removeEventListener('skill-leave', leave)
    }
  }, [dirty, pending])
  async function upload(file: File, replace?: string) {
    const path = replace ?? window.prompt(l('Đường dẫn tương đối', 'Relative path'), file.name)
    if (!path) return
    try {
      if (file.size > 10485760) throw Error('10 MiB')
      const next = await request<SkillFile>(url + '/files', { method: 'POST', body: await encodeFile(file, path) })
      change({ files: [...draft.files.filter(f => f.path !== path), next] })
    } catch (e) { setError(String(e)) }
  }
  async function view(file: SkillFile) {
    try {
      const data = await request<{ data: string; content: string; mime: string }>(url + '/files/' + file.hash)
      setPreview({ ...data, path: file.path })
    } catch (e) { setError(String(e)) }
  }
  const compare = skill.versions.find(v => v.version === baseline) ?? draft
  const summaries = (value: SkillDraft) => [value.title, value.category, value.description, ...value.bodyMd.split('\n'), ...value.files.map(f => f.path + ' · ' + f.hash.slice(0, 10))]
  const label = (f: string) => f === 'title' ? l('Tên hiển thị', 'Display name') : f === 'category' ? l('Danh mục', 'Category') : l('Mô tả', 'Description')
  const locked = busy || dirty || pending
  return <section className="skills">
    <div className="sk-row"><button disabled={busy} onClick={() => { if (!locked || confirm(l('Bỏ thay đổi chưa lưu?', 'Discard unsaved edits?'))) back() }}>← {l('Thư viện', 'Library')}</button>
      <div className="sk-grow"><h2>{draft.title}</h2><small>{skill.name} · {skill.version ? 'v' + skill.version : skill.builtin ? l('Mặc định', 'Default') : '—'} {skill.archived && l('· Lưu trữ', '· Archived')}</small></div>
      {manage && <><small role="status">{busy ? '…' : dirty || pending ? l('Chưa lưu', 'Unsaved') : skill.draft ? l('Đã lưu nháp', 'Draft saved') : ''}</small>
        <button disabled={busy || !dirty} onClick={() => update()}>{l('Lưu nháp', 'Save draft')}</button>
        <button disabled={locked} onClick={() => setTab(4)}>▷ {tabs[4]}</button>
        <button className="sk-primary" disabled={locked || !skill.draft || skill.archived} onClick={() => setPublishing(true)}>{l('Phát hành', 'Publish')}</button></>}
    </div>
    {error && <p role="alert">{error}</p>}
    {publishing && <div className="sk-panel"><b>{l('Agent nhận bản mới từ lần chạy tiếp theo', 'Agents receiving the next release')} · {affected}</b>
      <input placeholder={l('Ghi chú thay đổi', 'Release notes')} value={note} onChange={e => setNote(e.target.value)} />
      <label><input type="checkbox" checked={major} onChange={() => setMajor(!major)} /> {l('Tăng phiên bản chính', 'Major release')}</label>
      <div className="sk-row"><button onClick={() => setPublishing(false)}>{l('Hủy', 'Cancel')}</button><button className="sk-primary" disabled={locked} onClick={() => update('/publish', { note, major })}>{l('Xác nhận phát hành', 'Confirm release')}</button></div></div>}
    <nav className="sk-row">{tabs.map((title, i) => (manage || i < 2) && <button key={i} aria-pressed={tab === i} disabled={i === 4 && locked} onClick={() => setTab(i)}>{title}</button>)}</nav>
    {tab === 0 && <div className="sk-panel">
      {(['title', 'category', 'description'] as const).map(key => <label key={key}>{label(key)}<input readOnly={!manage} value={draft[key]} onChange={e => change({ [key]: e.target.value })} /></label>)}
      <p>{l('Đang gán cho', 'Assigned to')} · {affected}</p>
      {manage && <div className="sk-row"><button disabled={locked} onClick={() => copy(draft)}>{l('Nhân bản', 'Duplicate')}</button>
        {skill.archived ? <button disabled={locked} onClick={() => update()}>{l('Mở lại bản nháp', 'Reopen draft')}</button> : <button disabled={locked || skill.builtin && !skill.version && !skill.draft} onClick={() => {
          if (confirm((skill.builtin ? l('Bỏ tùy chỉnh và bản nháp?', 'Discard override and draft?') : l('Lưu trữ và gỡ khỏi agent?', 'Archive and unassign?')) + ' ' + affected)) void update('', { action: skill.builtin ? 'default' : 'archive' })
        }}>{skill.builtin ? l('Về mặc định', 'Reset to default') : l('Lưu trữ', 'Archive')}</button>}</div>}
    </div>}
    {tab === 1 && <><div className="sk-cols"><div className="sk-panel"><b>Markdown</b><textarea readOnly={!manage} rows={23} value={draft.bodyMd} onChange={e => change({ bodyMd: e.target.value })} /><small>{draft.bodyMd.length} {l('ký tự', 'characters')} · ≈ {estimateTokens(draft.bodyMd)} tokens</small></div>
      <div className="sk-panel sk-preview"><b>{l('Xem trước', 'Preview')}</b><Markdown>{draft.bodyMd}</Markdown></div></div>
      {agents.filter(a => skill.roles.includes(a.role)).map(a => {
        const count = library.skills.filter(s => s.roles.includes(a.role)).length
        const limit = skillBodyLimit(a.budget, count)
        return draft.bodyMd.length > limit && <p key={a.role} role="alert">{a.label} · {l('Giới hạn khi chạy', 'Runtime limit')} {limit} {l('ký tự', 'characters')}</p>
      })}</>}
    {tab === 2 && <div className="sk-panel">
      <label>{l('Thêm tài liệu', 'Add file')}<input type="file" onChange={e => { if (e.target.files?.[0]) void upload(e.target.files[0]) }} /></label>
      {draft.files.slice().sort((a, b) => a.path.localeCompare(b.path)).map(f => <div className="sk-row" key={f.path}>
        <button disabled={dirty} onClick={() => view(f)}>{f.path} · {f.size} B</button>
        <label>{l('Thay thế', 'Replace')}<input type="file" onChange={e => { if (e.target.files?.[0]) void upload(e.target.files[0], f.path) }} /></label>
        <button onClick={() => change({ files: draft.files.filter(file => file !== f) })}>{l('Xóa', 'Remove')}</button>
      </div>)}
      {preview && <><a download={preview.path} href={`data:${preview.mime};base64,${preview.data}`}>↓ {preview.path}</a>{preview.mime.startsWith('image/') ? <img alt={preview.path} src={`data:${preview.mime};base64,${preview.data}`} /> : <pre>{preview.content}</pre>}</>}
    </div>}
    {tab === 3 && <div className="sk-panel">
      <label>{l('So sánh với', 'Compare with')}<select value={baseline} onChange={e => setBaseline(e.target.value)}><option value="">{l('Trình soạn thảo', 'Current editor')}</option>{skill.versions.map(v => <option key={v.version}>{v.version}</option>)}</select></label>
      {!skill.versions.length && <p>{l('Chưa có phiên bản phát hành riêng.', 'No company releases yet.')}</p>}
      {skill.versions.map(v => <details key={v.version}><summary>v{v.version} · {v.author} · {new Date(v.date).toLocaleString()} · {v.note}</summary>
        <button disabled={locked} onClick={() => { if (confirm(l('Tạo lại bản nháp từ phiên bản này?', 'Replace draft with this version?'))) void update('/restore', { version: v.version }) }}>{l('Khôi phục vào bản nháp', 'Restore into draft')}</button>
        <div className="sk-cols">{[v, compare].map((value, i) => {
          const other = new Set(summaries(i ? v : compare))
          return <pre key={i}>{summaries(value).map((line, n) => <div key={n} className={other.has(line) ? '' : i ? 'sk-add' : 'sk-del'}>{line || ' '}</div>)}</pre>
        })}</div>
      </details>)}
    </div>}
    {tab === 4 && <SkillTrials key={skill.revision} url={url} skill={skill} agents={agents} />}
    {tab === 5 && <div className="sk-panel"><p>{l('Agent sử dụng bản đã phát hành hoặc mặc định.', 'Agents use published or default instructions.')}</p>
      {!skill.version && !skill.builtin && (
        <div role="status" style={{ padding: '10px 12px', borderRadius: 8, background: 'var(--mau-canh-bao-nen, #FEF3C7)', color: 'var(--mau-canh-bao, #92400E)', display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 10, flexWrap: 'wrap', marginBottom: 10 }}>
          <span>{l('Kỹ năng tùy chỉnh cần được phát hành (v1.0) trước khi có thể gán cho Agent.', 'Custom skills must be published (v1.0) before they can be assigned to agents.')}</span>
          {manage && !skill.archived && (
            <button type="button" className="sk-primary" disabled={locked || !skill.draft} onClick={() => setPublishing(true)}>
              {l('Phát hành ngay', 'Publish now')}
            </button>
          )}
        </div>
      )}
      {agents.map(a => <label key={a.role}><input type="checkbox" disabled={busy || (!skill.version && !skill.builtin)} checked={roles.includes(a.role)} onChange={e => setRoles(e.target.checked ? [...roles, a.role] : roles.filter(r => r !== a.role))} /> {a.label} · {a.role}</label>)}
      <button className="sk-primary" disabled={busy || dirty || !pending || (!skill.version && !skill.builtin)} onClick={() => update('/agents', { roles }, 'PUT')}>{l('Lưu phân công', 'Save assignment')}</button>
    </div>}
  </section>
}
