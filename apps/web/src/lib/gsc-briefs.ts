/**
 * Pure brief & handoff builders converting Google Search Console metrics and
 * opportunities into structured, evidence-backed prompts for the Marketing Leader,
 * AI Office specialist dispatch, and WordPress draft creation.
 */
import type {
  GscAnalyticsPayload,
  GscOpportunity,
  GscPageRow,
  GscPropertyView,
  GscQueryRow,
} from '@marketing-agent/shared'
import type { WordpressHandoffPayload } from './handoff.ts'

function fmtPct(ratio: number): string {
  return `${(ratio * 100).toFixed(1)}%`
}

function fmtDeltaPct(value: number | null): string {
  if (value === null || !Number.isFinite(value)) return '—'
  return `${value >= 0 ? '+' : ''}${value.toFixed(1)}%`
}

/** Build a structured Marketing Leader / Agent brief from a detected GSC opportunity. */
export function buildGscOpportunityBrief(
  property: GscPropertyView,
  snapshot: GscAnalyticsPayload,
  opp: GscOpportunity,
  locale: 'vi' | 'en' = 'vi',
): string {
  const isNew = opp.recommendedAction === 'create_new_content'
  const period = `${snapshot.startDate} → ${snapshot.endDate} (${snapshot.rangeDays}d)`

  if (locale === 'en') {
    const header = isNew
      ? `[GSC Opportunity — Write New Content] Project: ${property.label} (${property.siteUrl})`
      : `[GSC Opportunity — Refresh / Optimize Content] Project: ${property.label} (${property.siteUrl})`
    const lines = [
      header,
      `- Opportunity type: ${opp.kind} (${opp.priority} priority) · Recommended action: ${opp.recommendedAction}`,
      `- Measured window: ${period}`,
      ...(opp.query ? [`- Target keyword: "${opp.query}"`] : []),
      ...(opp.page ? [`- Current URL: ${opp.page}`] : []),
      ...(opp.competingPages.length > 1
        ? [`- Competing URLs (cannibalization): ${opp.competingPages.join(', ')}`]
        : []),
      `- GSC evidence: ${Math.round(opp.clicks)} clicks · ${Math.round(opp.impressions)} impressions · CTR ${fmtPct(opp.ctr)} · Avg Position #${opp.position.toFixed(1)} (est. +${Math.round(opp.estimatedUpsideClicks)} clicks upside)`,
      `- Diagnosis: ${opp.reason}`,
      '',
      isNew
        ? 'Goal: Create a search-intent-matched SEO content brief & complete article draft targeting this keyword gap, aligned with our brand voice (10-brand) and internal linking plan. Keep as draft for review.'
        : 'Goal: Audit the current page against search intent, propose updated title/meta description, heading improvements, missing sections, internal links, and produce a refreshed draft ready for review (do not publish directly).',
    ]
    return lines.join('\n')
  }

  const header = isNew
    ? `[Cơ hội GSC — Viết nội dung mới] Dự án: ${property.label} (${property.siteUrl})`
    : `[Cơ hội GSC — Cập nhật & Tối ưu nội dung] Dự án: ${property.label} (${property.siteUrl})`
  const lines = [
    header,
    `- Nhóm cơ hội: ${opp.kind} (ưu tiên ${opp.priority}) · Hành động đề xuất: ${opp.recommendedAction}`,
    `- Kỳ đo GSC: ${period}`,
    ...(opp.query ? [`- Từ khoá trọng tâm: "${opp.query}"`] : []),
    ...(opp.page ? [`- URL hiện tại: ${opp.page}`] : []),
    ...(opp.competingPages.length > 1
      ? [`- Các URL đang cạnh tranh (ăn thịt từ khoá): ${opp.competingPages.join(', ')}`]
      : []),
    `- Số liệu GSC xác thực: ${Math.round(opp.clicks)} clicks · ${Math.round(opp.impressions)} impressions · CTR ${fmtPct(opp.ctr)} · Vị trí TB #${opp.position.toFixed(1)} (tiềm năng +${Math.round(opp.estimatedUpsideClicks)} clicks)`,
    `- Chẩn đoán: ${opp.reason}`,
    '',
    isNew
      ? 'Yêu cầu: Đọc Kho tri thức (10-brand, 00-cong-ty), lập dàn ý chuẩn SEO theo đúng search intent cho từ khoá trên và viết bản nháp bài viết mới kèm đề xuất internal link. Chưa tự xuất bản lên website.'
      : 'Yêu cầu: Soát lại trang hiện tại theo search intent của cụm từ khoá trên, đề xuất tối ưu Title/Meta Description, bổ sung phần nội dung thiếu, sửa cấu trúc heading và internal link, trả bản nháp cập nhật để tôi duyệt (chưa tự sửa live).',
  ]
  return lines.join('\n')
}

