import { z } from 'zod'

export const skillCode = z.string().regex(/^[a-z0-9][a-z0-9_-]{0,95}$/)
export const skillPath = z.string().min(1).max(240).refine(path =>
  !/[\\:\x00-\x1f]/.test(path) && path.split('/').every(part => part && !part.startsWith('.')))
export const skillUpload = z.object({ path: skillPath, data: z.string().max(14_000_000).base64() })
export const skillDraft = z.object({
  title: z.string().trim().min(1).max(180), description: z.string().max(4000),
  category: z.string().trim().min(1).max(100), bodyMd: z.string().max(200_000),
  files: z.array(z.object({ path: skillPath, hash: z.string().length(64), size: z.number().int().positive() })).max(100),
})
export type SkillDraft = z.infer<typeof skillDraft>
export type SkillFile = SkillDraft['files'][number]
export interface SkillEntry {
  name: string
  title: string
  description: string
  category: string
  builtin: boolean
  draft: boolean
  archived: boolean
  version: string | null
  revision: number
  updated: string
  roles: string[]
}
export interface SkillLibrary {
  manage: boolean
  skills: SkillEntry[]
  agents: { role: string; label: string; enabled: boolean; model: string; budget: number }[]
}
export interface SkillVersion extends SkillDraft {
  version: string
  author: string
  note: string
  date: string
}
export interface SkillDetail extends SkillEntry {
  content: SkillDraft
  versions: SkillVersion[]
  original: SkillDraft | null
}
export interface SkillTrial {
  id: string
  role: string
  prompt: string
  version: string
  knowledge: boolean
  date: string
  result: string
  status: string
  sources: string[]
  model: string
  tokens: number
  cost: number
  duration: number
  rating: string
  comment: string
}
export function skillBodyLimit(context: number, count: number) {
  return Math.max(1, Math.floor(context * 4 * 0.35 / Math.max(1, count)))
}
