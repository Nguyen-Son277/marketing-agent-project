/**
 * Lightweight History API router for the SPA.
 *
 * Uses clean pathname URLs (`/trao-doi`, `/van-phong`, `/cong-viec`,
 * `/cai-dat?tab=models`) instead of `#/...` hash fragments while transparently
 * upgrading any legacy `#/...` bookmark or link via `history.replaceState`.
 */
import type { MouseEvent } from 'react'

/** Custom window event fired whenever `navigateTo` updates the History API URL. */
export const APP_NAVIGATE_EVENT = 'ma:navigate'

/**
 * Normalize either a clean path (`/cong-viec?view=workflow`) or a legacy hash
 * (`#/cong-viec?view=workflow`) into a clean root-relative path starting with `/`.
 */
export function normalizeAppPath(raw: string): string {
  const trimmed = raw.trim()
  if (!trimmed) return '/'
  const withoutHash = trimmed.startsWith('#') ? trimmed.slice(1) : trimmed
  const [rawPath = '', query = ''] = withoutHash.split('?')
  const cleanPath = `/${rawPath.replace(/^\/+/, '')}`
  return query ? `${cleanPath}?${query}` : cleanPath
}

/**
 * Return the current clean path + query string, transparently rewriting any
 * legacy `#/...` hash URL into a clean History API URL in place.
 */
export function getCurrentLocation(): string {
  if (typeof window === 'undefined') return '/'
  const { hash, pathname, search } = window.location
  if (hash && /^#\/[a-z0-9-]/i.test(hash)) {
    const upgraded = normalizeAppPath(hash)
    try {
      window.history.replaceState(null, '', upgraded)
    } catch {
      // Ignore History API restrictions in unusual browser contexts.
    }
    return upgraded
  }
  const cleanPathname = pathname && pathname.startsWith('/') ? pathname : `/${pathname || ''}`
  return `${cleanPathname}${search || ''}`
}

/** Extract the first path segment (route slug) from a clean or legacy hash URL. */
export function getRouteSlug(location?: string): string {
  const normalized = normalizeAppPath(location ?? getCurrentLocation())
  const [pathOnly = '/'] = normalized.split('?')
  return pathOnly.replace(/^\/+/, '').split('/')[0] ?? ''
}

/** Parse query parameters from a clean or legacy hash URL. */
export function getRouteSearchParams(location?: string): URLSearchParams {
  const normalized = normalizeAppPath(location ?? getCurrentLocation())
  const query = normalized.split('?')[1] ?? ''
  return new URLSearchParams(query)
}

/**
 * Navigate to a clean SPA route using the History API.
 *
 * Fires the cancelable `skill-leave` event when switching away from the current
 * route slug so editors with unsaved drafts can prompt before leaving.
 */
export function navigateTo(
  target: string,
  options?: { readonly replace?: boolean; readonly skipLeaveGuard?: boolean },
): boolean {
  if (typeof window === 'undefined') return false
  const nextPath = normalizeAppPath(target)
  const currentPath = `${window.location.pathname || '/'}${window.location.search || ''}`
  const currentSlug = getRouteSlug(currentPath)
  const nextSlug = getRouteSlug(nextPath)

  if (
    !options?.skipLeaveGuard &&
    currentSlug !== nextSlug &&
    !window.dispatchEvent(new Event('skill-leave', { cancelable: true }))
  ) {
    return false
  }

  if (nextPath !== currentPath || window.location.hash) {
    if (options?.replace) {
      window.history.replaceState(null, '', nextPath)
    } else {
      window.history.pushState(null, '', nextPath)
    }
    window.dispatchEvent(new Event(APP_NAVIGATE_EVENT))
  }
  return true
}

/** Subscribe to SPA navigation updates (Back/Forward, `navigateTo`, and legacy hash changes). */
export function subscribeNavigation(listener: () => void): () => void {
  if (typeof window === 'undefined') return () => {}
  const onNav = () => listener()
  window.addEventListener('popstate', onNav)
  window.addEventListener(APP_NAVIGATE_EVENT, onNav)
  window.addEventListener('hashchange', onNav)
  return () => {
    window.removeEventListener('popstate', onNav)
    window.removeEventListener(APP_NAVIGATE_EVENT, onNav)
    window.removeEventListener('hashchange', onNav)
  }
}

/**
 * Click handler factory for standard `<a href="/...">` elements so regular
 * left-clicks use instant SPA navigation while Ctrl/Cmd/middle clicks open tabs natively.
 */
export function handleAppLinkClick(
  target: string,
  afterNavigate?: () => void,
): (event: MouseEvent<HTMLAnchorElement>) => void {
  return (event: MouseEvent<HTMLAnchorElement>) => {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.metaKey ||
      event.ctrlKey ||
      event.shiftKey ||
      event.altKey
    ) {
      return
    }
    event.preventDefault()
    if (navigateTo(target)) {
      afterNavigate?.()
    }
  }
}