/** Build a structured brief from a specific GSC keyword row. */
export function buildGscKeywordBrief(
  property: GscPropertyView,
  snapshot: GscAnalyticsPayload,
  row: GscQueryRow,
  locale: 'vi' | 'en' = 'vi',
): string {
  const isNew = !row.topPage || row.position > 12
  if (locale === 'en') {
    return [
      `[GSC Keyword ${isNew ? 'New Content' : 'Optimization'}] Project: ${property.label} (${property.siteUrl})`,
      `- Keyword: "${row.query}"`,
      `- Period (${snapshot.rangeDays}d): ${snapshot.startDate} → ${snapshot.endDate}`,
      `- Metrics: ${Math.round(row.clicks)} clicks (${fmtDeltaPct(row.clicksDeltaPct)} vs prev) · ${Math.round(row.impressions)} impressions · CTR ${fmtPct(row.ctr)} · Avg Position #${row.position.toFixed(1)}`,
      ...(row.topPage ? [`- Top ranking URL: ${row.topPage} (${row.pageCount} URL(s) ranking)`] : []),
      '',
      isNew
        ? 'Goal: Research SERP intent and write a dedicated SEO article draft targeting this keyword.'
        : 'Goal: Optimize the ranking page to improve CTR and push this keyword into Top 3.',
    ].join('\n')
  }
  return [
    `[GSC Từ khoá — ${isNew ? 'Viết bài mới' : 'Tối ưu lên Top'}] Dự án: ${property.label} (${property.siteUrl})`,
    `- Từ khoá mục tiêu: "${row.query}"`,
    `- Kỳ đo (${snapshot.rangeDays} ngày): ${snapshot.startDate} → ${snapshot.endDate}`,
    `- Hiệu quả GSC: ${Math.round(row.clicks)} clicks (${fmtDeltaPct(row.clicksDeltaPct)} so với kỳ trước) · ${Math.round(row.impressions)} impressions · CTR ${fmtPct(row.ctr)} · Vị trí TB #${row.position.toFixed(1)}`,
    ...(row.topPage ? [`- URL đang xếp hạng chính: ${row.topPage} (${row.pageCount} URL xuất hiện)`] : []),
    '',
    isNew
      ? 'Yêu cầu: Phân tích ý định tìm kiếm cho từ khoá này và viết bản nháp bài viết chuyên sâu mới phù hợp brand voice.'
      : 'Yêu cầu: Đề xuất cập nhật nội dung, Title/Meta và liên kết nội bộ cho URL trên để kéo từ khoá này lên Top 3.',
  ].join('\n')
}

/** Build a structured content-refresh brief from a specific GSC page/post row. */
export function buildGscPageRefreshBrief(
  property: GscPropertyView,
  snapshot: GscAnalyticsPayload,
  row: GscPageRow,
  locale: 'vi' | 'en' = 'vi',
): string {
  const topQueriesText = row.topQueries
    .slice(0, 5)
    .map((q) => `"${q.query}" (#${q.position.toFixed(1)}, ${Math.round(q.clicks)}/${Math.round(q.impressions)})`)
    .join('; ')
  if (locale === 'en') {
    return [
      `[GSC Page Refresh] Project: ${property.label} (${property.siteUrl})`,
      `- Page URL: ${row.page}`,
      `- Period (${snapshot.rangeDays}d): ${snapshot.startDate} → ${snapshot.endDate}`,
      `- Metrics: ${Math.round(row.clicks)} clicks (${fmtDeltaPct(row.clicksDeltaPct)} vs prev ${Math.round(row.prevClicks)}) · ${Math.round(row.impressions)} impressions · CTR ${fmtPct(row.ctr)} · Avg Position #${row.position.toFixed(1)}`,
      ...(topQueriesText ? [`- Top queries driving this page: ${topQueriesText}`] : []),
      ...(row.inContentPlan
        ? [`- SEO Plan match: ${row.contentPlanTitle ?? row.path} (${row.contentPlanStatus ?? 'tracked'})`]
        : ['- SEO Plan match: Not yet tracked in Editorial SEO Plan']),
      '',
      'Goal: Diagnose why this page underperforms or declines, propose an actionable update checklist (Title, Meta, H2/H3, missing facts, internal links) and draft the updated content for review.',
    ].join('\n')
  }
  return [
    `[GSC Làm mới Trang / Bài viết] Dự án: ${property.label} (${property.siteUrl})`,
    `- URL cần cập nhật: ${row.page}`,
    `- Kỳ đo (${snapshot.rangeDays} ngày): ${snapshot.startDate} → ${snapshot.endDate}`,
    `- Hiệu quả GSC: ${Math.round(row.clicks)} clicks (${fmtDeltaPct(row.clicksDeltaPct)} so với kỳ trước ${Math.round(row.prevClicks)}) · ${Math.round(row.impressions)} impressions · CTR ${fmtPct(row.ctr)} · Vị trí TB #${row.position.toFixed(1)}`,
    ...(topQueriesText ? [`- Từ khoá chính đang kéo traffic về trang: ${topQueriesText}`] : []),
    ...(row.inContentPlan
      ? [`- Kế hoạch SEO: Đã có (${row.contentPlanTitle ?? row.path} · ${row.contentPlanStatus ?? 'đang theo dõi'})`]
      : ['- Kế hoạch SEO: Chưa có trong bảng Kế hoạch SEO']),
    '',
    'Yêu cầu: Chẩn đoán điểm yếu nội dung/snippet của trang trên, đề xuất bản cập nhật chi tiết (Title, Meta, H2/H3, bổ sung bằng chứng/FAQ, internal link) và soạn bản nháp mới để duyệt.',
  ].join('\n')
}

/** Build a WordPress draft handoff payload from a GSC opportunity or keyword. */
export function buildGscWordpressDraftPayload(
  property: GscPropertyView,
  opts: { title: string; query?: string | null; url?: string | null; reason?: string },
): WordpressHandoffPayload {
  const cleanTitle = opts.title.trim() || opts.query?.trim() || property.label
  const notes = [
    `<!-- GSC Handoff from ${property.label} (${property.siteUrl}) -->`,
    opts.query ? `<p><strong>Target keyword:</strong> ${opts.query}</p>` : '',
    opts.url ? `<p><strong>Reference URL:</strong> ${opts.url}</p>` : '',
    opts.reason ? `<p><strong>GSC Diagnosis:</strong> ${opts.reason}</p>` : '',
  ]
    .filter(Boolean)
    .join('\n')
  return {
    resource: 'posts',
    title: cleanTitle,
    content: notes,
    ...(opts.url ? { canonical: opts.url } : {}),
    sourceLabel: `GSC · ${property.label}`,
  }
}
