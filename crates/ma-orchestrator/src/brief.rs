//! Six-field marketing brief extraction, deterministic clarification cards, and title derivation.
//!
//! Implements the BriefGate pipeline:
//! 1. Apply structured clarification option-card answers deterministically (highest priority).
//! 2. Extract labeled fields from natural Vietnamese/English prose without calling an LLM.
//! 3. Fall back to a strict JSON LLM extraction turn only for still-empty fields.
//! 4. Generate Tier-1 deterministic clarification cards (`vi` or `en`) and optionally merge
//!    Tier-2 contextual wording rewrites without altering field IDs or option IDs.

use std::collections::{BTreeMap, HashMap, HashSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{truncate_str, Locale};

/// Canonical field names of a marketing campaign brief.
pub const BRIEF_FIELDS: [&str; 6] = [
    "objective",
    "kpi",
    "scope",
    "deadline",
    "budget",
    "constraints",
];

/// Maximum number of clarification questions surfaced in a single turn.
pub const MAX_CLARIFICATION_QUESTIONS: usize = 3;

/// Marker identifying Tier-2 clarification rewrite prompts in logs and tests.
pub const CLARIFY_REWRITE_MARKER: &str = "clarify.rewrite";

/// Strict JSON prompt instruction used when asking the leader model to extract missing brief fields.
pub const BRIEF_EXTRACTION_INSTRUCTION: &str = r#"Read the conversation below and extract the 6 fields of the marketing brief.

MANDATORY RULES:
1. ONLY use facts actually stated in the conversation. NEVER invent or infer missing values.
2. Leave any field not mentioned in the conversation as an empty string "".
3. Preserve the user's original meaning verbatim without embellishing it.
4. Return ONLY a single JSON object, with no extra text and no markdown fence.

Format:
{"objective":"","kpi":"","scope":"","deadline":"","budget":"","constraints":""}

Field definitions:
- objective: desired business outcome
- kpi: measurable indicator with timeframe
- scope: what is in scope and what is NOT in scope
- deadline: target completion date
- budget: monetary spend and/or staff hours
- constraints: brand, legal, mandatory channel, or prohibition constraints"#;

/// Six-field marketing campaign brief persisted as JSON on a conversation.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Brief {
    #[serde(default)]
    pub objective: String,
    #[serde(default)]
    pub kpi: String,
    #[serde(default)]
    pub scope: String,
    #[serde(default)]
    pub deadline: String,
    #[serde(default)]
    pub budget: String,
    #[serde(default)]
    pub constraints: String,
}

impl Brief {
    /// Reads a brief field by canonical name.
    pub fn get(&self, field: &str) -> &str {
        match field {
            "objective" => &self.objective,
            "kpi" => &self.kpi,
            "scope" => &self.scope,
            "deadline" => &self.deadline,
            "budget" => &self.budget,
            "constraints" => &self.constraints,
            _ => "",
        }
    }

    /// Sets a brief field by canonical name.
    pub fn set(&mut self, field: &str, value: String) {
        match field {
            "objective" => self.objective = value,
            "kpi" => self.kpi = value,
            "scope" => self.scope = value,
            "deadline" => self.deadline = value,
            "budget" => self.budget = value,
            "constraints" => self.constraints = value,
            _ => {}
        }
    }
}

/// Result of checking whether all 6 fields of a brief contain substantive content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefCheck {
    pub complete: bool,
    pub missing: Vec<String>,
}

/// Single selectable option inside a structured clarification question card.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClarificationOption {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusive: Option<bool>,
}

/// Structured clarification question rendered as an interactive card in `apps/web`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClarificationQuestion {
    pub field: String,
    pub question: String,
    pub helper: String,
    pub input_mode: String,
    pub options: Vec<ClarificationOption>,
    pub allow_custom: bool,
}

/// Full clarification payload attached to a leader assistant message.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClarificationRequest {
    pub intro: String,
    pub questions: Vec<ClarificationQuestion>,
}

/// User selection submitted back from a clarification card.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClarificationAnswer {
    pub field: String,
    #[serde(default)]
    pub option_ids: Vec<String>,
    #[serde(default)]
    pub custom: Option<String>,
}

