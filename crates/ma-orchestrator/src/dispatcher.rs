//! Parallel DAG task dispatcher bounded by `max_parallel_tasks`.
//!
//! Executes specialist tasks in topological waves:
//! 1. Independent tasks run concurrently via `tokio::spawn` bounded by a `Semaphore`.
//! 2. Dependent tasks wait for all upstream tasks to finish with `'done'` and receive
//!    summarized upstream outputs as context.
//! 3. A failed or blocked task never aborts unrelated branches; only downstream
//!    dependents of the failed task are marked `'blocked'`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use ma_llm::outbound::LlmClient as Client;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Semaphore;

use ma_core::{truncate_str, AppResult};
use ma_db::repos::work::UpdateTaskPatch;
use ma_db::Repos;
use ma_llm::{LlmMessage, OrchestratorLimits};
use ma_runtime::{run_agent, AgentRunInput, AgentRunResult};
use ma_tools::ToolRegistry;

use crate::deliverables::{deliverable_prompt_template, DeliverableSpec};
use crate::events::EventBus;
use crate::planner::PlanResult;

/// Token usage snapshot embedded in a [`TaskRunSummary`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunUsageSummary {
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
}

/// Condensed run telemetry captured on a [`TaskOutcome`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRunSummary {
    pub run_id: Option<String>,
    pub steps: i64,
    pub stop_reason: String,
    pub usage: RunUsageSummary,
}

impl From<&AgentRunResult> for TaskRunSummary {
    fn from(r: &AgentRunResult) -> Self {
        Self {
            run_id: Some(r.run_id.clone()),
            steps: r.steps,
            stop_reason: r.stop_reason.clone(),
            usage: RunUsageSummary {
                tokens_in: r.tokens_in,
                tokens_out: r.tokens_out,
                cost_usd: r.cost_usd,
            },
        }
    }
}

/// Outcome recorded for a single planned task after DAG dispatch.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskOutcome {
    pub task_id: String,
    pub title: String,
    pub assignee_role: String,
    pub status: String,
    pub result_md: String,
    pub artifact_ids: Vec<String>,
    pub run: Option<TaskRunSummary>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Aggregated result of executing all tasks in a conversation's plan.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DispatchSummary {
    pub outcomes: Vec<TaskOutcome>,
    pub completed: usize,
    pub blocked: usize,
    pub failed: usize,
}

/// Input arguments for [`dispatch_plan`].
pub struct DispatchPlanInput {
    pub actor_user_id: Option<String>,
    pub company_id: String,
    pub conversation_id: Option<String>,
    pub plan: PlanResult,
    pub limits: OrchestratorLimits,
}

