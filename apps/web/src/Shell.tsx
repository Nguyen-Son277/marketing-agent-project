/**
 * Main application navigation shell.
 *
 * Uses History API clean URLs (`/cong-viec`, `/trao-doi`, `/van-phong`, etc.)
 * via `lib/router.ts`, with automatic backward-compatible upgrades for legacy
 * `#/...` bookmarks.
 */
import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { MessageKey } from '@marketing-agent/i18n'
import { useSession } from './lib/session.tsx'
import { useI18n } from './lib/i18n.tsx'
import { getCurrentLocation, getRouteSlug, navigateTo, normalizeAppPath } from './lib/router.ts'
import { Badge } from './components/ui.tsx'
import { LocaleSwitcher } from './components/LocaleSwitcher.tsx'
import { ThemeSwitcher } from './components/ThemeSwitcher.tsx'
import { NotificationBell } from './components/NotificationBell.tsx'
import { Logo } from './components/Logo.tsx'
import { DashboardScreen } from './screens/DashboardScreen.tsx'
import { ChatScreen } from './screens/ChatScreen.tsx'
import { TasksScreen } from './screens/TasksScreen.tsx'
import { AgentTeamScreen } from './screens/AgentTeamScreen.tsx'
import { Skills } from './screens/Skills.tsx'
import { KnowledgeBaseScreen } from './screens/KnowledgeBaseScreen.tsx'
import { KnowledgeProfileScreen } from './screens/KnowledgeProfileScreen.tsx'
import { SettingsScreen } from './screens/SettingsScreen.tsx'
import { MyCompaniesScreen } from './screens/MyCompaniesScreen.tsx'
import { CostsScreen } from './screens/CostsScreen.tsx'
import { SocialBrowserScreen } from './screens/SocialBrowserScreen.tsx'
import { Wordpress } from './screens/Wordpress.tsx'
import { ContentScreen } from './screens/content/ContentScreen.tsx'
import { SearchConsoleScreen } from './screens/SearchConsoleScreen.tsx'
import { EmailInboxScreen } from './screens/EmailInboxScreen.tsx'
import { CampaignLoop } from './screens/CampaignLoop.tsx'
import { AiOfficeScreen } from './screens/AiOfficeScreen.tsx'
import { IdeasScreen } from './screens/IdeasScreen.tsx'

/**
 * Route registry for the sidebar navigation.
 *
 * `label` and `group` hold i18n message keys rather than display strings so
 * switching locale updates menu labels immediately without rebuilding routes.
 * Route `id` slugs stay unchanged to preserve existing URLs and bookmarks.
 */
export const ROUTES = [
  { id: 'bang-dieu-khien', label: 'nav.dashboard', group: 'nav.group.operate', icon: '📊' },
  { id: 'trao-doi', label: 'nav.chat', group: 'nav.group.operate', icon: '💬' },
  { id: 'y-tuong', label: 'nav.ideas', group: 'nav.group.operate', icon: '💡' },
  { id: 'cong-viec', label: 'nav.tasks', group: 'nav.group.operate', icon: '🗂️' },
  { id: 'van-phong', label: 'nav.office', group: 'nav.group.operate', icon: '🏢' },
  { id: 'noi-dung', label: 'content.nav', group: 'nav.group.channels', icon: '📝' },
  { id: 'search-console', label: 'nav.searchConsole', group: 'nav.group.channels', icon: '📈' },
  { id: 'wordpress', label: 'nav.wordpress', group: 'nav.group.channels', icon: '🌍' },
  { id: 'campaign-loop', label: 'campaign.nav', group: 'nav.group.channels', icon: '🚀' },
  { id: 'hop-thu-email', label: 'nav.emailInbox', group: 'nav.group.channels', icon: '📥' },
  { id: 'trinh-duyet-xa-hoi', label: 'nav.socialBrowser', group: 'nav.group.channels', icon: '🌐' },
  { id: 'ho-so-kien-thuc', label: 'nav.knowledgeProfile', group: 'nav.group.brain', icon: '🧠' },
  { id: 'kho-kien-thuc', label: 'nav.knowledge', group: 'nav.group.brain', icon: '📚' },
  { id: 'doi-agent', label: 'nav.team', group: 'nav.group.brain', icon: '🎯' },
  { id: 'ky-nang', label: 'nav.skills', group: 'nav.group.brain', icon: '🧩' },
  { id: 'chi-phi', label: 'nav.costs', group: 'nav.group.admin', icon: '💰' },
  { id: 'cong-ty', label: 'nav.companies', group: 'nav.group.admin', icon: '🏛️' },
  { id: 'cai-dat', label: 'nav.settings', group: 'nav.group.admin', icon: '⚙️' },
] as const satisfies readonly { id: string; label: MessageKey; group: MessageKey; icon: string }[]

/** Valid application route identifier. */
export type RouteId = (typeof ROUTES)[number]['id']

/** Browser-scoped preference key for sidebar collapse state. */
const NAV_COLLAPSED_KEY = 'ma.navCollapsed'

