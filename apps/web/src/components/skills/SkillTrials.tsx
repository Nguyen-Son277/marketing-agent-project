import { useEffect, useRef, useState } from 'react'
import { skillBodyLimit, truncate, type SkillDetail, type SkillLibrary, type SkillTrial } from '@marketing-agent/shared'
import { request } from '../../lib/api.ts'
import { Markdown } from '../Markdown.tsx'
import { testSkill, useLabels } from './skill-client.ts'

export function SkillTrials({ url, skill, agents }: { url: string; skill: SkillDetail; agents: SkillLibrary['agents'] }) {
  const l = useLabels()
  const [role, setRole] = useState(agents.find(a => a.enabled && skill.roles.includes(a.role))?.role ?? agents.find(a => a.enabled)?.role ?? '')
  const [version, setVersion] = useState(skill.draft ? 'draft' : skill.version ?? 'default')
  const [knowledge, setKnowledge] = useState(true)
  const [prompt, setPrompt] = useState('')
  const [runs, setRuns] = useState<SkillTrial[]>([])
  const [output, setOutput] = useState('')
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  const [compare, setCompare] = useState<string[]>([])
  const active = useRef<AbortController | null>(null)
  const endpoint = url + '/test-runs'
  useEffect(() => {
    let live = true
    request<SkillTrial[]>(endpoint).then(rows => { if (live) setRuns(rows) }).catch(e => setError(String(e)))
    return () => { live = false; active.current?.abort() }
  }, [endpoint])
  const agent = agents.find(a => a.role === role)
  const content = version === 'default' ? skill.original : version === 'draft' ? skill.content : skill.versions.find(v => v.version === version)
  const limit = skillBodyLimit(agent?.budget ?? 0, 1)
  async function start() {
    const ctrl = new AbortController()
    active.current = ctrl
    setBusy(true)
    setError('')
    setOutput('')
    try {
      const trial = await testSkill(endpoint, { version, knowledge, role, prompt, revision: skill.revision }, ctrl.signal, text => setOutput(prev => prev + text))
      setRuns(prev => [trial, ...prev])
      setOutput('')
    } catch (e) { setError(ctrl.signal.aborted ? l('Đã dừng', 'Stopped') : String(e)) }
    finally { setBusy(false) }
  }
  async function rate(run: SkillTrial, rating: string) {
    const comment = window.prompt(l('Nhận xét', 'Comment'), run.comment)
    if (comment === null) return
    try {
      const next = await request<SkillTrial>(endpoint + '/' + run.id, { method: 'PATCH', body: { comment, rating } })
      setRuns(rows => rows.map(v => v.id === run.id ? next : v))
    } catch (e) { setError(String(e)) }
  }
  return <>
    <div className="sk-panel">
      <div className="sk-row">
        <label>{l('Phiên bản', 'Version')}<select value={version} onChange={e => setVersion(e.target.value)}>
          {skill.draft && <option value="draft">{l('Bản nháp', 'Draft')}</option>}
          {skill.original && <option value="default">{l('Mặc định', 'Default')}</option>}
          {skill.versions.map(v => <option key={v.version} value={v.version}>v{v.version}</option>)}
        </select></label>
        <label>Agent<select value={role} onChange={e => setRole(e.target.value)}>{agents.map(a => <option disabled={!a.enabled} key={a.role} value={a.role}>{a.label} · {a.model}</option>)}</select></label>
        <label><input type="checkbox" checked={knowledge} onChange={() => setKnowledge(!knowledge)} /> {l('Đọc kho kiến thức theo quyền agent', 'Use agent knowledge permissions')}</label>
      </div>
      <details><summary>{l('Nội dung nạp cho AI', 'Effective instructions')} {content && content.bodyMd.length > limit && l('· Đã rút gọn', '· Truncated')}</summary><pre>{truncate(content?.bodyMd.trim() ?? '', limit)}</pre></details>
      <label>{l('Đề bài thử nghiệm', 'Test prompt')}<textarea rows={5} value={prompt} onChange={e => setPrompt(e.target.value)} /></label>
      <div className="sk-row">
        {busy ? <button onClick={() => active.current?.abort()}>{l('Dừng', 'Stop')}</button> : <button className="sk-primary" disabled={!prompt.trim() || !agent || !content?.bodyMd} onClick={start}>▷ {l('Chạy thử AI', 'Run test')}</button>}
        <small>{l('Tính phí theo model. Chỉ đọc dữ liệu, không thực hiện hành động bên ngoài.', 'Model usage is billed. Read-only, no external actions.')}</small>
      </div>
      {error && <p role="alert">{error}</p>}
      {busy && <p role="status">{l('Đang chạy…', 'Running…')}</p>}
      {output && <pre>{output}</pre>}
    </div>
    <h3>{l('Kết quả và lịch sử', 'Results and history')} · {runs.length}</h3>
    {compare.length === 2 && <div className="sk-cols">{runs.filter(r => compare.includes(r.id)).map(r => <article className="sk-panel" key={r.id}><b>{r.version} · {r.prompt}</b><Markdown>{r.result}</Markdown></article>)}</div>}
    {runs.map((run, i) => <article className="sk-panel" key={run.id}>
      <div className="sk-row"><b>{run.version} · {run.role} · {run.status}</b><small>{new Date(run.date).toLocaleString()} · {run.model} · {run.tokens} tokens · {run.duration} ms · USD {run.cost.toFixed(6)}</small></div>
      <p>{run.prompt}</p><details open={i === 0}><summary>{l('Kết quả', 'Result')}</summary><Markdown>{run.result}</Markdown></details>
      <details><summary>{l('Nguồn tham khảo', 'Sources')} ({run.sources.length})</summary><pre>{run.sources.join('\n')}</pre></details>
      <div className="sk-row"><label><input type="checkbox" checked={compare.includes(run.id)} onChange={() => setCompare(compare.includes(run.id) ? compare.filter(id => id !== run.id) : [...compare.slice(-1), run.id])} /> {l('So sánh', 'Compare')}</label>
        <button onClick={() => { setPrompt(run.prompt); setRole(run.role); setKnowledge(run.knowledge) }}>{l('Dùng lại đề bài', 'Reuse prompt')}</button>
        <button onClick={() => rate(run, 'pass')}>{l('Đạt', 'Pass')}</button><button onClick={() => rate(run, 'fail')}>{l('Chưa đạt', 'Fail')}</button>
        <span>{run.rating} {run.comment}</span></div>
    </article>)}
  </>
}
