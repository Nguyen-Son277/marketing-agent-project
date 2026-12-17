import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  APP_NAVIGATE_EVENT,
  getCurrentLocation,
  getRouteSearchParams,
  getRouteSlug,
  navigateTo,
  normalizeAppPath,
} from '../src/lib/router.ts'

describe('History API clean URL router', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('normalizes clean paths and legacy #/ hash URLs without leaving #', () => {
    expect(normalizeAppPath('/trao-doi')).toBe('/trao-doi')
    expect(normalizeAppPath('#/trao-doi')).toBe('/trao-doi')
    expect(normalizeAppPath('#/van-phong?view=campus')).toBe('/van-phong?view=campus')
    expect(normalizeAppPath('///cong-viec?task=t-1')).toBe('/cong-viec?task=t-1')
    expect(normalizeAppPath('')).toBe('/')
    expect(getRouteSlug('#/van-phong?view=workflow')).toBe('van-phong')
    expect(getRouteSearchParams('/cai-dat?tab=models').get('tab')).toBe('models')
  })

  it('transparently upgrades legacy #/... browser hash URLs via history.replaceState', () => {
    const replaceState = vi.fn()
    vi.stubGlobal('window', {
      location: { pathname: '/', search: '', hash: '#/trao-doi?foo=1' },
      history: { replaceState, pushState: vi.fn() },
    })

    expect(getCurrentLocation()).toBe('/trao-doi?foo=1')
    expect(replaceState).toHaveBeenCalledWith(null, '', '/trao-doi?foo=1')
  })

  it('pushes clean URLs and respects cancelable skill-leave guards', () => {
    const pushState = vi.fn()
    const replaceState = vi.fn()
    const dispatched: string[] = []
    let blockLeave = false

    vi.stubGlobal('window', {
      location: { pathname: '/ky-nang', search: '', hash: '' },
      history: { pushState, replaceState },
      dispatchEvent: vi.fn((ev: Event) => {
        dispatched.push(ev.type)
        if (ev.type === 'skill-leave' && blockLeave) return false
        return true
      }),
    })

    blockLeave = true
    expect(navigateTo('/trao-doi')).toBe(false)
    expect(pushState).not.toHaveBeenCalled()

    blockLeave = false
    expect(navigateTo('/trao-doi')).toBe(true)
    expect(pushState).toHaveBeenCalledWith(null, '', '/trao-doi')
    expect(dispatched).toContain(APP_NAVIGATE_EVENT)
  })
})
