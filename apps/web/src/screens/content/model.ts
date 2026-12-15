import type {
  ColumnMapping,
  ContentBook,
  ContentSource,
  SheetRow,
  SheetTab,
} from '@marketing-agent/shared'

type Field = keyof ColumnMapping
const aliases: Record<Field, string[]> = {
  title: [
    'tiêu đề',
    'title',
    'post title',
    'page title',
    'tên trang',
    'tên bài viết',
    'tên bài',
    'tên page',
    'tên post',
    'tên nội dung',
    'name',
  ],
  id: ['post id', 'page id', 'id', 'mã bài', 'mã trang'],
  status: ['trạng thái', 'status', 'post status', 'page status'],
  stage: ['giai đoạn', 'stage', 'phase'],
  owner: ['người phụ trách', 'phụ trách', 'owner', 'assignee', 'author', 'tác giả'],
  date: ['ngày dự kiến đăng', 'ngày đăng', 'publish date', 'date', 'scheduled date', 'deadline'],
  category: ['category', 'danh mục', 'chuyên mục', 'categories'],
  tags: ['tags', 'tag', 'thẻ'],
  keyword: ['từ khóa chính', 'focus keyword', 'keyword', 'primary keyword'],
  audience: ['đối tượng đọc', 'audience', 'persona'],
  draft: ['url bản nháp', 'draft url', 'draft', 'bản nháp', 'link bài viết'],
  url: [
    'url bài đã đăng',
    'url',
    'website url',
    'published url',
    'permalink',
    'link',
    'page url',
    'post url',
  ],
}
export const fields = Object.keys(aliases) as Field[]
export const norm = (value: string) =>
  value
    .trim()
    .toLowerCase()
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .replace(/đ/g, 'd')
    .replace(/\s+/g, ' ')
/** Detect common editorial field names without altering the source text. */
export function detect(tab: SheetTab): ColumnMapping {
  const result: ColumnMapping = {}
  for (const field of fields) {
    for (const name of aliases[field]) {
      const header = tab.headers.find((h) => norm(h) === norm(name))
      if (header) {
        result[field] = header
        break
      }
    }
  }
  return result
}
export function preferredTab(tabs: SheetTab[], url: string) {
  const gid = url.match(/[?#&]gid=(-?\d+)/)?.[1]
  return (
    tabs.find((tab) => tab.gid === gid && detect(tab).title) ??
    tabs.find((tab) => norm(tab.name) === 'blog master') ??
    tabs.find((tab) => detect(tab).title) ??
    tabs.find((tab) => tab.gid === gid) ??
    tabs[0]!
  )
}
export function inferKind(tab: SheetTab): ContentSource['kind'] {
  return /\bpages?\b|^trang\b/.test(norm(tab.name)) ||
    tab.headers.some((h) => norm(h) === 'page id')
    ? 'page'
    : 'post'
}
/** Only allow browser links to web documents. */
export function webUrl(value: string) {
  try {
    const u = new URL(value)
    return ['http:', 'https:'].includes(u.protocol) && !u.username && !u.password
      ? u.href
      : undefined
  } catch {
    return undefined
  }
}
function columnName(n: number) {
  let name = ''
  while (n > 0) {
    n--
    name = String.fromCharCode(65 + (n % 26)) + name
    n = Math.floor(n / 26)
  }
  return name
}
/** Google uses physical row coordinates even when empty rows are omitted. */
export function sheetLink(id: string, tab?: SheetTab, row?: SheetRow) {
  const base = `https://docs.google.com/spreadsheets/d/${id}/edit`
  if (!tab?.gid) return base
  const range = row
    ? `&range=A${row.number}:${columnName(Math.max(1, tab.headers.length))}${row.number}`
    : ''
  return `${base}#gid=${tab.gid}${range}`
}
export function dayKey(date: Date) {
  return [
    date.getFullYear(),
    String(date.getMonth() + 1).padStart(2, '0'),
    String(date.getDate()).padStart(2, '0'),
  ].join('-')
}
/** XLSX dates arrive as ISO. Plain date strings default to day/month/year. */
export function dateKey(value: string) {
  const iso = value.match(/^(\d{4})-(\d{1,2})-(\d{1,2})(?:[ T]|$)/)
  const local = value.match(/^(\d{1,2})[./-](\d{1,2})[./-](\d{4})(?:\s|$)/)
  if (!iso && !local) return ''
  const [year, month, day] = iso
    ? [Number(iso[1]), Number(iso[2]), Number(iso[3])]
    : [Number(local![3]), Number(local![2]), Number(local![1])]
  const d = new Date(year, month - 1, day)
  return d.getFullYear() === year && d.getMonth() === month - 1 && d.getDate() === day
    ? dayKey(d)
    : ''
}
export function statusGroup(
  status: string,
  stage: string,
  url: string,
): 'published' | 'writing' | 'review' | 'planned' {
  const value = norm(status + ' ' + stage)
  if (/chua dang|chua xuat ban|unpublished|not published/.test(value)) return 'writing'
  if (/da dang|da xuat ban|published|^live\b/.test(value)) return 'published'
  if (/cho duyet|dang duyet|review|pending|approval/.test(value)) return 'review'
  if (/dang viet|dang soan|dang chinh|writing|draft|editing/.test(value)) return 'writing'
  if (!value && webUrl(url)) return 'published'
  return 'planned'
}
export function entry(book: ContentBook, tab: SheetTab, row: SheetRow) {
  const mapping = book.source.mapping
  const read = (name: Field) => row.cells[tab.headers.indexOf(mapping[name] ?? '\0')]?.trim() ?? ''
  const values = Object.fromEntries(fields.map((f) => [f, read(f)])) as Record<Field, string>
  const group = statusGroup(values.status, values.stage, values.url)
  return {
    ...values,
    group,
    day: dateKey(values.date),
    book,
    tab,
    row,
    key: book.source.id + ':' + row.number,
  }
}
export type Entry = ReturnType<typeof entry>
export function entries(book: ContentBook) {
  const tab = book.tabs.find((t) => t.name === book.source.tab)
  return tab
    ? tab.rows.map((row) => entry(book, tab, row)).filter((e) => e.title || e.id || e.url)
    : []
}
export function tokens(value: string) {
  return value
    .split(/[,;|\n]/)
    .map(norm)
    .filter(Boolean)
}
/** Match the LIA lookup tabs by label or ID, and keep every matching approval/measurement. */
export function related(item: Entry, tab: SheetTab) {
  const name = norm(tab.name)
  const lookup =
    name === 'categories'
      ? item.category
      : name === 'tag' || name === 'tags'
        ? item.tags
        : name === 'audience personas'
          ? item.audience
          : name === 'authors'
            ? item.owner
            : ''
  if (lookup) {
    const keys = tokens(lookup)
    return tab.rows.filter((row) => row.cells.slice(0, 2).some((v) => keys.includes(norm(v))))
  }
  const index = tab.headers.findIndex((h) => /^(post|page) id( |$)/.test(norm(h)))
  return item.id && index >= 0 ? tab.rows.filter((r) => r.cells[index]?.trim() === item.id) : []
}
