//! ReviewGate: deterministic mechanical and source-evidence checks plus leader judgment.
//!
//! Mechanical checks catch failed/blocked tasks and empty deliverables without spending
//! tokens. Only non-blocking major/minor warnings are escalated to the Marketing Leader
//! for a `PASS` / `REVISE` judgment, with a deterministic pass-with-warnings fallback if
//! the model call fails.

use ma_llm::outbound::LlmClient as Client;
use regex::Regex;
use serde::{Deserialize, Serialize};

use ma_db::Repos;
use ma_llm::{LlmMessage, OrchestratorLimits};
use ma_runtime::{run_agent, AgentRunInput};
use ma_tools::ToolRegistry;

use crate::dispatcher::DispatchSummary;
use crate::events::EventBus;

/// Single quality finding produced by [`mechanical_checks`] or [`source_checks`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewIssue {
    pub kind: &'static str,
    pub severity: &'static str,
    pub task_title: String,
    pub detail: String,
}

/// Quality review verdict returned after plan execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewDecision {
    pub verdict: String,
    pub issues: Vec<String>,
    pub note_md: String,
}

/// Runs deterministic mechanical checks for blocked, failed, or empty task deliverables.
pub fn mechanical_checks(summary: &DispatchSummary) -> Vec<ReviewIssue> {
    let mut issues = Vec::new();
    for outcome in &summary.outcomes {
        if outcome.status == "blocked" {
            issues.push(ReviewIssue {
                kind: "blocked_task",
                severity: "major",
                task_title: outcome.title.clone(),
                detail: outcome
                    .reason
                    .clone()
                    .unwrap_or_else(|| "Task was blocked without a specific reason.".to_string()),
            });
            continue;
        }
        if outcome.status == "failed" || outcome.status == "cancelled" {
            issues.push(ReviewIssue {
                kind: "failed_task",
                severity: "blocker",
                task_title: outcome.title.clone(),
                detail: outcome
                    .reason
                    .clone()
                    .unwrap_or_else(|| "Task failed without a specific reason.".to_string()),
            });
            continue;
        }
        if outcome.artifact_ids.is_empty() && outcome.result_md.trim().chars().count() < 120 {
            issues.push(ReviewIssue {
                kind: "missing_artifact",
                severity: "major",
                task_title: outcome.title.clone(),
                detail:
                    "Task reported completion without artifacts and with an overly short result."
                        .to_string(),
            });
        }
    }
    issues
}

/// Returns `true` if `text` cites at least one concrete URL, KB path, or analytics tool source.
pub fn has_source_evidence(text: &str) -> bool {
    let patterns = [
        r"(?i)https?://\S+",
        r"(?i)`?[0-9]{2}-[a-z0-9-]+/[a-z0-9./-]+\.md`?",
        r"(?i)(nguồn|source)\s*:",
        r"(?i)(theo|from)\s+(ga4|gsc|google search console|search console|meta|linkedin)",
        r"(?i)gsc\.query|ga4\.report|kb[._]search|web[._]scrape|web[._]search",
    ];
    patterns
        .iter()
        .any(|pat| Regex::new(pat).map(|r| r.is_match(text)).unwrap_or(false))
}

/// Checks completed long-form task outputs for source attribution.
pub fn source_checks(summary: &DispatchSummary) -> Vec<ReviewIssue> {
    let mut issues = Vec::new();
    for outcome in &summary.outcomes {
        if outcome.status != "done" || outcome.result_md.trim().chars().count() < 200 {
            continue;
        }
        if !has_source_evidence(&outcome.result_md) {
            issues.push(ReviewIssue {
                kind: "no_sources",
                severity: "minor",
                task_title: outcome.title.clone(),
                detail: "Output does not cite any knowledge-base document or tool source."
                    .to_string(),
            });
        }
    }
    issues
}

/// Returns `(task_title, joined_issue_details)` for tasks with auto-recoverable quality issues
/// (`failed_task`, `missing_artifact`, `no_sources`).
///
/// Explicitly skips `'blocked'` and `'cancelled'` tasks so bounded ReviewGate auto-revisions
/// never spin on tasks waiting for human input.
pub fn recoverable_task_issues(summary: &DispatchSummary) -> Vec<(String, String)> {
    let blocked_or_cancelled: std::collections::HashSet<&str> = summary
        .outcomes
        .iter()
        .filter(|o| matches!(o.status.as_str(), "blocked" | "cancelled"))
        .map(|o| o.title.as_str())
        .collect();
    let mut grouped: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for issue in mechanical_checks(summary)
        .into_iter()
        .chain(source_checks(summary))
    {
        if blocked_or_cancelled.contains(issue.task_title.as_str()) {
            continue;
        }
        if matches!(
            issue.kind,
            "failed_task" | "missing_artifact" | "no_sources"
        ) {
            grouped
                .entry(issue.task_title)
                .or_default()
                .push(issue.detail);
        }
    }
    grouped
        .into_iter()
        .map(|(title, details)| (title, details.join(" ")))
        .collect()
}

