/**
 * Regression & contract tests for Phase 1 UX & Day-0 workflow optimizations.
 *
 * Covers setup readiness, auth/company fixes, priority scale alignment,
 * ClarificationCard exclusive/skip rules, CampaignLoop policy persistence,
 * role gating, Costs display, and bilingual VI/EN i18n integrity.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { en, vi } from '@marketing-agent/i18n'

const read = (path: string): string =>
  readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

const dashboard = read('../src/screens/DashboardScreen.tsx')
const selectCompany = read('../src/screens/SelectCompanyScreen.tsx')
const changePassword = read('../src/screens/ChangePasswordScreen.tsx')
const loginScreen = read('../src/screens/LoginScreen.tsx')
const campaignLoop = read('../src/screens/CampaignLoop.tsx')
const officeDrawer = read('../src/components/office/OfficeTaskDispatchDrawer.tsx')
const tasksScreen = read('../src/screens/TasksScreen.tsx')
const chatScreen = read('../src/screens/ChatScreen.tsx')
const workflowStepper = read('../src/components/chat/WorkflowStepper.tsx')
const clarifyCard = read('../src/components/ClarificationCard.tsx')
const settingsScreen = read('../src/screens/SettingsScreen.tsx')
const teamScreen = read('../src/screens/AgentTeamScreen.tsx')
const costsScreen = read('../src/screens/CostsScreen.tsx')
const skillEditor = read('../src/components/skills/SkillEditor.tsx')

describe('Phase 1 — Day-0 Onboarding & Dashboard Readiness', () => {
  it('renders Setup Readiness Checklist driven by setupReadiness and removes hardcoded Vietnamese strings', () => {
    expect(dashboard).toContain('setupReadiness')
    expect(dashboard).toContain('dashboard.setupCardTitle')
    expect(dashboard).toContain('dashboard.setupRequired')
    expect(dashboard).toContain("goToSettingsTab('providers')")
    expect(dashboard).toContain("goToSettingsTab('models')")
    expect(dashboard).toContain("onNavigate('chi-phi')")
    expect(dashboard).not.toContain('Còn lại hôm nay')
    expect(dashboard).not.toContain('Đã vượt trần')
    expect(dashboard).not.toContain('30 ngày qua')
    expect(dashboard).not.toContain('Trao đổi chiến lược và giao việc cho AI Leader')
  })

  it('allows selecting an existing company on SelectCompanyScreen and supports form Enter submission', () => {
    expect(selectCompany).toContain('selectCompany')
    expect(selectCompany).toContain('onClick={() => selectCompany(company.id)}')
    expect(loginScreen).toContain('<form')
    expect(loginScreen).toContain('type="submit"')
    expect(changePassword).toContain('<form')
    expect(changePassword).toContain('auth.confirmPassword')
    expect(changePassword).toContain('auth.passwordMismatch')
  })
})

describe('Phase 1 — Chat BriefGate, ClarificationCard, AI Office & Tasks Re-Run', () => {
  it('locks Plan while BriefGate is incomplete and dismisses ClarificationCard without sending an LLM turn', () => {
    expect(workflowStepper).toContain('disabled={!conversation.briefComplete || runningStep !== null}')
    expect(chatScreen).toContain('<WorkflowStepper')
    expect(chatScreen).toContain('dismissedClarificationIds')
    expect(chatScreen).toContain('chat.openTasks')
    expect(chatScreen).toContain('chat.openWorkflow')
    expect(chatScreen).toContain('chat.startFirst')
    expect(clarifyCard).toContain('pickedOption?.exclusive')
    expect(clarifyCard).toContain('dismissed && !isSubmitted')
  })

  it('aligns AI Office priority scale to 1..4 (default 3) and fixes i18n interpolation token', () => {
    expect(officeDrawer).toContain('useState(3)')
    expect(officeDrawer).toContain('<option value={1}>')
    expect(officeDrawer).toContain('<option value={2}>')
    expect(officeDrawer).toContain('<option value={3}>')
    expect(officeDrawer).toContain('<option value={4}>')
    expect(officeDrawer).not.toContain('<option value={10}>')
    expect(vi['office.dispatch.priorityValue']).toBe('Ưu tiên {{value}}')
    expect(en['office.dispatch.priorityValue']).toBe('Priority {{value}}')
  })

  it('supports running and re-running tasks directly on TasksScreen', () => {
    expect(tasksScreen).toContain('api.runTask(')
    expect(tasksScreen).toContain("t('tasks.runTask')")
    expect(tasksScreen).toContain("t('tasks.requestChangesAndRerun')")
    expect(tasksScreen).toContain('scrollIntoView')
  })
})

describe('Phase 1 — CampaignLoop, Settings, Team, Skills & Costs', () => {
  it('persists allowedHosts, gates manage controls, and surfaces channel connections in CampaignLoop', () => {
    expect(campaignLoop).toContain('allowedHosts: policy.allowedHosts')
    expect(campaignLoop).toContain('canManage')
    expect(campaignLoop).toContain('campaign.connectionsTitle')
    expect(campaignLoop).toContain('/cai-dat?tab=integrations')
  })

  it('adds role gating and cross-links across Settings, Agent Team, Skills, and Costs', () => {
    expect(settingsScreen).toContain('settings.readOnlyNotice')
    expect(settingsScreen).toContain('settings.routes.openAgentTeam')
    expect(settingsScreen).toContain('settings.models.openProviders')
    expect(teamScreen).toContain('team.noModelsAlert')
    expect(teamScreen).toContain('team.unsavedBadge')
    expect(teamScreen).toContain('team.openSettingsProviders')
    expect(skillEditor).toContain('Publish now')
    expect(costsScreen).toContain('row.agentName ?? row.agentDefId')
    expect(costsScreen).toContain('run.agentName ?? run.agentDefId')
    expect(costsScreen).toContain('costs.dailyBudgetTitle')
  })

  it('fixes contradictory team.noPrimaryModel copy and updates company create hints to 11 agents in both locales', () => {
    expect(vi['company.createHint']).toContain('11 agent')
    expect(en['company.createHint']).toContain('11 agents')
    expect(vi['companies.createHint']).toContain('11 agent')
    expect(en['companies.createHint']).toContain('11 agents')
    expect(vi['team.noPrimaryModel']).not.toContain('chọn trong Cài đặt')
    expect(en['team.noPrimaryModel']).not.toContain('pick one in Settings')
  })
})
