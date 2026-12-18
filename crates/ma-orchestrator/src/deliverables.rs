//! Canonical deliverable classification, structured `deliverable_spec` serialization,
//! and tailored execution templates for specialist tasks.
//!
//! Ensures every planned task has an explicit, user-understandable output type
//! (e.g. ready-to-publish post + schedule vs. data-backed performance report vs.
//! technical SEO audit) so specialist outputs match user expectations and unlock
//! context-appropriate next-step actions in the UI.

use serde::{Deserialize, Serialize};

use crate::brief::strip_diacritics_lower;

/// Canonical deliverable categories supported by Leader planning and specialist execution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeliverableType {
    /// Ready-to-publish blog/social/landing copy paired with a concrete publishing schedule.
    ContentPost,
    /// Data-backed KPI performance report from GSC, Analytics, Email, or campaign metrics.
    PerformanceReport,
    /// Technical or on-page SEO / website audit with prioritized findings and fixes.
    SeoAudit,
    /// Market, audience, or competitor intelligence backed by cited sources.
    MarketResearch,
    /// Segmented email sequence, send cadence, and ready-to-send email drafts.
    EmailCampaign,
    /// Strategic marketing roadmap, rollout timeline, or multi-channel campaign plan.
    CampaignPlan,
}

impl DeliverableType {
    /// Returns the canonical snake_case slug persisted in `tasks.deliverable_spec`.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ContentPost => "content_post",
            Self::PerformanceReport => "performance_report",
            Self::SeoAudit => "seo_audit",
            Self::MarketResearch => "market_research",
            Self::EmailCampaign => "email_campaign",
            Self::CampaignPlan => "campaign_plan",
        }
    }

    /// Returns a clear Vietnamese human label for reports and plan summaries.
    pub fn label_vi(self) -> &'static str {
        match self {
            Self::ContentPost => "Bài đăng & Lịch đăng",
            Self::PerformanceReport => "Báo cáo hiệu suất",
            Self::SeoAudit => "Audit SEO & Kỹ thuật",
            Self::MarketResearch => "Nghiên cứu thị trường",
            Self::EmailCampaign => "Chuỗi Email & Kịch bản",
            Self::CampaignPlan => "Kế hoạch triển khai",
        }
    }

    /// Parses an explicit canonical slug or Vietnamese/English alias.
    pub fn parse_explicit(raw: &str) -> Option<Self> {
        let norm = strip_diacritics_lower(raw)
            .replace(['-', '/', '&'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        match norm.as_str() {
            "content_post" | "content post" | "bai dang" | "bai dang lich dang" | "noi dung"
            | "noi dung dang bai" | "social post" | "blog post" | "article" | "post" => {
                Some(Self::ContentPost)
            }
            "performance_report" | "performance report" | "bao cao hieu suat" | "hieu suat"
            | "bao cao" | "analytics report" | "kpi report" | "report" => {
                Some(Self::PerformanceReport)
            }
            "seo_audit" | "seo audit" | "audit seo" | "audit seo ky thuat" | "audit ky thuat"
            | "technical audit" | "audit" => Some(Self::SeoAudit),
            "market_research"
            | "market research"
            | "nghien cuu thi truong"
            | "nghien cuu"
            | "phan tich doi thu"
            | "competitor analysis"
            | "research" => Some(Self::MarketResearch),
            "email_campaign"
            | "email campaign"
            | "chuoi email"
            | "chuoi email kich ban"
            | "email"
            | "crm email" => Some(Self::EmailCampaign),
            "campaign_plan"
            | "campaign plan"
            | "ke hoach trien khai"
            | "ke hoach"
            | "chien luoc"
            | "strategy"
            | "action plan" => Some(Self::CampaignPlan),
            _ => None,
        }
    }

    /// Suggested next-step UI action identifiers unlocked once this deliverable completes.
    pub fn suggested_actions(self) -> &'static [&'static str] {
        match self {
            Self::ContentPost => &[
                "wordpress_draft",
                "content_schedule",
                "social_publish",
                "export_report",
                "save_kb",
            ],
            Self::PerformanceReport => &["export_report", "print_pdf", "save_kb"],
            Self::SeoAudit => &["export_report", "print_pdf", "open_wordpress", "save_kb"],
            Self::MarketResearch => &["save_idea", "export_report", "save_kb"],
            Self::EmailCampaign => &["open_campaign_loop", "export_report", "save_kb"],
            Self::CampaignPlan => &["export_report", "print_pdf", "save_idea", "save_kb"],
        }
    }
}

