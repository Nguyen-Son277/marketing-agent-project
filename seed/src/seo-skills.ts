import { readFileSync } from 'node:fs'
import { SEO_SKILL_NAMES } from '@marketing-agent/shared'
import type { SkillSeed } from './skills.ts'

// The bundled files use two single-line frontmatter fields. Reject other forms
// rather than accidentally including metadata in the runtime instructions.
export function parseSeoSkill(name: string, source: string): SkillSeed {
  const normalized = source.replaceAll('\r\n', '\n')
  const match = /^---\nname: ([a-z0-9-]+)\ndescription: ([^\n]+)\n---\n/.exec(normalized)
  const description = match?.[2]?.trim()
  if (!match || match[1] !== name || !description) {
    throw new Error('Metadata SKILL.md không hợp lệ cho ' + name)
  }
  const bodyMd = normalized.slice(match[0].length).trim()
  if (!bodyMd || bodyMd.length > 4_000) {
    throw new Error('Nội dung SKILL.md phải có từ 1 đến 4000 ký tự cho ' + name)
  }
  return { name, description, category: 'seo', bodyMd }
}

export const SEO_SKILL_SEEDS = SEO_SKILL_NAMES.map((name) => {
  const file = new URL('../seo-skills/' + name + '/SKILL.md', import.meta.url)
  return parseSeoSkill(name, readFileSync(file, 'utf8'))
})
