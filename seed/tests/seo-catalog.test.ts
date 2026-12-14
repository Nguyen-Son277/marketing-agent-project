import { describe, expect, it } from 'vitest'
import { createRepos } from '@marketing-agent/db'
import { SEO_SKILL_NAMES, SKILL_NAMES } from '@marketing-agent/shared'
import { seedCatalog, seedCompany } from '../src/index.ts'
import { parseSeoSkill } from '../src/seo-skills.ts'

describe('SEO skill catalog', () => {
  it('accepts CRLF and rejects mismatched or incomplete instructions before seed', () => {
    const header = '---\r\nname: seo-local\r\ndescription: Local SEO\r\n---\r\n'
    expect(parseSeoSkill('seo-local', header + 'Body').bodyMd).toBe('Body')
    expect(() => parseSeoSkill('seo-geo', header + 'Body')).toThrow()
    expect(() => parseSeoSkill('seo-local', header)).toThrow()
    expect(() => parseSeoSkill('seo-local', header + 'a'.repeat(4001))).toThrow()
  })

  it('resolves every SEO method and preserves company choices across reseeding', () => {
    const repos = createRepos({ file: ':memory:', allowWeakSecret: true })
    try {
      seedCatalog(repos)
      expect(repos.team.listSkills().map((s) => s.name).sort()).toEqual([...SKILL_NAMES].sort())
      const a = seedCompany(repos, { companyName: 'Site A' }).company
      const b = seedCompany(repos, { companyName: 'Site B' }).company
      const agents = repos.team.listAgentDefs().map((def) => repos.team.resolveAgent(a.id, def.role))
      const granted = agents.flatMap((agent) => agent.skills.map((skill) => skill.name))
      expect(granted).toEqual(expect.arrayContaining([...SEO_SKILL_NAMES]))
      const seo = repos.team.resolveAgent(a.id, 'seo-technical')
      repos.team.setPresetSkills(seo.preset.id, a.id, ['keyword-research'])
      seedCatalog(repos)
      seedCompany(repos, { companyName: a.name })
      expect(repos.team.resolveAgent(a.id, seo.role).skills.map((s) => s.name)).toEqual(['keyword-research'])
      expect(repos.team.resolveAgent(b.id, seo.role).skills.map((s) => s.name)).toContain('seo-on-page')
    } finally {
      repos.db.close()
    }
  })
})
