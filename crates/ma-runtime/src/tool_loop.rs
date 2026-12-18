//! Async agent model <-> tool loop with key failover, model escalation, and cost accounting.

use std::sync::Arc;
use std::time::Duration;

use ma_llm::outbound::LlmClient as Client;
use serde_json::{json, Value};

use ma_core::{AppError, AppErrorCode, AppResult};
use ma_db::{Repos, ResolvedAgent};
use ma_llm::{
    complete_chat, is_retryable_provider_error, read_company_limits, resolve_model_chain,
    CostMeter, LlmChatRequest, LlmMessage, LlmToolDefinition, LlmUsage, OrchestratorLimits,
    RouteRequirements,
};
use ma_tools::{ToolContext, ToolRegistry};

use crate::collaboration::{execute_collaboration_tool, is_collaboration_tool, CollaborationState};
use crate::context::{compact_messages, estimate_message_tokens, estimate_messages_tokens};
use crate::prompt::build_system_prompt;

const MAX_MODEL_ATTEMPTS: usize = 4;
const FAILOVER_RETRIES: usize = 3;

/// Log record of a single tool invocation executed during an agent run.
#[derive(Debug, Clone)]
pub struct AgentToolCallLog {
    pub id: String,
    pub name: String,
    pub arguments_json: String,
    pub ok: bool,
    pub output_preview: String,
    pub data: Option<Value>,
}

/// Input parameters for launching a single agent execution loop via [`run_agent`].
pub struct AgentRunInput {
    pub company_id: String,
    pub actor_user_id: Option<String>,
    pub conversation_id: Option<String>,
    pub task_id: Option<String>,
    pub agent: ResolvedAgent,
    pub initial_messages: Vec<LlmMessage>,
    pub allow_tools: bool,
    pub max_steps: Option<usize>,
    pub limits: Option<OrchestratorLimits>,
    /// Nesting depth (`0` for primary task/leader turns; `>= 1` for peer Q&A / triage sub-calls).
    pub call_depth: u8,
    /// When `true` (or when `call_depth > 0`), restricts tools to read-only inspection only.
    pub read_only_tools: bool,
}

/// Complete execution result produced by [`run_agent`].
#[derive(Debug, Clone)]
pub struct AgentRunResult {
    pub run_id: String,
    pub output: String,
    pub reasoning: String,
    pub stop_reason: String,
    pub steps: i64,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
    pub tool_calls: Vec<AgentToolCallLog>,
    pub published_artifact_ids: Vec<String>,
}

/// Optional observer hook receiving structured runtime lifecycle telemetry (`run.started`, etc.).
pub type RuntimeObserver = Arc<dyn Fn(&str, Value) + Send + Sync>;

