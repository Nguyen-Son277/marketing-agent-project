//! Real inter-agent Q&A (`agent_ask`) and 2-tier blocker escalation (`agent_escalate`,
//! `blocker_report`) executed inside the agent runtime with strict recursion, read-only,
//! peer-round, and unified task-budget guardrails.

use std::collections::HashSet;
use std::time::Duration;

use ma_llm::outbound::LlmClient as Client;
use serde_json::{json, Value};

use ma_core::{truncate_str, AppResult};
use ma_db::repos::work::UpdateTaskPatch;
use ma_db::{AgentMessageRecord, Repos};
use ma_llm::{LlmMessage, OrchestratorLimits};
use ma_tools::{ToolContext, ToolOutput, ToolRegistry};

use crate::tool_loop::{run_agent, AgentRunInput, RuntimeObserver};

const SUB_AGENT_MAX_STEPS: usize = 3;
const SUB_AGENT_TIMEOUT: Duration = Duration::from_secs(45);
const MAX_ESCALATIONS_PER_RUN: usize = 2;
const MAX_REPLY_CHARS: usize = 4_000;
const LEADER_ROLE: &str = "marketing-leader";

/// Returns `true` for inter-agent collaboration tools intercepted by the runtime loop.
pub fn is_collaboration_tool(name: &str) -> bool {
    matches!(name, "agent_ask" | "agent_escalate" | "blocker_report")
}

/// Per-run mutable counters enforcing peer-inquiry and escalation ceilings within one parent run.
#[derive(Debug, Default)]
pub struct CollaborationState {
    pub peer_calls_in_run: usize,
    pub escalations_in_run: usize,
}

/// Result of executing a collaboration tool inside [`run_agent`].
#[derive(Debug, Clone)]
pub struct CollaborationOutcome {
    /// Tool output fed back to the parent LLM conversation.
    pub output: ToolOutput,
    /// When `true`, the parent task transitioned to `'blocked'` and the tool loop must stop cleanly.
    pub task_blocked: bool,
    /// Structured blocker summary persisted as the task's `result_md`.
    pub blocker_summary: Option<String>,
}

/// Parsed decision returned by the Marketing Leader during Tier-1 internal triage.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaderTriageDecision {
    /// Leader found the answer in company KB, brief, or conversation history.
    Resolved(String),
    /// Information genuinely does not exist yet and requires human user input.
    NeedUser(String),
}

/// Parses a Leader triage reply following the `RESOLVED:` / `NEED_USER:` prefix contract.
///
/// Fails safe to [`LeaderTriageDecision::NeedUser`] when the prefix is ambiguous so a
/// genuine blocker is never silently treated as resolved.
pub fn parse_leader_triage(raw: &str) -> LeaderTriageDecision {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return LeaderTriageDecision::NeedUser(String::new());
    }

    let mut lines = trimmed.lines().skip_while(|l| l.trim().is_empty());
    let first = lines.next().unwrap_or("").trim();
    let first_upper = first.to_ascii_uppercase();
    let tail: String = lines.collect::<Vec<_>>().join("\n");

    if first_upper.starts_with("RESOLVED:") || first_upper == "RESOLVED" {
        let first_rest = first
            .get("RESOLVED".len()..)
            .unwrap_or("")
            .trim_start_matches(':')
            .trim();
        let combined = match (first_rest.is_empty(), tail.trim().is_empty()) {
            (false, false) => format!("{first_rest}\n{}", tail.trim()),
            (false, true) => first_rest.to_string(),
            (true, false) => tail.trim().to_string(),
            (true, true) => String::new(),
        };
        if !combined.is_empty() {
            return LeaderTriageDecision::Resolved(combined);
        }
    } else if first_upper.starts_with("NEED_USER:") || first_upper == "NEED_USER" {
        let first_rest = first
            .get("NEED_USER".len()..)
            .unwrap_or("")
            .trim_start_matches(':')
            .trim();
        let combined = match (first_rest.is_empty(), tail.trim().is_empty()) {
            (false, false) => format!("{first_rest}\n{}", tail.trim()),
            (false, true) => first_rest.to_string(),
            (true, false) => tail.trim().to_string(),
            (true, true) => String::new(),
        };
        return LeaderTriageDecision::NeedUser(combined);
    }

    LeaderTriageDecision::NeedUser(trimmed.to_string())
}