/// Strips Vietnamese diacritics and lowercases ASCII characters for resilient label matching.
pub fn strip_diacritics_lower(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let mapped = match ch {
            'à' | 'á' | 'ả' | 'ã' | 'ạ' | 'ă' | 'ằ' | 'ắ' | 'ẳ' | 'ẵ' | 'ặ' | 'â' | 'ầ' | 'ấ'
            | 'ẩ' | 'ẫ' | 'ậ' | 'À' | 'Á' | 'Ả' | 'Ã' | 'Ạ' | 'Ă' | 'Ằ' | 'Ắ' | 'Ẳ' | 'Ẵ' | 'Ặ'
            | 'Â' | 'Ầ' | 'Ấ' | 'Ẩ' | 'Ẫ' | 'Ậ' => 'a',
            'è' | 'é' | 'ẻ' | 'ẽ' | 'ẹ' | 'ê' | 'ề' | 'ế' | 'ể' | 'ễ' | 'ệ' | 'È' | 'É' | 'Ẻ'
            | 'Ẽ' | 'Ẹ' | 'Ê' | 'Ề' | 'Ế' | 'Ể' | 'Ễ' | 'Ệ' => 'e',
            'ì' | 'í' | 'ỉ' | 'ĩ' | 'ị' | 'Ì' | 'Í' | 'Ỉ' | 'Ĩ' | 'Ị' => 'i',
            'ò' | 'ó' | 'ỏ' | 'õ' | 'ọ' | 'ô' | 'ồ' | 'ố' | 'ổ' | 'ỗ' | 'ộ' | 'ơ' | 'ờ' | 'ớ'
            | 'ở' | 'ỡ' | 'ợ' | 'Ò' | 'Ó' | 'Ỏ' | 'Õ' | 'Ọ' | 'Ô' | 'Ồ' | 'Ố' | 'Ổ' | 'Ỗ' | 'Ộ'
            | 'Ơ' | 'Ờ' | 'Ớ' | 'Ở' | 'Ỡ' | 'Ợ' => 'o',
            'ù' | 'ú' | 'ủ' | 'ũ' | 'ụ' | 'ư' | 'ừ' | 'ứ' | 'ử' | 'ữ' | 'ự' | 'Ù' | 'Ú' | 'Ủ'
            | 'Ũ' | 'Ụ' | 'Ư' | 'Ừ' | 'Ứ' | 'Ử' | 'Ữ' | 'Ự' => 'u',
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' | 'Ỳ' | 'Ý' | 'Ỷ' | 'Ỹ' | 'Ỵ' => 'y',
            'đ' | 'Đ' => 'd',
            other => other.to_ascii_lowercase(),
        };
        out.push(mapped);
    }
    out
}

/// Checks whether all 6 brief fields have substantive content (at least 3 trimmed chars).
pub fn check_brief(brief: Option<&Brief>) -> BriefCheck {
    let Some(b) = brief else {
        return BriefCheck {
            complete: false,
            missing: BRIEF_FIELDS.iter().map(|s| (*s).to_string()).collect(),
        };
    };
    let missing: Vec<String> = BRIEF_FIELDS
        .iter()
        .filter(|f| b.get(f).trim().chars().count() < 3)
        .map(|s| (*s).to_string())
        .collect();
    BriefCheck {
        complete: missing.is_empty(),
        missing,
    }
}

/// Safely parses a stored `brief_json` string, returning `None` on empty or corrupt JSON.
pub fn parse_brief(json: Option<&str>) -> Option<Brief> {
    let raw = json?.trim();
    if raw.is_empty() {
        return None;
    }
    let val: Value = serde_json::from_str(raw).ok()?;
    let obj = val.as_object()?;
    let mut brief = Brief::default();
    for field in BRIEF_FIELDS {
        if let Some(s) = obj.get(field).and_then(Value::as_str) {
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                brief.set(field, trimmed.to_string());
            }
        }
    }
    Some(brief)
}

/// Formats a 6-field brief as readable Markdown bullet points for prompts.
pub fn format_brief(brief: &Brief) -> String {
    [
        format!("- Mục tiêu: {}", brief.objective),
        format!("- KPI: {}", brief.kpi),
        format!("- Phạm vi: {}", brief.scope),
        format!("- Thời hạn: {}", brief.deadline),
        format!("- Ngân sách: {}", brief.budget),
        format!("- Ràng buộc: {}", brief.constraints),
    ]
    .join("\n")
}

/// Merges newly extracted brief values into `existing`, filling only empty slots.
pub fn merge_brief_fields(existing: Option<&Brief>, found: &BTreeMap<String, String>) -> Brief {
    let mut base = existing.cloned().unwrap_or_default();
    for field in BRIEF_FIELDS {
        if base.get(field).trim().is_empty() {
            if let Some(val) = found.get(field) {
                let trimmed = val.trim();
                if trimmed.chars().count() >= 3 {
                    base.set(field, truncate_str(trimmed, 600));
                }
            }
        }
    }
    base
}

fn field_labels(field: &str) -> &'static [&'static str] {
    match field {
        "objective" => &["muc tieu", "objective", "goal"],
        "kpi" => &["kpi", "chi so", "chi tieu", "metric"],
        "scope" => &["pham vi", "scope", "gioi han"],
        "deadline" => &["thoi han", "deadline", "han chot", "han"],
        "budget" => &["ngan sach", "budget", "kinh phi"],
        "constraints" => &["rang buoc", "constraint", "luu y", "dieu kien"],
        _ => &[],
    }
}

#[derive(Debug, Clone)]
struct LabelMark {
    field: &'static str,
    start_char: usize,
    end_char: usize,
}

fn find_label_marks(normalized_chars: &[char], require_colon: bool) -> Vec<LabelMark> {
    let norm_str: String = normalized_chars.iter().collect();
    // Map byte offsets in `norm_str` back to char indices (1-to-1 with original chars).
    let mut byte_to_char = vec![0usize; norm_str.len() + 1];
    for (ci, (bi, ch)) in norm_str.char_indices().enumerate() {
        for slot in byte_to_char.iter_mut().skip(bi).take(ch.len_utf8()) {
            *slot = ci;
        }
    }
    byte_to_char[norm_str.len()] = normalized_chars.len();

    let mut marks = Vec::new();
    for field in BRIEF_FIELDS {
        for label in field_labels(field) {
            let pat = if require_colon {
                format!(r"{}\s*[:：]", regex::escape(label))
            } else {
                regex::escape(label)
            };
            if let Ok(re) = Regex::new(&pat) {
                for m in re.find_iter(&norm_str) {
                    let start_char = byte_to_char[m.start()];
                    let end_char = byte_to_char[m.end()];
                    marks.push(LabelMark {
                        field,
                        start_char,
                        end_char,
                    });
                }
            }
        }
    }
    marks.sort_by_key(|m| m.start_char);
    marks
}