function readNavCollapsed(): boolean {
  try {
    return window.localStorage.getItem(NAV_COLLAPSED_KEY) === 'true'
  } catch {
    return false
  }
}

function storeNavCollapsed(value: boolean): void {
  try {
    window.localStorage.setItem(NAV_COLLAPSED_KEY, String(value))
  } catch {
    // Sidebar still works in-memory if localStorage is blocked.
  }
}

export { NAV_COLLAPSED_KEY }

/** Resolve legacy `/so-do` or `#/so-do` routes into their unified clean destinations. */
export function resolveLegacyHashRedirect(location: string): string | null {
  const normalized = normalizeAppPath(location)
  const [rawPath = '/', queryString = ''] = normalized.split('?')
  if (rawPath !== '/so-do') return null
  const params = new URLSearchParams(queryString)
  if (params.get('tab') === 'workflow') {
    const conversation = params.get('conversation')
    return conversation
      ? `/cong-viec?view=workflow&conversation=${encodeURIComponent(conversation)}`
      : '/cong-viec?view=workflow'
  }
  return '/doi-agent?tab=diagram'
}

function readRoute(): RouteId {
  const current = getCurrentLocation()
  const redirect = resolveLegacyHashRedirect(current)
  if (redirect) {
    window.history.replaceState(null, '', redirect)
    return redirect.startsWith('/cong-viec') ? 'cong-viec' : 'doi-agent'
  }
  const raw = getRouteSlug(current)
  const found = ROUTES.find((route) => route.id === raw)
  return found ? found.id : 'bang-dieu-khien'
}

/** Subscribe to History API route changes and return `[currentRoute, navigate]`. */
export function useRoute(): [RouteId, (route: RouteId) => void] {
  const [route, setRoute] = useState<RouteId>(readRoute)
  const lastLocationRef = useRef<string>(getCurrentLocation())

  useEffect(() => {
    const syncAfterNav = () => {
      const nextLocation = getCurrentLocation()
      const nextSlug = getRouteSlug(nextLocation)
      const prevSlug = getRouteSlug(lastLocationRef.current)
      if (
        prevSlug !== nextSlug &&
        !window.dispatchEvent(new Event('skill-leave', { cancelable: true }))
      ) {
        window.history.pushState(null, '', lastLocationRef.current)
        return
      }
      const nextRoute = readRoute()
      lastLocationRef.current = getCurrentLocation()
      setRoute(nextRoute)
    }

    const onAppNavigate = () => {
      const nextRoute = readRoute()
      lastLocationRef.current = getCurrentLocation()
      setRoute(nextRoute)
    }

    window.addEventListener('popstate', syncAfterNav)
    window.addEventListener('hashchange', syncAfterNav)
    window.addEventListener('ma:navigate', onAppNavigate)
    return () => {
      window.removeEventListener('popstate', syncAfterNav)
      window.removeEventListener('hashchange', syncAfterNav)
      window.removeEventListener('ma:navigate', onAppNavigate)
    }
  }, [])

  const navigate = useCallback((next: RouteId) => {
    navigateTo(`/${next}`)
  }, [])

  return [route, navigate]
}

