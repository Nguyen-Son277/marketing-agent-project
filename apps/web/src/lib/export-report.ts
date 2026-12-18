/**
 * Safe client-side deliverable export utilities (Markdown download, clipboard
 * copy, and XSS-safe print / Save-as-PDF preview).
 *
 * Reuses `escapeHtml` and `markdownToHtml` from `Markdown.tsx` so agent-authored
 * Markdown is always HTML-escaped before being written to a printable window.
 */
import { parseDeliverableSpec, type TaskView } from '@marketing-agent/shared'
import { escapeHtml, markdownToHtml } from '../components/Markdown.tsx'

/** Convert a Vietnamese or English document title into a clean ASCII filename slug. */
export function slugifyFilename(title: string): string {
  const slug = title
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[đĐ]/g, 'd')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64)
  return slug.length > 0 ? slug : 'bao-cao-marketing'
}

/** Combine all tasks with results into a single structured Markdown deliverable package. */
export function buildCombinedDeliverablesMarkdown(
  conversationTitle: string,
  tasks: readonly Pick<TaskView, 'title' | 'status' | 'assigneeName' | 'assigneeRole' | 'deliverableSpec' | 'resultMd'>[],
): string {
  const lines: string[] = [
    `# ${conversationTitle}`,
    '',
    `> Xuất lúc: ${new Date().toLocaleString('vi-VN')}`,
    '',
  ]
  for (let i = 0; i < tasks.length; i++) {
    const task = tasks[i]!
    const spec = parseDeliverableSpec(task.deliverableSpec, task.title, task.assigneeRole)
    const owner = task.assigneeName ?? task.assigneeRole ?? 'Agent'
    lines.push(`## ${i + 1}. ${task.title}`)
    lines.push('')
    lines.push(`- **Phụ trách:** ${owner}`)
    lines.push(`- **Loại đầu ra:** ${spec.type}`)
    lines.push(`- **Trạng thái:** ${task.status}`)
    lines.push('')
    lines.push(task.resultMd && task.resultMd.trim().length > 0 ? task.resultMd.trim() : '_Chưa có nội dung đầu ra._')
    lines.push('')
    lines.push('---')
    lines.push('')
  }
  return lines.join('\n')
}

/** Trigger a browser download of a UTF-8 Markdown file with `.md` extension. */
export function downloadMarkdownFile(filenameBase: string, markdown: string): void {
  const slug = slugifyFilename(filenameBase)
  const blob = new Blob(['\uFEFF' + markdown], { type: 'text/markdown;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = `${slug}.md`
  link.rel = 'noopener'
  document.body.appendChild(link)
  link.click()
  document.body.removeChild(link)
  window.setTimeout(() => URL.revokeObjectURL(url), 1000)
}

/** Copy plain or Markdown text to the user's clipboard with a safe DOM fallback. */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
    try {
      await navigator.clipboard.writeText(text)
      return true
    } catch {
      // Fall through to execCommand fallback.
    }
  }
  if (typeof document === 'undefined') return false
  const area = document.createElement('textarea')
  area.value = text
  area.setAttribute('readonly', '')
  area.style.position = 'fixed'
  area.style.opacity = '0'
  document.body.appendChild(area)
  area.select()
  let copied = false
  try {
    copied = document.execCommand('copy')
  } catch {
    copied = false
  } finally {
    document.body.removeChild(area)
  }
  return copied
}

/**
 * Build a self-contained, XSS-safe HTML document for browser print / Save as PDF.
 * Both `title` and `markdown` are strictly escaped via `escapeHtml` / `markdownToHtml`.
 */
export function buildPrintableReportHtml(title: string, markdown: string): string {
  const safeTitle = escapeHtml(title)
  const bodyHtml = markdownToHtml(markdown)
  return `<!DOCTYPE html>
<html lang="vi">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>${safeTitle}</title>
  <style>
    :root { color-scheme: light; }
    body {
      font-family: 'Be Vietnam Pro', 'Inter', -apple-system, BlinkMacSystemFont, 'Segoe UI', Roboto, sans-serif;
      color: #111827;
      background: #ffffff;
      margin: 0 auto;
      padding: 32px 36px;
      max-width: 860px;
      line-height: 1.65;
      font-size: 14px;
    }
    h1 { font-size: 24px; margin: 0 0 12px; color: #0d3a2c; border-bottom: 2px solid #1b5e4a; padding-bottom: 8px; }
    h2 { font-size: 18px; margin: 24px 0 8px; color: #1b5e4a; }
    h3 { font-size: 15px; margin: 18px 0 6px; color: #1f2937; }
    p { margin: 8px 0; }
    ul, ol { margin: 8px 0; padding-left: 22px; }
    li { margin: 4px 0; }
    blockquote {
      margin: 12px 0;
      padding: 8px 14px;
      border-left: 3px solid #1b5e4a;
      background: #f4f9f7;
      color: #374151;
    }
    table {
      width: 100%;
      border-collapse: collapse;
      margin: 14px 0;
      font-size: 13px;
    }
    th, td {
      border: 1px solid #d1d5db;
      padding: 8px 10px;
      text-align: left;
      vertical-align: top;
    }
    th { background: #f3f4f6; font-weight: 600; }
    pre {
      background: #f3f4f6;
      padding: 12px;
      border-radius: 6px;
      overflow-x: auto;
      font-size: 12px;
    }
    code {
      font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
      background: #f3f4f6;
      padding: 1px 4px;
      border-radius: 4px;
    }
    pre code { background: transparent; padding: 0; }
    hr { border: 0; border-top: 1px solid #e5e7eb; margin: 20px 0; }
    @media print {
      body { padding: 0; max-width: none; }
      h2, h3 { break-after: avoid; }
      table, pre, blockquote { break-inside: avoid; }
    }
  </style>
</head>
<body>
  <article>
    <h1>${safeTitle}</h1>
    ${bodyHtml}
  </article>
</body>
</html>`
}

/** Open a print / Save-as-PDF browser preview window with sanitized HTML. */
export function printMarkdownReport(title: string, markdown: string): boolean {
  if (typeof window === 'undefined') return false
  const win = window.open('', '_blank')
  if (!win) return false
  win.opener = null
  const html = buildPrintableReportHtml(title, markdown)
  win.document.open()
  win.document.write(html)
  win.document.close()
  win.focus()
  win.print()
  return true
}
