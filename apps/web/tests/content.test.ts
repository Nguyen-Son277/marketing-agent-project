import { describe, it, expect } from 'vitest'
import {
  dateKey,
  detect,
  entries,
  inferKind,
  preferredTab,
  related,
  sheetLink,
  statusGroup,
  webUrl,
} from '../src/screens/content/model.ts'
import {
  analyzeBacklinks,
  auditEntry,
  auditWorkbook,
  buildDlnLinkTsv,
  buildSafeTsvRow,
  DLN_LINK_HEADERS,
  filterBacklinkRows,
} from '../src/screens/content/seoSop.ts'
import type { ContentBook, SheetTab } from '@marketing-agent/shared'
const main: SheetTab = {
  name: 'Blog Master',
  gid: '0',
  headers: ['Tiêu đề', 'Post ID', 'Đối tượng đọc', 'Tags', 'Ngày dự kiến đăng', 'Trạng thái'],
  rows: [
    {
      number: 8,
      cells: ['Title', 'A', 'P01', 'One, Two', '2026-12-15', 'Chưa viết - brief chờ duyệt'],
    },
  ],
}
const book: ContentBook = {
  source: {
    id: 's',
    website: 'site',
    kind: 'post',
    tab: main.name,
    sheetId: 'abc',
    mapping: detect(main),
    updated: '',
    ymyl: false,
  },
  tabs: [main],
}
const item = entries(book)[0]!
describe('content tracker', () => {
  it('detects master columns and links the original row after gaps', () => {
    expect(item).toMatchObject({ title: 'Title', day: '2026-12-15', id: 'A', group: 'review' })
    expect(sheetLink('abc', main, item.row)).toMatch(/#gid=0&range=A8:F8$/)
    expect(sheetLink('abc', { ...main, headers: Array(28).fill('X') }, item.row)).toContain('AB8')
    expect(sheetLink('abc', { ...main, gid: null }, item.row)).toMatch(/edit$/)
  })
  it('uses the requested page tab and supports reordered headers', () => {
    const page = { ...main, name: 'Pages', gid: '42', headers: ['Page ID', 'Title'] }
    expect(preferredTab([main, page], 'https://example.test/edit#gid=42')).toBe(page)
    expect(inferKind(page)).toBe('page')
    const alternate = {
      ...main,
      headers: ['Post ID', 'Tiêu đề'],
      rows: [{ number: 4, cells: ['A', 'Title'] }],
    }
    const next = entries({ ...book, tabs: [alternate] })[0]!
    expect(next.title).toBe('Title')
    expect(next.row.number).toBe(4)
  })
  it('joins multiple reviews, audience IDs, tags and optional backlink IDs', () => {
    const rows = [
      { number: 2, cells: ['A'] },
      { number: 3, cells: ['B'] },
      { number: 4, cells: ['A'] },
    ]
    expect(
      related(item, { ...main, name: 'Review & Approvals', headers: ['Post ID'], rows }),
    ).toHaveLength(2)
    expect(
      related(item, { ...main, name: 'Backlink Checklist', headers: ['Post ID (nếu có)'], rows }),
    ).toHaveLength(2)
    expect(
      related(item, { ...main, name: 'Audience Personas ', rows: [{ number: 2, cells: ['P01'] }] }),
    ).toHaveLength(1)
    expect(
      related(item, { ...main, name: 'Tag', rows: [{ number: 2, cells: ['T1', 'Two'] }] }),
    ).toHaveLength(1)
    expect(
      related({ ...item, id: '' }, { ...main, name: 'Performance', headers: ['Post ID'], rows }),
    ).toEqual([])
  })
  it('handles calendar boundaries without timezone shifts', () => {
    expect(dateKey('29/02/2024')).toBe('2024-02-29')
    expect(dateKey('29/02/2025')).toBe('')
    expect(dateKey('2026-12-15 00:00:00')).toBe('2026-12-15')
  })
  it('does not make arbitrary cell contents clickable', () => {
    expect(webUrl('javascript:alert(1)')).toBeUndefined()
    expect(webUrl('https://example.org')).toBe('https://example.org/')
    expect(statusGroup('Unpublished', '', '')).not.toBe('published')
  })
  it('audits workbook health, 7-step YMYL SEO gates, backlink triage, and formula-safe TSV', () => {
    const seoTab: SheetTab = {
      name: 'SEO & Keywords',
      gid: '10',
      headers: [
        'Post ID',
        'Từ khóa chính',
        'SERP đã kiểm tra?',
        'Title tag',
        'Meta description',
        'Slug',
        'Internal links',
        'Nguồn/ghi chú số liệu',
        'Tiêu đề (từ Blog Master)',
        'Category',
        'Tags',
      ],
      rows: [
        {
          number: 2,
          cells: [
            'LIA-BLOG-004',
            'how to use LIA Module A',
            'Chưa',
            'How to Use LIA Module A: A Step-by-Step Guide and FAQ',
            'Learn how to describe your situation in LIA Module A, review the response, and ask follow-up questions. Includes a first-message example and FAQ.',
            '/blog/how-to-use-lia-module-a',
            'About Us; FAQ',
            'Chưa có số liệu volume',
            'How to Use LIA Module A: A Step-by-Step Guide and FAQ',
            'Inside LIA',
            'Module A, Getting Started',
          ],
        },
        {
          number: 3,
          cells: [
            'LIA-BLOG-005',
            'how to use LIA Module A',
            'Đã kiểm',
            'Too short',
            'Short',
            '/blog/guide-2026',
            '',
            'Vol: 200',
            'Second Post',
            'Inside LIA',
            'Module A',
          ],
        },
      ],
    }
    const masterTab: SheetTab = {
      name: 'Blog Master',
      gid: '0',
      headers: [
        'Post ID',
        'Tiêu đề',
        'Tags',
        'Category',
        'Đối tượng đọc',
        'Từ khóa chính',
        'Giai đoạn',
        'Người phụ trách',
        'Ngày dự kiến đăng',
        'Trạng thái',
        'URL bài đã đăng',
        'Ghi chú',
      ],
      rows: [
        {
          number: 2,
          cells: [
            'LIA-BLOG-004',
            'How to Use LIA Module A: A Step-by-Step Guide and FAQ',
            'Module A, Getting Started',
            'Inside LIA',
            'P01',
            'how to use LIA Module A',
            'Lên brief',
            'Son',
            '2026-12-15',
            'Chưa viết - brief chờ duyệt',
            '',
            'Byline chưa chốt',
          ],
        },
        {
          number: 3,
          cells: [
            'LIA-BLOG-005',
            'Second Post',
            'Module A',
            'Inside LIA',
            'P01',
            'how to use LIA Module A',
            'Sẵn sàng đăng',
            'Son',
            '2026-12-20',
            'Sẵn sàng đăng',
            '',
            '',
          ],
        },
      ],
    }
    const reviewTab: SheetTab = {
      name: 'Review & Approvals',
      gid: '20',
      headers: ['Post ID', 'Loại duyệt', 'Ngày gửi duyệt', 'Kết quả'],
      rows: [{ number: 2, cells: ['LIA-BLOG-004', 'Duyệt brief', '10/12/2026', 'Chờ duyệt'] }],
    }
    const perfTab: SheetTab = {
      name: 'Performance',
      gid: '30',
      headers: ['Post ID', 'Organic sessions'],
      rows: [],
    }
    const authorsTab: SheetTab = {
      name: 'Authors',
      gid: '40',
      headers: ['Contributor ID', 'Tên hiển thị'],
      rows: [],
    }
    const pubTab: SheetTab = {
      name: ' Publishing & Distribution',
      gid: '50',
      headers: ['Post ID', 'Website URL'],
      rows: [],
    }
    const blTab: SheetTab = {
      name: 'Backlink Checklist',
      gid: '60',
      headers: [
        'Mã việc',
        'Website',
        'Ưu tiên',
        'Loại cơ hội',
        'Hướng dẫn chính thức',
        'Post ID (nếu có)',
        'Trạng thái',
      ],
      rows: [
        {
          number: 2,
          cells: [
            'BL-03',
            'LinkedIn',
            'Cao',
            'Phân phối bài blog',
            'https://business.linkedin.com/advertise/linkedin-pages',
            'LIA-BLOG-004',
            'Chờ bài xuất bản',
          ],
        },
        {
          number: 3,
          cells: [
            'BL-14',
            'Active Search Results',
            'Chưa xếp hạng',
            'Design',
            'https://www.activesearchresults.com/addw',
            '',
            'Cần xác minh',
          ],
        },
      ],
    }
    const ymylBook: ContentBook = {
      source: {
        id: 'lia',
        website: 'LIA Blog',
        kind: 'post',
        tab: masterTab.name,
        sheetId: 'sheet-lia',
        mapping: detect(masterTab),
        updated: '',
        ymyl: true,
      },
      tabs: [masterTab, seoTab, reviewTab, pubTab, perfTab, authorsTab, blTab],
    }

    const health = auditWorkbook(ymylBook)
    const wbCodes = health.findings.map((f) => f.code)
    expect(wbCodes).toContain('missing_authors')
    expect(wbCodes).toContain('tab_whitespace')
    expect(wbCodes).toContain('date_format_mismatch')
    expect(wbCodes).toContain('missing_gsc_columns')
    expect(wbCodes).toContain('keyword_cannibalization')
    expect(wbCodes).toContain('backlink_truncated_urls')
    expect(health.findings.find((f) => f.code === 'missing_authors')?.severity).toBe('blocker')

    // Non-YMYL mode downgrades empty Authors from blocker to warning.
    const standardHealth = auditWorkbook({ ...ymylBook, source: { ...ymylBook.source, ymyl: false } })
    expect(standardHealth.findings.find((f) => f.code === 'missing_authors')?.severity).toBe('warning')

    const allEntries = entries(ymylBook)
    const audit004 = auditEntry(allEntries[0]!, allEntries)
    const codes004 = audit004.findings.map((f) => f.code)
    expect(codes004).toContain('serp_not_checked')
    expect(codes004).toContain('keyword_cannibalization')
    expect(codes004).toContain('ymyl_missing_author')
    expect(codes004).not.toContain('title_tag_length')
    expect(codes004).not.toContain('meta_description_length')

    const audit005 = auditEntry(allEntries[1]!, allEntries)
    const codes005 = audit005.findings.map((f) => f.code)
    expect(codes005).toContain('ymyl_missing_legal_approval')
    expect(codes005).toContain('slug_format')

    const blSummary = analyzeBacklinks(blTab)
    expect(blSummary.truncatedUrl).toBe(1)
    expect(blSummary.offVertical).toBe(1)
    expect(blSummary.highOrMediumPriority).toBe(1)
    expect(blSummary.linkedPost).toBe(1)
    expect(filterBacklinkRows(blSummary, 'truncated_url')).toHaveLength(1)

    // Formula-safe TSV skips ARRAYFORMULA columns in Blog Master and SEO & Keywords.
    const masterTsv = buildSafeTsvRow(masterTab, 'LIA-BLOG-006', '2026-12-16')
    const kwColIndex = masterTab.headers.indexOf('Từ khóa chính')
    expect(masterTsv.preview[kwColIndex]?.formula).toBe(true)
    expect(masterTsv.tsv.split('\t')[kwColIndex]).toBe('')

    const seoTsv = buildSafeTsvRow(seoTab, 'LIA-BLOG-006', '2026-12-16')
    expect(seoTsv.preview.filter((p) => p.formula).map((p) => p.header)).toEqual([
      'Tiêu đề (từ Blog Master)',
      'Category',
      'Tags',
    ])
  })
  it('supports optional OCPRA detection, CTA/Title intent checks, and 8-field DLN link TSV', () => {
    const masterTab: SheetTab = {
      name: 'Blog Master',
      gid: '0',
      headers: ['Post ID', 'Tiêu đề', 'Category', 'Tags', 'Đối tượng đọc', 'Giai đoạn', 'Trạng thái'],
      rows: [
        {
          number: 2,
          cells: [
            'B2B-01',
            'Understanding Industrial Water Filtration Basics',
            'Education',
            'Filtration',
            'P01',
            'Lên brief',
            'Chưa viết',
          ],
        },
      ],
    }
    const seoTab: SheetTab = {
      name: 'SEO & Keywords',
      gid: '10',
      headers: [
        'Post ID',
        'Từ khóa chính',
        'OCPRA',
        'SERP đã kiểm tra?',
        'Title tag',
        'Meta description',
        'Slug',
        'Internal links',
        'Nguồn/ghi chú số liệu',
      ],
      rows: [
        {
          number: 2,
          cells: [
            'B2B-01',
            'industrial water filtration basics',
            'O - Orient',
            'Đã kiểm',
            'Request Commercial Fleet Trailer Pricing Today Online',
            'Learn how commercial fleet buyers evaluate maintenance schedules, filter capacity, and operating reliability before choosing a filtration setup.',
            '/blog/industrial-water-filtration-basics',
            'Compare filtration models',
            'Vol: 120',
          ],
        },
      ],
    }
    const briefTab: SheetTab = {
      name: 'Content Briefs',
      gid: '20',
      headers: [
        'Post ID',
        'Mục tiêu bài',
        'Câu hỏi người đọc cần được giải đáp',
        'Phạm vi nội dung',
        'Điểm cần tránh',
        'CTA',
      ],
      rows: [
        {
          number: 2,
          cells: [
            'B2B-01',
            'Explain basics',
            'How does filtration work?',
            'Overview',
            'No unverified specs',
            'Buy now / Request a quote',
          ],
        },
      ],
    }
    const b2bBook: ContentBook = {
      source: {
        id: 'b2b',
        website: 'Northstar',
        kind: 'post',
        tab: masterTab.name,
        sheetId: 'sheet-b2b',
        mapping: detect(masterTab),
        updated: '',
        ymyl: false,
      },
      tabs: [masterTab, seoTab, briefTab],
    }

    const b2bEntries = entries(b2bBook)
    const audit = auditEntry(b2bEntries[0]!, b2bEntries)
    expect(audit.ocpra).toBe('O')
    expect(audit.ocpraSource).toBe('explicit')
    const codes = audit.findings.map((f) => f.code)
    expect(codes).toContain('cta_ocpra_mismatch')
    expect(codes).toContain('title_intent_mismatch')

    const dlnTsv = buildDlnLinkTsv('/blog/industrial-water-filtration-basics', 'O')
    const lines = dlnTsv.split('\n')
    expect(lines[0]?.split('\t')).toEqual([...DLN_LINK_HEADERS])
    expect(lines[1]?.split('\t')[0]).toBe('/blog/industrial-water-filtration-basics')
    expect(lines[1]?.split('\t')[1]).toBe('O')
  })
})
