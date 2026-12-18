//! Deterministic 7-section final Markdown report composer and artifact persister.
//!
//! Uses verified database cost totals from `runs` (never model-estimated costs) and
//! embeds up to 3 relevant company product images when available.

use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use ma_core::{now_iso, AppResult};
use ma_db::Repos;

use crate::deliverables::infer_deliverable_type;
use crate::dispatcher::{DispatchSummary, TaskOutcome};
use crate::review::ReviewDecision;

/// Input required to compose and persist a final campaign report.
pub struct BuildReportInput<'a> {
    pub company_id: &'a str,
    pub conversation_id: Option<&'a str>,
    pub title: &'a str,
    pub brief: &'a str,
    pub summary: &'a DispatchSummary,
    pub review: &'a ReviewDecision,
    /// Actual cost recorded in the `runs` table for this conversation.
    pub cost_usd: f64,
}

/// Result returned after persisting a final report artifact.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportResult {
    pub markdown: String,
    pub artifact_id: String,
    pub cost_usd: f64,
}

/// Composes the structured 7-section Markdown campaign report from verified outcomes.
pub fn compose_report(repos: &Repos, input: &BuildReportInput<'_>) -> String {
    let done: Vec<&TaskOutcome> = input
        .summary
        .outcomes
        .iter()
        .filter(|o| matches!(o.status.as_str(), "done" | "review"))
        .collect();
    let pending: Vec<&TaskOutcome> = input
        .summary
        .outcomes
        .iter()
        .filter(|o| !matches!(o.status.as_str(), "done" | "review"))
        .collect();

    let mut sections: Vec<String> = Vec::new();
    sections.push(format!("# {}", input.title));
    sections.push(format!(
        "_Tạo lúc {} · chi phí {:.4} USD_",
        now_iso(),
        input.cost_usd
    ));

    sections.push("## 1. Tóm tắt điều hành".to_string());
    sections.push(executive_summary(input, &done, &pending));

    if let Ok(product_images) =
        repos
            .knowledge
            .list_product_images(input.company_id, Some(input.brief), 3)
    {
        if !product_images.is_empty() {
            sections.push("## Hình ảnh sản phẩm".to_string());
            let encoded_cid = utf8_percent_encode(input.company_id, NON_ALPHANUMERIC).to_string();
            let img_md: String = product_images
                .iter()
                .map(|img| {
                    let encoded_id = utf8_percent_encode(&img.id, NON_ALPHANUMERIC).to_string();
                    let url =
                        format!("/api/companies/{encoded_cid}/knowledge/{encoded_id}/original");
                    let desc = img
                        .image_description
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .map(|d| format!(" — {d}"))
                        .unwrap_or_default();
                    format!("![{}]({})\n\n*{}{}*", img.title, url, img.title, desc)
                })
                .collect::<Vec<_>>()
                .join("\n\n");
            sections.push(img_md);
        }
    }

    sections.push("## 2. Kết quả theo mục tiêu".to_string());
    sections.extend(outcome_sections(&input.summary.outcomes));

    sections.push("## 3. Bằng chứng & nguồn".to_string());
    sections.push(evidence_section(&input.summary.outcomes));

    sections.push("## 4. Chi phí & thời gian".to_string());
    sections.push(cost_section(input));

    sections.push("## 5. Rủi ro & giả định".to_string());
    sections.push(risk_section(input));

    sections.push("## 6. Đề xuất bước tiếp theo".to_string());
    sections.push(next_steps_section(input));

    sections.push("## 7. Phụ lục".to_string());
    sections.push(annex_section(&input.summary.outcomes));

    sections.join("\n\n")
}

/// Persists `markdown` as a `final-report` artifact row in SQLite and returns its ID.
pub fn persist_report(
    repos: &Repos,
    input: &BuildReportInput<'_>,
    markdown: String,
) -> AppResult<ReportResult> {
    let artifact = repos.work.add_artifact(
        input.company_id,
        None,
        input.title,
        "markdown",
        Some(&markdown),
        None,
        Some(json!({
            "kind": "final-report",
            "conversationId": input.conversation_id,
            "costUsd": input.cost_usd,
            "reviewVerdict": input.review.verdict,
        })),
    )?;
    Ok(ReportResult {
        markdown,
        artifact_id: artifact.id,
        cost_usd: input.cost_usd,
    })
}