/// Executes all tasks in `input.plan` following dependency order and concurrency limits.
///
/// Tasks are keyed by persisted `task.id` when available (falling back to `title` for
/// in-memory unit tests), preventing duplicate titles from colliding and skipping tasks
/// that already finished (`done` / `review`) with non-empty output when resuming a plan.
pub async fn dispatch_plan(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    events: &EventBus,
    input: DispatchPlanInput,
) -> AppResult<DispatchSummary> {
    let task_key = |t: &crate::planner::PlannedTask| -> String {
        if !t.id.is_empty() {
            t.id.clone()
        } else {
            t.title.clone()
        }
    };

    let company_tasks = repos.work.list_tasks(
        &input.company_id,
        None,
        input.conversation_id.as_deref(),
        200,
    )?;
    let db_by_id: HashMap<String, ma_db::TaskRecord> = company_tasks
        .iter()
        .map(|t| (t.id.clone(), t.clone()))
        .collect();
    let mut db_id_by_title: HashMap<String, String> = HashMap::new();
    for task in &company_tasks {
        db_id_by_title
            .entry(task.title.clone())
            .or_insert_with(|| task.id.clone());
    }

    let mut ordered_keys: Vec<String> = Vec::with_capacity(input.plan.tasks.len());
    let mut by_key: HashMap<String, crate::planner::PlannedTask> = HashMap::new();
    let mut keys_by_title: HashMap<String, Vec<String>> = HashMap::new();
    let mut task_id_by_key: HashMap<String, String> = HashMap::new();
    let mut outcomes: HashMap<String, TaskOutcome> = HashMap::new();
    let mut remaining: HashSet<String> = HashSet::new();

    for task in &input.plan.tasks {
        let key = task_key(task);
        if by_key.contains_key(&key) {
            continue;
        }
        ordered_keys.push(key.clone());
        keys_by_title
            .entry(task.title.clone())
            .or_default()
            .push(key.clone());

        let persisted_id = if !task.id.is_empty() && db_by_id.contains_key(&task.id) {
            Some(task.id.clone())
        } else {
            db_id_by_title.get(&task.title).cloned()
        };
        if let Some(ref pid) = persisted_id {
            task_id_by_key.insert(key.clone(), pid.clone());
        }

        // Preserve already-completed tasks when resuming a partially executed plan.
        if let Some(db_task) = persisted_id.as_deref().and_then(|id| db_by_id.get(id)) {
            let existing_md = db_task.result_md.as_deref().unwrap_or("").trim();
            if matches!(db_task.status.as_str(), "done" | "review") && !existing_md.is_empty() {
                let artifact_ids: Vec<String> = repos
                    .work
                    .list_artifacts(&input.company_id, Some(&db_task.id), 50)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.id)
                    .collect();
                outcomes.insert(
                    key.clone(),
                    TaskOutcome {
                        task_id: db_task.id.clone(),
                        title: db_task.title.clone(),
                        assignee_role: task.assignee_role.clone(),
                        status: db_task.status.clone(),
                        result_md: existing_md.to_string(),
                        artifact_ids,
                        run: None,
                        reason: None,
                    },
                );
                by_key.insert(key, task.clone());
                continue;
            }
        }

        remaining.insert(key.clone());
        by_key.insert(key, task.clone());
    }

    let dep_outcome = |dep: &str, outcomes: &HashMap<String, TaskOutcome>| -> Option<TaskOutcome> {
        if let Some(o) = outcomes.get(dep) {
            return Some(o.clone());
        }
        keys_by_title.get(dep).and_then(|keys| {
            keys.iter()
                .filter_map(|k| outcomes.get(k))
                .find(|o| matches!(o.status.as_str(), "done" | "review"))
                .or_else(|| keys.iter().filter_map(|k| outcomes.get(k)).next())
                .cloned()
        })
    };

    let max_parallel = input.limits.max_parallel_tasks.max(1);
    let semaphore = Arc::new(Semaphore::new(max_parallel));

    while !remaining.is_empty() {
        let ready: Vec<String> = remaining
            .iter()
            .filter(|key| {
                by_key
                    .get(*key)
                    .map(|task| {
                        task.depends_on.iter().all(|dep| {
                            dep_outcome(dep, &outcomes)
                                .map(|o| matches!(o.status.as_str(), "done" | "review"))
                                .unwrap_or(false)
                        })
                    })
                    .unwrap_or(false)
            })
            .cloned()
            .collect();

        if ready.is_empty() {
            // Remaining tasks cannot run because an upstream dependency failed or was blocked.
            let leftover: Vec<String> = remaining.drain().collect();
            for key in leftover {
                let task = by_key.get(&key);
                let title = task.map(|t| t.title.clone()).unwrap_or_else(|| key.clone());
                let failed_dep = task.and_then(|t| {
                    t.depends_on
                        .iter()
                        .find(|d| {
                            dep_outcome(d, &outcomes)
                                .map(|o| !matches!(o.status.as_str(), "done" | "review"))
                                .unwrap_or(true)
                        })
                        .cloned()
                });
                let reason = match failed_dep {
                    Some(dep) => format!(
                        "Upstream task \"{dep}\" did not finish, so this task could not run."
                    ),
                    None => {
                        "Cannot run because required dependencies did not complete.".to_string()
                    }
                };
                let task_id = task_id_by_key.get(&key).cloned();
                let role = task
                    .map(|t| t.assignee_role.clone())
                    .unwrap_or_else(|| "marketing-leader".to_string());
                let outcome = make_blocked_outcome(
                    repos,
                    &input.company_id,
                    task_id.as_deref(),
                    &title,
                    &role,
                    &reason,
                );
                if let Some(ref tid) = task_id {
                    if let Ok(msg) = repos.work.add_agent_message(
                        &input.company_id,
                        &role,
                        "marketing-leader",
                        Some(tid),
                        "blocker",
                        &build_handoff_message(&outcome),
                    ) {
                        publish_agent_message(
                            events,
                            &input.company_id,
                            input.conversation_id.as_deref(),
                            &msg,
                        );
                    }
                }
                publish_outcome(
                    events,
                    &input.company_id,
                    input.conversation_id.as_deref(),
                    &outcome,
                );
                outcomes.insert(key, outcome);
            }
            break;
        }

        let batch: Vec<String> = ready.into_iter().take(max_parallel).collect();
        let mut handles = Vec::with_capacity(batch.len());

        for key in &batch {
            remaining.remove(key);
            let task = match by_key.get(key) {
                Some(t) => t.clone(),
                None => continue,
            };
            let dep_outcomes: Vec<TaskOutcome> = task
                .depends_on
                .iter()
                .filter_map(|d| dep_outcome(d, &outcomes))
                .collect();
            let task_id = task_id_by_key.get(key).cloned();

            let repos_c = repos.clone();
            let tools_c = tools.clone();
            let client_c = client.clone();
            let events_c = events.clone();
            let sem_c = semaphore.clone();
            let company_id = input.company_id.clone();
            let conversation_id = input.conversation_id.clone();
            let actor_user_id = input.actor_user_id.clone();
            let limits = input.limits.clone();
            let key_c = key.clone();
            let title_c = task.title.clone();

            handles.push(tokio::spawn(async move {
                let _permit = sem_c.acquire_owned().await.ok();
                let outcome = execute_single_task(
                    &repos_c,
                    &tools_c,
                    &client_c,
                    &events_c,
                    &company_id,
                    conversation_id.as_deref(),
                    actor_user_id.as_deref(),
                    task_id.as_deref(),
                    &title_c,
                    &task.assignee_role,
                    &dep_outcomes,
                    &limits,
                )
                .await;
                publish_outcome(&events_c, &company_id, conversation_id.as_deref(), &outcome);
                (key_c, outcome)
            }));
        }

        for h in handles {
            if let Ok((key, outcome)) = h.await {
                outcomes.insert(key, outcome);
            }
        }
    }

    let ordered_outcomes: Vec<TaskOutcome> = ordered_keys
        .iter()
        .filter_map(|key| outcomes.get(key).cloned())
        .collect();
    let completed = ordered_outcomes
        .iter()
        .filter(|o| matches!(o.status.as_str(), "done" | "review"))
        .count();
    let blocked = ordered_outcomes
        .iter()
        .filter(|o| o.status == "blocked")
        .count();
    let failed = ordered_outcomes
        .iter()
        .filter(|o| o.status == "failed" || o.status == "cancelled")
        .count();

    Ok(DispatchSummary {
        outcomes: ordered_outcomes,
        completed,
        blocked,
        failed,
    })
}