fn slice_by_marks(orig_chars: &[char], marks: &[LabelMark]) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for (idx, mark) in marks.iter().enumerate() {
        if out.contains_key(mark.field) {
            continue;
        }
        let boundary = marks
            .get(idx + 1)
            .map(|n| n.start_char)
            .unwrap_or(orig_chars.len())
            .min(orig_chars.len());
        if mark.end_char >= boundary {
            continue;
        }
        let rest: String = orig_chars[mark.end_char..boundary].iter().collect();
        let value = match rest.find([';', ',', '\n']) {
            Some(sep) => &rest[..sep],
            None => &rest,
        };
        let cleaned = value
            .trim_start_matches(|c: char| {
                c.is_whitespace() || matches!(c, ':' | '：' | ';' | ',' | '•' | '-')
            })
            .trim_end_matches(|c: char| c.is_whitespace() || matches!(c, ';' | ','))
            .trim();
        if cleaned.chars().count() >= 3 {
            out.insert(mark.field.to_string(), truncate_str(cleaned, 600));
        }
    }
    out
}

/// Extracts explicitly labeled brief fields from natural prose using a two-pass strategy:
/// strict `label: value` matches win over lenient prose matches.
pub fn extract_labeled_brief(text: &str) -> BTreeMap<String, String> {
    let orig_chars: Vec<char> = text.chars().collect();
    let norm_chars: Vec<char> = strip_diacritics_lower(text).chars().collect();
    if orig_chars.len() != norm_chars.len() {
        // Fallback when Unicode char length differs unexpectedly.
        return BTreeMap::new();
    }
    let mut strict = slice_by_marks(&orig_chars, &find_label_marks(&norm_chars, true));
    let lenient = slice_by_marks(&orig_chars, &find_label_marks(&norm_chars, false));
    for field in BRIEF_FIELDS {
        if !strict.contains_key(field) {
            if let Some(val) = lenient.get(field) {
                strict.insert(field.to_string(), val.clone());
            }
        }
    }
    strict
}

/// Extracts the first JSON object from an LLM response (tolerating optional markdown fences).
fn extract_json_object(output: &str) -> Option<serde_json::Map<String, Value>> {
    let fence_re = Regex::new(r"(?i)```(?:json)?\s*([\s\S]*?)```").ok();
    let candidate = fence_re
        .and_then(|re| re.captures(output))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str())
        .unwrap_or(output)
        .trim();
    let start = candidate.find('{')?;
    let end = candidate.rfind('}')?;
    if end <= start {
        return None;
    }
    let parsed: Value = serde_json::from_str(&candidate[start..=end]).ok()?;
    parsed.as_object().cloned()
}

/// Parses the JSON object returned by an LLM brief extraction turn.
pub fn parse_extracted_brief(output: &str) -> BTreeMap<String, String> {
    let Some(obj) = extract_json_object(output) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for field in BRIEF_FIELDS {
        if let Some(s) = obj.get(field).and_then(Value::as_str) {
            let trimmed = s.trim();
            if trimmed.chars().count() >= 3 {
                out.insert(field.to_string(), truncate_str(trimmed, 600));
            }
        }
    }
    out
}

/* ------------------------------------------- clarification cards (Tier 1/2) */

struct ClarifyFieldSpec {
    input_mode: &'static str,
    option_ids: &'static [&'static str],
    exclusive_ids: &'static [&'static str],
}

fn clarify_spec(field: &str) -> Option<ClarifyFieldSpec> {
    Some(match field {
        "objective" => ClarifyFieldSpec {
            input_mode: "single",
            option_ids: &[
                "objective-trial",
                "objective-lead",
                "objective-cpl",
                "objective-revenue",
                "objective-brand",
                "objective-other",
            ],
            exclusive_ids: &[],
        },
        "kpi" => ClarifyFieldSpec {
            input_mode: "single",
            option_ids: &[
                "kpi-leads",
                "kpi-cpl",
                "kpi-signups",
                "kpi-traffic",
                "kpi-engagement",
                "kpi-other",
            ],
            exclusive_ids: &[],
        },
        "scope" => ClarifyFieldSpec {
            input_mode: "multi",
            option_ids: &[
                "scope-facebook",
                "scope-seo",
                "scope-social-organic",
                "scope-email",
                "scope-no-tiktok",
                "scope-no-influencer",
                "scope-no-ads",
                "scope-no-redesign",
                "scope-no-video",
                "scope-other",
            ],
            exclusive_ids: &[
                "scope-no-tiktok",
                "scope-no-influencer",
                "scope-no-ads",
                "scope-no-redesign",
                "scope-no-video",
            ],
        },
        "deadline" => ClarifyFieldSpec {
            input_mode: "single",
            option_ids: &[
                "deadline-30",
                "deadline-60",
                "deadline-90",
                "deadline-quarter-end",
                "deadline-year-end",
                "deadline-unknown",
                "deadline-other",
            ],
            exclusive_ids: &[],
        },
        "budget" => ClarifyFieldSpec {
            input_mode: "single",
            option_ids: &[
                "budget-under-20m",
                "budget-20-50m",
                "budget-50-100m",
                "budget-over-100m",
                "budget-hours-only",
                "budget-unknown",
                "budget-other",
            ],
            exclusive_ids: &[],
        },
        "constraints" => ClarifyFieldSpec {
            input_mode: "multi",
            option_ids: &[
                "constraints-no-customer-photos",
                "constraints-no-unverified-claims",
                "constraints-brand-guidelines",
                "constraints-legal-review",
                "constraints-tone",
                "constraints-none",
                "constraints-other",
            ],
            exclusive_ids: &[],
        },
        _ => return None,
    })
}

