import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import { API_ROUTES, MCP_ACCESS_SCOPES } from '@marketing-agent/shared'
import { vi_settings } from '../../../packages/i18n/src/catalogs/vi/settings.ts'
import { en_settings } from '../../../packages/i18n/src/catalogs/en/settings.ts'

const rootDir = resolve(import.meta.dirname, '../../..')

describe('MCP & External Agents settings contracts, i18n, UI wiring, and skill template', () => {
  it('exposes the five canonical MCP access scopes and route builders', () => {
    expect(MCP_ACCESS_SCOPES).toEqual([
      'kb:read',
      'kb:write',
      'leader:chat',
      'tasks:read',
      'tasks:manage',
    ])
    expect(API_ROUTES.mcpTokens('co 1')).toBe('/api/companies/co%201/mcp-tokens')
    expect(API_ROUTES.mcpTokenRevoke('c1', 't1')).toBe('/api/companies/c1/mcp-tokens/t1/revoke')
    expect(API_ROUTES.mcpTokenDelete('c1', 't1')).toBe('/api/companies/c1/mcp-tokens/t1')
    expect(API_ROUTES.mcpSetup('c1')).toBe('/api/companies/c1/mcp/setup')
    expect(API_ROUTES.mcpSkillMd('c1')).toBe('/api/companies/c1/mcp/skill.md')
    expect(API_ROUTES.mcpSkillZip('c1')).toBe('/api/companies/c1/mcp/skill.zip')
    expect(API_ROUTES.mcpEndpoint('c1')).toBe('/mcp/c1')
  })

  it('keeps VI and EN settings catalogs in 100% key parity for settings.tabs.mcp and settings.mcp.*', () => {
    const viKeys = Object.keys(vi_settings).filter((k) => k === 'settings.tabs.mcp' || k.startsWith('settings.mcp.')).sort()
    const enKeys = Object.keys(en_settings).filter((k) => k === 'settings.tabs.mcp' || k.startsWith('settings.mcp.')).sort()
    expect(viKeys.length).toBeGreaterThan(40)
    expect(viKeys).toEqual(enKeys)
  })

  it('wires McpAccessSettings into SettingsScreen mcp tab and removes duplicate outbound mount from IntegrationsSection', () => {
    const settingsScreen = readFileSync(resolve(rootDir, 'apps/web/src/screens/SettingsScreen.tsx'), 'utf8')
    expect(settingsScreen).toContain("import { McpAccessSettings } from '../components/McpAccessSettings.tsx'")
    expect(settingsScreen).toContain('mcp: (')
    expect(settingsScreen).toContain('<McpAccessSettings')
    const mounts = settingsScreen.match(/<McpServerSection\b/g) ?? []
    expect(mounts).toHaveLength(1)

    const mcpComponent = readFileSync(resolve(rootDir, 'apps/web/src/components/McpAccessSettings.tsx'), 'utf8')
    expect(mcpComponent).toContain('api.mcpSetup(')
    expect(mcpComponent).toContain('api.mcpTokens(')
    expect(mcpComponent).toContain('api.createMcpToken(')
    expect(mcpComponent).toContain('api.revokeMcpToken(')
    expect(mcpComponent).toContain('api.deleteMcpToken(')
    expect(mcpComponent).toContain('api.probeInboundMcp(')
    expect(mcpComponent).toContain('api.mcpSkillZipUrl(')
    expect(mcpComponent).toContain('api.mcpSkillMdUrl(')
    expect(mcpComponent).toContain('<ConfirmDialog')
  })

  it('provides a valid canonical Agent Skill package with company placeholders and tools reference', () => {
    const skillMd = readFileSync(resolve(rootDir, 'skills/marketing-agent-mcp/SKILL.md'), 'utf8')
    expect(skillMd.startsWith('---\n')).toBe(true)
    expect(skillMd).toContain('name: marketing-agent-mcp')
    expect(skillMd).toContain('description:')
    expect(skillMd).toContain('{{COMPANY_NAME}}')
    expect(skillMd).toContain('{{COMPANY_ID}}')
    expect(skillMd).toContain('{{ENDPOINT_URL}}')
    expect(skillMd).toContain('{{ENABLED_ROLES}}')
    expect(skillMd).toContain('leader_run_plan')
    expect(skillMd).toContain('task_respond')
    expect(skillMd).toContain('kb_upsert')

    const toolsRef = readFileSync(resolve(rootDir, 'skills/marketing-agent-mcp/references/tools-reference.md'), 'utf8')
    expect(toolsRef).toContain('marketing://skill')
    expect(toolsRef).toContain('office_dispatch_task')
    expect(toolsRef).toContain('kb_search')
  })
})