/// Evaluates dispatch outcomes and produces a `pass` or `revise` [`ReviewDecision`].
#[allow(clippy::too_many_arguments)]
pub async fn review_outcomes(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    brief: &str,
    summary: &DispatchSummary,
    limits: &OrchestratorLimits,
) -> ReviewDecision {
    let mut issues = mechanical_checks(summary);
    issues.extend(source_checks(summary));

    if issues.iter().any(|i| i.severity == "blocker") {
        return ReviewDecision {
            verdict: "revise".to_string(),
            issues: issues.iter().map(describe_issue).collect(),
            note_md: build_review_note(
                &issues,
                "One or more tasks failed, so the final report cannot be approved yet.",
            ),
        };
    }

    if issues.is_empty() {
        return ReviewDecision {
            verdict: "pass".to_string(),
            issues: Vec::new(),
            note_md: "All tasks completed with deliverables and cited sources.".to_string(),
        };
    }

    match ask_leader_to_judge(
        repos,
        tools,
        client,
        events,
        company_id,
        conversation_id,
        brief,
        summary,
        &issues,
        limits,
    )
    .await
    {
        Ok(decision) => decision,
        Err(_) => ReviewDecision {
            verdict: "pass".to_string(),
            issues: issues.iter().map(describe_issue).collect(),
            note_md: build_review_note(
                &issues,
                "Approved with warnings (leader review model unavailable). Review the items below.",
            ),
        },
    }
}

#[allow(clippy::too_many_arguments)]
async fn ask_leader_to_judge(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    brief: &str,
    summary: &DispatchSummary,
    issues: &[ReviewIssue],
    limits: &OrchestratorLimits,
) -> ma_core::AppResult<ReviewDecision> {
    let leader = repos.team.resolve_agent(company_id, "marketing-leader")?;

    let outcomes_text: String = summary
        .outcomes
        .iter()
        .map(|o| {
            let run_info = o
                .run
                .as_ref()
                .map(|r| format!(" · {} steps · {:.4} USD", r.steps, r.usage.cost_usd))
                .unwrap_or_default();
            format!(
                "- {} ({}) — {}{}",
                o.title, o.assignee_role, o.status, run_info
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let issues_text: String = issues
        .iter()
        .map(|i| format!("- [{}] {}: {}", i.severity, i.task_title, i.detail))
        .collect::<Vec<_>>()
        .join("\n");

    let prompt = [
        "You are performing the QUALITY REVIEW step before compiling the user report.",
        "",
        "## Approved Brief",
        brief,
        "",
        "## Task Outcomes",
        &outcomes_text,
        "",
        "## Detected Issues",
        &issues_text,
        "",
        "## Your Decision",
        "Decide whether to PASS (proceed to final report) or REVISE.",
        "Only choose REVISE when issues prevent the output from meeting the approved goal.",
        "Reply strictly with:",
        "LINE 1: PASS or REVISE",
        "REST: brief rationale and exact fixes if REVISE.",
    ]
    .join("\n");

    let observer = events.runtime_observer(
        company_id.to_string(),
        conversation_id.map(str::to_string),
        leader.agent_def.id.clone(),
    );

    let run = run_agent(
        repos,
        tools,
        client,
        AgentRunInput {
            company_id: company_id.to_string(),
            actor_user_id: None,
            conversation_id: conversation_id.map(str::to_string),
            task_id: None,
            agent: leader,
            initial_messages: vec![LlmMessage::text("user", prompt)],
            allow_tools: false,
            max_steps: Some(3),
            limits: Some(limits.clone()),
            call_depth: 0,
            read_only_tools: false,
        },
        Some(observer),
    )
    .await?;

    let text = run.output.trim();
    let verdict = if text.to_ascii_uppercase().starts_with("REVISE") {
        "revise"
    } else {
        "pass"
    };
    Ok(ReviewDecision {
        verdict: verdict.to_string(),
        issues: issues.iter().map(describe_issue).collect(),
        note_md: if !text.is_empty() {
            text.to_string()
        } else {
            build_review_note(issues, "Leader provided no additional notes.")
        },
    })
}

fn describe_issue(issue: &ReviewIssue) -> String {
    let label = match issue.severity {
        "blocker" => "Blocker",
        "major" => "Major",
        _ => "Minor",
    };
    format!("[{label}] {}: {}", issue.task_title, issue.detail)
}

fn build_review_note(issues: &[ReviewIssue], headline: &str) -> String {
    let mut lines = vec![headline.to_string(), String::new()];
    for issue in issues {
        lines.push(format!("- {}", describe_issue(issue)));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dispatcher::TaskOutcome;

    #[test]
    fn mechanical_and_source_checks_detect_blockers_and_missing_sources() {
        let summary = DispatchSummary {
            outcomes: vec![
                TaskOutcome {
                    task_id: "t1".into(),
                    title: "SEO Audit".into(),
                    assignee_role: "seo-technical".into(),
                    status: "done".into(),
                    result_md: "Long audit findings without any URLs or citations repeated enough to exceed two hundred characters so that the source checker inspects it properly and emits a minor warning for missing evidence in the output.".into(),
                    artifact_ids: vec!["a1".into()],
                    run: None,
                    reason: None,
                },
                TaskOutcome {
                    task_id: "t2".into(),
                    title: "Ads Launch".into(),
                    assignee_role: "paid-media".into(),
                    status: "failed".into(),
                    result_md: "Error: token expired".into(),
                    artifact_ids: vec![],
                    run: None,
                    reason: Some("token expired".into()),
                },
            ],
            completed: 1,
            blocked: 0,
            failed: 1,
        };
        let mech = mechanical_checks(&summary);
        assert_eq!(mech.len(), 1);
        assert_eq!(mech[0].severity, "blocker");
        let src = source_checks(&summary);
        assert_eq!(src.len(), 1);
        assert_eq!(src[0].kind, "no_sources");
        assert!(has_source_evidence(
            "According to https://example.com/report"
        ));
    }
}
