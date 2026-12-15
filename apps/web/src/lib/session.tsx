/**
 * Authenticated session and active company state.
 *
 * Uses a lightweight React context as the single source of truth for the signed-in
 * user and selected company rather than an external state library.
 */
import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import type { CompanySummary, MeResponse, PublicUser } from '@marketing-agent/shared'
import { api, ApiError, setUnauthorizedHandler } from './api.ts'

/**
 * Per-user storage prefix for the last selected company ID so multiple users
 * sharing a browser never overwrite each other's workspace selection.
 */
const COMPANY_STORAGE_PREFIX = 'ma.companyId'
/** Legacy unscoped key migrated once on first read. */
const LEGACY_COMPANY_STORAGE_KEY = 'ma.companyId'

const companyStorageKey = (userId: string): string => `${COMPANY_STORAGE_PREFIX}:${userId}`

const readStoredCompanyId = (userId: string): string | null => {
  try {
    const scoped = localStorage.getItem(companyStorageKey(userId))
    if (scoped) return scoped
    // One-time migration from the legacy shared storage key.
    const legacy = localStorage.getItem(LEGACY_COMPANY_STORAGE_KEY)
    if (legacy) {
      localStorage.setItem(companyStorageKey(userId), legacy)
      localStorage.removeItem(LEGACY_COMPANY_STORAGE_KEY)
      return legacy
    }
    return null
  } catch {
    // Continue running even when `localStorage` is disabled.
    return null
  }
}

const writeStoredCompanyId = (userId: string, companyId: string): void => {
  try {
    localStorage.setItem(companyStorageKey(userId), companyId)
  } catch {
    // Selection still persists in memory for the current session.
  }
}

const clearStoredCompanyId = (userId: string): void => {
  try {
    localStorage.removeItem(companyStorageKey(userId))
  } catch {
    // Server always re-validates company membership on next sign-in.
  }
}

/** Session context state and actions exposed via {@link useSession}. */
export interface SessionState {
  readonly user: PublicUser | null
  readonly companies: readonly CompanySummary[]
  readonly companyId: string | null
  readonly company: CompanySummary | null
  readonly loading: boolean
  readonly ready: boolean
  readonly systemProblem: string | null
  selectCompany(companyId: string): void
  refresh(): Promise<void>
  signIn(user: PublicUser, companies: readonly CompanySummary[]): void
  signOut(): Promise<void>
  /** Create a new company workspace and immediately switch to it. */
  createCompany(name: string): Promise<CompanySummary>
  /** Rename a company's display name while preserving its immutable slug. */
  renameCompany(companyId: string, name: string): Promise<CompanySummary>
}

const SessionContext = createContext<SessionState | undefined>(undefined)

