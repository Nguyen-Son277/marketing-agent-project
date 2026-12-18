/**
 * Unit & structural tests for the 4-step Leader workflow, deliverable-typed results,
 * XSS-safe report export, AI Office false-working fix, clickable task results,
 * and Notification Drawer polish.
 */
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import { inferDeliverableType, parseDeliverableSpec } from '@marketing-agent/shared'
import { vi_chat } from '../../../packages/i18n/src/catalogs/vi/chat.ts'
import { en_chat } from '../../../packages/i18n/src/catalogs/en/chat.ts'
import { vi_office } from '../../../packages/i18n/src/catalogs/vi/office.ts'
import { en_office } from '../../../packages/i18n/src/catalogs/en/office.ts'
import {
  buildCombinedDeliverablesMarkdown,
  buildPrintableReportHtml,
  slugifyFilename,
} from '../src/lib/export-report.ts'
import { deriveWorkflowStage } from '../src/components/chat/WorkflowStepper.tsx'

const read = (path: string): string => readFileSync(fileURLToPath(new URL(path, import.meta.url)), 'utf8')

describe('deliverable taxonomy and parser', () => {
  it('parses structured JSON DeliverableSpec and falls back cleanly on legacy plain text', () => {
    const structured = parseDeliverableSpec(
      JSON.stringify({
        type: 'performance_report',
        expectedOutput: 'Bảng KPI 28 ngày + xu hướng CTR',
        suggestedActions: ['export_report', 'print_pdf', 'save_kb'],
      }),
      'Báo cáo tháng 11',
      'analytics',
    )
    expect(structured.type).toBe('performance_report')
    expect(structured.expectedOutput).toBe('Bảng KPI 28 ngày + xu hướng CTR')
    expect(structured.suggestedActions).toEqual(['export_report', 'print_pdf', 'save_kb'])

    const legacyContent = parseDeliverableSpec(
      'Bài viết blog SEO kèm lịch đăng 7 ngày',
      'Đăng bài giới thiệu sản phẩm mới',
      'content-writer',
    )
    expect(legacyContent.type).toBe('content_post')
    expect(legacyContent.suggestedActions).toContain('wordpress_draft')
    expect(legacyContent.suggestedActions).toContain('content_schedule')

    expect(inferDeliverableType('Đo tốc độ trang & Core Web Vitals', 'seo-technical')).toBe('seo_audit')
    expect(inferDeliverableType('Chuỗi email nuôi dưỡng khách hàng mới', 'email-crm')).toBe('email_campaign')
    expect(inferDeliverableType('Phân tích đối thủ ngành F&B', 'market-research')).toBe('market_research')
    expect(inferDeliverableType('Chiến dịch ra mắt Q4', 'marketing-leader')).toBe('campaign_plan')
  })
})

describe('4-step Leader workflow stage derivation', () => {
  it('transitions cleanly across Brief -> Plan -> Running -> Results', () => {
    expect(
      deriveWorkflowStage({
        conversation: { phase: 'clarify', briefComplete: false },
        tasks: [],
        isExecuting: false,
        runningStep: null,
      }),
    ).toBe(1)

    expect(
      deriveWorkflowStage({
        conversation: { phase: 'plan', briefComplete: true },
        tasks: [{ status: 'assigned' }, { status: 'assigned' }],
        isExecuting: false,
        runningStep: null,
      }),
    ).toBe(2)

    expect(
      deriveWorkflowStage({
        conversation: { phase: 'execute', briefComplete: true },
        tasks: [{ status: 'in_progress' }, { status: 'assigned' }],
        isExecuting: true,
        runningStep: null,
      }),
    ).toBe(3)

    expect(
      deriveWorkflowStage({
        conversation: { phase: 'review', briefComplete: true },
        tasks: [{ status: 'done' }, { status: 'done' }],
        isExecuting: false,
        runningStep: null,
      }),
    ).toBe(4)
  })
})