/// Looks up localized clarify catalog copy matching `packages/i18n/src/catalogs/{vi,en}/clarify.ts`.
pub fn clarify_text(locale: Locale, key: &str) -> Option<&'static str> {
    match locale {
        Locale::Vi => clarify_vi(key),
        Locale::En => clarify_en(key),
    }
}

fn clarify_vi(key: &str) -> Option<&'static str> {
    Some(match key {
        "clarify.intro" => "Trước khi lập kế hoạch, tôi cần chốt vài điểm để đội làm đúng việc:",
        "clarify.improved" => "Gợi ý dưới đây được soạn theo ngữ cảnh công ty.",
        "clarify.objective.question" => "Kết quả kinh doanh cuối cùng bạn muốn đạt là gì?",
        "clarify.objective.helper" => "Chọn kết quả gần nhất; có thể bổ sung ở ô ý kiến khác.",
        "clarify.objective-trial.label" => "Tăng số đăng ký dùng thử",
        "clarify.objective-trial.hint" => "Ưu tiên số lượng người dùng mới.",
        "clarify.objective-lead.label" => "Tăng số lead chất lượng",
        "clarify.objective-lead.hint" => "Ưu tiên lead đã đủ điều kiện cho đội bán.",
        "clarify.objective-cpl.label" => "Giảm chi phí trên mỗi lead (CPL)",
        "clarify.objective-cpl.hint" => "Giữ nguyên sản lượng, giảm chi phí.",
        "clarify.objective-revenue.label" => "Tăng doanh thu",
        "clarify.objective-revenue.hint" => "Gắn với đơn hàng hoặc hợp đồng đã ký.",
        "clarify.objective-brand.label" => "Tăng nhận diện thương hiệu",
        "clarify.objective-brand.hint" => "Ưu tiên độ phủ và mức nhớ thương hiệu.",
        "clarify.objective-other.label" => "Mục tiêu khác (tôi sẽ ghi rõ)",
        "clarify.kpi.question" => "Đo thành công bằng chỉ số nào, mốc bao nhiêu?",
        "clarify.kpi.helper" => "Nêu con số và khoảng thời gian nếu có.",
        "clarify.kpi-leads.label" => "Số lead mỗi tháng",
        "clarify.kpi-cpl.label" => "CPL tối đa cho phép",
        "clarify.kpi-signups.label" => "Số đăng ký dùng thử",
        "clarify.kpi-traffic.label" => "Lưu lượng truy cập hoặc thứ hạng tìm kiếm",
        "clarify.kpi-engagement.label" => "Mức tương tác trên mạng xã hội",
        "clarify.kpi-other.label" => "Chỉ số khác (tôi sẽ ghi rõ)",
        "clarify.scope.question" => "Lần này làm gì, và điều gì KHÔNG làm?",
        "clarify.scope.helper" => "Chọn nhiều được. Những mục đánh dấu \"không làm\" sẽ loại trừ.",
        "clarify.scope-facebook.label" => "Chạy quảng cáo Facebook",
        "clarify.scope-seo.label" => "Làm SEO và nội dung tìm kiếm",
        "clarify.scope-social-organic.label" => "Vận hành mạng xã hội (bài đăng tự nhiên)",
        "clarify.scope-email.label" => "Chuỗi email/CRM nuôi dưỡng",
        "clarify.scope-no-tiktok.label" => "Không chạy TikTok lần này",
        "clarify.scope-no-influencer.label" => "Không thuê influencer/KOL",
        "clarify.scope-no-ads.label" => "Không chạy quảng cáo trả phí",
        "clarify.scope-no-redesign.label" => "Không làm lại website/thương hiệu",
        "clarify.scope-no-video.label" => "Không sản xuất video",
        "clarify.scope-other.label" => "Phạm vi khác (tôi sẽ ghi rõ)",
        "clarify.deadline.question" => "Cần xong trước khi nào?",
        "clarify.deadline.helper" => {
            "Chọn mốc gần nhất; ghi mốc trung gian ở ô ý kiến khác nếu có."
        }
        "clarify.deadline-30.label" => "Trong 30 ngày tới",
        "clarify.deadline-60.label" => "Trong 60 ngày tới",
        "clarify.deadline-90.label" => "Trong 90 ngày tới (một quý)",
        "clarify.deadline-quarter-end.label" => "Trước khi kết thúc quý này",
        "clarify.deadline-year-end.label" => "Trước khi kết thúc năm nay",
        "clarify.deadline-unknown.label" => "Chưa xác định",
        "clarify.deadline-other.label" => "Mốc khác (tôi sẽ ghi rõ)",
        "clarify.budget.question" => "Ngân sách cho lần này là bao nhiêu?",
        "clarify.budget.helper" => "Có thể là tiền quảng cáo, số giờ người, hoặc cả hai.",
        "clarify.budget-under-20m.label" => "Dưới 20 triệu VNĐ",
        "clarify.budget-20-50m.label" => "20–50 triệu VNĐ",
        "clarify.budget-50-100m.label" => "50–100 triệu VNĐ",
        "clarify.budget-over-100m.label" => "Trên 100 triệu VNĐ",
        "clarify.budget-hours-only.label" => "Chỉ có thời gian người, không có tiền quảng cáo",
        "clarify.budget-unknown.label" => "Chưa xác định",
        "clarify.budget-other.label" => "Mức khác (tôi sẽ ghi rõ)",
        "clarify.constraints.question" => "Có ràng buộc bắt buộc nào không?",
        "clarify.constraints.helper" => {
            "Chọn những điều bắt buộc phải tuân; thêm chi tiết ở ô ý kiến khác."
        }
        "clarify.constraints-no-customer-photos.label" => {
            "Không dùng ảnh khách hàng khi chưa xin phép"
        }
        "clarify.constraints-no-unverified-claims.label" => {
            "Không cam kết/khẳng định chưa kiểm chứng"
        }
        "clarify.constraints-brand-guidelines.label" => "Phải theo đúng hướng dẫn thương hiệu",
        "clarify.constraints-legal-review.label" => "Nội dung phải qua kiểm duyệt pháp lý",
        "clarify.constraints-tone.label" => "Giữ đúng giọng điệu thương hiệu đã định",
        "clarify.constraints-none.label" => "Không có ràng buộc đặc biệt",
        "clarify.constraints-other.label" => "Ràng buộc khác (tôi sẽ ghi rõ)",
        "clarify.field.objective" => "Mục tiêu (kết quả kinh doanh mong muốn)",
        "clarify.field.kpi" => "KPI (chỉ số đo được + mốc thời gian)",
        "clarify.field.scope" => "Phạm vi (làm gì, và KHÔNG làm gì)",
        "clarify.field.deadline" => "Thời hạn",
        "clarify.field.budget" => "Ngân sách (tiền và/hoặc số giờ người)",
        "clarify.field.constraints" => "Ràng buộc (thương hiệu, pháp lý, kênh bắt buộc)",
        _ => return None,
    })
}