/// Runs a single specialist task end-to-end and returns its [`TaskOutcome`].
#[allow(clippy::too_many_arguments)]
pub async fn execute_single_task(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    actor_user_id: Option<&str>,
    task_id: Option<&str>,
    title: &str,
    assignee_role: &str,
    dependency_outcomes: &[TaskOutcome],
    limits: &OrchestratorLimits,
) -> TaskOutcome {
    let started = Instant::now();
    if let Some(tid) = task_id {
        let _ = repos.work.update_task(
            tid,
            company_id,
            UpdateTaskPatch {
                status: Some("in_progress".to_string()),
                ..Default::default()
            },
        );
        let _ = repos.work.add_task_event(
            tid,
            company_id,
            "started",
            Some(json!({ "role": assignee_role })),
        );
        events.emit(
            "task.updated",
            company_id,
            json!({
                "conversationId": conversation_id,
                "taskId": tid,
                "title": title,
                "assigneeRole": assignee_role,
                "status": "in_progress",
            }),
        );
    }
    if conversation_id.is_some() {
        events.emit(
            "agent.started",
            company_id,
            json!({
                "conversationId": conversation_id,
                "taskId": task_id,
                "title": title,
                "assigneeRole": assignee_role,
            }),
        );
    }

    let resolved_agent = match repos.team.resolve_agent(company_id, assignee_role) {
        Ok(a) => a,
        Err(err) => {
            return record_task_failure(
                repos,
                events,
                company_id,
                conversation_id,
                task_id,
                title,
                assignee_role,
                &err.to_string(),
            );
        }
    };

    let mut prompt = build_task_brief(repos, company_id, task_id, title, assignee_role);
    if let Some(dep_ctx) = compose_dependency_context(dependency_outcomes) {
        prompt.push_str("\n\n## Upstream Task Results\n");
        prompt.push_str(&dep_ctx);
    }

    let observer = events.runtime_observer(
        company_id.to_string(),
        conversation_id.map(str::to_string),
        resolved_agent.agent_def.id.clone(),
    );

    let run_res = run_agent(
        repos,
        tools,
        client,
        AgentRunInput {
            company_id: company_id.to_string(),
            actor_user_id: actor_user_id.map(str::to_string),
            conversation_id: conversation_id.map(str::to_string),
            task_id: task_id.map(str::to_string),
            agent: resolved_agent,
            initial_messages: vec![LlmMessage::text("user", prompt)],
            allow_tools: true,
            max_steps: Some(limits.max_steps_per_run),
            limits: Some(limits.clone()),
            call_depth: 0,
            read_only_tools: false,
        },
        Some(observer),
    )
    .await;

    match run_res {
        Ok(run) => {
            let stored =
                task_id.and_then(|tid| repos.work.find_task(company_id, tid).ok().flatten());
            let stored_status = stored.as_ref().map(|t| t.status.as_str());
            let status = task_status_for_run(&run.stop_reason, stored_status);
            let explicit_blocker = matches!(stored_status, Some("blocked" | "cancelled"));
            let artifact_ids: Vec<String> = match task_id {
                Some(tid) => repos
                    .work
                    .list_artifacts(company_id, Some(tid), 50)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| a.id)
                    .collect(),
                None => run.published_artifact_ids.clone(),
            };
            let result_md = if explicit_blocker {
                stored
                    .as_ref()
                    .and_then(|t| t.result_md.clone())
                    .unwrap_or_else(|| run.output.clone())
            } else if !run.output.trim().is_empty() {
                run.output.clone()
            } else {
                format!("Stopped ({})", run.stop_reason)
            };
            let reason = if status == "done" {
                None
            } else {
                Some(result_md.clone())
            };

            let outcome = TaskOutcome {
                task_id: task_id.unwrap_or("").to_string(),
                title: title.to_string(),
                assignee_role: assignee_role.to_string(),
                status: status.to_string(),
                result_md: result_md.clone(),
                artifact_ids: artifact_ids.clone(),
                run: Some(TaskRunSummary::from(&run)),
                reason,
            };

            if let Some(tid) = task_id {
                let _ = repos.work.update_task(
                    tid,
                    company_id,
                    UpdateTaskPatch {
                        status: Some(status.to_string()),
                        result_md: Some(Some(result_md)),
                        ..Default::default()
                    },
                );
                if matches!(status, "review" | "blocked") {
                    let _ = repos
                        .notifications
                        .observe_task_attention(company_id, tid, title, status);
                }
                let _ = repos.work.add_task_event(
                    tid,
                    company_id,
                    "finished",
                    Some(json!({
                        "status": status,
                        "steps": run.steps,
                        "stopReason": run.stop_reason,
                        "latencyMs": started.elapsed().as_millis() as i64,
                    })),
                );
                if run.stop_reason != "blocked" {
                    if let Ok(msg) = repos.work.add_agent_message(
                        company_id,
                        assignee_role,
                        "marketing-leader",
                        Some(tid),
                        if status == "done" {
                            "handoff"
                        } else {
                            "blocker"
                        },
                        &build_handoff_message(&outcome),
                    ) {
                        publish_agent_message(events, company_id, conversation_id, &msg);
                    }
                }
            }

            if !artifact_ids.is_empty() && conversation_id.is_some() {
                events.emit(
                    "artifact.created",
                    company_id,
                    json!({
                        "conversationId": conversation_id,
                        "taskId": task_id,
                        "artifactIds": artifact_ids,
                        "agentRole": assignee_role,
                    }),
                );
            }
            outcome
        }
        Err(err) => record_task_failure(
            repos,
            events,
            company_id,
            conversation_id,
            task_id,
            title,
            assignee_role,
            &err.to_string(),
        ),
    }
}

