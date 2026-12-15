/**
 * Safe Markdown renderer for agent-generated output.
 *
 * Uses a minimal custom converter instead of a large Markdown dependency so HTML
 * escaping is guaranteed to run before any tag assembly, preventing agent output
 * from executing arbitrary markup in the browser.
 */
import type { ReactNode } from 'react'

/** Escape HTML metacharacters; must run before any tag interpolation. */
export function escapeHtml(text: string): string {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;')
}

/**
 * Convert Markdown into escaped HTML.
 *
 * Processes block structures (code fences, tables, lists, blockquotes) before
 * inline formatting so characters like `*` inside code blocks are never parsed
 * as emphasis.
 */
export function markdownToHtml(markdown: string): string {
  const lines = markdown.replace(/\r\n/g, '\n').split('\n')
  const html: string[] = []
  let inCode = false
  let codeBuffer: string[] = []
  let listType: 'ul' | 'ol' | null = null
  let tableBuffer: string[] = []

  const closeList = (): void => {
    if (listType) {
      html.push(`</${listType}>`)
      listType = null
    }
  }

  const flushTable = (): void => {
    if (tableBuffer.length === 0) return
    html.push(renderTable(tableBuffer))
    tableBuffer = []
  }

  for (const rawLine of lines) {
    const line = rawLine

    // Fenced code blocks: keep literal content, escaped only.
    if (line.trimStart().startsWith('```')) {
      if (inCode) {
        html.push(`<pre><code>${escapeHtml(codeBuffer.join('\n'))}</code></pre>`)
        codeBuffer = []
        inCode = false
      } else {
        closeList()
        flushTable()
        inCode = true
      }
      continue
    }
    if (inCode) {
      codeBuffer.push(line)
      continue
    }

    // Pipe tables: buffer consecutive `|` rows and render together.
    if (line.trim().startsWith('|')) {
      closeList()
      tableBuffer.push(line.trim())
      continue
    }
    flushTable()

    if (line.trim().length === 0) {
      closeList()
      continue
    }

    const heading = /^(#{1,6})\s+(.*)$/.exec(line)
    if (heading) {
      closeList()
      const level = Math.min(6, heading[1]?.length ?? 1)
      html.push(`<h${level}>${inline(heading[2] ?? '')}</h${level}>`)
      continue
    }

    if (/^\s*([-*_])\s*\1\s*\1[\s-*_]*$/.test(line)) {
      closeList()
      html.push('<hr />')
      continue
    }

    const quote = /^>\s?(.*)$/.exec(line)
    if (quote) {
      closeList()
      html.push(`<blockquote>${inline(quote[1] ?? '')}</blockquote>`)
      continue
    }

    const unordered = /^\s*[-*+]\s+(.*)$/.exec(line)
    if (unordered) {
      if (listType !== 'ul') {
        closeList()
        html.push('<ul>')
        listType = 'ul'
      }
      html.push(`<li>${inline(unordered[1] ?? '')}</li>`)
      continue
    }

    const ordered = /^\s*\d+[.)]\s+(.*)$/.exec(line)
    if (ordered) {
      if (listType !== 'ol') {
        closeList()
        html.push('<ol>')
        listType = 'ol'
      }
      html.push(`<li>${inline(ordered[1] ?? '')}</li>`)
      continue
    }

    closeList()
    html.push(`<p>${inline(line)}</p>`)
  }

  if (inCode) html.push(`<pre><code>${escapeHtml(codeBuffer.join('\n'))}</code></pre>`)
  flushTable()
  closeList()
  return html.join('\n')
}

/** Render a Markdown pipe table with header row and optional separator row. */
function renderTable(rows: readonly string[]): string {
  const cells = rows.map((row) =>
    row
      .split('|')
      .slice(1, -1)
      .map((cell) => cell.trim()),
  )
  const [header, ...body] = cells
  if (!header) return ''
  const isSeparator = (row: readonly string[] | undefined): boolean =>
    row !== undefined && row.every((cell) => /^:?-{2,}:?$/.test(cell))
  const dataRows = isSeparator(body[0]) ? body.slice(1) : body

  const head = `<tr>${header.map((cell) => `<th>${inline(cell)}</th>`).join('')}</tr>`
  const bodyHtml = dataRows
    .map((row) => `<tr>${row.map((cell) => `<td>${inline(cell)}</td>`).join('')}</tr>`)
    .join('')
  return `<table><thead>${head}</thead><tbody>${bodyHtml}</tbody></table>`
}

/**
 * Format inline Markdown. Escapes HTML first so raw markup in content is never
 * executed.
 */
function inline(text: string): string {
  let out = escapeHtml(text)
  // Render only same-origin knowledge images or HTTPS images. The URL is still
  // escaped above, and restricting the source prevents agent-authored markup
  // from loading arbitrary protocols.
  out = out.replace(/!\[([^\]]*)\]\(((?:https:\/\/|\/api\/)[^\s)]+)\)/g, '<img src="$2" alt="$1" loading="lazy" />')
  // Inline code first so `*` inside code spans is not formatted as emphasis.
  out = out.replace(/`([^`]+)`/g, (_match, code: string) => `<code>${code}</code>`)
  out = out.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
  out = out.replace(/(^|[^*])\*([^*]+)\*/g, '$1<em>$2</em>')
  // Links: allow only http/https and reject javascript: or data: URIs.
  out = out.replace(/\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)/g, '<a href="$2" target="_blank" rel="noopener noreferrer">$1</a>')
  out = out.replace(/(^|\s)(https?:\/\/[^\s<]+)/g, '$1<a href="$2" target="_blank" rel="noopener noreferrer">$2</a>')
  return out
}

/** React component rendering sanitized Markdown HTML. */
export function Markdown({ children }: { children: string }): ReactNode {
  return <div className="md" dangerouslySetInnerHTML={{ __html: markdownToHtml(children) }} />
}