fn clarify_en(key: &str) -> Option<&'static str> {
    Some(match key {
        "clarify.intro" => {
            "Before I plan, I need to pin down a few points so the team does the right work:"
        }
        "clarify.improved" => "The suggestions below were written for this company’s context.",
        "clarify.objective.question" => "What business result do you ultimately want?",
        "clarify.objective.helper" => {
            "Pick the closest result; add anything else in the free-text box."
        }
        "clarify.objective-trial.label" => "Increase trial sign-ups",
        "clarify.objective-trial.hint" => "Prioritise the number of new users.",
        "clarify.objective-lead.label" => "Increase qualified leads",
        "clarify.objective-lead.hint" => "Prioritise leads the sales team can work.",
        "clarify.objective-cpl.label" => "Reduce cost per lead (CPL)",
        "clarify.objective-cpl.hint" => "Keep the volume, cut the cost.",
        "clarify.objective-revenue.label" => "Increase revenue",
        "clarify.objective-revenue.hint" => "Tied to placed orders or signed contracts.",
        "clarify.objective-brand.label" => "Increase brand awareness",
        "clarify.objective-brand.hint" => "Prioritise reach and brand recall.",
        "clarify.objective-other.label" => "A different objective (I will describe it)",
        "clarify.kpi.question" => "Which metric defines success, and at what level?",
        "clarify.kpi.helper" => "State the number and the time window if you have one.",
        "clarify.kpi-leads.label" => "Leads per month",
        "clarify.kpi-cpl.label" => "Maximum CPL allowed",
        "clarify.kpi-signups.label" => "Trial sign-ups",
        "clarify.kpi-traffic.label" => "Traffic or search ranking",
        "clarify.kpi-engagement.label" => "Social engagement",
        "clarify.kpi-other.label" => "A different metric (I will describe it)",
        "clarify.scope.question" => "What is in scope this time, and what is NOT?",
        "clarify.scope.helper" => {
            "Multiple choices allowed. Items marked \"not doing\" are exclusions."
        }
        "clarify.scope-facebook.label" => "Run Facebook ads",
        "clarify.scope-seo.label" => "Do SEO and search content",
        "clarify.scope-social-organic.label" => "Run organic social posts",
        "clarify.scope-email.label" => "Email/CRM nurture sequence",
        "clarify.scope-no-tiktok.label" => "Not doing TikTok this time",
        "clarify.scope-no-influencer.label" => "Not hiring influencers/KOLs",
        "clarify.scope-no-ads.label" => "Not running paid ads",
        "clarify.scope-no-redesign.label" => "Not redesigning the website or brand",
        "clarify.scope-no-video.label" => "Not producing video",
        "clarify.scope-other.label" => "A different scope (I will describe it)",
        "clarify.deadline.question" => "When does it need to be done?",
        "clarify.deadline.helper" => {
            "Pick the nearest milestone; note interim milestones in the free-text box."
        }
        "clarify.deadline-30.label" => "Within 30 days",
        "clarify.deadline-60.label" => "Within 60 days",
        "clarify.deadline-90.label" => "Within 90 days (one quarter)",
        "clarify.deadline-quarter-end.label" => "Before the end of this quarter",
        "clarify.deadline-year-end.label" => "Before the end of this year",
        "clarify.deadline-unknown.label" => "Not decided yet",
        "clarify.deadline-other.label" => "A different date (I will describe it)",
        "clarify.budget.question" => "What is the budget for this round?",
        "clarify.budget.helper" => "Ad spend, people’s time, or both.",
        "clarify.budget-under-20m.label" => "Under 20 million VND",
        "clarify.budget-20-50m.label" => "20–50 million VND",
        "clarify.budget-50-100m.label" => "50–100 million VND",
        "clarify.budget-over-100m.label" => "Over 100 million VND",
        "clarify.budget-hours-only.label" => "Time only, no ad spend",
        "clarify.budget-unknown.label" => "Not decided yet",
        "clarify.budget-other.label" => "A different amount (I will describe it)",
        "clarify.constraints.question" => "Are there any mandatory constraints?",
        "clarify.constraints.helper" => {
            "Pick every constraint that must be respected; add detail in the free-text box."
        }
        "clarify.constraints-no-customer-photos.label" => {
            "No customer photos without written consent"
        }
        "clarify.constraints-no-unverified-claims.label" => "No unverified claims or promises",
        "clarify.constraints-brand-guidelines.label" => "Must follow the brand guidelines exactly",
        "clarify.constraints-legal-review.label" => "Content must pass legal review",
        "clarify.constraints-tone.label" => "Must keep the established brand tone",
        "clarify.constraints-none.label" => "No special constraints",
        "clarify.constraints-other.label" => "A different constraint (I will describe it)",
        "clarify.field.objective" => "Objective (the business result you want)",
        "clarify.field.kpi" => "KPI (a measurable metric plus its target)",
        "clarify.field.scope" => "Scope (what is in, and what is NOT)",
        "clarify.field.deadline" => "Deadline",
        "clarify.field.budget" => "Budget (money and/or people’s time)",
        "clarify.field.constraints" => "Constraints (brand, legal, mandatory channels)",
        _ => return None,
    })
}

