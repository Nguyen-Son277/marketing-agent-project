//! Multi-agent campaign workflow orchestration crate.
//!
//! Coordinates the end-to-end marketing conversation lifecycle:
//! - [`brief`] — 6-field BriefGate extraction, deterministic Tier-1/2 clarification cards, and auto-titles.
//! - [`planner`] — 4-column Markdown plan table parsing, fuzzy role resolution, and DAG validation.
//! - [`dispatcher`] — bounded-concurrency parallel DAG task execution and upstream handoffs.
//! - [`review`] — deterministic quality/source checks plus Marketing Leader `PASS`/`REVISE` review.
//! - [`reporter`] — 7-section final Markdown report composition with real `runs` cost totals.
//! - [`events`] — tenant-scoped broadcast [`EventBus`] and in-process [`WorkflowLiveRegistry`].
//! - [`service`] — unified [`ConversationOrchestrator`] facade used by `ma-server`.

pub mod brief;
pub mod deliverables;
pub mod dispatcher;
pub mod events;
pub mod planner;
pub mod reporter;
pub mod review;
pub mod service;

pub use brief::{
    apply_clarification_answers, build_clarification, check_brief, derive_conversation_title,
    extract_labeled_brief, format_brief, merge_brief_fields, parse_brief, Brief, BriefCheck,
    ClarificationAnswer, ClarificationOption, ClarificationQuestion, ClarificationRequest,
    BRIEF_FIELDS,
};
pub use deliverables::{
    deliverable_prompt_template, infer_deliverable_type, DeliverableSpec, DeliverableType,
};
pub use dispatcher::{
    dispatch_plan, execute_single_task, DispatchPlanInput, DispatchSummary, RunUsageSummary,
    TaskOutcome, TaskRunSummary,
};
pub use events::{
    AppEvent, EventBus, WorkflowActiveRun, WorkflowLiveRegistry, WorkflowModelRequest,
    WorkflowRetryState, WorkflowToolRun,
};
pub use planner::{
    has_cycle, normalize_dependencies, normalize_role, parse_dependencies, parse_plan_table,
    plan_levels, resolve_role, topological_order, validate_plan, PlanResult, PlanRow, PlannedTask,
    PlannedTaskInput,
};
pub use reporter::{
    compose_report, first_sentence, persist_report, BuildReportInput, ReportResult,
};
pub use review::{
    has_source_evidence, mechanical_checks, review_outcomes, source_checks, ReviewDecision,
    ReviewIssue,
};
pub use service::{
    ConversationOrchestrator, LeaderTurnResult, RunPlanResult, SendMessageInput,
    WorkflowConversationHeader, WorkflowDependencyEdge, WorkflowRunNode, WorkflowSnapshotResponse,
    WorkflowTaskNode, WorkflowUsageTotals,
};
