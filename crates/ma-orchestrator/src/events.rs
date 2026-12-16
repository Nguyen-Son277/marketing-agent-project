//! Real-time domain event bus and in-process live workflow run registry.
//!
//! [`EventBus`] fans out tenant-scoped events over `tokio::sync::broadcast` for
//! SSE streams (both conversation streams and AI Office streams), retains a
//! bounded 50-event ring buffer per company for short reconnects, and updates
//! [`WorkflowLiveRegistry`] so `GET /api/conversations/:id/workflow` reports
//! genuine in-process run activity rather than guessing from persisted DB rows.

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::broadcast;

use ma_core::now_iso;
use ma_runtime::RuntimeObserver;

const RECENT_PER_COMPANY_LIMIT: usize = 50;
const FINISHED_TOMBSTONE_LIMIT: usize = 500;
const MAX_ACTIVE_TOOLS_PER_RUN: usize = 100;

/// Envelope broadcast to Server-Sent Event listeners and buffered per tenant.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppEvent {
    /// Event discriminator (e.g. `"task.updated"`, `"run.started"`, `"office.ping"`).
    #[serde(rename = "type")]
    pub event_type: String,
    /// Owning company identifier for tenant isolation.
    pub company_id: String,
    /// Millisecond ISO-8601 UTC timestamp when the event was created.
    pub at: String,
    /// Arbitrary JSON payload (always an object for frontend consumers).
    pub payload: Value,
}

impl AppEvent {
    /// Constructs a timestamped [`AppEvent`].
    pub fn new(
        event_type: impl Into<String>,
        company_id: impl Into<String>,
        payload: Value,
    ) -> Self {
        Self {
            event_type: event_type.into(),
            company_id: company_id.into(),
            at: now_iso(),
            payload,
        }
    }
}

/// Active model call metadata tracked inside a live workflow run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowModelRequest {
    pub request_index: i64,
    pub started_at: String,
}

/// Active tool invocation tracked inside a live workflow run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowToolRun {
    pub id: String,
    pub name: String,
    pub started_at: String,
}

/// Retry state tracked inside a live workflow run.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowRetryState {
    pub strategy: String,
    pub at: String,
}

/// Snapshot of an in-process active agent run returned in workflow responses.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkflowActiveRun {
    pub run_id: String,
    pub task_id: Option<String>,
    pub agent_def_id: String,
    pub agent_role: String,
    pub model_id: Option<String>,
    pub provider_id: Option<String>,
    pub started_at: String,
    pub updated_at: String,
    pub model_request: Option<WorkflowModelRequest>,
    pub tools: Vec<WorkflowToolRun>,
    pub retry: Option<WorkflowRetryState>,
}

#[derive(Debug, Clone)]
struct LiveRunEntry {
    company_id: String,
    conversation_id: String,
    value: WorkflowActiveRun,
}

/// Tracks genuinely running in-process agent turns for workflow reconciliation.
///
/// Bounded tombstones ensure that out-of-order late observations cannot revive a
/// run after `run.finished` has been recorded.
#[derive(Debug, Default)]
pub struct WorkflowLiveRegistry {
    active: HashMap<String, LiveRunEntry>,
    finished_order: VecDeque<String>,
    finished_set: std::collections::HashSet<String>,
}

