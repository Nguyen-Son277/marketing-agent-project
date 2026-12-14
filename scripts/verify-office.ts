/** Isolated production-build browser smoke test; no server or real API writes. */
import { createRequire } from 'node:module'
import { mkdir, readFile } from 'node:fs/promises'
import { resolve, extname } from 'node:path'
import { OFFICE_ROOMS, OFFICE_PERSONA_NAMES } from '../packages/shared/src/office.ts'
const require = createRequire(new URL('../apps/browser-worker/package.json', import.meta.url))
const { chromium } = require('playwright-core')
const browser = await chromium.launch({ executablePath: '/usr/bin/google-chrome', headless: true, args: ['--no-sandbox', '--use-angle=swiftshader', '--enable-unsafe-swiftshader'] })
const page = await browser.newPage({ viewport: { width: 1600, height: 1000 }, deviceScaleFactor: 1 })
const errors: string[] = []
const expectedInjectedErrors: string[] = []
const consoleDiagnostics: string[] = []
let injecting: 'api' | 'render' | null = null
function recordDiagnostic(message: string): void {
  const expectedApiError = injecting === 'api' && /Failed to load agent desk|Failed to load resource.*503|503.*Service Unavailable/.test(message)
  const expectedRenderError = injecting === 'render' && /Objects are not valid as a React child|Minified React error #31|An error occurred in the <span>|React will try to recreate.*error boundary|smokeInvalidTier/.test(message)
  if (expectedApiError || expectedRenderError) expectedInjectedErrors.push(message)
  else errors.push(message)
}
page.on('pageerror', (error: Error) => recordDiagnostic(error.message))
page.on('console', (message: any) => {
  const text = message.text()
  const isRegressionWarning = /Encountered two children with the same key|unique ["']?key|THREE\.Clock|PCFSoftShadowMap/.test(text)
  if (message.type() === 'error' || isRegressionWarning) {
    consoleDiagnostics.push(`${message.type()}: ${text}`)
    recordDiagnostic(text)
  }
})
const company = { id: 'office-preview', name: 'Studio Marketing', slug: 'studio', role: 'owner' }
const agents = OFFICE_ROOMS.map((room, index) => ({ agentDefId: `agent-${index}`, role: room.role, department: room.role, name: room.nameVi, displayName: room.nameVi, personaName: OFFICE_PERSONA_NAMES[room.role], isLeader: room.role === 'marketing-leader', enabled: true, tier: 'standard', modelLabel: 'AI', status: index % 3 === 0 ? 'working' : 'idle', currentTaskId: null, currentTaskTitle: null, currentActionVi: 'Đang sẵn sàng', currentActionEn: 'Ready', deskPosition: { x: 0, y: 0, z: 0 }, stats: { tasksCompletedToday: 0, tokensUsedToday: 0, costUsdToday: 0 } }))
const overview = { campus: { width: 1300, height: 1400, rooms: OFFICE_ROOMS }, rooms: OFFICE_ROOMS, agents, stats: { totalAgents: 11, workingAgents: 4, tasksToday: 12, totalCostTodayUsd: 0.42 }, recentInteractions: [] }
const apiFailureRole = agents[0]!.role
const malformedTierRole = agents[1]!.role
let failDeskOnce: string | null = null
let malformedDeskOnce: string | null = null
let holdDeskOnce: string | null = null
let releaseDesk: (() => void) | null = null
function deskFixture(role: string): unknown {
  const index = agents.findIndex(agent => agent.role === role)
  const agent = agents[index]!
  const toolName = `smoke_tool_${role.replaceAll('-', '_')}`
  const tool = { presetId: `preset-${index}`, companyId: company.id, toolName, configJson: '{"private":"must-not-render"}' }
  return {
    agent: malformedDeskOnce === role ? { ...agent, tier: { smokeInvalidTier: true } } : agent,
    // Alternate canonical API strings and the legacy object shape that caused the crash.
    // Duplicates must collapse without React object children or duplicate keys.
    tools: index % 2 === 0 ? [toolName, toolName, 'shared_fixture_tool'] : [tool, { ...tool }, 'shared_fixture_tool', 'shared_fixture_tool'],
    skills: [{ name: `Fixture skill ${role}`, description: 'Populated regression skill', category: 'regression' }],
    knowledge: [{ category: 'brand', canRead: true, canWrite: false }],
    recentArtifacts: [{ id: `artifact-${index}`, taskId: null, name: `Fixture artifact ${role}`, kind: 'markdown', createdAt: '2026-10-29T04:00:00.000Z' }],
    recentMessages: [{ id: `message-${index}`, fromAgent: role, toAgent: 'marketing-leader', contentMd: 'Fixture peer message', createdAt: '2026-10-29T04:00:00.000Z' }],
  }
}
await page.addInitScript({ content: `
  window.__name = (value) => value
  localStorage.setItem('ma.navCollapsed', 'true')
  class FakeEventSource {
    static instances = []
    onopen = null
    onmessage = null
    onerror = null
    constructor() { FakeEventSource.instances.push(this); setTimeout(() => this.onopen?.(), 20) }
    close() {}
  }
  Object.assign(window, { EventSource: FakeEventSource, __officeSources: FakeEventSource.instances })
` })
// Serve the production build inside this isolated browser context, without
// starting or replacing any local server and without touching real API data.
await page.route('http://office.test/**', async (route: any) => {
  const path = new URL(route.request().url()).pathname
  if (path.startsWith('/api/')) return route.fallback()
  const file = resolve('apps/web/dist', path === '/' ? 'index.html' : `.${path}`)
  if (!file.startsWith(resolve('apps/web/dist') + '/')) return route.abort()
  const contentType = ({ '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.svg': 'image/svg+xml' } as Record<string, string>)[extname(file)] ?? 'application/octet-stream'
  try { await route.fulfill({ status: 200, contentType, body: await readFile(file) }) } catch { await route.fulfill({ status: 404, body: 'Not found' }) }
})
await page.route('**/api/**', async (route: any) => {
  const path = new URL(route.request().url()).pathname
  let data: unknown = {}
  if (path === '/api/auth/me') data = { user: { id: 'preview-user', name: 'Preview', email: 'preview@example.test', approvalStatus: 'approved', isAdmin: false, accountType: 'user', mustChangePassword: false }, companies: [company] }
  else if (path.endsWith('/status')) data = { ready: true, catalog: {} }
  else if (path.endsWith('/office/overview')) data = overview
  else if (path.includes('/office/desks/')) {
    const role = decodeURIComponent(path.split('/').at(-1)!)
    if (failDeskOnce === role) {
      failDeskOnce = null
      await route.fulfill({ status: 503, contentType: 'application/json', body: JSON.stringify({ error: { code: 'smoke_unavailable', message: 'Fixture desk is temporarily unavailable' } }) })
      return
    }
    data = deskFixture(role)
    if (malformedDeskOnce === role) malformedDeskOnce = null
    if (holdDeskOnce === role) {
      holdDeskOnce = null
      await new Promise<void>(resolve => { releaseDesk = resolve })
    }
  }
  else if (path.includes('/notifications')) data = { notifications: [], unreadCount: 0 }
  await route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(data) })
})
function dockFor(role: string) {
  return page.locator('.office-dock-item').filter({ hasText: agents.find(agent => agent.role === role)!.personaName })
}
function labelFor(role: string) {
  return page.locator(`[data-actor-role="${role}"] .office-scene-person-label`)
}
async function assertDeskLoaded(role: string): Promise<void> {
  const modal = page.locator('.office-modal')
  await modal.waitFor()
  const toolName = `smoke_tool_${role.replaceAll('-', '_')}`
  await modal.getByText(toolName, { exact: true }).waitFor()
  if (await modal.getByText(toolName, { exact: true }).count() !== 1) throw new Error(`Duplicate tool badges for ${role}`)
  if (await modal.getByText('shared_fixture_tool', { exact: true }).count() !== 1) throw new Error(`Duplicate shared tool badges for ${role}`)
  await modal.getByText(`★ Fixture skill ${role}`, { exact: true }).waitFor()
  await modal.getByText(`Fixture artifact ${role}`, { exact: true }).waitFor()
  if ((await modal.innerText()).includes('[object Object]') || (await modal.innerText()).includes('must-not-render')) throw new Error(`Leaked configuration object in desk ${role}`)
}
async function closeDesk(): Promise<void> {
  await page.locator('.office-modal .office-btn-icon').first().click()
  await page.locator('.office-modal-backdrop').waitFor({ state: 'hidden' })
  if (await page.locator('.office-scene-person-label').count() !== 11 || await page.locator('.office-render-surface canvas').count() !== 1) throw new Error('Closing a desk lost the office canvas or personnel labels')
}
try {
  await page.goto('http://office.test/#/van-phong')
  await page.locator('.office-scene-person-label').first().waitFor({ timeout: 60000 })
  await page.waitForTimeout(8000)
  const labelCount = await page.locator('.office-scene-person-label').count()
  if (labelCount !== 11) throw new Error(`Expected 11 human labels, got ${labelCount}`)
  // Every person also carries a localized department caption under the name.
  const roomLabelCount = await page.locator('.office-scene-room-label').count()
  if (roomLabelCount !== 11) throw new Error(`Expected 11 room labels, got ${roomLabelCount}`)
  const filterOptions = await page.locator('.office-mode-switch select option').count()
  if (filterOptions !== 6) throw new Error(`Expected 6 status filter options, got ${filterOptions}`)
  await page.locator('.office-mode-switch select').selectOption('working')
  await page.waitForTimeout(250)
  const dimmedCount = await page.locator('.office-scene-person-label.is-dimmed').count()
  if (dimmedCount !== 7) throw new Error(`Expected 7 dimmed people for the working filter, got ${dimmedCount}`)
  await page.locator('.office-mode-switch select').selectOption('all')
  await page.waitForTimeout(250)
  if (await page.locator('.office-scene-person-label.is-dimmed').count() !== 0) throw new Error('Clearing the filter left people dimmed')
  await mkdir('artifacts/office', { recursive: true })
  await page.screenshot({ path: 'artifacts/office/desktop.png' })
  const startTransform = await page.locator('[data-actor-role="content-writer"]').getAttribute('style')
  await page.evaluate(() => {
    const payload = { messageId: 'smoke-request', createdAt: new Date().toISOString(), from: 'content-writer', to: 'analytics', kind: 'request', taskId: null, conversationId: 'smoke-conversation' }
    for (const source of (window as any).__officeSources) source.onmessage?.({ data: JSON.stringify({ type: 'agent.message', companyId: 'office-preview', payload }) })
  })
  await page.waitForTimeout(3500)
  if (await page.locator('.office-exchanges .is-active').count() !== 1) throw new Error('Real SSE metadata did not start a meeting')
  if (startTransform === await page.locator('[data-actor-role="content-writer"]').getAttribute('style')) throw new Error('Sender position did not change after an exchange')
  await page.screenshot({ path: 'artifacts/office/exchange.png' })
  // A visible modal shell is insufficient: wait for populated API fields for
  // every person, through both entry points that previously crashed the screen.
  for (const agent of agents) {
    await dockFor(agent.role).click()
    await assertDeskLoaded(agent.role)
    await closeDesk()
    await page.locator('.office-controls button').last().click()
    await page.waitForTimeout(400)
    await labelFor(agent.role).click()
    await assertDeskLoaded(agent.role)
    await closeDesk()
  }
  // Request failures must remain local to the desk, with a working retry.
  injecting = 'api'
  failDeskOnce = apiFailureRole
  await dockFor(apiFailureRole).click()
  const requestAlert = page.locator('.office-modal [role="alert"]')
  await requestAlert.waitFor()
  await page.locator('.office-modal').getByRole('button', { name: /^(Retry|Thử lại)$/ }).click()
  await assertDeskLoaded(apiFailureRole)
  await closeDesk()
  injecting = null
  // Switching roles while an earlier response is still pending must not show stale data.
  holdDeskOnce = agents[2]!.role
  const pendingRole = agents[2]!.role
  await dockFor(pendingRole).click()
  await page.waitForTimeout(100)
  await closeDesk()
  await dockFor(agents[3]!.role).click()
  releaseDesk?.(); releaseDesk = null
  await assertDeskLoaded(agents[3]!.role)
  if ((await page.locator('.office-modal').innerText()).includes(`Fixture skill ${pendingRole}`)) throw new Error('Stale desk response replaced the selected employee')
  await closeDesk()
  // A render failure is deliberately injected once to test the modal boundary.
  // Expected React diagnostics are isolated; unrelated errors still fail the run.
  injecting = 'render'
  malformedDeskOnce = malformedTierRole
  await dockFor(malformedTierRole).click()
  const boundaryAlert = page.locator('[role="alert"]').filter({ has: page.getByRole('button', { name: /^(Retry|Thử lại)$/ }) })
  await boundaryAlert.waitFor()
  if (await page.locator('.office-scene-person-label').count() !== 11) throw new Error('Desk boundary swallowed the office')
  await boundaryAlert.getByRole('button', { name: /^(Retry|Thử lại)$/ }).click()
  await assertDeskLoaded(malformedTierRole)
  await closeDesk()
  injecting = null
  await dockFor(agents[0]!.role).click()
  await assertDeskLoaded(agents[0]!.role)
  await page.screenshot({ path: 'artifacts/office/desk.png' })
  await closeDesk()
  await page.waitForTimeout(1000)
  await page.screenshot({ path: 'artifacts/office/closeup.png' })
  await page.locator('.office-controls button').last().click()
  await page.evaluate(() => document.documentElement.setAttribute('data-theme', 'dark'))
  await page.waitForTimeout(1000)
  await page.screenshot({ path: 'artifacts/office/dark.png' })
  await page.setViewportSize({ width: 430, height: 932 })
  await page.waitForTimeout(1200)
  await page.screenshot({ path: 'artifacts/office/mobile.png' })
  await page.setViewportSize({ width: 1600, height: 1000 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.evaluate(() => {
    const payload = { messageId: 'smoke-reduced', createdAt: new Date().toISOString(), from: 'market-research', to: 'marketing-leader', kind: 'handoff', taskId: null }
    for (const source of (window as any).__officeSources) source.onmessage?.({ data: JSON.stringify({ type: 'agent.message', companyId: 'office-preview', payload }) })
  })
  await page.locator('.office-reduced-meeting').waitFor()
  await page.screenshot({ path: 'artifacts/office/reduced-motion.png' })
  await page.evaluate(() => document.querySelector('canvas')?.dispatchEvent(new Event('webglcontextlost')))
  await page.locator('.office-flat-grid button').first().waitFor()
  if (await page.locator('.office-flat-grid button').count() !== 11) throw new Error('Fallback lost team access')
  if (errors.length) throw new Error(errors.join('\n'))
  console.log(JSON.stringify({ ok: true, labels: labelCount, populatedDeskChecks: agents.length * 2, retriedApiFailure: apiFailureRole, recoveredRenderBoundary: malformedTierRole, screenshots: 'artifacts/office', browserErrors: errors, expectedInjectedErrors, consoleDiagnostics }))
} catch (error) {
  await mkdir('artifacts/office', { recursive: true })
  await page.screenshot({ path: 'artifacts/office/failure.png' })
  console.error({ errors, expectedInjectedErrors, consoleDiagnostics, injecting, body: (await page.locator('body').innerText()).slice(0, 5000) })
  throw error
} finally { await browser.close() }