/// Structured deliverable contract persisted as JSON in `tasks.deliverable_spec`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeliverableSpec {
    #[serde(rename = "type")]
    pub kind: DeliverableType,
    pub expected_output: String,
    #[serde(default)]
    pub suggested_actions: Vec<String>,
}

impl DeliverableSpec {
    /// Constructs a [`DeliverableSpec`] with canonical suggested UI actions.
    pub fn new(kind: DeliverableType, expected_output: impl Into<String>) -> Self {
        Self {
            kind,
            expected_output: expected_output.into().trim().to_string(),
            suggested_actions: kind
                .suggested_actions()
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
        }
    }

    /// Serializes this spec to compact JSON for `tasks.deliverable_spec`.
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| self.expected_output.clone())
    }

    /// Parses either structured JSON or legacy plain-text `tasks.deliverable_spec`.
    pub fn parse(raw: Option<&str>, fallback_title: &str, fallback_role: &str) -> Self {
        if let Some(text) = raw.map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(parsed) = serde_json::from_str::<DeliverableSpec>(text) {
                return parsed;
            }
            let kind = infer_deliverable_type(None, fallback_title, fallback_role, text);
            return Self::new(kind, text);
        }
        let kind = infer_deliverable_type(None, fallback_title, fallback_role, "");
        Self::new(kind, fallback_title)
    }
}

/// Infers the most fitting [`DeliverableType`] from an explicit type cell, task title,
/// assigned specialist role, and expected deliverable description.
pub fn infer_deliverable_type(
    explicit_raw: Option<&str>,
    title: &str,
    assignee_role: &str,
    deliverable_text: &str,
) -> DeliverableType {
    if let Some(raw) = explicit_raw {
        if let Some(parsed) = DeliverableType::parse_explicit(raw) {
            return parsed;
        }
    }

    let combined = strip_diacritics_lower(&format!("{title} {deliverable_text}"));

    // Performance / KPI / analytics reporting signals.
    if contains_any(
        &combined,
        &[
            "hieu suat",
            "bao cao",
            "performance",
            "kpi",
            "search console",
            "gsc",
            "traffic",
            "ctr",
            "chuyen doi",
            "conversion",
            "thong ke",
            "roi",
            "roas",
            "phan tich so lieu",
            "analytics",
        ],
    ) {
        return DeliverableType::PerformanceReport;
    }

    // Technical / SEO audit signals.
    if contains_any(
        &combined,
        &[
            "audit",
            "kiem tra seo",
            "toi uu ky thuat",
            "toc do trang",
            "lighthouse",
            "pagespeed",
            "technical seo",
            "index",
            "schema",
            "broken link",
            "core web vitals",
        ],
    ) {
        return DeliverableType::SeoAudit;
    }

    // Email sequence / CRM signals.
    if contains_any(
        &combined,
        &[
            "email",
            "newsletter",
            "drip",
            "crm",
            "cham soc khach",
            "cold mail",
            "campaignloop",
            "nurture",
        ],
    ) {
        return DeliverableType::EmailCampaign;
    }

    // Content creation & publishing schedule signals.
    if contains_any(
        &combined,
        &[
            "dang bai",
            "viet bai",
            "bai viet",
            "bai dang",
            "lich dang",
            "caption",
            "blog",
            "facebook",
            "tiktok",
            "linkedin",
            "instagram",
            "social",
            "landing page",
            "copywriting",
            "pr",
            "video script",
            "kich ban video",
            "post",
            "content",
            "noi dung",
        ],
    ) {
        return DeliverableType::ContentPost;
    }

    // Market / competitor / persona research signals.
    if contains_any(
        &combined,
        &[
            "nghien cuu",
            "doi thu",
            "thi truong",
            "chan dung",
            "persona",
            "insight",
            "khao sat",
            "xu huong",
            "competitor",
            "research",
        ],
    ) {
        return DeliverableType::MarketResearch;
    }

    // Fallback to specialist canonical role when text is terse.
    match assignee_role {
        "content-writer" | "social-media" | "design-video" => DeliverableType::ContentPost,
        "analytics" => DeliverableType::PerformanceReport,
        "seo-technical" | "web-technical" => DeliverableType::SeoAudit,
        "market-research" => DeliverableType::MarketResearch,
        "email-crm" => DeliverableType::EmailCampaign,
        _ => DeliverableType::CampaignPlan,
    }
}