/// Maps an agent run's stop reason and any explicit persisted task status to the final task status.
pub fn task_status_for_run(stop_reason: &str, stored_status: Option<&str>) -> &'static str {
    if matches!(stored_status, Some("cancelled")) {
        return "cancelled";
    }
    if matches!(stored_status, Some("blocked")) {
        return "blocked";
    }
    match stop_reason {
        "completed" | "stop" | "end_turn" | "stop_sequence" => "done",
        "blocked" | "budget" | "max_steps" => "blocked",
        _ => "failed",
    }
}

/// Formats completed upstream task outputs into bounded dependency context for downstream agents.
pub fn compose_dependency_context(outcomes: &[TaskOutcome]) -> Option<String> {
    let blocks: Vec<String> = outcomes
        .iter()
        .filter(|o| !o.result_md.trim().is_empty())
        .map(|o| {
            format!(
                "### Upstream result: {} ({})\n{}",
                o.title,
                o.assignee_role,
                truncate_str(o.result_md.trim(), 4_000)
            )
        })
        .collect();
    if blocks.is_empty() {
        None
    } else {
        Some(blocks.join("\n\n"))
    }
}

/// Formats an inter-agent handoff or blocker message persisted to `agent_messages`.
pub fn build_handoff_message(outcome: &TaskOutcome) -> String {
    let mut lines = vec![
        format!(
            "Task handoff \"{}\" — status: {}",
            outcome.title, outcome.status
        ),
        String::new(),
        truncate_str(outcome.result_md.trim(), 3_000),
    ];
    if !outcome.artifact_ids.is_empty() {
        lines.push(String::new());
        lines.push(format!("Artifacts: {}", outcome.artifact_ids.join(", ")));
    }
    if let Some(ref run) = outcome.run {
        lines.push(String::new());
        lines.push(format!(
            "Cost: {:.4} USD · {} tokens · {} steps",
            run.usage.cost_usd,
            run.usage.tokens_in + run.usage.tokens_out,
            run.steps
        ));
    }
    lines.join("\n")
}

