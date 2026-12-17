import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  API_ROUTES,
  INBOUND_EMAIL_INTENTS,
  INBOUND_EMAIL_PRIORITIES,
  INBOUND_EMAIL_SENTIMENTS,
  INBOUND_EMAIL_STATUSES,
  INTEGRATION_KINDS,
  imapConfigSchema,
  upsertIntegrationSchema,
} from '@marketing-agent/shared'
import { vi_emailInbox } from '../../../packages/i18n/src/catalogs/vi/email-inbox.ts'
import { en_emailInbox } from '../../../packages/i18n/src/catalogs/en/email-inbox.ts'

const rootDir = resolve(import.meta.dirname, '../../..')

describe('IMAP Customer Email Inbox contracts, i18n, and UI safety wiring', () => {
  it('registers email-imap kind, validates IMAP config strictly, and defines API routes', () => {
    expect(INTEGRATION_KINDS).toContain('email-imap')
    expect(INBOUND_EMAIL_STATUSES).toEqual(['new', 'reviewed', 'replied', 'archived'])
    expect(INBOUND_EMAIL_SENTIMENTS).toEqual(['positive', 'neutral', 'negative', 'urgent'])
    expect(INBOUND_EMAIL_INTENTS).toContain('pricing')
    expect(INBOUND_EMAIL_INTENTS).toContain('complaint')
    expect(INBOUND_EMAIL_PRIORITIES).toEqual(['high', 'medium', 'low'])

    const parsed = imapConfigSchema.parse({
      host: 'imap.gmail.com',
      port: '993',
      user: 'support@example.com',
      password: 'app-password-123',
      folder: 'INBOX',
      secure: true,
      pollIntervalMinutes: '5',
    })
    expect(parsed.port).toBe(993)
    expect(parsed.pollIntervalMinutes).toBe(5)

    const validUpsert = upsertIntegrationSchema.safeParse({
      kind: 'email-imap',
      name: 'Support IMAP',
      config: parsed,
    })
    expect(validUpsert.success).toBe(true)

    const badUpsert = upsertIntegrationSchema.safeParse({
      kind: 'email-imap',
      name: 'Bad IMAP',
      config: { host: 'imap.gmail.com', extraUnknownField: true },
    })
    expect(badUpsert.success).toBe(false)

    expect(API_ROUTES.emailInboxStatus('co 1')).toBe('/api/companies/co%201/email-inbox/status')
    expect(API_ROUTES.emailInboxSync('c1')).toBe('/api/companies/c1/email-inbox/sync')
    expect(API_ROUTES.emailInboxMessages('c1')).toBe('/api/companies/c1/email-inbox/messages')
    expect(API_ROUTES.emailInboxMessage('c1', 'm1')).toBe(
      '/api/companies/c1/email-inbox/messages/m1',
    )
    expect(API_ROUTES.emailInboxAnalyze('c1', 'm1')).toBe(
      '/api/companies/c1/email-inbox/messages/m1/analyze',
    )
    expect(API_ROUTES.emailInboxReply('c1', 'm1')).toBe(
      '/api/companies/c1/email-inbox/messages/m1/reply',
    )
  })

  it('maintains 100% VI/EN key parity in email-inbox i18n catalogs', () => {
    const viKeys = Object.keys(vi_emailInbox).sort()
    const enKeys = Object.keys(en_emailInbox).sort()
    expect(viKeys.length).toBeGreaterThan(60)
    expect(viKeys).toEqual(enKeys)
    expect(vi_emailInbox['nav.emailInbox']).toBeTruthy()
    expect(en_emailInbox['nav.emailInbox']).toBeTruthy()
  })

  it('wires EmailInboxScreen safely (plain text only, ConfirmDialog for send, clean URLs) and Settings IMAP form', () => {
    const shell = readFileSync(resolve(rootDir, 'apps/web/src/Shell.tsx'), 'utf8')
    expect(shell).toContain("id: 'hop-thu-email'")
    expect(shell).toContain('<EmailInboxScreen')

    const screen = readFileSync(resolve(rootDir, 'apps/web/src/screens/EmailInboxScreen.tsx'), 'utf8')
    expect(screen).not.toContain('dangerouslySetInnerHTML')
    expect(screen).toContain('<ConfirmDialog')
    expect(screen).toContain('.emailInboxStatus(companyId)')
    expect(screen).toContain('api.emailInboxSync(companyId)')
    expect(screen).toContain('api.emailInboxAnalyze(companyId')
    expect(screen).toContain('api.emailInboxReply(companyId')
    expect(screen).toContain('/cai-dat?tab=integrations')
    expect(screen).not.toContain('#/cai-dat')
    expect(screen).not.toContain('#/hop-thu-email')

    const settings = readFileSync(resolve(rootDir, 'apps/web/src/screens/SettingsScreen.tsx'), 'utf8')
    expect(settings).toContain("kind === 'email-imap'")
    expect(settings).toContain("setImapPassword('')")
    expect(settings).toContain("navigateTo('/hop-thu-email')")

    const dashboard = readFileSync(resolve(rootDir, 'apps/web/src/screens/DashboardScreen.tsx'), 'utf8')
    expect(dashboard).toContain("customer_email: 'dashboard.actionInbox.kind.customer_email'")
  })
})
