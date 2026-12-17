//! Shared domain constants, category definitions, and string utilities.

/// Role identifier for the orchestrating Marketing Leader agent.
pub const LEADER_ROLE: &str = "marketing-leader";

/// Ordered list of all eleven agent roles (display order).
pub const AGENT_ROLES: &[&str] = &[
    "marketing-leader",
    "market-research",
    "content-writer",
    "seo-technical",
    "web-technical",
    "social-media",
    "paid-media",
    "email-crm",
    "design-video",
    "analytics",
    "community-care",
];

/// Supported LLM cost/quality routing tiers in escalation order.
pub const MODEL_TIERS: &[&str] = &["light", "standard", "deep"];

/// Supported LLM provider wire protocols.
pub const PROVIDER_KINDS: &[&str] = &["openai_compatible", "anthropic"];

/// Company membership roles in descending privilege order.
pub const COMPANY_ROLES: &[&str] = &["owner", "admin", "member", "viewer"];

/// Lifecycle statuses for specialist workflow tasks.
pub const TASK_STATUSES: &[&str] = &[
    "draft",
    "assigned",
    "in_progress",
    "blocked",
    "review",
    "done",
    "failed",
    "cancelled",
];

/// Knowledge base category descriptor used for ACL scoping and directory layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KbCategoryInfo {
    /// Stable directory prefix and `kb_acl.category` value.
    pub code: &'static str,
    /// Human-readable default label.
    pub label: &'static str,
    /// Short description of documents stored in this category.
    pub description: &'static str,
}

/// The six canonical knowledge base categories.
pub const KB_CATEGORIES: &[KbCategoryInfo] = &[
    KbCategoryInfo {
        code: "00-cong-ty",
        label: "Công ty & sản phẩm",
        description: "Tổng quan, sản phẩm/dịch vụ, khách hàng mục tiêu, đối thủ.",
    },
    KbCategoryInfo {
        code: "10-brand",
        label: "Thương hiệu & giọng nói",
        description: "Brand guidelines, tone of voice, quy định pháp lý.",
    },
    KbCategoryInfo {
        code: "20-thi-truong",
        label: "Thị trường & đối thủ",
        description: "Nghiên cứu thị trường, xu hướng ngành, hồ sơ đối thủ.",
    },
    KbCategoryInfo {
        code: "30-kenh",
        label: "Kênh & playbook",
        description: "SEO, social, ads — chiến lược và playbook theo kênh.",
    },
    KbCategoryInfo {
        code: "40-du-lieu",
        label: "Dữ liệu & hiệu suất",
        description: "Chỉ số GA4, kết quả chiến dịch, bài học.",
    },
    KbCategoryInfo {
        code: "90-ket-qua",
        label: "Kết quả & tài sản",
        description: "Báo cáo, nội dung đã duyệt, tài sản tái sử dụng.",
    },
];

/// Stable knowledge category codes.
pub const KB_CATEGORY_CODES: &[&str] = &[
    "00-cong-ty",
    "10-brand",
    "20-thi-truong",
    "30-kenh",
    "40-du-lieu",
    "90-ket-qua",
];

/// Checks whether a string matches one of the six canonical knowledge categories.
pub fn is_kb_category(value: &str) -> bool {
    KB_CATEGORY_CODES.contains(&value)
}

/// Thirteen specialized multi-project SEO skill identifiers.
pub const SEO_SKILL_NAMES: &[&str] = &[
    "seo-project-brief",
    "keyword-research",
    "seo-on-page",
    "technical-seo-audit",
    "seo-content-portfolio",
    "seo-editorial-tracker",
    "seo-off-page",
    "seo-local",
    "seo-international",
    "seo-geo",
    "seo-performance-report",
    "seo-data-sources",
    "seo-operations",
];

/// All built-in skill names seeded into `agent_skills`.
pub const SKILL_NAMES: &[&str] = &[
    "brief-intake",
    "task-decomposition",
    "quality-review",
    "report-writing",
    "market-research",
    "competitor-analysis",
    "persona-building",
    "copywriting",
    "seo-writing",
    "brand-voice",
    "seo-project-brief",
    "keyword-research",
    "seo-on-page",
    "technical-seo-audit",
    "seo-content-portfolio",
    "seo-editorial-tracker",
    "seo-off-page",
    "seo-local",
    "seo-international",
    "seo-geo",
    "seo-performance-report",
    "seo-data-sources",
    "seo-operations",
    "website-editing",
    "web-technical-maintenance",
    "content-calendar",
    "social-copywriting",
    "campaign-structure",
    "audience-targeting",
    "budget-optimization",
    "email-sequence",
    "crm-segmentation",
    "creative-brief",
    "storyboarding",
    "data-analysis",
    "kpi-reporting",
    "anomaly-detection",
    "community-response",
    "crisis-escalation",
];

/// Converts an arbitrary Unicode string (including Vietnamese diacritics) into a URL-safe ASCII slug.
pub fn slugify(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_dash = true;
    for ch in input.chars() {
        let mapped = match ch {
            'đ' | 'Đ' => Some('d'),
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => Some('a'),
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => Some('e'),
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => Some('i'),
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => Some('o'),
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => Some('u'),
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => {
                Some('y')
            }
            c if c.is_ascii_alphanumeric() => Some(c.to_ascii_lowercase()),
            _ => None,
        };
        if let Some(c) = mapped {
            out.push(c);
            last_dash = false;
        } else if !last_dash {
            out.push('-');
            last_dash = true;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "item".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Truncates a string to at most `max_chars` Unicode scalar values, appending `…` when clipped.
pub fn truncate_str(input: &str, max_chars: usize) -> String {
    if input.chars().count() <= max_chars {
        return input.to_string();
    }
    if max_chars == 0 {
        return String::new();
    }
    let mut out: String = input.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Rough token estimate matching the TypeScript heuristic (`ceil(chars / 4)`).
pub fn estimate_tokens(text: &str) -> usize {
    let chars = text.chars().count();
    chars.div_ceil(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_handles_vietnamese_diacritics() {
        assert_eq!(slugify("Công ty TNHH An Phát!"), "cong-ty-tnhh-an-phat");
        assert_eq!(slugify("Đội Agent Marketing"), "doi-agent-marketing");
    }

    #[test]
    fn truncate_respects_unicode_boundaries() {
        assert_eq!(truncate_str("Xin chào thế giới", 9), "Xin chào…");
        assert_eq!(truncate_str("short", 10), "short");
    }
}