fn build_task_brief(
    repos: &Repos,
    company_id: &str,
    task_id: Option<&str>,
    fallback_title: &str,
    assignee_role: &str,
) -> String {
    let Some(tid) = task_id else {
        let spec = DeliverableSpec::parse(None, fallback_title, assignee_role);
        return format!("{fallback_title}\n\n{}", deliverable_prompt_template(&spec));
    };
    let Ok(Some(task)) = repos.work.find_task(company_id, tid) else {
        let spec = DeliverableSpec::parse(None, fallback_title, assignee_role);
        return format!("{fallback_title}\n\n{}", deliverable_prompt_template(&spec));
    };
    let spec = DeliverableSpec::parse(task.deliverable_spec.as_deref(), &task.title, assignee_role);
    let mut parts = vec![format!("### {}", task.title), String::new(), task.brief_md];
    parts.push(String::new());
    parts.push(deliverable_prompt_template(&spec));
    if let Some(dl) = task.deadline.filter(|s| !s.trim().is_empty()) {
        parts.push(String::new());
        parts.push(format!("**Deadline:** {dl}"));
    }
    let task_events = repos
        .work
        .list_task_events(company_id, tid)
        .unwrap_or_default();

    // Inject chronological user clarifications supplied to unblock this task.
    let clarifications: Vec<String> = task_events
        .iter()
        .filter(|ev| ev.kind == "user_clarification")
        .filter_map(|ev| {
            let payload: serde_json::Value =
                serde_json::from_str(ev.payload_json.as_deref()?).ok()?;
            payload
                .get("answer")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|ans| format!("- {}", truncate_str(ans, 2_000)))
        })
        .collect();
    if !clarifications.is_empty() {
        parts.push(String::new());
        parts.push(format!(
            "## User Clarifications Provided\n{}",
            clarifications.join("\n")
        ));
    }

    // Inject recent prior peer/leader Q&A so resumed or revised runs avoid re-asking answered items.
    if let Ok(agent_msgs) = repos.work.list_agent_messages_for_task(company_id, tid) {
        let qa_lines: Vec<String> = agent_msgs
            .iter()
            .filter(|m| matches!(m.kind.as_str(), "request" | "reply"))
            .rev()
            .take(6)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .map(|m| {
                format!(
                    "- **{} → {} ({})**: {}",
                    m.from_agent,
                    m.to_agent,
                    m.kind,
                    truncate_str(m.content_md.trim(), 800)
                )
            })
            .collect();
        if !qa_lines.is_empty() {
            parts.push(String::new());
            parts.push(format!("## Prior Team Q&A\n{}", qa_lines.join("\n")));
        }
    }

    if task.revision_count > 0 {
        let latest_feedback = task_events.into_iter().rev().find_map(|ev| {
            if ev.kind != "reviewed" {
                return None;
            }
            let payload: serde_json::Value =
                serde_json::from_str(ev.payload_json.as_deref()?).ok()?;
            if payload.get("decision").and_then(|v| v.as_str()) != Some("request_changes") {
                return None;
            }
            payload
                .get("note")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        });
        if let Some(note) = latest_feedback {
            parts.push(String::new());
            parts.push(format!(
                "## Revision Feedback (Round {})\n{}",
                task.revision_count, note
            ));
        }
        if let Some(prev) = task
            .result_md
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            parts.push(String::new());
            parts.push(format!(
                "## Previous Output (to revise)\n{}",
                truncate_str(prev, 3_000)
            ));
        }
    }
    parts.join("\n")
}