describe('export-report utilities and XSS safety', () => {
  it('slugifies Vietnamese titles cleanly and builds combined Markdown', () => {
    expect(slugifyFilename('Báo cáo Hiệu suất Đợt 1 — Q4/2026!')).toBe('bao-cao-hieu-suat-dot-1-q4-2026')
    expect(slugifyFilename('   ')).toBe('bao-cao-marketing')

    const combined = buildCombinedDeliverablesMarkdown('Chiến dịch Trà Hữu Cơ', [
      {
        title: 'Viết bài blog ra mắt',
        status: 'done',
        assigneeName: 'An',
        assigneeRole: 'content-writer',
        deliverableSpec: JSON.stringify({
          type: 'content_post',
          expectedOutput: 'Bài blog',
          suggestedActions: ['wordpress_draft'],
        }),
        resultMd: '## Nội dung bài viết\nNội dung chuẩn SEO.',
      },
    ])
    expect(combined).toContain('# Chiến dịch Trà Hữu Cơ')
    expect(combined).toContain('## 1. Viết bài blog ra mắt')
    expect(combined).toContain('content_post')
    expect(combined).toContain('Nội dung chuẩn SEO.')
  })

  it('escapes HTML tags and rejects script injection in printable report HTML', () => {
    const html = buildPrintableReportHtml(
      'Báo cáo <script>alert("xss")</script>',
      'Nội dung <img src=x onerror=alert(1)> và [click](javascript:alert(2))',
    )
    expect(html).not.toContain('<script>')
    expect(html).not.toContain('<img src=x')
    expect(html).not.toContain('href="javascript:')
    expect(html).toContain('&lt;script&gt;alert(&quot;xss&quot;)&lt;/script&gt;')
  })
})

describe('VI/EN i18n parity and AI Office + Notification UI invariants', () => {
  it('keeps vi_chat/en_chat and vi_office/en_office keys 100% aligned', () => {
    expect(Object.keys(vi_chat).sort()).toEqual(Object.keys(en_chat).sort())
    expect(Object.keys(vi_office).sort()).toEqual(Object.keys(en_office).sort())
  })

  it('eliminates the false 24/7 working bug in OfficeWorkflowCanvas and wires TaskResultModal across AI Office', () => {
    const canvas = read('../src/components/office/OfficeWorkflowCanvas.tsx')
    const desk = read('../src/components/office/OfficeAgentDeskModal.tsx')
    const office = read('../src/screens/AiOfficeScreen.tsx')
    const chat = read('../src/screens/ChatScreen.tsx')

    // Smoking gun: OfficeWorkflowCanvas must NEVER treat static `agent.activeTools?.[0]` as a live running tool.
    expect(canvas).not.toContain('agent.activeTools?.[0]')
    expect(canvas).toContain('onInspectTask')
    expect(canvas).toContain('office.workflow.queuedTask')

    // Desk modal exposes clickable recentTasks and recentMessages.taskId.
    expect(desk).toContain('data.recentTasks')
    expect(desk).toContain('message.taskId')
    expect(desk).toContain('onInspectTask')

    // Both AiOfficeScreen and ChatScreen mount the shared TaskResultModal.
    expect(office).toContain('<TaskResultModal')
    expect(office).toContain('interaction.taskId')
    expect(chat).toContain('<TaskResultModal')
    expect(chat).toContain('<WorkflowStepper')
    expect(chat).toContain('<InlinePlanCard')
    expect(chat).toContain('<InlineExecutionCard')
    expect(chat).toContain('<InlineDeliverablesCard')
    expect(chat).toContain("runConversation(selectedConversationId, { async: true })")
  })

  it('keeps sticky notification tabs/toolbar and thin scrollbar polish in styles.css', () => {
    const css = read('../src/styles.css')
    expect(css).toContain('scrollbar-width: thin')
    expect(css).toMatch(/\.notification-tabs\s*\{[^}]*position:\s*sticky/)
    expect(css).toMatch(/\.notification-toolbar\s*\{[^}]*position:\s*sticky/)
  })

  it('keeps Final Report visible above-the-fold via modal + bottom chat placement and guards unstarted tasks', () => {
    const chat = read('../src/screens/ChatScreen.tsx')
    const stepper = read('../src/components/chat/WorkflowStepper.tsx')
    const cards = read('../src/components/chat/InlineWorkflowCards.tsx')
    const modal = read('../src/components/TaskResultModal.tsx')

    // Final report must NEVER push InlineDeliverablesCard below the final-report message.
    expect(chat).toContain("if (kind === 'execution-summary') latestExecSummaryMsgId = msg.id")
    expect(chat).toContain('firstFinalReportMsgId')
    expect(chat).toContain('setFinalReportModalOpen(true)')
    expect(chat).toContain('tin--final-report')
    expect(chat).toContain("payload['message']")

    // Stepper & cards expose View Final Report and warn/disable when no task has executed yet.
    expect(stepper).toContain('hasAnyExecutedTask')
    expect(stepper).toContain('onViewReport')
    expect(cards).toContain('chat.inlineResult.unstartedWarning')
    expect(cards).toContain('chat.inlineResult.viewBrief')
    expect(cards).toContain('finalReportMarkdown')

    // TaskResultModal shows brief + direct single-task Run CTA for unstarted assigned tasks.
    expect(modal).toContain('api.runTask(task.id)')
    expect(modal).toContain('chat.taskModal.notRunHint')
    expect(modal).toContain('chat.taskModal.briefHeading')
  })
})