fn contains_any(haystack: &str, needles: &[&str]) -> bool {
    needles.iter().any(|n| haystack.contains(n))
}

/// Returns the structured Markdown output contract injected into a specialist's task prompt.
pub fn deliverable_prompt_template(spec: &DeliverableSpec) -> String {
    let header = format!(
        "## Required Deliverable Format: {} (`{}`)\nExpected output: {}\n\n\
         ACCURACY RULE: Use real tools and workspace data first; never fabricate metrics, URLs, or quotes. \
         If an integration is not configured, state that clearly.",
        spec.kind.label_vi(),
        spec.kind.as_str(),
        spec.expected_output
    );

    let structure = match spec.kind {
        DeliverableType::ContentPost => {
            "Organize your final answer into these clear sections so the user can publish or schedule immediately:\n\
             1. **Tóm tắt mục tiêu & kênh đăng** (đối tượng mục tiêu, thông điệp chính, mục tiêu CTA).\n\
             2. **Nội dung đăng bài hoàn chỉnh** (đầy đủ Tiêu đề / Hook, Thân bài sẵn sàng đăng ngay — không viết dàn ý chung chung, CTA, Hashtags hoặc SEO Title/Meta Description nếu là bài web).\n\
             3. **Gợi ý hình ảnh / media đi kèm** (mô tả ảnh/carousel/video ngắn cần dùng).\n\
             4. **Lịch đăng bài đề xuất** — bắt buộc có bảng Markdown:\n\
                `| Ngày / Tuần | Khung giờ | Kênh | Tiêu đề / Nội dung | CTA | Ghi chú triển khai |`"
        }
        DeliverableType::PerformanceReport => {
            "Organize your final answer as an objective, data-backed Performance Report:\n\
             1. **Tóm tắt điều hành (Executive Summary)** (3–5 ý nổi bật nhất về hiệu suất hiện tại).\n\
             2. **Bảng chỉ số KPI thực tế** — bắt buộc có bảng Markdown từ dữ liệu thật (GSC, Email Inbox, WordPress, KB, Ads nếu có):\n\
                `| Chỉ số / Kênh | Giá trị hiện tại | So sánh / Xu hướng | Nguồn dữ liệu | Đánh giá |`\n\
             3. **Điểm sáng & Điểm yếu cần xử lý** (nêu nguyên nhân gốc có dẫn chứng).\n\
             4. **Đề xuất hành động ưu tiên** — bảng `| Ưu tiên | Hành động cụ thể | Tác động kỳ vọng | Người/Kênh phụ trách |`."
        }
        DeliverableType::SeoAudit => {
            "Organize your final answer as an actionable Technical / On-Page SEO Audit:\n\
             1. **Tổng quan sức khoẻ SEO** (nhận định ngắn + phạm vi đã kiểm tra bằng tool thật).\n\
             2. **Bảng phát hiện lỗi ưu tiên** — bắt buộc có bảng Markdown:\n\
                `| Mức độ (Nghiêm trọng/Cao/TB) | Vấn đề | URL / Khu vực | Bằng chứng thực tế | Hướng dẫn khắc phục |`\n\
             3. **Cơ hội tăng trưởng nhanh (Quick Wins)** (từ khoá/trang có thể tối ưu ngay trong 7 ngày).\n\
             4. **Lộ trình sửa lỗi theo tuần**."
        }
        DeliverableType::MarketResearch => {
            "Organize your final answer as an evidence-backed Market & Competitor Research Report:\n\
             1. **Tóm tắt phát hiện chính**.\n\
             2. **Phân tích khách hàng & Nhu cầu thực tế** (trích dẫn KB, email khách hàng, truy vấn tìm kiếm nếu có).\n\
             3. **Bảng so sánh đối thủ & khoảng trống thị trường** (`| Tiêu chí | Công ty mình | Đối thủ | Khoảng trống cơ hội |`).\n\
             4. **Đề xuất định vị / hướng đi cụ thể** kèm nguồn trích dẫn."
        }
        DeliverableType::EmailCampaign => {
            "Organize your final answer as a ready-to-launch Email Sequence & Schedule:\n\
             1. **Phân khúc mục tiêu & Mục tiêu chiến dịch**.\n\
             2. **Bảng lịch gửi chuỗi email** (`| Email # | Thời điểm gửi | Tiêu đề (Subject) | Mục đích | CTA chính |`).\n\
             3. **Nội dung hoàn chỉnh từng email** (Subject line, Preview text, Nội dung đầy đủ sẵn sàng gửi, CTA).\n\
             4. **Chỉ số theo dõi & quy tắc dừng gửi**."
        }
        DeliverableType::CampaignPlan => {
            "Organize your final answer as a concrete, executable Action Plan:\n\
             1. **Mục tiêu, KPI & Phạm vi**.\n\
             2. **Lộ trình triển khai chi tiết** (`| Giai đoạn / Tuần | Hạng mục | Kênh | Đầu ra cụ thể | KPI đo lường |`).\n\
             3. **Phân bổ nguồn lực & ngân sách**.\n\
             4. **Rủi ro, giả định & bước khởi động ngay tuần này**."
        }
    };

    format!("{header}\n\n{structure}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infers_distinct_deliverable_types_from_user_intent_and_aliases() {
        assert_eq!(
            infer_deliverable_type(
                Some("content_post"),
                "Viết bài ra mắt",
                "content-writer",
                ""
            ),
            DeliverableType::ContentPost
        );
        assert_eq!(
            infer_deliverable_type(Some("Báo cáo hiệu suất"), "Tổng hợp tháng", "analytics", ""),
            DeliverableType::PerformanceReport
        );
        assert_eq!(
            infer_deliverable_type(
                None,
                "Viết bài đăng Facebook và lên lịch đăng tuần tới",
                "social-media",
                "Bài đăng + lịch đăng"
            ),
            DeliverableType::ContentPost
        );
        assert_eq!(
            infer_deliverable_type(
                None,
                "Xem hiệu suất SEO tháng này từ Search Console",
                "seo-technical",
                "Bảng KPI traffic và CTR"
            ),
            DeliverableType::PerformanceReport
        );
        assert_eq!(
            infer_deliverable_type(
                None,
                "Audit tốc độ trang chủ và lỗi index",
                "seo-technical",
                "Danh sách lỗi kỹ thuật"
            ),
            DeliverableType::SeoAudit
        );
        assert_eq!(
            infer_deliverable_type(
                None,
                "Soạn chuỗi email chăm sóc khách đăng ký mới",
                "email-crm",
                "3 email nurture"
            ),
            DeliverableType::EmailCampaign
        );
    }

    #[test]
    fn roundtrips_json_spec_and_generates_tailored_templates() {
        let post = DeliverableSpec::new(
            DeliverableType::ContentPost,
            "3 bài Facebook + lịch đăng tuần 1",
        );
        let parsed = DeliverableSpec::parse(Some(&post.to_json()), "fallback", "content-writer");
        assert_eq!(parsed.kind, DeliverableType::ContentPost);
        assert!(parsed
            .suggested_actions
            .contains(&"wordpress_draft".to_string()));
        let post_tpl = deliverable_prompt_template(&parsed);
        assert!(post_tpl.contains("Lịch đăng bài đề xuất"));

        let perf = DeliverableSpec::new(
            DeliverableType::PerformanceReport,
            "Báo cáo KPI 28 ngày gần nhất",
        );
        let perf_tpl = deliverable_prompt_template(&perf);
        assert!(perf_tpl.contains("Bảng chỉ số KPI thực tế"));
        assert!(!perf_tpl.contains("Lịch đăng bài đề xuất"));
    }
}