/// Loads completed upstream [`TaskOutcome`] records for all `depends_on` edges of `task_id`.
pub fn load_completed_dependency_outcomes(
    repos: &Repos,
    company_id: &str,
    task_id: &str,
) -> Vec<TaskOutcome> {
    let Ok((deps, _)) = repos.work.list_task_edges_scoped(company_id, task_id) else {
        return Vec::new();
    };
    if deps.is_empty() {
        return Vec::new();
    }
    let role_by_def: HashMap<String, String> = repos
        .team
        .list_agent_defs()
        .unwrap_or_default()
        .into_iter()
        .map(|d| (d.id, d.role))
        .collect();
    let mut out = Vec::new();
    for dep_id in deps {
        let Ok(Some(dep)) = repos.work.find_task(company_id, &dep_id) else {
            continue;
        };
        if dep.status != "done" {
            continue;
        }
        let role = dep
            .assignee_agent_def_id
            .as_deref()
            .and_then(|id| role_by_def.get(id))
            .cloned()
            .unwrap_or_else(|| "marketing-leader".to_string());
        let artifact_ids: Vec<String> = repos
            .work
            .list_artifacts(company_id, Some(&dep.id), 50)
            .unwrap_or_default()
            .into_iter()
            .map(|a| a.id)
            .collect();
        out.push(TaskOutcome {
            task_id: dep.id,
            title: dep.title,
            assignee_role: role,
            status: dep.status,
            result_md: dep.result_md.unwrap_or_default(),
            artifact_ids,
            run: None,
            reason: None,
        });
    }
    out
}

/// Returns `true` when `task_id`'s latest `blocked` event came directly from an `agent_escalate`
/// call waiting on its own user clarification rather than an upstream dependency cascade.
fn is_directly_escalated_blocker(repos: &Repos, company_id: &str, task_id: &str) -> bool {
    let Ok(events) = repos.work.list_task_events(company_id, task_id) else {
        return false;
    };
    let Some(latest_blocked) = events.iter().rev().find(|ev| ev.kind == "blocked") else {
        return false;
    };
    let Some(payload_str) = latest_blocked.payload_json.as_deref() else {
        return false;
    };
    serde_json::from_str::<serde_json::Value>(payload_str)
        .ok()
        .and_then(|v| v.get("source").and_then(|s| s.as_str()).map(str::to_string))
        .map(|src| src == "agent_escalate")
        .unwrap_or(false)
}