/** Provides session, company list, and workspace switching to the app tree. */
export function SessionProvider({ children }: { children: ReactNode }): ReactNode {
  const [user, setUser] = useState<PublicUser | null>(null)
  const [companies, setCompanies] = useState<readonly CompanySummary[]>([])
  const [companyId, setCompanyId] = useState<string | null>(null)
  const [loading, setLoading] = useState(true)
  const [ready, setReady] = useState(false)
  const [systemProblem, setSystemProblem] = useState<string | null>(null)
  /**
   * Mutable ref tracking the current user so `selectCompany` and `signOut` can
   * access user-scoped storage keys without adding `user` to callback deps.
   */
  const userRef = useRef<PublicUser | null>(null)

  useEffect(() => {
    userRef.current = user
  }, [user])

  /** Pick the stored company if still accessible; otherwise default to the first company. */
  const resolveCompanyId = useCallback((userId: string, list: readonly CompanySummary[]): string | null => {
    if (list.length === 0) return null
    const stored = readStoredCompanyId(userId)
    if (stored && list.some((company) => company.id === stored)) return stored
    return list[0]?.id ?? null
  }, [])

  const applySession = useCallback(
    (response: MeResponse) => {
      setUser(response.user)
      const allowedCompanies =
        response.user.approvalStatus === 'approved' &&
        !response.user.isAdmin &&
        response.user.accountType === 'user' &&
        !response.user.mustChangePassword
          ? response.companies
          : []
      setCompanies(allowedCompanies)
      setCompanyId((current) => {
        if (
          response.user.approvalStatus !== 'approved' ||
          response.user.isAdmin ||
          response.user.accountType === 'employee' ||
          response.user.mustChangePassword
        ) {
          return null
        }
        if (current && response.companies.some((company) => company.id === current)) return current
        return resolveCompanyId(response.user.id, response.companies)
      })
    },
    [resolveCompanyId],
  )

  const refresh = useCallback(async () => {
    try {
      const status = await api.systemStatus()
      setSystemProblem(status.ready ? null : (status.catalog.problem ?? 'System is not ready'))
    } catch {
      setSystemProblem(null)
    }
    try {
      const me = await api.me()
      applySession(me)
    } catch (error) {
      if (error instanceof ApiError && error.isUnauthorized) {
        setUser(null)
        setCompanies([])
        setCompanyId(null)
      } else {
        // Keep current session intact on transient network failures.
      }
    } finally {
      setLoading(false)
      setReady(true)
    }
  }, [applySession])

  useEffect(() => {
    // Redirect any 401 response back to the login gate cleanly.
    setUnauthorizedHandler(() => {
      setUser(null)
      setCompanies([])
      setCompanyId(null)
    })
    return () => setUnauthorizedHandler(undefined)
  }, [])

  useEffect(() => {
    void refresh()
  }, [refresh])

  const selectCompany = useCallback((next: string) => {
    setCompanyId(next)
    const currentUser = userRef.current
    if (currentUser) writeStoredCompanyId(currentUser.id, next)
  }, [])

  const signIn = useCallback(
    (nextUser: PublicUser, nextCompanies: readonly CompanySummary[]) => {
      setUser(nextUser)
      const allowedCompanies =
        nextUser.approvalStatus === 'approved' &&
        !nextUser.isAdmin &&
        nextUser.accountType === 'user' &&
        !nextUser.mustChangePassword
          ? nextCompanies
          : []
      setCompanies(allowedCompanies)
      const resolved = resolveCompanyId(nextUser.id, allowedCompanies)
      setCompanyId(resolved)
      if (resolved) writeStoredCompanyId(nextUser.id, resolved)
    },
    [resolveCompanyId],
  )

  const signOut = useCallback(async () => {
    const currentUser = userRef.current
    try {
      await api.logout()
    } finally {
      // Clear only the signing-out user's stored company choice.
      if (currentUser) clearStoredCompanyId(currentUser.id)
      setUser(null)
      setCompanies([])
      setCompanyId(null)
    }
  }, [])

  const createCompany = useCallback(
    async (name: string) => {
      const created = await api.createCompany({ name })
      const list = await api.listCompanies()
      setCompanies(list.companies)
      const next = list.companies.find((company) => company.id === created.company.id) ?? created.company
      selectCompany(next.id)
      return next
    },
    [selectCompany],
  )

  const renameCompany = useCallback(async (targetId: string, name: string) => {
    const updated = await api.renameCompany(targetId, name)
    const list = await api.listCompanies()
    setCompanies(list.companies)
    return list.companies.find((company) => company.id === targetId) ?? updated.company
  }, [])

  const value = useMemo<SessionState>(
    () => ({
      user,
      companies,
      companyId,
      company: companies.find((company) => company.id === companyId) ?? null,
      loading,
      ready,
      systemProblem,
      selectCompany,
      refresh,
      signIn,
      signOut,
      createCompany,
      renameCompany,
    }),
    [user, companies, companyId, loading, ready, systemProblem, selectCompany, refresh, signIn, signOut, createCompany, renameCompany],
  )

  return <SessionContext.Provider value={value}>{children}</SessionContext.Provider>
}

/** Read current session state; must be used inside `<SessionProvider>`. */
export function useSession(): SessionState {
  const context = useContext(SessionContext)
  if (!context) throw new Error('useSession must be used inside <SessionProvider>')
  return context
}

/**
 * Return current session state when inside `<SessionProvider>`, or `undefined`
 * when rendered standalone (for example in isolated unit tests).
 */
export function useOptionalSession(): SessionState | undefined {
  return useContext(SessionContext)
}

/** Return the active company or throw if none is selected. */
export function useRequiredCompany(): CompanySummary {
  const { company } = useSession()
  if (!company) throw new Error('No company selected')
  return company
}
