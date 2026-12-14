import { createHash } from 'node:crypto'
import { Unzip, UnzipInflate } from 'fflate'
import { parseFrontmatter } from '@marketing-agent/kb'
import { parseOrThrow, skillDraft, skillPath, skillUpload, validation, type SkillFile } from '@marketing-agent/shared'
import { extractKnowledgeFile } from './knowledge-upload.ts'

const maxBytes = 10 * 1024 * 1024
export function unpack(input: unknown) {
  const uploads = parseOrThrow(skillUpload.array().min(1).max(100), input)
  const files = new Map<string, Buffer>()
  let size = 0
  function reserve(bytes: number) {
    size += bytes
    if (size > maxBytes) throw validation('Tổng dung lượng sau giải nén vượt 10 MiB')
  }
  function add(path: string, data: Buffer) {
    parseOrThrow(skillPath, path)
    if (!data.length || files.has(path) || files.size >= 100) throw validation('Tệp rỗng, trùng đường dẫn hoặc quá 100 tệp')
    files.set(path, data)
  }
  for (const upload of uploads) {
    const data = Buffer.from(upload.data, 'base64')
    if (!upload.path.toLowerCase().endsWith('.zip')) {
      reserve(data.length)
      add(upload.path, data)
      continue
    }
    if (uploads.length !== 1 || data.length > maxBytes) throw validation('Chọn một ZIP tối đa 10 MiB')
    const zip = new Unzip(entry => {
      if (entry.name.endsWith('/')) return
      parseOrThrow(skillPath, entry.name)
      const chunks: Buffer[] = []
      entry.ondata = (error, chunk, final) => {
        if (error) throw error
        reserve(chunk.length)
        chunks.push(Buffer.from(chunk))
        if (final) add(entry.name, Buffer.concat(chunks))
      }
      entry.start()
    })
    zip.register(UnzipInflate)
    try {
      for (let i = 0; i < data.length; i += 4096) zip.push(data.subarray(i, i + 4096), i + 4096 >= data.length)
    } catch { throw validation('ZIP không hợp lệ hoặc vượt giới hạn 10 MiB, 100 tệp') }
  }
  return files
}

export async function attachment(path: string, bytes: Buffer) {
  if (!/\.(md|txt|csv|json|pdf|docx|png|jpe?g|webp)$/i.test(path)) throw validation(`Không hỗ trợ ${path}`)
  const filename = path.split('/').pop()!.replace(/\.(csv|json)$/i, '.txt')
  const { content, mimeType } = await extractKnowledgeFile(filename, bytes)
  const file: SkillFile = { path, size: bytes.length, hash: createHash('sha256').update(bytes).digest('hex') }
  return { file, content, data: bytes.toString('base64'), mime: mimeType }
}

export async function importPackages(input: unknown) {
  const files = unpack(input)
  const roots = [...files.keys()].filter(p => /(^|\/)skill\.md$/i.test(p)).sort((a, b) => b.length - a.length)
  if (!roots.length) throw validation('Thiếu SKILL.md')
  const bundles = []
  for (const path of roots) {
    const folder = path.slice(0, -8)
    const { content } = await extractKnowledgeFile('SKILL.md', files.get(path)!)
    const parsed = parseFrontmatter(content)
    const meta = parsed.data
    const title = meta.title || meta.extra.name || folder.split('/').at(-2) || 'skill'
    const name = (meta.extra.name || title).toLowerCase().replace(/[^a-z0-9_-]+/g, '-').replace(/^-+|-+$/g, '').slice(0, 96) || 'skill'
    const assets = []
    files.delete(path)
    for (const [key, data] of files) {
      if (!key.startsWith(folder)) continue
      assets.push(await attachment(key.slice(folder.length), data))
      files.delete(key)
    }
    const draft = parseOrThrow(skillDraft, { title, category: meta.category || 'custom', description: meta.extra.description || '', bodyMd: parsed.content, files: assets.map(a => a.file) })
    bundles.push({ path, name, draft, assets })
  }
  if (files.size) throw validation('Có tệp nằm ngoài thư mục kỹ năng')
  return bundles
}