/// Counts downstream tasks currently in `'blocked'` status waiting on `root_task_id` (excluding
/// tasks directly blocked on their own unanswered `agent_escalate` questions).
pub fn count_resumable_dependents(repos: &Repos, company_id: &str, root_task_id: &str) -> usize {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(root_task_id.to_string());
    queue.push_back(root_task_id.to_string());
    let mut count = 0usize;

    while let Some(curr) = queue.pop_front() {
        let Ok((_, blocks)) = repos.work.list_task_edges_scoped(company_id, &curr) else {
            continue;
        };
        for dst_id in blocks {
            if !visited.insert(dst_id.clone()) {
                continue;
            }
            if let Ok(Some(dst)) = repos.work.find_task(company_id, &dst_id) {
                if dst.status == "blocked"
                    && !is_directly_escalated_blocker(repos, company_id, &dst.id)
                {
                    count += 1;
                    queue.push_back(dst.id);
                }
            }
        }
    }
    count
}

/// Resumes downstream `'blocked'` tasks whose upstream dependencies have all finished `'done'`,
/// cascading wave-by-wave under `limits.max_parallel_tasks`.
#[allow(clippy::too_many_arguments)]
pub async fn resume_unblocked_dependents(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    events: &EventBus,
    company_id: &str,
    completed_task_id: &str,
    actor_user_id: Option<&str>,
    limits: &OrchestratorLimits,
) -> AppResult<Vec<TaskOutcome>> {
    let role_by_def: HashMap<String, String> = repos
        .team
        .list_agent_defs()?
        .into_iter()
        .map(|d| (d.id, d.role))
        .collect();
    let max_parallel = limits.max_parallel_tasks.max(1);
    let semaphore = Arc::new(Semaphore::new(max_parallel));

    let mut frontier: Vec<String> = vec![completed_task_id.to_string()];
    let mut dispatched: HashSet<String> = HashSet::new();
    dispatched.insert(completed_task_id.to_string());
    let mut resumed_outcomes = Vec::new();

    while !frontier.is_empty() {
        let mut ready_tasks = Vec::new();
        for src_id in frontier.drain(..) {
            let Ok((_, blocks)) = repos.work.list_task_edges_scoped(company_id, &src_id) else {
                continue;
            };
            for dst_id in blocks {
                if dispatched.contains(&dst_id) {
                    continue;
                }
                let Ok(Some(dst)) = repos.work.find_task(company_id, &dst_id) else {
                    continue;
                };
                if dst.status != "blocked"
                    || is_directly_escalated_blocker(repos, company_id, &dst.id)
                {
                    continue;
                }
                let Ok((deps, _)) = repos.work.list_task_edges_scoped(company_id, &dst.id) else {
                    continue;
                };
                let all_deps_done = deps.iter().all(|dep_id| {
                    repos
                        .work
                        .find_task(company_id, dep_id)
                        .ok()
                        .flatten()
                        .map(|t| t.status == "done")
                        .unwrap_or(false)
                });
                if all_deps_done {
                    dispatched.insert(dst.id.clone());
                    ready_tasks.push(dst);
                }
            }
        }

        if ready_tasks.is_empty() {
            break;
        }

        let mut handles = Vec::with_capacity(ready_tasks.len());
        for dst in ready_tasks {
            let role = dst
                .assignee_agent_def_id
                .as_deref()
                .and_then(|id| role_by_def.get(id))
                .cloned()
                .unwrap_or_else(|| "marketing-leader".to_string());
            let dep_outcomes = load_completed_dependency_outcomes(repos, company_id, &dst.id);

            let repos_c = repos.clone();
            let tools_c = tools.clone();
            let client_c = client.clone();
            let events_c = events.clone();
            let sem_c = semaphore.clone();
            let cid = company_id.to_string();
            let actor = actor_user_id.map(str::to_string);
            let lim = limits.clone();
            let conv_id = dst.conversation_id.clone();
            let tid = dst.id.clone();
            let title = dst.title.clone();

            handles.push(tokio::spawn(async move {
                let _permit = sem_c.acquire_owned().await.ok();
                let outcome = execute_single_task(
                    &repos_c,
                    &tools_c,
                    &client_c,
                    &events_c,
                    &cid,
                    conv_id.as_deref(),
                    actor.as_deref(),
                    Some(&tid),
                    &title,
                    &role,
                    &dep_outcomes,
                    &lim,
                )
                .await;
                publish_outcome(&events_c, &cid, conv_id.as_deref(), &outcome);
                outcome
            }));
        }

        for h in handles {
            if let Ok(outcome) = h.await {
                if outcome.status == "done" && !outcome.task_id.is_empty() {
                    frontier.push(outcome.task_id.clone());
                }
                resumed_outcomes.push(outcome);
            }
        }
    }

    Ok(resumed_outcomes)
}

