import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  API_ROUTES,
  CHAT_MODES,
  IDEA_CATEGORIES,
  IDEA_LEVELS,
  IDEA_STATUSES,
} from '@marketing-agent/shared'
import { vi_ideas } from '../../../packages/i18n/src/catalogs/vi/ideas.ts'
import { en_ideas } from '../../../packages/i18n/src/catalogs/en/ideas.ts'
import { vi_chat } from '../../../packages/i18n/src/catalogs/vi/chat.ts'
import { en_chat } from '../../../packages/i18n/src/catalogs/en/chat.ts'
import {
  consumeChatPrefill,
  consumeChatPrefillMode,
  saveChatPrefill,
} from '../src/lib/handoff.ts'

const rootDir = resolve(import.meta.dirname, '../../..')

function installMemorySessionStorage(): void {
  const store = new Map<string, string>()
  vi.stubGlobal('window', {
    sessionStorage: {
      getItem: (key: string) => store.get(key) ?? null,
      setItem: (key: string, value: string) => {
        store.set(key, value)
      },
      removeItem: (key: string) => {
        store.delete(key)
      },
    },
  })
}

beforeEach(installMemorySessionStorage)
afterEach(() => vi.unstubAllGlobals())

describe('Brainstorm mode & Growth Ideas Hub contracts, handoff, i18n, and UI safety', () => {
  it('defines canonical shared constants and encoded API routes for ideas', () => {
    expect(CHAT_MODES).toEqual(['campaign', 'brainstorm'])
    expect(IDEA_CATEGORIES).toEqual(['content', 'product_offer', 'growth_channel'])
    expect(IDEA_STATUSES).toEqual(['new', 'approved', 'in_progress', 'done', 'archived'])
    expect(IDEA_LEVELS).toEqual(['high', 'medium', 'low'])

    expect(API_ROUTES.ideas('co 1')).toBe('/api/companies/co%201/ideas')
    expect(API_ROUTES.idea('c1', 'idea/1')).toBe('/api/companies/c1/ideas/idea%2F1')
    expect(API_ROUTES.ideasGenerate('c1')).toBe('/api/companies/c1/ideas/generate')
  })

  it('scopes chat prefill text and mode cleanly by companyId without leaking across tenants', () => {
    saveChatPrefill('co-a', 'Brainstorm Q3 product bundles', 'brainstorm')
    expect(consumeChatPrefill('co-b')).toBeNull()
    expect(consumeChatPrefillMode('co-b')).toBeNull()

    expect(consumeChatPrefill('co-a')).toBe('Brainstorm Q3 product bundles')
    expect(consumeChatPrefillMode('co-a')).toBe('brainstorm')
    // One-shot consumption clears both keys.
    expect(consumeChatPrefill('co-a')).toBeNull()
    expect(consumeChatPrefillMode('co-a')).toBeNull()

    // Saving a prefill without an explicit mode clears any previously stored mode.
    saveChatPrefill('co-a', 'Old brainstorm', 'brainstorm')
    saveChatPrefill('co-a', 'Plain campaign brief')
    expect(consumeChatPrefill('co-a')).toBe('Plain campaign brief')
    expect(consumeChatPrefillMode('co-a')).toBeNull()
  })

  it('maintains 100% VI/EN i18n key parity for ideas and chat catalogs', () => {
    const viIdeaKeys = Object.keys(vi_ideas).sort()
    const enIdeaKeys = Object.keys(en_ideas).sort()
    expect(viIdeaKeys.length).toBeGreaterThan(70)
    expect(viIdeaKeys).toEqual(enIdeaKeys)
    expect(vi_ideas['nav.ideas']).toBeTruthy()
    expect(en_ideas['nav.ideas']).toBeTruthy()

    const viChatKeys = Object.keys(vi_chat).sort()
    const enChatKeys = Object.keys(en_chat).sort()
    expect(viChatKeys).toEqual(enChatKeys)
    for (const key of [
      'chat.mode.campaign',
      'chat.mode.brainstorm',
      'chat.brainstormReplied',
      'chat.brainstormBadge',
      'chat.brainstormConsulted',
      'chat.saveAsIdea',
    ] as const) {
      expect(vi_chat[key]).toBeTruthy()
      expect(en_chat[key]).toBeTruthy()
    }
  })

  it('wires Brainstorm mode pill switcher and Save-as-Idea cleanly inside ChatScreen', async () => {
    const chat = readFileSync(resolve(rootDir, 'apps/web/src/screens/ChatScreen.tsx'), 'utf8')
    expect(chat).toContain("useState<ChatMode>('campaign')")
    expect(chat).toContain('consumeChatPrefillMode(companyId)')
    expect(chat).toContain("scope.mode === 'brainstorm'")
    expect(chat).toContain('className="chat__mode-bar"')
    expect(chat).toContain("t('chat.mode.campaign')")
    expect(chat).toContain("t('chat.mode.brainstorm')")
    expect(chat).toContain("t('chat.saveAsIdea')")
    expect(chat).toContain('onSaveIdea={canManage ? openSaveIdeaDialog : undefined}')
    expect(chat).toContain('{savingIdeaError ? <Alert tone="error">{savingIdeaError}</Alert> : null}')
    expect(chat).toContain('api.ideasCreate(companyId')
    expect(chat).not.toContain('#/y-tuong')
    expect(chat).not.toContain('#/trao-doi')

    // Execute real `sendChatTurn` to verify Brainstorm sends `mode: 'brainstorm'`,
    // whereas submitting ClarificationCard `answers` never sends `mode: 'brainstorm'`.
    const body = chat
      .slice(chat.indexOf('  async function sendChatTurn'), chat.indexOf('\n  async function handleSend()'))
      .replace(
        'async function sendChatTurn(content: string, answers?: ClarificationAnswer[], attachmentIds: string[] = []): Promise<boolean>',
        'async function sendChatTurn(content, answers, attachmentIds = [])',
      )
    const mockApi = { sendMessage: vi.fn(async () => ({ briefComplete: false, missingFields: ['kpi'] })) }
    const notices: string[] = []
    const scope = { current: { companyId: 'co-1', conversationId: 'conv-1', mode: 'brainstorm' as const } }
    const lock = { current: false }
    const acquire = (ref: { current: boolean }) => {
      if (ref.current) return false
      ref.current = true
      return true
    }
    const createSender = new Function(
      'api',
      'loadConversationDetail',
      'chatScope',
      'sendLock',
      'acquireChatSend',
      'composerRef',
      'requestAnimationFrame',
      'setError',
      'ApiError',
      'setStatusNotice',
      'getBriefFieldLabel',
      `const selectedConversationId='conv-1';const setSending=()=>{},t=(k)=>k;${body};return sendChatTurn`,
    )
    const sendChatTurn = createSender(
      mockApi,
      vi.fn(async () => {}),
      scope,
      lock,
      acquire,
      { current: { focus: vi.fn() } },
      (fn: () => void) => fn(),
      vi.fn(),
      Error,
      (msg: string | null) => {
        if (msg) notices.push(msg)
      },
      (field: string) => field,
    ) as (content: string, answers?: unknown, attachmentIds?: string[]) => Promise<boolean>

    expect(await sendChatTurn('Suggest 3 product offers')).toBe(true)
    expect(mockApi.sendMessage).toHaveBeenNthCalledWith(1, 'conv-1', {
      content: 'Suggest 3 product offers',
      mode: 'brainstorm',
    })
    expect(notices[0]).toBe('chat.brainstormReplied')

    // Even when toggled to brainstorm, submitting ClarificationCard answers must run in campaign BriefGate mode.
    const answers = [{ field: 'kpi', optionIds: ['leads'], custom: '50 leads/mo' }]
    expect(await sendChatTurn('KPI: 50 leads/mo', answers)).toBe(true)
    expect(mockApi.sendMessage).toHaveBeenNthCalledWith(2, 'conv-1', {
      content: 'KPI: 50 leads/mo',
      answers,
    })
  })

  it('wires IdeasScreen, Shell route /y-tuong, and Dashboard quick action safely', () => {
    const shell = readFileSync(resolve(rootDir, 'apps/web/src/Shell.tsx'), 'utf8')
    expect(shell).toContain("id: 'y-tuong'")
    expect(shell).toContain("label: 'nav.ideas'")
    expect(shell).toContain('<IdeasScreen')

    const screen = readFileSync(resolve(rootDir, 'apps/web/src/screens/IdeasScreen.tsx'), 'utf8')
    expect(screen).not.toContain('dangerouslySetInnerHTML')
    expect(screen).not.toContain('window.confirm')
    expect(screen).not.toContain('#/trao-doi')
    expect(screen).not.toContain('#/y-tuong')
    expect(screen).toContain('<Dialog')
    expect(screen).toContain('<ConfirmDialog')
    expect(screen).toContain('{generateError ? <Alert tone="error">{generateError}</Alert> : null}')
    expect(screen).toContain('{formError ? <Alert tone="error">{formError}</Alert> : null}')
    expect(screen).toContain('{dispatchError ? <Alert tone="error">{dispatchError}</Alert> : null}')
    expect(screen).toContain('visibleCounts.byStatus.approved')
    expect(screen).not.toContain('visibleCounts.byStatus.approved + visibleCounts.byStatus.inProgress')
    expect(screen).toContain('api.ideasList(companyId')
    expect(screen).toContain('api.ideasGenerate(companyId')
    expect(screen).toContain('api.ideasCreate(companyId')
    expect(screen).toContain('api.ideasUpdate(companyId')
    expect(screen).toContain('api.ideasDelete(companyId')
    expect(screen).toContain('api.officeDispatch(companyId')
    expect(screen).toContain("saveChatPrefill(companyId, promptLines.join('\\n'), 'campaign')")
    expect(screen).toContain("saveChatPrefill(companyId, promptLines.join('\\n'), 'brainstorm')")
    expect(screen).toContain("onNavigate('trao-doi')")

    const dashboard = readFileSync(resolve(rootDir, 'apps/web/src/screens/DashboardScreen.tsx'), 'utf8')
    expect(dashboard).toContain("onNavigate('y-tuong')")
    expect(dashboard).toContain("t('nav.ideas')")
  })
})