/// Formats the localized "Still missing: ..." footer line for clarification replies.
pub fn format_remaining_fields_note(missing: &[String], locale: Locale) -> String {
    let fields_text: String = missing
        .iter()
        .map(|f| {
            clarify_text(locale, &format!("clarify.field.{f}"))
                .unwrap_or(f.as_str())
                .to_string()
        })
        .collect::<Vec<_>>()
        .join(" · ");
    match locale {
        Locale::Vi => format!("Còn thiếu: {fields_text}"),
        Locale::En => format!("Still missing: {fields_text}"),
    }
}

/// Builds a Tier-1 deterministic clarification request covering up to [`MAX_CLARIFICATION_QUESTIONS`]
/// missing brief fields.
pub fn build_clarification(missing: &[String], locale: Locale) -> ClarificationRequest {
    let mut seen = HashSet::new();
    let mut questions = Vec::new();
    for field in missing {
        if !seen.insert(field.as_str()) {
            continue;
        }
        let Some(spec) = clarify_spec(field) else {
            continue;
        };
        let exclusive: HashSet<&str> = spec.exclusive_ids.iter().copied().collect();
        let options = spec
            .option_ids
            .iter()
            .map(|id| ClarificationOption {
                id: (*id).to_string(),
                label: clarify_text(locale, &format!("clarify.{id}.label"))
                    .unwrap_or(id)
                    .to_string(),
                hint: clarify_text(locale, &format!("clarify.{id}.hint")).map(str::to_string),
                exclusive: if exclusive.contains(id) {
                    Some(true)
                } else {
                    None
                },
            })
            .collect();
        questions.push(ClarificationQuestion {
            field: field.clone(),
            question: clarify_text(locale, &format!("clarify.{field}.question"))
                .unwrap_or(field)
                .to_string(),
            helper: clarify_text(locale, &format!("clarify.{field}.helper"))
                .unwrap_or("")
                .to_string(),
            input_mode: spec.input_mode.to_string(),
            options,
            allow_custom: true,
        });
        if questions.len() >= MAX_CLARIFICATION_QUESTIONS {
            break;
        }
    }
    ClarificationRequest {
        intro: clarify_text(locale, "clarify.intro")
            .unwrap_or("")
            .to_string(),
        questions,
    }
}

/// Deterministically applies option-card answers into the brief before running prose extraction.
pub fn apply_clarification_answers(
    existing: Option<&Brief>,
    answers: &[ClarificationAnswer],
    locale: Locale,
) -> Brief {
    let (in_scope_lbl, out_scope_lbl, addition_lbl) = match locale {
        Locale::Vi => ("TRONG phạm vi", "NGOÀI phạm vi", "Bổ sung từ người dùng"),
        Locale::En => ("IN SCOPE", "OUT OF SCOPE", "User addition"),
    };
    let mut found = BTreeMap::new();

    for answer in answers {
        let Some(spec) = clarify_spec(&answer.field) else {
            continue;
        };
        let exclusive: HashSet<&str> = spec.exclusive_ids.iter().copied().collect();
        let chosen: Vec<&str> = answer
            .option_ids
            .iter()
            .map(String::as_str)
            .filter(|id| spec.option_ids.contains(id))
            .collect();

        let main = if !exclusive.is_empty() {
            let in_scope: Vec<String> = chosen
                .iter()
                .filter(|id| !exclusive.contains(**id))
                .map(|id| {
                    clarify_text(locale, &format!("clarify.{id}.label"))
                        .unwrap_or(id)
                        .to_string()
                })
                .collect();
            let out_scope: Vec<String> = chosen
                .iter()
                .filter(|id| exclusive.contains(**id))
                .map(|id| {
                    clarify_text(locale, &format!("clarify.{id}.label"))
                        .unwrap_or(id)
                        .to_string()
                })
                .collect();
            let mut clauses = Vec::new();
            if !in_scope.is_empty() {
                clauses.push(format!("{in_scope_lbl}: {}.", in_scope.join(", ")));
            }
            if !out_scope.is_empty() {
                clauses.push(format!("{out_scope_lbl}: {}.", out_scope.join(", ")));
            }
            clauses.join(" ")
        } else {
            chosen
                .iter()
                .map(|id| {
                    clarify_text(locale, &format!("clarify.{id}.label"))
                        .unwrap_or(id)
                        .to_string()
                })
                .collect::<Vec<_>>()
                .join(" · ")
        };

        let custom = answer.custom.as_deref().unwrap_or("").trim();
        let mut segments = Vec::new();
        if !main.is_empty() {
            if main.ends_with('.') {
                segments.push(main);
            } else {
                segments.push(format!("{main}."));
            }
        }
        if !custom.is_empty() {
            segments.push(format!("{addition_lbl}: {custom}"));
        }
        let value = segments.join(" ");
        let trimmed = value.trim();
        if trimmed.chars().count() >= 3 {
            found.insert(answer.field.clone(), truncate_str(trimmed, 600));
        }
    }

    merge_brief_fields(existing, &found)
}