/** Top-level authenticated workspace shell with header, sidebar, and active screen. */
export function Shell(): ReactNode {
  const { user, companies, company, companyId, selectCompany, signOut } = useSession()
  const { t } = useI18n()
  const [route, navigate] = useRoute()
  const [navCollapsed, setNavCollapsed] = useState<boolean>(readNavCollapsed)
  const [userMenuOpen, setUserMenuOpen] = useState(false)

  const toggleNavCollapsed = useCallback(() => {
    setNavCollapsed((previous) => {
      const next = !previous
      storeNavCollapsed(next)
      return next
    })
  }, [])

  // Annotate the group key as `MessageKey` so `t(groupKey)` preserves strict key checking.
  const routeGroups = useMemo(() => {
    type Route = (typeof ROUTES)[number]
    const map = new Map<MessageKey, Route[]>()
    for (const item of ROUTES) {
      const bucket = map.get(item.group) ?? []
      bucket.push(item)
      map.set(item.group, bucket)
    }
    return [...map.entries()]
  }, [])

  const activeScreen = useMemo<ReactNode>(() => {
    if (!companyId) return null
    switch (route) {
      case 'bang-dieu-khien':
        return <DashboardScreen companyId={companyId} onNavigate={navigate} />
      case 'van-phong':
        return <AiOfficeScreen key={companyId} companyId={companyId} onNavigate={navigate} />
      case 'trao-doi':
        return <ChatScreen companyId={companyId} onNavigate={navigate} />
      case 'y-tuong':
        return <IdeasScreen key={companyId} companyId={companyId} onNavigate={navigate} />
      case 'noi-dung':
        return <ContentScreen key={companyId} companyId={companyId} />
      case 'search-console':
        return <SearchConsoleScreen key={companyId} companyId={companyId} onNavigate={navigate} />
      case 'wordpress':
        return <Wordpress key={companyId} companyId={companyId} />
      case 'campaign-loop':
        return <CampaignLoop companyId={companyId} />
      case 'hop-thu-email':
        return <EmailInboxScreen key={companyId} companyId={companyId} onNavigate={navigate} />
      case 'cong-viec':
        return <TasksScreen companyId={companyId} onNavigate={navigate} />
      case 'trinh-duyet-xa-hoi':
        return <SocialBrowserScreen key={`${user?.id}:${companyId}`} companyId={companyId} />
      case 'ky-nang':
        return <Skills key={companyId} companyId={companyId} />
      case 'doi-agent':
        return <AgentTeamScreen companyId={companyId} onNavigate={navigate} />
      case 'ho-so-kien-thuc':
        return <KnowledgeProfileScreen key={companyId} companyId={companyId} onNavigate={navigate} />
      case 'kho-kien-thuc':
        return <KnowledgeBaseScreen companyId={companyId} />
      case 'cong-ty':
        return <MyCompaniesScreen />
      case 'cai-dat':
        return <SettingsScreen key={`${user?.id}:${companyId}`} companyId={companyId} />
      case 'chi-phi':
        return <CostsScreen companyId={companyId} onNavigate={navigate} />
    }
  }, [route, companyId, user?.id, navigate])

  return (
    <div className={navCollapsed ? 'app app--nav-thu-gon' : 'app'}>
      <header className="app__header">
        <span className="app__brand"><Logo />{t('nav.brand')}</span>

        {companies.length > 0 ? (
          <select
            className="o-chon app__company-picker"
            aria-label={t('nav.switchCompany')}
            value={companyId ?? ''}
            onChange={(event) => { if (window.dispatchEvent(new Event('skill-leave', { cancelable: true }))) selectCompany(event.target.value) }}
          >
            {companies.map((item) => (
              <option key={item.id} value={item.id}>
                {item.name}
              </option>
            ))}
          </select>
        ) : null}

        {company ? <Badge tone="muted">{company.role}</Badge> : null}

        <button
          type="button"
          className="btn btn--phu btn--nho"
          aria-label={t('nav.companies')}
          title={t('nav.companies')}
          onClick={() => navigate('cong-ty')}
        >
          <span aria-hidden="true">🏛️</span>
        </button>

        <span className="app__spacer" />

        {companyId && user ? <NotificationBell key={`${user.id}:${companyId}`} companyId={companyId} userId={user.id} /> : null}
        <LocaleSwitcher compact />
        <ThemeSwitcher compact />
      </header>

      <nav className="app__nav" id="main-navigation" aria-label={t('nav.label')}>
        {/* Route list lives in its own scroll container so the collapse toggle stays anchored at the bottom. */}
        <div className="app__nav-links">
          {routeGroups.map(([groupKey, items]) => (
            <div key={groupKey} className="app__nav-group-wrap">
              <div className="app__nav-group">{t(groupKey)}</div>
              {items.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  className={route === item.id ? 'app__nav-item app__nav-item--active' : 'app__nav-item'}
                  aria-label={t(item.label)}
                  title={navCollapsed ? t(item.label) : undefined}
                  onClick={() => navigate(item.id)}
                >
                  <span className="app__nav-icon" aria-hidden>{item.icon}</span>
                  <span className="app__nav-label">{t(item.label)}</span>
                </button>
              ))}
            </div>
          ))}
        </div>
        <button
          type="button"
          className="app__nav-toggle"
          aria-expanded={!navCollapsed}
          aria-controls="main-navigation"
          aria-label={t(navCollapsed ? 'nav.expand' : 'nav.collapse')}
          title={t(navCollapsed ? 'nav.expand' : 'nav.collapse')}
          onClick={toggleNavCollapsed}
        >
          <svg className="app__nav-toggle-icon" width="22" height="22" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
            <rect x="3" y="4" width="18" height="16" rx="2" />
            <path d="M9 4v16" />
            <path d={navCollapsed ? 'm13 9 3 3-3 3' : 'm16 9-3 3 3 3'} />
          </svg>
        </button>
        <div className="app__sidebar-user" data-menu-open={userMenuOpen}>
          <button
            type="button"
            className="app__sidebar-user-trigger"
            aria-label={user?.name ?? t('nav.userMenu')}
            aria-expanded={userMenuOpen}
            aria-haspopup="true"
            onClick={() => setUserMenuOpen((open) => !open)}
          >
            <span className="app__sidebar-user-avatar" aria-hidden="true">{user?.name?.trim().charAt(0).toLocaleUpperCase() || 'U'}</span>
            <span className="app__sidebar-user-name" title={user?.name}>{user?.name}</span>
          </button>
          <button
            type="button"
            className="app__sidebar-signout"
            aria-label={t('nav.signOut')}
            title={t('nav.signOut')}
            onClick={() => void signOut()}
          >
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden="true" focusable="false">
              <path d="M10 17l5-5-5-5" />
              <path d="M15 12H3" />
              <path d="M12 3h6a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-6" />
            </svg>
          </button>
        </div>
      </nav>

      {/* The chat screen locks outer page scroll so the composer remains anchored in view. */}
      <main className={route === 'trao-doi' ? 'app__main app__main--cao-day' : 'app__main'}>{activeScreen}</main>
    </div>
  )
}