/// Extracts a concise opening sentence (up to `max_chars`) for executive summary bullets.
pub fn first_sentence(text: &str, max_chars: usize) -> String {
    let heading_re = Regex::new(r"(?m)^#+\s*").unwrap();
    let strip_re = Regex::new(r"[*_`>]").unwrap();
    let ws_re = Regex::new(r"\s+").unwrap();

    let s = heading_re.replace_all(text, "");
    let s = strip_re.replace_all(&s, "");
    let cleaned = ws_re.replace_all(&s, " ").trim().to_string();
    if cleaned.is_empty() {
        return "không có nội dung".to_string();
    }
    let stop_re = Regex::new(r"[.!?]\s").unwrap();
    if let Some(m) = stop_re.find(&cleaned) {
        let prefix_chars = cleaned[..m.start() + 1].chars().count();
        if prefix_chars > 20 && prefix_chars <= max_chars {
            let cut = &cleaned[..m.start() + 1];
            return if cut.len() < cleaned.len() {
                format!("{cut}…")
            } else {
                cut.to_string()
            };
        }
    }
    let chars: Vec<char> = cleaned.chars().collect();
    if chars.len() <= max_chars {
        cleaned
    } else {
        let cut: String = chars[..max_chars].iter().collect();
        format!("{cut}…")
    }
}

fn executive_summary(
    input: &BuildReportInput<'_>,
    done: &[&TaskOutcome],
    pending: &[&TaskOutcome],
) -> String {
    let mut lines = vec![format!(
        "Đã hoàn thành **{}/{}** công việc{}",
        done.len(),
        input.summary.outcomes.len(),
        if !pending.is_empty() {
            format!(", còn **{}** việc chưa xong.", pending.len())
        } else {
            ".".to_string()
        }
    )];
    if !done.is_empty() {
        lines.push(String::new());
        lines.push("Kết quả chính:".to_string());
        for outcome in done.iter().take(5) {
            lines.push(format!(
                "- **{}** — {}",
                outcome.title,
                first_sentence(&outcome.result_md, 180)
            ));
        }
        if done.len() > 5 {
            lines.push(format!("- …và {} việc khác (xem mục 7).", done.len() - 5));
        }
    }
    if !pending.is_empty() {
        lines.push(String::new());
        lines.push("Chưa xong:".to_string());
        for outcome in pending {
            let reason = outcome
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(match outcome.status.as_str() {
                    "assigned" | "draft" => "chưa được thực thi (bấm Chạy kế hoạch ngay)",
                    "in_progress" => "đang trong quá trình thực thi",
                    _ => "không rõ lý do",
                });
            lines.push(format!(
                "- **{}** ({}) — {}",
                outcome.title, outcome.status, reason
            ));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "**Cần quyết định:** {}.",
        if !pending.is_empty() {
            "bổ sung dữ liệu hoặc phê duyệt cho các việc còn lại"
        } else {
            "phê duyệt để triển khai và chuyển sang bước đo lường"
        }
    ));
    lines.push(String::new());
    lines.push(format!(
        "_Ghi chú kiểm tra chất lượng: {}._",
        if input.review.verdict == "pass" {
            "đạt"
        } else {
            "cần sửa"
        }
    ));
    lines.join("\n")
}

fn outcome_sections(outcomes: &[TaskOutcome]) -> Vec<String> {
    let mut blocks = Vec::new();
    for outcome in outcomes {
        let badge = match outcome.status.as_str() {
            "done" => "✅",
            "review" => "📝",
            "blocked" => "⏸️",
            "assigned" | "draft" => "⏳",
            "in_progress" => "⚡",
            _ => "❌",
        };
        let dtype = infer_deliverable_type(None, &outcome.title, &outcome.assignee_role, "");
        blocks.push(format!(
            "### {badge} {} — {} · _{}_",
            outcome.title,
            outcome.assignee_role,
            dtype.label_vi()
        ));
        let body = outcome.result_md.trim();
        blocks.push(if body.is_empty() {
            match outcome.status.as_str() {
                "assigned" | "draft" => "_Chưa được thực thi._".to_string(),
                "in_progress" => "_Đang thực thi._".to_string(),
                _ => "_Không có kết quả._".to_string(),
            }
        } else {
            body.to_string()
        });
    }
    blocks
}