/// Builds the Tier-2 rewrite prompt asking the leader model to tailor clarification labels to company context.
pub fn build_clarification_rewrite_instruction(base: &ClarificationRequest) -> String {
    let base_json = serde_json::to_string_pretty(base).unwrap_or_else(|_| "{}".to_string());
    [
        "You are helping the Marketing Leader ask clarifying questions to complete a marketing brief.",
        &format!("(task code: {CLARIFY_REWRITE_MARKER})"),
        "Rewrite the questions and option labels to fit the company context; call kb_search if helpful.",
        "",
        "MANDATORY RULES:",
        "1. Keep `field`, `inputMode`, `allowCustom`, and EVERY option `id` unchanged.",
        "2. Only adjust `question`, `helper`, and option `label`/`hint`. Do not add or remove options.",
        "3. Return ONLY a single JSON object with no extra text and no markdown fence.",
        "4. Write all text in the conversation language.",
        "",
        "## Deterministic questions to rewrite (JSON)",
        &truncate_str(&base_json, 8_000),
        "",
        "Output format:",
        r#"{"questions":[{"field":"...","question":"...","helper":"...","options":[{"id":"...","label":"...","hint":"..."}]}]}"#,
    ]
    .join("\n")
}

/// Parses a Tier-2 model rewrite JSON and merges text-only edits onto `base`.
///
/// Returns `None` if the JSON is malformed or produces no effective text edits, allowing
/// the caller to fall back silently to Tier 1.
pub fn parse_clarification_rewrite(
    output: &str,
    base: &ClarificationRequest,
    locale: Locale,
) -> Option<ClarificationRequest> {
    let obj = extract_json_object(output)?;
    let raw_questions = obj.get("questions")?.as_array()?;
    let mut by_field: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
    for entry in raw_questions {
        if let Some(map) = entry.as_object() {
            if let Some(f) = map.get("field").and_then(Value::as_str) {
                by_field.entry(f.to_string()).or_insert(map);
            }
        }
    }
    if by_field.is_empty() {
        return None;
    }

    let mut changed = false;
    let rewritten: Vec<ClarificationQuestion> = base
        .questions
        .iter()
        .map(|q| {
            let Some(rw) = by_field.get(&q.field) else {
                return q.clone();
            };
            let mut next_q = q.clone();
            if let Some(s) = rw
                .get("question")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let cut = truncate_str(s, 500);
                if cut != next_q.question {
                    next_q.question = cut;
                    changed = true;
                }
            }
            if let Some(s) = rw
                .get("helper")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                let cut = truncate_str(s, 300);
                if cut != next_q.helper {
                    next_q.helper = cut;
                    changed = true;
                }
            }
            let mut opt_rewrites: HashMap<String, &serde_json::Map<String, Value>> = HashMap::new();
            if let Some(arr) = rw.get("options").and_then(Value::as_array) {
                for raw_opt in arr {
                    if let Some(om) = raw_opt.as_object() {
                        if let Some(id) = om.get("id").and_then(Value::as_str) {
                            opt_rewrites.insert(id.to_string(), om);
                        }
                    }
                }
            }
            for opt in &mut next_q.options {
                if let Some(om) = opt_rewrites.get(&opt.id) {
                    if let Some(lbl) = om
                        .get("label")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let cut = truncate_str(lbl, 200);
                        if cut != opt.label {
                            opt.label = cut;
                            changed = true;
                        }
                    }
                    if let Some(h) = om
                        .get("hint")
                        .and_then(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                    {
                        let cut = truncate_str(h, 300);
                        if opt.hint.as_deref() != Some(cut.as_str()) {
                            opt.hint = Some(cut);
                            changed = true;
                        }
                    }
                }
            }
            next_q
        })
        .collect();

    if !changed {
        return None;
    }
    let improved_note = clarify_text(locale, "clarify.improved").unwrap_or("");
    Some(ClarificationRequest {
        intro: format!("{}\n\n{improved_note}", base.intro),
        questions: rewritten,
    })
}

/* ----------------------------------------------------- title derivation */

/// Returns `true` if `title` is empty or one of the system placeholder conversation titles.
pub fn is_default_conversation_title(title: Option<&str>) -> bool {
    let Some(t) = title else {
        return true;
    };
    let norm = t.trim().to_lowercase();
    norm.is_empty()
        || norm == "cuộc trao đổi mới"
        || norm == "new conversation"
        || norm == "cuộc trò chuyện mới"
        || norm == "untitled"
}

