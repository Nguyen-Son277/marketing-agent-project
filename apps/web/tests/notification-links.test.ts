import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import { safeNotificationLink } from '../src/lib/notifications.ts'

const source = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8')
const chat = source('../src/screens/ChatScreen.tsx')
const backend = source('../../../crates/ma-db/src/repos/notifications.rs')

describe('agent notification deep links', () => {
  it('accepts task and conversation deep links emitted by finished agent runs', () => {
    expect(safeNotificationLink('/cong-viec?task=0f3a9c1d2b')).toBe('/cong-viec?task=0f3a9c1d2b')
    expect(safeNotificationLink('/trao-doi?conversation=ab12-cd34')).toBe('/trao-doi?conversation=ab12-cd34')
    expect(safeNotificationLink('/trao-doi?conversation=x y')).toBeUndefined()
  })

  it('no longer routes agent success/failure notifications to the costs screen', () => {
    const observe = backend.slice(
      backend.indexOf('pub fn observe_run_finished'),
      backend.indexOf('pub fn observe_task_attention'),
    )
    expect(observe).toContain('let detail_link = run_detail_link(run)')
    const success = observe.slice(observe.indexOf('"succeeded"'), observe.indexOf('"budget_exceeded"'))
    const failure = observe.slice(observe.indexOf('"failed"'))
    expect(success).toContain('detail_link.as_deref()')
    expect(success).not.toContain('/chi-phi')
    expect(failure).toContain('detail_link.as_deref()')
    expect(failure).not.toContain('/chi-phi')
    // Budget stops still belong on the costs screen.
    const budget = observe.slice(observe.indexOf('"budget_exceeded"'), observe.indexOf('"failed"'))
    expect(budget).toContain('Some("/chi-phi")')
  })

  it('opens the requested conversation from a company-scoped list and follows in-place navigation', () => {
    expect(chat).toContain("getRouteSearchParams().get('conversation')")
    expect(chat).toContain("getRouteSlug() !== 'trao-doi'")
    expect(chat).toContain('result.conversations.some((item) => item.id === requested)')
    expect(chat).toContain('subscribeNavigation(() => {')
    expect(chat).toContain("navigateTo('/trao-doi', { replace: true, skipLeaveGuard: true })")
    expect(chat).not.toContain('#/trao-doi')
  })
})