fn evidence_section(outcomes: &[TaskOutcome]) -> String {
    let mut rows = vec![
        "| Công việc | Tài sản | Ghi chú |".to_string(),
        "|---|---|---|".to_string(),
    ];
    for o in outcomes {
        let arts = if o.artifact_ids.is_empty() {
            "—".to_string()
        } else {
            o.artifact_ids.join(", ")
        };
        rows.push(format!("| {} | {} | {} |", o.title, arts, o.status));
    }
    rows.push(String::new());
    rows.push(
        "Nguồn số liệu: tài liệu trong kho kiến thức công ty và kết quả công cụ (Google Search Console, GA4, Firecrawl, Meta, LinkedIn) ghi trong phần kết quả từng việc."
            .to_string(),
    );
    rows.join("\n")
}

fn cost_section(input: &BuildReportInput<'_>) -> String {
    let mut rows = vec![
        "| Công việc | Agent | Bước | Token | Chi phí (USD) |".to_string(),
        "|---|---|---|---|---|".to_string(),
    ];
    let mut tokens: i64 = 0;
    let mut cost: f64 = 0.0;
    for o in &input.summary.outcomes {
        if let Some(ref run) = o.run {
            let used = run.usage.tokens_in + run.usage.tokens_out;
            tokens += used;
            cost += run.usage.cost_usd;
            rows.push(format!(
                "| {} | {} | {} | {} | {:.4} |",
                o.title, o.assignee_role, run.steps, used, run.usage.cost_usd
            ));
        }
    }
    rows.push(String::new());
    rows.push(format!(
        "**Tổng theo lượt chạy:** {tokens} token · {cost:.4} USD"
    ));
    rows.push(String::new());
    rows.push(format!(
        "**Tổng ghi trong sổ chi phí của phiên:** {:.4} USD",
        input.cost_usd
    ));
    if input.summary.outcomes.iter().any(|o| o.run.is_none()) {
        rows.push(String::new());
        rows.push("_Một số việc không có số liệu lượt chạy vì chưa chạy được._".to_string());
    }
    rows.join("\n")
}

fn risk_section(input: &BuildReportInput<'_>) -> String {
    let mut lines = Vec::new();
    let failed: Vec<&TaskOutcome> = input
        .summary
        .outcomes
        .iter()
        .filter(|o| !matches!(o.status.as_str(), "done" | "review"))
        .collect();
    if !failed.is_empty() {
        lines.push("Rủi ro đã biết:".to_string());
        for o in failed {
            let reason = o
                .reason
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(match o.status.as_str() {
                    "assigned" | "draft" => "chưa được thực thi",
                    "in_progress" => "đang thực thi",
                    _ => "không rõ lý do",
                });
            lines.push(format!("- **{}** chưa xong: {}", o.title, reason));
        }
    } else {
        lines.push("Không có công việc nào thất bại trong lượt này.".to_string());
    }
    if !input.review.issues.is_empty() {
        lines.push(String::new());
        lines.push("Điểm cần lưu ý từ bước kiểm tra:".to_string());
        for issue in &input.review.issues {
            lines.push(format!("- {issue}"));
        }
    }
    lines.push(String::new());
    lines.push(
        "Giả định: các số liệu hiệu suất phụ thuộc vào việc kết nối đúng tài khoản (GA4, Search Console, Meta, LinkedIn)."
            .to_string(),
    );
    lines.join("\n")
}

fn next_steps_section(input: &BuildReportInput<'_>) -> String {
    let mut steps = Vec::new();
    let blocked: Vec<&str> = input
        .summary
        .outcomes
        .iter()
        .filter(|o| o.status == "blocked")
        .map(|o| o.title.as_str())
        .collect();
    if !blocked.is_empty() {
        steps.push(format!(
            "1. Gỡ chặn cho các việc đang dừng: {}.",
            blocked.join(", ")
        ));
    }
    steps.push(format!(
        "{}. Phê duyệt nội dung/kế hoạch đã soạn và tiến hành triển khai theo lịch.",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. Kết nối các nguồn dữ liệu còn thiếu (GA4, Search Console, Meta, LinkedIn) để lượt sau có số liệu thật.",
        steps.len() + 1
    ));
    steps.push(format!(
        "{}. Đặt lịch đo kết quả theo KPI đã chốt và giao cho Analytics tổng hợp.",
        steps.len() + 1
    ));
    steps.join("\n")
}