/// Cleans markdown syntax and social greetings from `text` into a concise title (<= `max_len` chars).
pub fn clean_conversation_title(text: &str, max_len: usize) -> String {
    if text.trim().is_empty() {
        return String::new();
    }
    let mut cleaned = Regex::new(r"```[\s\S]*?```")
        .unwrap()
        .replace_all(text, "")
        .to_string();
    cleaned = Regex::new(r"(?m)^#+\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();
    cleaned = Regex::new(r"(?m)^[-*+]\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();
    cleaned = Regex::new(r"(?m)^>\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();
    cleaned = Regex::new(r"`([^`]+)`")
        .unwrap()
        .replace_all(&cleaned, "$1")
        .to_string();
    cleaned = Regex::new(r"\[([^\]]+)\]\([^)]+\)")
        .unwrap()
        .replace_all(&cleaned, "$1")
        .to_string();
    cleaned = Regex::new(r"https?://\S+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    let first_line = cleaned
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");

    let s = Regex::new(
        r"(?i)^((xin\s+chào|chào|hello|hi|dear)(\s+(bạn|leader|anh|chị|em|ad))?)\s*[,.:;!-]?\s*",
    )
    .unwrap()
    .replace(first_line, "")
    .to_string();
    let s = Regex::new(
        r"(?i)^(tôi\s+muốn|hãy\s+giúp\s+tôi|nhờ\s+leader|please\s+help\s+me\s+to|please)\s+",
    )
    .unwrap()
    .replace(&s, "")
    .to_string();
    let s = Regex::new(r"(?i)^(mục\s+tiêu|muc\s+tieu|objective|yêu\s+cầu|yeu\s+cau)\s*[:：]\s*")
        .unwrap()
        .replace(&s, "")
        .to_string();
    let mut trimmed = s.trim().to_string();
    if trimmed.is_empty() {
        return String::new();
    }

    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() > max_len {
        let cut: String = chars[..max_len].iter().collect();
        let final_cut = match cut.rfind(' ') {
            Some(pos) if cut[..pos].chars().count() > 20 => cut[..pos].trim().to_string(),
            _ => cut.trim().to_string(),
        };
        trimmed = format!("{final_cut}…");
    }

    let mut chs = trimmed.chars();
    match chs.next() {
        None => String::new(),
        Some(first) => format!("{}{}", first.to_uppercase(), chs.as_str()),
    }
}

/// Derives a clean title from the brief objective, user message content, or attached filenames.
pub fn derive_conversation_title(
    content: Option<&str>,
    objective: Option<&str>,
    filenames: &[String],
) -> String {
    let obj = objective
        .map(|s| clean_conversation_title(s, 60))
        .unwrap_or_default();
    let cnt = content
        .map(|s| clean_conversation_title(s, 60))
        .unwrap_or_default();

    let starts_with_digit = obj
        .chars()
        .next()
        .map(|c| c.is_ascii_digit())
        .unwrap_or(false);
    if obj.chars().count() >= 10 && !starts_with_digit {
        return obj;
    }
    if cnt.chars().count() >= 8 {
        return cnt;
    }
    if !obj.is_empty() {
        return obj;
    }
    if !cnt.is_empty() {
        return cnt;
    }
    if let Some(first_file) = filenames.first() {
        return clean_conversation_title(&format!("Tài liệu: {first_file}"), 60);
    }
    "Cuộc trao đổi mới".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_vietnamese_and_english_labeled_brief_fields() {
        let text = "Mục tiêu: Tăng 30% đăng ký dùng thử; KPI: 150 lead/tháng, Phạm vi: SEO và Facebook Ads\nThời hạn: 60 ngày\nNgân sách: 50 triệu VNĐ\nRàng buộc: Không chạy TikTok";
        let extracted = extract_labeled_brief(text);
        let brief = merge_brief_fields(None, &extracted);
        let check = check_brief(Some(&brief));
        assert!(check.complete, "missing: {:?}", check.missing);
        assert!(brief.objective.contains("30%"));
        assert!(brief.budget.contains("50"));
    }

    #[test]
    fn builds_and_applies_clarification_card_answers_deterministically() {
        let req = build_clarification(&["objective".into(), "scope".into()], Locale::En);
        assert_eq!(req.questions.len(), 2);
        let updated = apply_clarification_answers(
            None,
            &[
                ClarificationAnswer {
                    field: "objective".into(),
                    option_ids: vec!["objective-lead".into()],
                    custom: Some("Focus on B2B SaaS".into()),
                },
                ClarificationAnswer {
                    field: "scope".into(),
                    option_ids: vec!["scope-seo".into(), "scope-no-tiktok".into()],
                    custom: None,
                },
            ],
            Locale::En,
        );
        assert!(updated.objective.contains("Increase qualified leads"));
        assert!(updated.objective.contains("B2B SaaS"));
        assert!(updated.scope.contains("IN SCOPE: Do SEO"));
        assert!(updated.scope.contains("OUT OF SCOPE: Not doing TikTok"));
    }

    #[test]
    fn derives_clean_conversation_title() {
        assert_eq!(
            derive_conversation_title(
                Some("Xin chào leader, tôi muốn lập kế hoạch SEO quý 4"),
                None,
                &[]
            ),
            "Lập kế hoạch SEO quý 4"
        );
    }
}