/// Dispatches `agent_ask`, `agent_escalate`, or `blocker_report` with full runtime context.
#[allow(clippy::too_many_arguments)]
pub async fn execute_collaboration_tool(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    observer: Option<&RuntimeObserver>,
    name: &str,
    args: &Value,
    ctx: &ToolContext,
    call_depth: u8,
    limits: &OrchestratorLimits,
    parent_spent_usd: f64,
    state: &mut CollaborationState,
) -> CollaborationOutcome {
    if call_depth > 0 {
        return CollaborationOutcome {
            output: ToolOutput {
                content: format!(
                    "[ERROR] Tool '{name}' is disabled inside nested sub-agent inquiries to prevent recursion."
                ),
                is_error: true,
                data: None,
            },
            task_blocked: false,
            blocker_summary: None,
        };
    }

    match name {
        "agent_ask" => {
            handle_agent_ask(
                repos,
                tools,
                client,
                observer,
                args,
                ctx,
                call_depth,
                limits,
                parent_spent_usd,
                state,
            )
            .await
        }
        "agent_escalate" | "blocker_report" => {
            handle_escalation(
                repos,
                tools,
                client,
                observer,
                args,
                ctx,
                call_depth,
                limits,
                parent_spent_usd,
                state,
            )
            .await
        }
        other => CollaborationOutcome {
            output: ToolOutput {
                content: format!("[ERROR] Unsupported collaboration tool '{other}'."),
                is_error: true,
                data: None,
            },
            task_blocked: false,
            blocker_summary: None,
        },
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_agent_ask(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    observer: Option<&RuntimeObserver>,
    args: &Value,
    ctx: &ToolContext,
    call_depth: u8,
    limits: &OrchestratorLimits,
    parent_spent_usd: f64,
    state: &mut CollaborationState,
) -> CollaborationOutcome {
    let to_role = args
        .get("toRole")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let question = args
        .get("question")
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    let extra_context = args
        .get("context")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if to_role.is_empty() || question.is_empty() {
        return error_outcome(
            "Both 'toRole' and 'question' must be non-empty strings when calling `agent_ask`.",
        );
    }
    if limits.max_peer_rounds == 0 {
        return error_outcome(
            "Peer inquiries (`agent_ask`) are disabled by company limits (`maxPeerRounds = 0`). Proceed with available context or call `agent_escalate`.",
        );
    }
    if to_role == ctx.agent.role {
        return error_outcome(
            "Cannot call `agent_ask` targeting your own role. Choose another enabled specialist role or `marketing-leader`.",
        );
    }

    let enabled_roles = list_enabled_roles(repos, &ctx.company_id);
    if !enabled_roles.iter().any(|r| r == to_role) {
        let choices: Vec<&str> = enabled_roles
            .iter()
            .filter(|r| r.as_str() != ctx.agent.role)
            .map(String::as_str)
            .collect();
        return error_outcome(&format!(
            "Target role '{to_role}' is unknown or disabled for this company. Available roles: {}.",
            if choices.is_empty() {
                "none".to_string()
            } else {
                choices.join(", ")
            }
        ));
    }

    // Enforce per-pair round ceiling on this task.
    if let Some(tid) = ctx.task_id.as_deref() {
        if let Ok(rounds) =
            repos
                .work
                .count_peer_rounds(&ctx.company_id, tid, &ctx.agent.role, to_role)
        {
            if rounds as usize >= limits.max_peer_rounds {
                return error_outcome(&format!(
                    "Peer inquiry limit reached with '{to_role}' ({rounds}/{} rounds on this task). Proceed with collected facts or call `agent_escalate` if essential data is still missing.",
                    limits.max_peer_rounds
                ));
            }
        }
    }

    // Enforce overall per-run inquiry ceiling to prevent fan-out spam.
    let max_total_calls = limits.max_peer_rounds.saturating_mul(3).clamp(1, 6);
    if state.peer_calls_in_run >= max_total_calls {
        return error_outcome(&format!(
            "Maximum total peer inquiries ({max_total_calls}) reached for this run. Proceed with available facts or call `agent_escalate`."
        ));
    }

    let sub_limits = match compute_sub_limits(
        repos,
        &ctx.company_id,
        ctx.task_id.as_deref(),
        limits,
        parent_spent_usd,
    ) {
        Ok(Some(l)) => l,
        Ok(None) => {
            return error_outcome(
                "Remaining task or daily budget is insufficient to spawn a peer inquiry. Finish with available information or escalate.",
            );
        }
        Err(err) => return error_outcome(&format!("Budget check failed: {err}")),
    };

    let target_agent = match repos.team.resolve_agent(&ctx.company_id, to_role) {
        Ok(a) => a,
        Err(err) => {
            return error_outcome(&format!("Failed to load target role '{to_role}': {err}"));
        }
    };

    state.peer_calls_in_run += 1;

    let request_md = match extra_context {
        Some(c) => format!("{question}\n\n_Context:_ {}", truncate_str(c, 1_000)),
        None => question.to_string(),
    };
    let req_msg = match repos.work.add_agent_message(
        &ctx.company_id,
        &ctx.agent.role,
        &target_agent.role,
        ctx.task_id.as_deref(),
        "request",
        &request_md,
    ) {
        Ok(m) => m,
        Err(err) => return error_outcome(&format!("Failed recording peer inquiry: {err}")),
    };
    emit_agent_message(observer, &req_msg, ctx.conversation_id.as_deref(), None);

    let prompt = build_peer_inquiry_prompt(repos, ctx, &target_agent.role, question, extra_context);
    let sub_run_res = tokio::time::timeout(
        SUB_AGENT_TIMEOUT,
        Box::pin(run_agent(
            repos,
            tools,
            client,
            AgentRunInput {
                company_id: ctx.company_id.clone(),
                actor_user_id: ctx.actor_user_id.clone(),
                conversation_id: ctx.conversation_id.clone(),
                task_id: ctx.task_id.clone(),
                agent: target_agent.clone(),
                initial_messages: vec![LlmMessage::text("user", prompt)],
                allow_tools: true,
                max_steps: Some(SUB_AGENT_MAX_STEPS),
                limits: Some(sub_limits),
                call_depth: call_depth.saturating_add(1),
                read_only_tools: true,
            },
            observer.cloned(),
        )),
    )
    .await;

    match sub_run_res {
        Ok(Ok(sub_run)) => {
            let reply_text = if sub_run.output.trim().is_empty() {
                "No additional information found within permitted sources.".to_string()
            } else {
                truncate_str(sub_run.output.trim(), MAX_REPLY_CHARS)
            };
            let reply_msg = repos.work.add_agent_message(
                &ctx.company_id,
                &target_agent.role,
                &ctx.agent.role,
                ctx.task_id.as_deref(),
                "reply",
                &reply_text,
            );
            let reply_id = match reply_msg {
                Ok(ref msg) => {
                    emit_agent_message(
                        observer,
                        msg,
                        ctx.conversation_id.as_deref(),
                        Some(&req_msg.id),
                    );
                    Some(msg.id.clone())
                }
                Err(_) => None,
            };
            CollaborationOutcome {
                output: ToolOutput {
                    content: format!(
                        "Reply from {} (`{}`):\n\n{}",
                        target_agent.display_name, target_agent.role, reply_text
                    ),
                    is_error: false,
                    data: Some(json!({
                        "requestMessageId": req_msg.id,
                        "replyMessageId": reply_id,
                        "fromRole": target_agent.role,
                        "runId": sub_run.run_id,
                        "costUsd": sub_run.cost_usd,
                    })),
                },
                task_blocked: false,
                blocker_summary: None,
            }
        }
        Ok(Err(err)) => error_outcome(&format!(
            "Peer agent '{}' could not answer ({err}). Proceed using available sources or call `agent_escalate` if this information is strictly required.",
            target_agent.role
        )),
        Err(_) => error_outcome(&format!(
            "Peer agent '{}' timed out after {}s while answering. Proceed using available sources or call `agent_escalate`.",
            target_agent.role,
            SUB_AGENT_TIMEOUT.as_secs()
        )),
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_escalation(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    observer: Option<&RuntimeObserver>,
    args: &Value,
    ctx: &ToolContext,
    call_depth: u8,
    limits: &OrchestratorLimits,
    parent_spent_usd: f64,
    state: &mut CollaborationState,
) -> CollaborationOutcome {
    let reason = args
        .get("reason")
        .or_else(|| args.get("message"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Missing required information to complete this task.")
        .to_string();
    let questions: Vec<String> = args
        .get("questions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .take(5)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let escalation_md = format_escalation_markdown(&reason, &questions);

    let esc_msg = match repos.work.add_agent_message(
        &ctx.company_id,
        &ctx.agent.role,
        LEADER_ROLE,
        ctx.task_id.as_deref(),
        "blocker",
        &escalation_md,
    ) {
        Ok(m) => m,
        Err(err) => return error_outcome(&format!("Failed recording escalation: {err}")),
    };
    emit_agent_message(observer, &esc_msg, ctx.conversation_id.as_deref(), None);

    let can_try_leader =
        ctx.agent.role != LEADER_ROLE && state.escalations_in_run < MAX_ESCALATIONS_PER_RUN;
    state.escalations_in_run += 1;

    // Tier 1: Ask Marketing Leader (full company KB [*] + brief + conversation context) first.
    let mut leader_user_questions: Option<String> = None;
    if can_try_leader {
        if let Ok(Some(sub_limits)) = compute_sub_limits(
            repos,
            &ctx.company_id,
            ctx.task_id.as_deref(),
            limits,
            parent_spent_usd,
        ) {
            if let Ok(leader) = repos.team.resolve_agent(&ctx.company_id, LEADER_ROLE) {
                if leader.preset.enabled {
                    let triage_prompt = build_leader_triage_prompt(repos, ctx, &reason, &questions);
                    let triage_res = tokio::time::timeout(
                        SUB_AGENT_TIMEOUT,
                        Box::pin(run_agent(
                            repos,
                            tools,
                            client,
                            AgentRunInput {
                                company_id: ctx.company_id.clone(),
                                actor_user_id: ctx.actor_user_id.clone(),
                                conversation_id: ctx.conversation_id.clone(),
                                task_id: ctx.task_id.clone(),
                                agent: leader,
                                initial_messages: vec![LlmMessage::text("user", triage_prompt)],
                                allow_tools: true,
                                max_steps: Some(SUB_AGENT_MAX_STEPS),
                                limits: Some(sub_limits),
                                call_depth: call_depth.saturating_add(1),
                                read_only_tools: true,
                            },
                            observer.cloned(),
                        )),
                    )
                    .await;

                    if let Ok(Ok(triage_run)) = triage_res {
                        match parse_leader_triage(&triage_run.output) {
                            LeaderTriageDecision::Resolved(answer) => {
                                let clean_answer = truncate_str(&answer, MAX_REPLY_CHARS);
                                let reply_id = repos
                                    .work
                                    .add_agent_message(
                                        &ctx.company_id,
                                        LEADER_ROLE,
                                        &ctx.agent.role,
                                        ctx.task_id.as_deref(),
                                        "reply",
                                        &clean_answer,
                                    )
                                    .ok()
                                    .map(|msg| {
                                        emit_agent_message(
                                            observer,
                                            &msg,
                                            ctx.conversation_id.as_deref(),
                                            Some(&esc_msg.id),
                                        );
                                        msg.id
                                    });
                                return CollaborationOutcome {
                                    output: ToolOutput {
                                        content: format!(
                                            "Marketing Leader resolved your escalation from company context:\n\n{clean_answer}\n\nContinue completing your task using this information."
                                        ),
                                        is_error: false,
                                        data: Some(json!({
                                            "resolved": true,
                                            "escalationMessageId": esc_msg.id,
                                            "replyMessageId": reply_id,
                                            "runId": triage_run.run_id,
                                            "costUsd": triage_run.cost_usd,
                                        })),
                                    },
                                    task_blocked: false,
                                    blocker_summary: None,
                                };
                            }
                            LeaderTriageDecision::NeedUser(q_md) => {
                                let trimmed_q = q_md.trim();
                                if !trimmed_q.is_empty() {
                                    let truncated_q = truncate_str(trimmed_q, MAX_REPLY_CHARS);
                                    if let Ok(msg) = repos.work.add_agent_message(
                                        &ctx.company_id,
                                        LEADER_ROLE,
                                        &ctx.agent.role,
                                        ctx.task_id.as_deref(),
                                        "blocker",
                                        &truncated_q,
                                    ) {
                                        emit_agent_message(
                                            observer,
                                            &msg,
                                            ctx.conversation_id.as_deref(),
                                            Some(&esc_msg.id),
                                        );
                                    }
                                    leader_user_questions = Some(truncated_q);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Tier 2: Genuine missing info -> block task, persist clear questions, alert user, and stop loop.
    let blocker_md = build_user_blocker_markdown(
        &ctx.agent.display_name,
        &ctx.agent.role,
        &reason,
        &questions,
        leader_user_questions.as_deref(),
    );

    if let Some(tid) = ctx.task_id.as_deref() {
        let task_title = repos
            .work
            .find_task(&ctx.company_id, tid)
            .ok()
            .flatten()
            .map(|t| t.title)
            .unwrap_or_else(|| tid.to_string());
        let _ = repos.work.update_task(
            tid,
            &ctx.company_id,
            UpdateTaskPatch {
                status: Some("blocked".to_string()),
                result_md: Some(Some(blocker_md.clone())),
                ..Default::default()
            },
        );
        let _ = repos.work.add_task_event(
            tid,
            &ctx.company_id,
            "blocked",
            Some(json!({
                "source": "agent_escalate",
                "by": ctx.agent.role,
                "reason": reason,
                "questions": questions,
                "leaderEscalated": leader_user_questions.is_some(),
            })),
        );
        let _ = repos.notifications.observe_task_attention(
            &ctx.company_id,
            tid,
            &task_title,
            "blocked",
        );
        if let Some(obs) = observer {
            let mut payload = json!({
                "taskId": tid,
                "title": task_title,
                "assigneeRole": ctx.agent.role,
                "status": "blocked",
                "reason": truncate_str(&blocker_md, 400),
            });
            if let (Some(obj), Some(cid)) =
                (payload.as_object_mut(), ctx.conversation_id.as_deref())
            {
                obj.insert("conversationId".to_string(), json!(cid));
            }
            obs("task.updated", payload);
        }
    }

    CollaborationOutcome {
        output: ToolOutput {
            content: format!(
                "Task paused in 'blocked' status awaiting user input:\n\n{blocker_md}"
            ),
            is_error: false,
            data: Some(json!({
                "blocked": true,
                "escalationMessageId": esc_msg.id,
            })),
        },
        task_blocked: true,
        blocker_summary: Some(blocker_md),
    }
}

fn error_outcome(msg: &str) -> CollaborationOutcome {
    CollaborationOutcome {
        output: ToolOutput {
            content: format!("[ERROR] {msg}"),
            is_error: true,
            data: None,
        },
        task_blocked: false,
        blocker_summary: None,
    }
}

fn list_enabled_roles(repos: &Repos, company_id: &str) -> Vec<String> {
    let Ok(defs) = repos.team.list_agent_defs() else {
        return Vec::new();
    };
    let Ok(presets) = repos.team.list_presets(company_id) else {
        return Vec::new();
    };
    let enabled_ids: HashSet<String> = presets
        .into_iter()
        .filter(|p| p.enabled)
        .map(|p| p.agent_def_id)
        .collect();
    defs.into_iter()
        .filter(|d| enabled_ids.contains(&d.id))
        .map(|d| d.role)
        .collect()
}

fn compute_sub_limits(
    repos: &Repos,
    company_id: &str,
    task_id: Option<&str>,
    limits: &OrchestratorLimits,
    parent_spent_usd: f64,
) -> AppResult<Option<OrchestratorLimits>> {
    let mut sub = limits.clone();
    sub.max_steps_per_run = SUB_AGENT_MAX_STEPS;

    if limits.task_cost_usd > 0.0 {
        let prior_task_db = match task_id {
            Some(tid) => repos.accounting.task_cost_usd(company_id, tid)?,
            None => 0.0,
        };
        let remaining_task = limits.task_cost_usd - (prior_task_db + parent_spent_usd);
        if remaining_task <= 0.0 {
            return Ok(None);
        }
        // Child's CostMeter checks `prior_task_db + child_self_cost >= sub.task_cost_usd`.
        sub.task_cost_usd = (limits.task_cost_usd - parent_spent_usd).max(0.0001);
    }

    if limits.daily_cost_usd > 0.0 {
        let daily_db = repos.accounting.daily_cost_usd(company_id)?;
        let remaining_daily = limits.daily_cost_usd - (daily_db + parent_spent_usd);
        if remaining_daily <= 0.0 {
            return Ok(None);
        }
        sub.daily_cost_usd = (limits.daily_cost_usd - parent_spent_usd).max(0.0001);
    }

    Ok(Some(sub))
}

fn emit_agent_message(
    observer: Option<&RuntimeObserver>,
    msg: &AgentMessageRecord,
    conversation_id: Option<&str>,
    reply_to_message_id: Option<&str>,
) {
    let Some(obs) = observer else {
        return;
    };
    // Security invariant: metadata only; never expose `content_md` on live SSE events.
    let mut payload = json!({
        "messageId": msg.id,
        "createdAt": msg.created_at,
        "from": msg.from_agent,
        "to": msg.to_agent,
        "kind": msg.kind,
        "taskId": msg.task_id,
    });
    if let Some(obj) = payload.as_object_mut() {
        if let Some(cid) = conversation_id {
            obj.insert("conversationId".to_string(), json!(cid));
        }
        if let Some(rid) = reply_to_message_id {
            obj.insert("replyToMessageId".to_string(), json!(rid));
        }
    }
    obs("agent.message", payload);
}

fn build_peer_inquiry_prompt(
    repos: &Repos,
    ctx: &ToolContext,
    target_role: &str,
    question: &str,
    extra_context: Option<&str>,
) -> String {
    let mut sections = vec![format!(
        "A teammate ({} / `{}`) is asking you a focused question while working on a task.",
        ctx.agent.display_name, ctx.agent.role
    )];

    if let Some(tid) = ctx.task_id.as_deref() {
        if let Ok(Some(task)) = repos.work.find_task(&ctx.company_id, tid) {
            sections.push(format!("## Active Task\n**{}**", task.title));
        }
    }

    if target_role == LEADER_ROLE {
        if let Some(conv_ctx) =
            load_conversation_context(repos, &ctx.company_id, ctx.conversation_id.as_deref())
        {
            sections.push(conv_ctx);
        }
    }

    sections.push(format!("## Question\n{question}"));
    if let Some(c) = extra_context {
        sections.push(format!("## Provided Context\n{}", truncate_str(c, 1_200)));
    }
    sections.push(
        "## Instructions\n\
         - Answer concisely and directly using ONLY your permitted knowledge base, read-only tools, and provided context.\n\
         - Cite document paths or tool outputs for factual claims.\n\
         - If the requested information is not available in your scope, state explicitly what is missing instead of guessing."
            .to_string(),
    );

    sections.join("\n\n")
}

fn build_leader_triage_prompt(
    repos: &Repos,
    ctx: &ToolContext,
    reason: &str,
    questions: &[String],
) -> String {
    let mut sections = vec![format!(
        "You are performing TIER-1 BLOCKER TRIAGE as Marketing Leader.\n\
         Specialist {} (`{}`) escalated a blocker while working on their task.",
        ctx.agent.display_name, ctx.agent.role
    )];

    if let Some(tid) = ctx.task_id.as_deref() {
        if let Ok(Some(task)) = repos.work.find_task(&ctx.company_id, tid) {
            sections.push(format!(
                "## Blocked Task\n**{}**\n{}",
                task.title,
                truncate_str(&task.brief_md, 1_500)
            ));
        }
    }

    if let Some(conv_ctx) =
        load_conversation_context(repos, &ctx.company_id, ctx.conversation_id.as_deref())
    {
        sections.push(conv_ctx);
    }

    sections.push(format!(
        "## Specialist Escalation\n{}",
        format_escalation_markdown(reason, questions)
    ));

    sections.push(
        "## Your Decision\n\
         First check the approved brief, conversation history, and company Knowledge Base (`kb_search` / `kb_read` / `content_tracker_read`) to see if this information ALREADY EXISTS.\n\
         Reply strictly in ONE of two formats:\n\
         1. If you found the needed information in company data or the brief:\n\
            LINE 1: RESOLVED: <concise direct answer>\n\
            REST: supporting details and exact KB/source citations.\n\
         2. If the information genuinely does not exist in company data or requires a human business/budget/approval decision:\n\
            LINE 1: NEED_USER:\n\
            REST: 1-3 clear, concise questions for the user (in the conversation language, default Vietnamese) explaining exactly what they should provide so the task can resume."
            .to_string(),
    );

    sections.join("\n\n")
}

fn load_conversation_context(
    repos: &Repos,
    company_id: &str,
    conversation_id: Option<&str>,
) -> Option<String> {
    let cid = conversation_id?;
    let conv = repos.work.find_conversation(company_id, cid).ok()??;
    let mut blocks = Vec::new();
    if let Some(brief_raw) = conv
        .brief_json
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        blocks.push(format!(
            "## Campaign Brief\n{}",
            truncate_str(brief_raw, 2_000)
        ));
    }
    if let Ok(msgs) = repos.work.list_messages(company_id, cid) {
        let start = msgs.len().saturating_sub(6);
        let snippet: String = msgs[start..]
            .iter()
            .map(|m| {
                let who = if m.author_kind == "user" {
                    "User"
                } else {
                    "Leader"
                };
                format!("- **{who}:** {}", truncate_str(m.content_md.trim(), 500))
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !snippet.is_empty() {
            blocks.push(format!("## Recent Conversation\n{snippet}"));
        }
    }
    if blocks.is_empty() {
        None
    } else {
        Some(blocks.join("\n\n"))
    }
}

fn format_escalation_markdown(reason: &str, questions: &[String]) -> String {
    if questions.is_empty() {
        return reason.to_string();
    }
    let mut lines = vec![
        reason.to_string(),
        String::new(),
        "**Questions:**".to_string(),
    ];
    for (idx, q) in questions.iter().enumerate() {
        lines.push(format!("{}. {q}", idx + 1));
    }
    lines.join("\n")
}

fn build_user_blocker_markdown(
    agent_name: &str,
    agent_role: &str,
    reason: &str,
    specialist_questions: &[String],
    leader_questions: Option<&str>,
) -> String {
    let mut lines = vec![
        format!("**Tạm dừng — cần bổ sung thông tin** ({agent_name} / `{agent_role}`)"),
        String::new(),
        format!("**Lý do:** {reason}"),
    ];
    if let Some(lq) = leader_questions.map(str::trim).filter(|s| !s.is_empty()) {
        lines.push(String::new());
        lines.push("**Câu hỏi cần bạn trả lời:**".to_string());
        lines.push(lq.to_string());
    } else if !specialist_questions.is_empty() {
        lines.push(String::new());
        lines.push("**Câu hỏi cần bạn trả lời:**".to_string());
        for (idx, q) in specialist_questions.iter().enumerate() {
            lines.push(format!("{}. {q}", idx + 1));
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_leader_triage_prefixes_and_fails_safe() {
        assert_eq!(
            parse_leader_triage("RESOLVED: Target CPA is 150,000 VND.\nSource: 00-cong-ty/kpi.md"),
            LeaderTriageDecision::Resolved(
                "Target CPA is 150,000 VND.\nSource: 00-cong-ty/kpi.md".to_string()
            )
        );
        assert_eq!(
            parse_leader_triage("need_user:\n1. Ngân sách quảng cáo tháng này là bao nhiêu?"),
            LeaderTriageDecision::NeedUser(
                "1. Ngân sách quảng cáo tháng này là bao nhiêu?".to_string()
            )
        );
        // Ambiguous replies without RESOLVED prefix must fail safe to NeedUser.
        assert_eq!(
            parse_leader_triage("We still need the exact discount percentage from the client."),
            LeaderTriageDecision::NeedUser(
                "We still need the exact discount percentage from the client.".to_string()
            )
        );
    }
}