fn annex_section(outcomes: &[TaskOutcome]) -> String {
    let mut lines = Vec::new();
    for o in outcomes {
        lines.push(format!("- **{}** — {}", o.title, o.status));
        if !o.artifact_ids.is_empty() {
            lines.push(format!("  - Tài sản: {}", o.artifact_ids.join(", ")));
        }
        if let Some(ref run) = o.run {
            lines.push(format!(
                "  - Lượt chạy: {} · {} bước · dừng vì {}",
                run.run_id.as_deref().unwrap_or("không rõ"),
                run.steps,
                run.stop_reason
            ));
        }
    }
    if lines.is_empty() {
        "_Không có phụ lục._".to_string()
    } else {
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ma_db::Repos;

    #[test]
    fn composes_seven_section_report_and_persists_artifact() {
        let repos = Repos::open(":memory:", "test-secret-0123456789").unwrap();
        let company = repos.auth.create_company_standalone("Acme").unwrap();

        let summary = DispatchSummary {
            outcomes: vec![TaskOutcome {
                task_id: "t1".into(),
                title: "Keyword Research".into(),
                assignee_role: "market-research".into(),
                status: "done".into(),
                result_md:
                    "# Findings\nIdentified 40 high-intent B2B keywords from https://example.com."
                        .into(),
                artifact_ids: vec![],
                run: None,
                reason: None,
            }],
            completed: 1,
            blocked: 0,
            failed: 0,
        };
        let review = ReviewDecision {
            verdict: "pass".into(),
            issues: vec![],
            note_md: "Passed.".into(),
        };
        let input = BuildReportInput {
            company_id: &company.id,
            conversation_id: None,
            title: "Q4 SEO Campaign",
            brief: "Increase trial sign-ups",
            summary: &summary,
            review: &review,
            cost_usd: 0.0425,
        };
        let md = compose_report(&repos, &input);
        assert!(md.contains("## 1. Tóm tắt điều hành"));
        assert!(md.contains("## 7. Phụ lục"));
        assert!(md.contains("0.0425 USD"));

        let saved = persist_report(&repos, &input, md).unwrap();
        assert!(!saved.artifact_id.is_empty());
    }

    #[test]
    fn treats_review_tasks_as_completed_and_labels_unstarted_tasks_cleanly() {
        let repos = Repos::open(":memory:", "test-secret-0123456789").unwrap();
        let company = repos.auth.create_company_standalone("Acme").unwrap();

        let summary = DispatchSummary {
            outcomes: vec![
                TaskOutcome {
                    task_id: "t1".into(),
                    title: "Draft Blog Post".into(),
                    assignee_role: "content-writer".into(),
                    status: "review".into(),
                    result_md: "Bài viết hoàn chỉnh về giải pháp B2B.".into(),
                    artifact_ids: vec![],
                    run: None,
                    reason: None,
                },
                TaskOutcome {
                    task_id: "t2".into(),
                    title: "Unstarted Audit".into(),
                    assignee_role: "seo-technical".into(),
                    status: "assigned".into(),
                    result_md: String::new(),
                    artifact_ids: vec![],
                    run: None,
                    reason: Some(String::new()),
                },
            ],
            completed: 1,
            blocked: 0,
            failed: 0,
        };
        let review = ReviewDecision {
            verdict: "pass".into(),
            issues: vec![],
            note_md: String::new(),
        };
        let input = BuildReportInput {
            company_id: &company.id,
            conversation_id: None,
            title: "B2B Campaign",
            brief: "Launch B2B campaign",
            summary: &summary,
            review: &review,
            cost_usd: 0.01,
        };
        let md = compose_report(&repos, &input);
        assert!(md.contains("Đã hoàn thành **1/2** công việc, còn **1** việc chưa xong."));
        assert!(md.contains("### 📝 Draft Blog Post"));
        assert!(md.contains("### ⏳ Unstarted Audit"));
        assert!(md.contains("chưa được thực thi"));
        assert!(!md.contains("(assigned) — \n"));
    }
}
