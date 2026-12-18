/**
 * Contract & structural tests for approval-gated SEO Content Plan Google Sheet
 * edit proposals (`SheetProposalsPanel`, `ContentScreen`, `ChatScreen`, and VI/EN i18n).
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { vi_content } from '../../../packages/i18n/src/catalogs/vi/content.ts'
import { en_content } from '../../../packages/i18n/src/catalogs/en/content.ts'
import { API_ROUTES } from '@marketing-agent/shared'

const read = (path: string): string => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('SEO Content Plan Google Sheet edit proposals UI & contracts', () => {
  it('keeps vi_content and en_content keys 100% aligned including proposal keys', () => {
    expect(Object.keys(vi_content).sort()).toEqual(Object.keys(en_content).sort())
    expect(vi_content['content.proposals.approve']).toBeTruthy()
    expect(en_content['content.proposals.approve']).toBeTruthy()
    expect(vi_content['content.writeRequiresOauth']).toBeTruthy()
    expect(en_content['content.writeRequiresOauth']).toBeTruthy()
  })

  it('exposes tenant-scoped API_ROUTES for listing, approving, rejecting, and rolling back proposals', () => {
    expect(API_ROUTES.contentProposals('co-1')).toBe('/api/companies/co-1/content-proposals')
    expect(API_ROUTES.contentProposalApprove('co-1', 'p-1')).toBe(
      '/api/companies/co-1/content-proposals/p-1/approve',
    )
    expect(API_ROUTES.contentProposalReject('co-1', 'p-1')).toBe(
      '/api/companies/co-1/content-proposals/p-1/reject',
    )
    expect(API_ROUTES.contentProposalRollback('co-1', 'p-1')).toBe(
      '/api/companies/co-1/content-proposals/p-1/rollback',
    )
  })

  it('wires SheetProposalsPanel into both ContentScreen and ChatScreen with auto-refresh and conflict handling', () => {
    const panel = read('../src/screens/content/SheetProposalsPanel.tsx')
    const content = read('../src/screens/content/ContentScreen.tsx')
    const chat = read('../src/screens/ChatScreen.tsx')
    const css = read('../src/styles.css')

    expect(panel).toContain('api.approveContentProposal')
    expect(panel).toContain('api.rejectContentProposal')
    expect(panel).toContain('api.rollbackContentProposal')
    expect(panel).toContain('onWorkbookUpdated(res.workbook)')
    expect(panel).toContain('parseConflicts')

    expect(content).toContain('<SheetProposalsPanel')
    expect(content).toMatch(/api\s*\.\s*contentProposals\(companyId\)/)
    expect(content).toContain("getRouteSearchParams().get('proposal')")

    expect(chat).toContain('<SheetProposalsPanel')
    expect(chat).toContain('api.contentProposals(companyId, { conversationId })')
    expect(chat).toContain('sheet_proposal.updated')

    expect(css).toContain('.sp-panel')
    expect(css).toContain('.sp-diff-before')
    expect(css).toContain('.sp-diff-after')
  })
})
