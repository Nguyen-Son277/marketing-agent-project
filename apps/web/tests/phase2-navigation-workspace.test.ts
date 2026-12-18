import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { ROUTES, resolveLegacyHashRedirect } from '../src/Shell.tsx'

const read = (path: string) => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('Phase 2 navigation and unified operational workspace', () => {
  it('organizes Sidebar into 4 lifecycle groups with unique icons and removes legacy so-do', () => {
    expect(ROUTES).toHaveLength(18)
    expect(ROUTES.some((r) => r.id === 'y-tuong')).toBe(true)
    expect(ROUTES.some((r) => r.id === 'ho-so-kien-thuc')).toBe(true)
    expect(ROUTES.some((r) => r.id === 'search-console')).toBe(true)
    expect(ROUTES.some((r) => r.id === 'hop-thu-email')).toBe(true)
    expect(ROUTES.some((r) => (r.id as string) === 'so-do')).toBe(false)
    const groups = [...new Set(ROUTES.map((r) => r.group))]
    expect(groups).toEqual([
      'nav.group.operate',
      'nav.group.channels',
      'nav.group.brain',
      'nav.group.admin',
    ])
    const office = ROUTES.find((r) => r.id === 'van-phong')
    const companies = ROUTES.find((r) => r.id === 'cong-ty')
    expect(office?.icon).toBe('🏢')
    expect(companies?.icon).toBe('🏛️')
    expect(office?.icon).not.toBe(companies?.icon)
  })

  it('redirects legacy /so-do and #/so-do routes to clean Team diagram or Tasks live workflow', () => {
    expect(resolveLegacyHashRedirect('#/so-do')).toBe('/doi-agent?tab=diagram')
    expect(resolveLegacyHashRedirect('/so-do')).toBe('/doi-agent?tab=diagram')
    expect(resolveLegacyHashRedirect('#/so-do?tab=team')).toBe('/doi-agent?tab=diagram')
    expect(resolveLegacyHashRedirect('#/so-do?tab=workflow')).toBe('/cong-viec?view=workflow')
    expect(resolveLegacyHashRedirect('/so-do?tab=workflow&conversation=conv-123')).toBe(
      '/cong-viec?view=workflow&conversation=conv-123',
    )
    expect(resolveLegacyHashRedirect('/cong-viec')).toBeNull()
  })

  it('unifies TasksScreen with Review, Kanban filters + SSE, and WorkflowRealtime DAG tabs', () => {
    const tasks = read('../src/screens/TasksScreen.tsx')
    const chat = read('../src/screens/ChatScreen.tsx')
    const workflow = read('../src/components/workflow/WorkflowRealtime.tsx')
    const hook = read('../src/lib/useLiveWorkflow.ts')

    expect(tasks).toContain('tasks.tab.review')
    expect(tasks).toContain('tasks.tab.kanban')
    expect(tasks).toContain('tasks.tab.workflow')
    expect(tasks).toContain('<WorkflowRealtime')
    expect(tasks).toContain('initialConversationId={queryConversationId}')
    expect(tasks).toContain('tasks.searchPlaceholder')
    expect(tasks).toContain('tasks.filterAllAgents')
    expect(tasks).toContain('tasks.filterAllStatuses')
    expect(tasks).toContain('tasks.showEmptyColumns')
    expect(tasks).toContain('/office/stream')
    expect(tasks).toContain('parseTasksHash')

    expect(workflow).toContain('initialConversationId')
    expect(hook).toContain('initialConversationId?: string | null')
    expect(chat).toContain('/cong-viec?view=workflow&conversation=')
    expect(chat).not.toContain("onNavigate('so-do')")
  })

  it('embeds Team Architecture & Permissions diagram tab inside AgentTeamScreen', () => {
    const team = read('../src/screens/AgentTeamScreen.tsx')
    expect(team).toContain('team.tab.config')
    expect(team).toContain('team.tab.diagram')
    expect(team).toMatch(/api\s*\.\s*diagram\(companyId\)/)
    expect(team).toContain('team.editInConfig')
    expect(team).toContain('diagram.permissions.title')
  })

  it('renders Unified Action Inbox on DashboardScreen with direct deep-links', () => {
    const dashboard = read('../src/screens/DashboardScreen.tsx')
    const css = read('../src/styles.css')
    expect(dashboard).toContain('data.actionItems')
    expect(dashboard).toContain('dashboard.actionInbox.title')
    expect(dashboard).toContain('dashboard.actionInbox.actionGo')
    expect(dashboard).toContain('dashboard__inbox-list')
    expect(dashboard).toContain('openActionLink(item.link)')
    expect(css).toContain('.dashboard__inbox-list')
  })

  it('cleanly separates KB documents from product images and fixes upload/render bugs', () => {
    const kb = read('../src/screens/KnowledgeBaseScreen.tsx')
    expect(kb).toContain('uploadImageDescription')
    expect(kb).toContain('description: uploadImageDescription.trim() || undefined')
    expect(kb).toContain('knowledge.uploadImagesNow')
    expect(kb).not.toContain('void processImageUploadQueue()\n  }, [imageUploadQueue')
    expect(kb).not.toContain('imagesOnly')
    expect(kb).toContain('accept=".pdf,.docx,.txt,.md"')
    // Only one reindexClassificationResult translation render remains.
    expect(kb.match(/t\('knowledge\.reindexClassificationResult'/g)).toHaveLength(1)
    // Section tags use explicit local drafts + save button instead of per-keystroke PATCH.
    expect(kb).toContain('sectionTagDrafts')
    expect(kb).toContain('knowledge.saveSectionTags')
    expect(kb).not.toMatch(/onChange=\{\(value\) => void saveSection\(section\.id/)
  })

  it('adds Company Members management with ConfirmDialog to MyCompaniesScreen', () => {
    const companies = read('../src/screens/MyCompaniesScreen.tsx')
    expect(companies).toContain('api.listMembers')
    expect(companies).toContain('api.addMember')
    expect(companies).toContain('api.updateMemberRole')
    expect(companies).toContain('api.removeMember')
    expect(companies).toContain('<ConfirmDialog')
    expect(companies).toContain('companies.members.title')
    expect(companies).toContain('companies.members.readOnlyHint')
  })
})
