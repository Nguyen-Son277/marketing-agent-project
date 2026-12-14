import { useState } from 'react'
import type { SkillDraft, SkillEntry } from '@marketing-agent/shared'
import { request } from '../../lib/api.ts'
import { encodeFile, useLabels } from './skill-client.ts'

interface Bundle { name: string; path: string; draft: SkillDraft; skip?: boolean }
async function collect(entry: FileSystemEntry): Promise<File[]> {
  if (entry.isFile) {
    const file = await new Promise<File>((ok, fail) => (entry as FileSystemFileEntry).file(ok, fail))
    Object.defineProperty(file, 'webkitRelativePath', { value: entry.fullPath.slice(1) })
    return [file]
  }
  const reader = (entry as FileSystemDirectoryEntry).createReader()
  const files: File[] = []
  while (true) {
    const batch = await new Promise<FileSystemEntry[]>((ok, fail) => reader.readEntries(ok, fail))
    if (!batch.length) return files
    for (const child of batch) files.push(...await collect(child))
  }
}

export function SkillImport({ root, skills, done }: { root: string; skills: SkillEntry[]; done: (name: string) => void }) {
  const l = useLabels()
  const [files, setFiles] = useState<Awaited<ReturnType<typeof encodeFile>>[]>([])
  const [bundles, setBundles] = useState<Bundle[]>([])
  const [error, setError] = useState('')
  const [busy, setBusy] = useState(false)
  async function preview(input: Promise<File[]>) {
    setBusy(true)
    setBundles([])
    setError('')
    try {
      const list = await input
      if (list.length > 100 || list.reduce((n, file) => n + file.size, 0) > 10485760) throw Error(l('Tối đa 100 tệp, 10 MiB', 'Maximum 100 files, 10 MiB'))
      const uploads = await Promise.all(list.map(file => encodeFile(file)))
      setFiles(uploads)
      setBundles(await request<Bundle[]>(root + '/import/preview', { method: 'POST', body: { files: uploads } }))
    } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  const existing = (name: string) => skills.find(s => s.name === name)
  const selection = bundles.filter(b => !b.skip).map(({ path, name }) => ({ path, name, revision: existing(name)?.revision }))
  async function save() {
    if (selection.some(s => s.revision !== undefined) && !confirm(l('Thay thế các bản nháp trùng mã?', 'Replace drafts with matching codes?'))) return
    setBusy(true)
    try {
      const names = await request<string[]>(root + '/import', { method: 'POST', body: { files, selection } })
      done(names[0]!)
    } catch (e) { setError(String(e)) } finally { setBusy(false) }
  }
  return <fieldset disabled={busy} className="sk-panel">
    <div className="sk-drop" onDragOver={e => e.preventDefault()} onDrop={e => {
      e.preventDefault()
      const entries = Array.from(e.dataTransfer.items).map(i => i.webkitGetAsEntry()).filter((e): e is FileSystemEntry => !!e)
      if (!busy) void preview(Promise.all(entries.map(collect)).then(rows => rows.flat()))
    }}>
      <h3>{l('Thả thư mục kỹ năng hoặc ZIP vào đây', 'Drop a skill folder or ZIP here')}</h3>
      <p>SKILL.md · MD, TXT, JSON, CSV, PDF, DOCX, JPG, PNG, WebP · 10 MiB</p>
      <div className="sk-row">
        <label>{l('Chọn thư mục', 'Select folder')}<input type="file" multiple {...{ webkitdirectory: '' }} onChange={e => void preview(Promise.resolve(Array.from(e.target.files ?? [])))} /></label>
        <label>ZIP / SKILL.md<input type="file" accept=".zip,.md" onChange={e => void preview(Promise.resolve(Array.from(e.target.files ?? [])))} /></label>
      </div>
    </div>
    {bundles.map((b, i) => {
      const update = (patch: Partial<Bundle>) => setBundles(bundles.map((v, n) => i === n ? { ...v, ...patch } : v))
      return <div className="sk-panel" key={b.path}>
        <label><input type="checkbox" checked={!b.skip} onChange={() => update({ skip: !b.skip })} /> {b.path}</label>
        <label>{l('Mã kỹ năng', 'Skill code')}<input value={b.name} onChange={e => update({ name: e.target.value })} /></label>
        {existing(b.name) && <strong>{l('Trùng mã. Đổi mã để tạo mới hoặc giữ nguyên để cập nhật bản nháp.', 'Code exists. Rename to create a copy or keep to update the draft.')}</strong>}
        <details><summary>{b.draft.title} · {b.draft.files.length} {l('tài liệu', 'files')}</summary>
          {b.draft.files.map(f => <p key={f.path}>{f.path} · {f.size} B</p>)}<pre>{b.draft.bodyMd}</pre>
        </details>
      </div>
    })}
    {error && <p role="alert">{error}</p>}
    <button className="sk-primary" disabled={!selection.length} onClick={save}>{busy ? '…' : l('Nhập bản nháp', 'Import drafts')} ({selection.length})</button>
  </fieldset>
}