/// Runs the agent model <-> tool execution loop until the model produces a final answer,
/// exhausts its step budget, or exceeds company cost limits.
pub async fn run_agent(
    repos: &Repos,
    tools: &ToolRegistry,
    client: &Client,
    input: AgentRunInput,
    observer: Option<RuntimeObserver>,
) -> AppResult<AgentRunResult> {
    let limits = match input.limits {
        Some(l) => l,
        None => read_company_limits(repos, &input.company_id)?,
    };
    let max_steps = input.max_steps.unwrap_or(limits.max_steps_per_run).max(1);

    let mut granted_tools = if input.allow_tools {
        tools.tools_for_agent(&input.agent)
    } else {
        Vec::new()
    };
    if input.read_only_tools || input.call_depth > 0 {
        granted_tools.retain(ToolRegistry::is_read_only_tool);
    }
    let allowed_tool_names: std::collections::HashSet<String> =
        granted_tools.iter().map(|t| t.name.clone()).collect();
    let llm_tool_defs: Vec<LlmToolDefinition> = granted_tools
        .iter()
        .map(|t| LlmToolDefinition {
            name: t.name.clone(),
            description: t.description.clone(),
            parameters: t.parameters.clone(),
        })
        .collect();

    let needs_vision = input.initial_messages.iter().any(|m| !m.images.is_empty());
    let candidates = resolve_model_chain(
        repos,
        &input.agent,
        RouteRequirements {
            needs_tools: !llm_tool_defs.is_empty(),
            needs_vision,
        },
    )?;

    let mut meter = CostMeter::open(
        repos.clone(),
        &input.company_id,
        input.task_id.as_deref(),
        input.conversation_id.as_deref(),
        &input.agent.agent_def.id,
        limits.clone(),
    )?;
    // Avoid flooding the user's inbox with individual success pings for nested `agent_ask` sub-runs.
    if input.call_depth > 0 {
        meter.set_suppress_success_notification(true);
    }
    let run_id = meter.run_id().to_string();

    if let Some(ref obs) = observer {
        obs(
            "run.started",
            json!({
                "runId": run_id,
                "conversationId": input.conversation_id,
                "taskId": input.task_id,
                "agentDefId": input.agent.agent_def.id,
                "role": input.agent.role,
            }),
        );
    }

    let system_prompt = build_system_prompt(&input.agent, &granted_tools);
    let mut messages = Vec::with_capacity(input.initial_messages.len() + 1);
    messages.push(LlmMessage::text("system", system_prompt));
    messages.extend(input.initial_messages);

    let mut all_tool_logs = Vec::new();
    let mut published_artifact_ids = Vec::new();
    let mut final_output = String::new();
    let mut final_reasoning = String::new();
    let mut stop_reason = "completed".to_string();
    let mut collab_state = CollaborationState::default();

    for step_idx in 0..max_steps {
        if let Err(budget_err) = meter.assert_within_budget() {
            let _ = meter.finish("budget_exceeded", Some(&budget_err.to_string()));
            if let Some(ref obs) = observer {
                obs(
                    "run.finished",
                    json!({ "runId": run_id, "status": "budget_exceeded", "role": input.agent.role }),
                );
            }
            return Err(budget_err);
        }

        let (compacted, _) = compact_messages(
            &messages,
            input.agent.preset.context_budget_tokens.max(8_000) as usize,
            0.7,
            6,
        );
        messages = compacted;

        let call_outcome = invoke_with_failover(
            repos,
            client,
            &candidates,
            &messages,
            &llm_tool_defs,
            &run_id,
            &input.agent.role,
            observer.as_ref(),
        )
        .await;

        let (chosen_candidate, mut response) = match call_outcome {
            Ok(pair) => pair,
            Err(err) => {
                let status = if err.code == AppErrorCode::BudgetExceeded {
                    "budget_exceeded"
                } else {
                    "failed"
                };
                let _ = meter.finish(status, Some(&err.to_string()));
                if let Some(ref obs) = observer {
                    obs(
                        "run.finished",
                        json!({ "runId": run_id, "status": status, "role": input.agent.role }),
                    );
                }
                return Err(err);
            }
        };

        // Estimate token usage when upstream omits usage frames.
        if response.usage.prompt_tokens == 0 && response.usage.completion_tokens == 0 {
            let est_in = estimate_messages_tokens(&messages) as i64;
            let est_out =
                estimate_message_tokens(&LlmMessage::text("assistant", &response.text)) as i64;
            response.usage = LlmUsage {
                prompt_tokens: est_in,
                completion_tokens: est_out,
                cached_tokens: 0,
            };
        }
        meter.record_step(&chosen_candidate.model, &response.usage);

        if !response.reasoning.is_empty() {
            if !final_reasoning.is_empty() {
                final_reasoning.push('\n');
            }
            final_reasoning.push_str(&response.reasoning);
        }

        if response.tool_calls.is_empty() {
            final_output = response.text;
            stop_reason = match response.finish_reason.as_deref().map(str::trim) {
                None | Some("" | "stop" | "end_turn" | "stop_sequence" | "completed") => {
                    "completed".to_string()
                }
                Some(other) => other.to_string(),
            };
            break;
        }

        // Push assistant message requesting tool calls.
        messages.push(LlmMessage {
            role: "assistant".to_string(),
            content: response.text.clone(),
            images: Vec::new(),
            tool_calls: response.tool_calls.clone(),
            tool_call_id: None,
            name: None,
        });

        // Partition regular tools (run concurrently) and collaboration tools (run sequentially to
        // enforce peer-round caps, unified task budget, and clean short-circuit on blocker).
        let tool_ctx = ToolContext {
            company_id: input.company_id.clone(),
            actor_user_id: input.actor_user_id.clone(),
            agent: input.agent.clone(),
            task_id: input.task_id.clone(),
            conversation_id: input.conversation_id.clone(),
        };

        let mut regular_calls = Vec::new();
        let mut collab_calls = Vec::new();
        for tc in response.tool_calls {
            if is_collaboration_tool(&tc.name) {
                collab_calls.push(tc);
            } else {
                regular_calls.push(tc);
            }
        }

        let mut handles = Vec::with_capacity(regular_calls.len());
        for tc in regular_calls {
            let registry = tools.clone();
            let ctx = tool_ctx.clone();
            let obs_clone = observer.clone();
            let run_id_clone = run_id.clone();
            let permitted = allowed_tool_names.contains(&tc.name);
            handles.push(tokio::spawn(async move {
                if let Some(ref obs) = obs_clone {
                    obs(
                        "tool.started",
                        json!({
                            "runId": run_id_clone,
                            "tool": tc.name,
                            "toolName": tc.name,
                            "toolInvocationId": tc.id,
                            "callId": tc.id,
                            "agentRole": ctx.agent.role,
                        }),
                    );
                }
                let output = if !permitted {
                    ma_tools::ToolOutput {
                        content: format!(
                            "[ERROR] Tool '{}' is not permitted in this execution mode.",
                            tc.name
                        ),
                        is_error: true,
                        data: None,
                    }
                } else {
                    let parsed_args: Value =
                        serde_json::from_str(&tc.arguments_json).unwrap_or_else(|_| json!({}));
                    registry.execute(&tc.name, &parsed_args, &ctx).await
                };
                if let Some(ref obs) = obs_clone {
                    obs(
                        "tool.finished",
                        json!({
                            "runId": run_id_clone,
                            "tool": tc.name,
                            "toolName": tc.name,
                            "toolInvocationId": tc.id,
                            "callId": tc.id,
                            "agentRole": ctx.agent.role,
                            "ok": !output.is_error,
                            "outcome": if output.is_error { "failed" } else { "succeeded" },
                        }),
                    );
                }
                (tc, output)
            }));
        }

        for handle in handles {
            if let Ok((tc, out)) = handle.await {
                if tc.name == "artifact_publish" && !out.is_error {
                    if let Some(art_id) = out
                        .data
                        .as_ref()
                        .and_then(|d| d.get("artifactId"))
                        .and_then(Value::as_str)
                    {
                        published_artifact_ids.push(art_id.to_string());
                    }
                }
                all_tool_logs.push(AgentToolCallLog {
                    id: tc.id.clone(),
                    name: tc.name.clone(),
                    arguments_json: tc.arguments_json.clone(),
                    ok: !out.is_error,
                    output_preview: ma_core::truncate_str(&out.content, 400),
                    data: out.data,
                });
                messages.push(LlmMessage {
                    role: "tool".to_string(),
                    content: out.content,
                    images: Vec::new(),
                    tool_calls: Vec::new(),
                    tool_call_id: Some(tc.id),
                    name: Some(tc.name),
                });
            }
        }

        let mut blocked_now: Option<String> = None;
        for tc in collab_calls {
            if let Some(ref obs) = observer {
                obs(
                    "tool.started",
                    json!({
                        "runId": run_id,
                        "tool": tc.name,
                        "toolName": tc.name,
                        "toolInvocationId": tc.id,
                        "callId": tc.id,
                        "agentRole": tool_ctx.agent.role,
                    }),
                );
            }
            let outcome = if !allowed_tool_names.contains(&tc.name) {
                crate::collaboration::CollaborationOutcome {
                    output: ma_tools::ToolOutput {
                        content: format!(
                            "[ERROR] Tool '{}' is not permitted in this execution mode.",
                            tc.name
                        ),
                        is_error: true,
                        data: None,
                    },
                    task_blocked: false,
                    blocker_summary: None,
                }
            } else {
                let parsed_args: Value =
                    serde_json::from_str(&tc.arguments_json).unwrap_or_else(|_| json!({}));
                execute_collaboration_tool(
                    repos,
                    tools,
                    client,
                    observer.as_ref(),
                    &tc.name,
                    &parsed_args,
                    &tool_ctx,
                    input.call_depth,
                    &limits,
                    meter.spent_usd(),
                    &mut collab_state,
                )
                .await
            };
            if let Some(ref obs) = observer {
                obs(
                    "tool.finished",
                    json!({
                        "runId": run_id,
                        "tool": tc.name,
                        "toolName": tc.name,
                        "toolInvocationId": tc.id,
                        "callId": tc.id,
                        "agentRole": tool_ctx.agent.role,
                        "ok": !outcome.output.is_error,
                        "outcome": if outcome.output.is_error { "failed" } else { "succeeded" },
                    }),
                );
            }
            all_tool_logs.push(AgentToolCallLog {
                id: tc.id.clone(),
                name: tc.name.clone(),
                arguments_json: tc.arguments_json.clone(),
                ok: !outcome.output.is_error,
                output_preview: ma_core::truncate_str(&outcome.output.content, 400),
                data: outcome.output.data,
            });
            messages.push(LlmMessage {
                role: "tool".to_string(),
                content: outcome.output.content,
                images: Vec::new(),
                tool_calls: Vec::new(),
                tool_call_id: Some(tc.id),
                name: Some(tc.name),
            });
            if outcome.task_blocked {
                blocked_now = Some(
                    outcome
                        .blocker_summary
                        .unwrap_or_else(|| "Task blocked awaiting user input.".to_string()),
                );
                break;
            }
        }

        if let Some(blocker_md) = blocked_now {
            final_output = blocker_md;
            stop_reason = "blocked".to_string();
            break;
        }

        if step_idx + 1 == max_steps {
            final_output = response.text;
            stop_reason = "max_steps".to_string();
        }
    }

    let (tokens_in, tokens_out, cost_usd, steps) = meter.totals();
    let _ = meter.finish("succeeded", None);
    if let Some(ref obs) = observer {
        obs(
            "run.finished",
            json!({
                "runId": run_id,
                "status": "succeeded",
                "role": input.agent.role,
                "costUsd": cost_usd,
                "steps": steps,
            }),
        );
    }

    Ok(AgentRunResult {
        run_id,
        output: final_output,
        reasoning: final_reasoning,
        stop_reason,
        steps,
        tokens_in,
        tokens_out,
        cost_usd,
        tool_calls: all_tool_logs,
        published_artifact_ids,
    })
}