fn make_blocked_outcome(
    repos: &Repos,
    company_id: &str,
    task_id: Option<&str>,
    title: &str,
    role: &str,
    reason: &str,
) -> TaskOutcome {
    if let Some(tid) = task_id {
        let _ = repos.work.update_task(
            tid,
            company_id,
            UpdateTaskPatch {
                status: Some("blocked".to_string()),
                result_md: Some(Some(reason.to_string())),
                ..Default::default()
            },
        );
        let _ = repos.work.add_task_event(
            tid,
            company_id,
            "blocked",
            Some(json!({ "reason": reason })),
        );
        let _ = repos
            .notifications
            .observe_task_attention(company_id, tid, title, "blocked");
    }
    TaskOutcome {
        task_id: task_id.unwrap_or("").to_string(),
        title: title.to_string(),
        assignee_role: role.to_string(),
        status: "blocked".to_string(),
        result_md: reason.to_string(),
        artifact_ids: Vec::new(),
        run: None,
        reason: Some(reason.to_string()),
    }
}

#[allow(clippy::too_many_arguments)]
fn record_task_failure(
    repos: &Repos,
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    task_id: Option<&str>,
    title: &str,
    assignee_role: &str,
    err_msg: &str,
) -> TaskOutcome {
    let stored = task_id.and_then(|tid| repos.work.find_task(company_id, tid).ok().flatten());
    let status = match stored.as_ref().map(|t| t.status.as_str()) {
        Some("cancelled") => "cancelled",
        Some("blocked") => "blocked",
        _ => "failed",
    };
    let result_md = if matches!(status, "cancelled" | "blocked") {
        stored
            .as_ref()
            .and_then(|t| t.result_md.clone())
            .unwrap_or_else(|| format!("Error: {err_msg}"))
    } else {
        format!("Error: {err_msg}")
    };
    if let Some(tid) = task_id {
        if stored.is_some() {
            let _ = repos.work.update_task(
                tid,
                company_id,
                UpdateTaskPatch {
                    status: Some(status.to_string()),
                    result_md: Some(Some(result_md.clone())),
                    ..Default::default()
                },
            );
            let _ = repos.work.add_task_event(
                tid,
                company_id,
                "error",
                Some(json!({ "message": err_msg })),
            );
            if let Ok(blocker) = repos.work.add_agent_message(
                company_id,
                assignee_role,
                "marketing-leader",
                Some(tid),
                "blocker",
                &format!("Task \"{title}\" failed.\n\nError: {err_msg}"),
            ) {
                publish_agent_message(events, company_id, conversation_id, &blocker);
            }
        }
    }
    TaskOutcome {
        task_id: task_id.unwrap_or("").to_string(),
        title: title.to_string(),
        assignee_role: assignee_role.to_string(),
        status: status.to_string(),
        result_md,
        artifact_ids: Vec::new(),
        run: None,
        reason: Some(err_msg.to_string()),
    }
}

fn publish_outcome(
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    outcome: &TaskOutcome,
) {
    events.emit(
        "task.updated",
        company_id,
        json!({
            "conversationId": conversation_id,
            "taskId": outcome.task_id,
            "title": outcome.title,
            "assigneeRole": outcome.assignee_role,
            "status": outcome.status,
            "reason": outcome.reason,
        }),
    );
}

fn publish_agent_message(
    events: &EventBus,
    company_id: &str,
    conversation_id: Option<&str>,
    msg: &ma_db::AgentMessageRecord,
) {
    let mut payload = json!({
        "messageId": msg.id,
        "createdAt": msg.created_at,
        "from": msg.from_agent,
        "to": msg.to_agent,
        "kind": msg.kind,
        "taskId": msg.task_id,
    });
    if let (Some(obj), Some(cid)) = (payload.as_object_mut(), conversation_id) {
        obj.insert("conversationId".to_string(), json!(cid));
    }
    events.emit("agent.message", company_id, payload);
}