impl WorkflowLiveRegistry {
    /// Creates an empty live-run registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Processes a runtime lifecycle event (`run.started`, `model.*`, `tool.*`, `run.finished`).
    ///
    /// Runs dispatched directly from the AI Office carry no `conversationId` and are indexed
    /// under `""` so `company_activity` reflects them without leaking into conversation snapshots.
    pub fn observe(&mut self, company_id: &str, event_type: &str, payload: &Value) {
        let Some(run_id) = payload
            .get("runId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 256)
        else {
            return;
        };
        let conversation_id = payload
            .get("conversationId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .unwrap_or("");

        let key = format!("{company_id}\x1f{conversation_id}\x1f{run_id}");
        let at = payload
            .get("at")
            .and_then(Value::as_str)
            .map(str::to_string)
            .unwrap_or_else(now_iso);

        if event_type == "run.finished" {
            self.active.remove(&key);
            if self.finished_set.insert(key.clone()) {
                self.finished_order.push_back(key);
                while self.finished_order.len() > FINISHED_TOMBSTONE_LIMIT {
                    if let Some(oldest) = self.finished_order.pop_front() {
                        self.finished_set.remove(&oldest);
                    }
                }
            }
            return;
        }

        if self.finished_set.contains(&key) {
            return;
        }

        if event_type == "run.started" {
            if self.active.contains_key(&key) {
                return;
            }
            let agent_def_id = payload
                .get("agentDefId")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let agent_role = payload
                .get("agentRole")
                .or_else(|| payload.get("role"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let task_id = payload
                .get("taskId")
                .and_then(Value::as_str)
                .map(str::to_string);
            let model_id = payload
                .get("modelId")
                .or_else(|| payload.get("model"))
                .and_then(Value::as_str)
                .map(str::to_string);
            let provider_id = payload
                .get("providerId")
                .and_then(Value::as_str)
                .map(str::to_string);

            self.active.insert(
                key,
                LiveRunEntry {
                    company_id: company_id.to_string(),
                    conversation_id: conversation_id.to_string(),
                    value: WorkflowActiveRun {
                        run_id: run_id.to_string(),
                        task_id,
                        agent_def_id,
                        agent_role,
                        model_id,
                        provider_id,
                        started_at: at.clone(),
                        updated_at: at,
                        model_request: None,
                        tools: Vec::new(),
                        retry: None,
                    },
                },
            );
            return;
        }

        let Some(live) = self.active.get_mut(&key) else {
            return;
        };
        let run = &mut live.value;
        run.updated_at = at.clone();
        if let Some(m) = payload
            .get("modelId")
            .or_else(|| payload.get("model"))
            .and_then(Value::as_str)
        {
            run.model_id = Some(m.to_string());
        }
        if let Some(p) = payload.get("providerId").and_then(Value::as_str) {
            run.provider_id = Some(p.to_string());
        }

        match event_type {
            "model.started" => {
                let idx = payload
                    .get("requestIndex")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                run.model_request = Some(WorkflowModelRequest {
                    request_index: idx,
                    started_at: at,
                });
                run.retry = None;
            }
            "model.finished" => {
                let idx = payload.get("requestIndex").and_then(Value::as_i64);
                if idx.is_none()
                    || run
                        .model_request
                        .as_ref()
                        .map(|r| r.request_index)
                        == idx
                {
                    run.model_request = None;
                }
            }
            "run.retrying" => {
                let strategy = payload
                    .get("strategy")
                    .and_then(Value::as_str)
                    .unwrap_or("retry")
                    .to_string();
                run.retry = Some(WorkflowRetryState { strategy, at });
            }
            "tool.started" => {
                let tool_id = payload
                    .get("toolInvocationId")
                    .and_then(Value::as_str)
                    .or_else(|| payload.get("tool").and_then(Value::as_str))
                    .unwrap_or("");
                let tool_name = payload
                    .get("toolName")
                    .or_else(|| payload.get("tool"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !tool_id.is_empty()
                    && !tool_name.is_empty()
                    && !run.tools.iter().any(|t| t.id == tool_id)
                    && run.tools.len() < MAX_ACTIVE_TOOLS_PER_RUN
                {
                    run.tools.push(WorkflowToolRun {
                        id: tool_id.to_string(),
                        name: tool_name.to_string(),
                        started_at: at,
                    });
                }
            }
            "tool.finished" => {
                let tool_id = payload
                    .get("toolInvocationId")
                    .or_else(|| payload.get("tool"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                run.tools.retain(|t| t.id != tool_id);
            }
            _ => {}
        }
    }

    /// Returns defensive copies of all active runs for `(company_id, conversation_id)`,
    /// sorted by `started_at` then `run_id`.
    pub fn activity(&self, company_id: &str, conversation_id: &str) -> Vec<WorkflowActiveRun> {
        if conversation_id.is_empty() {
            return Vec::new();
        }
        let mut out: Vec<WorkflowActiveRun> = self
            .active
            .values()
            .filter(|e| e.company_id == company_id && e.conversation_id == conversation_id)
            .map(|e| e.value.clone())
            .collect();
        out.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.run_id.cmp(&b.run_id))
        });
        out
    }

    /// Lists all active runs across all conversations for a company (used by AI Office).
    pub fn company_activity(&self, company_id: &str) -> Vec<WorkflowActiveRun> {
        let mut out: Vec<WorkflowActiveRun> = self
            .active
            .values()
            .filter(|e| e.company_id == company_id)
            .map(|e| e.value.clone())
            .collect();
        out.sort_by(|a, b| a.started_at.cmp(&b.started_at));
        out
    }
}

/// Shared event bus connecting the orchestrator, agent runtime, and HTTP SSE endpoints.
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<AppEvent>,
    recent: Arc<RwLock<HashMap<String, VecDeque<AppEvent>>>>,
    live: Arc<RwLock<WorkflowLiveRegistry>>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new()
    }
}

impl EventBus {
    /// Creates a new [`EventBus`] with a 512-slot broadcast channel.
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(512);
        Self {
            tx,
            recent: Arc::new(RwLock::new(HashMap::new())),
            live: Arc::new(RwLock::new(WorkflowLiveRegistry::new())),
        }
    }

    /// Publishes an event to all subscribers, updates live run tracking, and appends to
    /// the company's bounded recent buffer.
    pub fn publish(&self, ev: AppEvent) {
        self.live
            .write()
            .observe(&ev.company_id, &ev.event_type, &ev.payload);

        {
            let mut recent = self.recent.write();
            let buf = recent.entry(ev.company_id.clone()).or_default();
            buf.push_back(ev.clone());
            while buf.len() > RECENT_PER_COMPANY_LIMIT {
                buf.pop_front();
            }
        }

        let _ = self.tx.send(ev);
    }

    /// Convenience helper constructing and publishing a new [`AppEvent`].
    pub fn emit(&self, event_type: &str, company_id: &str, payload: Value) {
        self.publish(AppEvent::new(event_type, company_id, payload));
    }

    /// Subscribes to live events across all tenants (callers must filter by `company_id`).
    pub fn subscribe(&self) -> broadcast::Receiver<AppEvent> {
        self.tx.subscribe()
    }

    /// Returns up to 50 recent events buffered for `company_id`.
    pub fn recent(&self, company_id: &str) -> Vec<AppEvent> {
        self.recent
            .read()
            .get(company_id)
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Returns currently active runs for `(company_id, conversation_id)`.
    pub fn workflow_activity(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> Vec<WorkflowActiveRun> {
        self.live.read().activity(company_id, conversation_id)
    }

    /// Returns all currently active runs for `company_id`.
    pub fn company_activity(&self, company_id: &str) -> Vec<WorkflowActiveRun> {
        self.live.read().company_activity(company_id)
    }

    /// Builds a [`RuntimeObserver`] callback forwarding runtime lifecycle telemetry
    /// (`run.started`, `model.*`, `tool.*`, `run.finished`) into this [`EventBus`].
    pub fn runtime_observer(
        &self,
        company_id: String,
        conversation_id: Option<String>,
        agent_def_id: String,
    ) -> RuntimeObserver {
        let bus = self.clone();
        Arc::new(move |event_type: &str, mut payload: Value| {
            if let Some(obj) = payload.as_object_mut() {
                if event_type == "agent.message" {
                    if let Some(ref cid) = conversation_id {
                        obj.entry("conversationId").or_insert_with(|| json!(cid));
                    }
                } else {
                    obj.entry("companyId")
                        .or_insert_with(|| json!(company_id));
                    if let Some(ref cid) = conversation_id {
                        obj.entry("conversationId").or_insert_with(|| json!(cid));
                    }
                    obj.entry("agentDefId")
                        .or_insert_with(|| json!(agent_def_id));
                    obj.entry("at").or_insert_with(|| json!(now_iso()));
                    if let Some(role) = obj.get("role").cloned() {
                        obj.entry("agentRole").or_insert(role);
                    }
                }
            }
            bus.publish(AppEvent::new(event_type, company_id.clone(), payload));
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_registry_tracks_lifecycle_and_prevents_resurrection() {
        let mut reg = WorkflowLiveRegistry::new();
        reg.observe(
            "co1",
            "run.started",
            &json!({
                "conversationId": "conv1",
                "runId": "r1",
                "agentDefId": "def_seo",
                "agentRole": "seo-technical",
                "at": "2026-01-01T00:00:00.000Z"
            }),
        );
        reg.observe(
            "co1",
            "tool.started",
            &json!({
                "conversationId": "conv1",
                "runId": "r1",
                "toolInvocationId": "t1",
                "toolName": "kb_search",
                "at": "2026-01-01T00:00:01.000Z"
            }),
        );
        let act = reg.activity("co1", "conv1");
        assert_eq!(act.len(), 1);
        assert_eq!(act[0].tools.len(), 1);
        assert_eq!(act[0].tools[0].name, "kb_search");

        reg.observe(
            "co1",
            "run.finished",
            &json!({ "conversationId": "conv1", "runId": "r1" }),
        );
        assert!(reg.activity("co1", "conv1").is_empty());

        // Late observation must not resurrect a finished run.
        reg.observe(
            "co1",
            "run.started",
            &json!({
                "conversationId": "conv1",
                "runId": "r1",
                "agentDefId": "def_seo",
                "agentRole": "seo-technical"
            }),
        );
        assert!(reg.activity("co1", "conv1").is_empty());
    }

    #[test]
    fn tracks_standalone_office_runs_in_company_activity_without_leaking_to_conversations() {
        let mut reg = WorkflowLiveRegistry::new();
        reg.observe(
            "co1",
            "run.started",
            &json!({
                "runId": "r-office",
                "taskId": "task-1",
                "agentDefId": "def_writer",
                "agentRole": "content-writer",
                "at": "2026-12-16T07:00:00.000Z"
            }),
        );
        reg.observe(
            "co1",
            "tool.started",
            &json!({
                "runId": "r-office",
                "toolInvocationId": "call_1",
                "toolName": "kb_search",
                "at": "2026-12-16T07:00:01.000Z"
            }),
        );
        assert!(reg.activity("co1", "").is_empty());
        assert!(reg.activity("co1", "conv1").is_empty());
        let company_runs = reg.company_activity("co1");
        assert_eq!(company_runs.len(), 1);
        assert_eq!(company_runs[0].agent_role, "content-writer");
        assert_eq!(company_runs[0].tools.len(), 1);
        assert_eq!(company_runs[0].tools[0].name, "kb_search");
        assert!(reg.company_activity("co2").is_empty());

        reg.observe("co1", "run.finished", &json!({ "runId": "r-office" }));
        assert!(reg.company_activity("co1").is_empty());
    }
}