#[allow(clippy::too_many_arguments)]
async fn invoke_with_failover(
    repos: &Repos,
    client: &Client,
    candidates: &[ma_llm::ModelCandidate],
    messages: &[LlmMessage],
    tools: &[LlmToolDefinition],
    run_id: &str,
    role: &str,
    observer: Option<&RuntimeObserver>,
) -> AppResult<(ma_llm::ModelCandidate, ma_llm::LlmChatResponse)> {
    let mut last_error: Option<AppError> = None;

    for candidate in candidates.iter().take(MAX_MODEL_ATTEMPTS) {
        let mut excluded_keys: Vec<String> = Vec::new();
        let all_keys_count = repos
            .llm
            .list_provider_keys(&candidate.provider.id, false)?
            .len();
        let max_key_tries = all_keys_count.max(1);

        for _ in 0..max_key_tries {
            let selected = repos
                .llm
                .select_provider_key(&candidate.provider, &excluded_keys)?;
            let (key_id, api_key, block_id) = match selected {
                Some(k) => (Some(k.id), k.api_key, k.block_id),
                None => (None, String::new(), None),
            };

            let req = LlmChatRequest {
                model: candidate.model.model_id.clone(),
                messages: messages.to_vec(),
                tools: tools.to_vec(),
                max_tokens: candidate.max_tokens.or(Some(candidate.model.max_output)),
                reasoning_effort: candidate.reasoning_effort.clone(),
                temperature: None,
            };

            let retries = if candidate.provider.key_usage_mode == "round_robin" {
                1
            } else {
                FAILOVER_RETRIES
            };

            for attempt in 0..retries {
                if let Some(obs) = observer {
                    obs(
                        "model.started",
                        json!({
                            "runId": run_id,
                            "role": role,
                            "model": candidate.model.model_id,
                            "provider": candidate.provider.name,
                        }),
                    );
                }
                match complete_chat(client, &candidate.provider, &api_key, &req, None).await {
                    Ok(resp) => {
                        if let Some(obs) = observer {
                            obs(
                                "model.finished",
                                json!({
                                    "runId": run_id,
                                    "role": role,
                                    "model": candidate.model.model_id,
                                    "ok": true,
                                }),
                            );
                        }
                        return Ok((candidate.clone(), resp));
                    }
                    Err(err) => {
                        if let Some(obs) = observer {
                            obs(
                                "model.finished",
                                json!({
                                    "runId": run_id,
                                    "role": role,
                                    "model": candidate.model.model_id,
                                    "ok": false,
                                }),
                            );
                        }
                        let retryable = is_retryable_provider_error(&err);
                        last_error = Some(err);
                        if !retryable || attempt + 1 >= retries {
                            break;
                        }
                        if let Some(obs) = observer {
                            obs(
                                "run.retrying",
                                json!({ "runId": run_id, "role": role, "attempt": attempt + 1 }),
                            );
                        }
                        tokio::time::sleep(Duration::from_millis(400 * (attempt as u64 + 1))).await;
                    }
                }
            }

            if let Some(kid) = key_id {
                if let Some(bid) = block_id {
                    let _ = repos
                        .llm
                        .skip_failed_provider_key(&candidate.provider.id, &kid, &bid);
                }
                excluded_keys.push(kid);
            } else {
                break;
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        AppError::provider_error("All configured LLM models and API keys failed.")
    }))
}
