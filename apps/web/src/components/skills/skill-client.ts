import type { SkillTrial } from '@marketing-agent/shared'
import { useI18n } from '../../lib/i18n.tsx'

export function useLabels() {
  const { locale } = useI18n()
  return (vi: string, en: string) => locale === 'vi' ? vi : en
}

export async function encodeFile(file: File, path = file.webkitRelativePath || file.name) {
  const data = await new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result).split(',')[1]!)
    reader.onerror = () => reject(reader.error)
    reader.readAsDataURL(file)
  })
  return { path, data }
}

export async function testSkill(url: string, body: unknown, signal: AbortSignal, onText: (text: string) => void) {
  const response = await fetch(url, { signal, method: 'POST', headers: { 'Content-Type': 'application/json', Accept: 'text/event-stream' }, body: JSON.stringify(body) })
  if (!response.ok) throw new Error((await response.json()).error?.message || response.statusText)
  const reader = response.body!.pipeThrough(new TextDecoderStream()).getReader()
  let buffer = ''
  while (true) {
    const chunk = await reader.read()
    if (chunk.done) throw new Error('Stream ended')
    buffer += chunk.value
    const events = buffer.split('\n\n')
    buffer = events.pop()!
    for (const event of events) {
      const line = event.split('\n').find(row => row.startsWith('data: '))
      if (!line) continue
      const data = JSON.parse(line.slice(6))
      if (event.startsWith('event: result')) return data as SkillTrial
      if (event.startsWith('event: failed')) throw new Error(data.message)
      if (event.startsWith('event: delta')) onText(data.text)
    }
  }
}
