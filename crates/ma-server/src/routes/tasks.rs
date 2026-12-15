//! Specialist task listing, detail inspection, human review decisions, and deliverable artifacts.

use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::AppError;
use ma_db::repos::work::UpdateTaskPatch;

use crate::http::{
    require_artifact_access, require_auth_user, require_member, require_membership,
    require_task_access, ApiError, ApiResult,
};
use crate::services::view_mappers::{artifact_view, task_view};
use crate::state::AppState;

/// Registers task and artifact endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/companies/{company_id}/tasks", get(list_tasks))
        .route("/api/tasks/{task_id}", get(task_detail))
        .route("/api/tasks/{task_id}/review", post(review_task))
        .route("/api/companies/{company_id}/artifacts", get(list_artifacts))
        .route("/api/artifacts/{artifact_id}", get(get_artifact))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskListQuery {
    status: Option<String>,
    conversation_id: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtifactListQuery {
    task_id: Option<String>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct ReviewBody {
    decision: String,
    #[serde(default)]
    note: Option<String>,
}

async fn list_tasks(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<TaskListQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let defs_by_id: HashMap<String, ma_db::AgentDefRecord> = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect();
    let presets_by_def: HashMap<String, ma_db::AgentPresetRecord> = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();

    let raw = state
        .repos
        .work
        .list_tasks(
            &company_id,
            q.status.as_deref(),
            q.conversation_id.as_deref(),
            q.limit.unwrap_or(200),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut tasks = Vec::with_capacity(raw.len());
    for t in &raw {
        tasks.push(
            task_view(&state.repos, t, &defs_by_id, &presets_by_def)
                .map_err(|e| ApiError::from_headers(e, &headers))?,
        );
    }
    let counts = state
        .repos
        .work
        .count_tasks_by_status(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "tasks": tasks, "counts": counts })))
}

async fn task_detail(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) = require_task_access(&state.repos, &task_id, &user, &headers)?;
    let task = state
        .repos
        .work
        .find_task(&company_id, &task_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Task not found."), &headers))?;

    let defs_by_id: HashMap<String, ma_db::AgentDefRecord> = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect();
    let presets_by_def: HashMap<String, ma_db::AgentPresetRecord> = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();

    let task_json = task_view(&state.repos, &task, &defs_by_id, &presets_by_def)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let events: Vec<Value> = state
        .repos
        .work
        .list_task_events(&company_id, &task.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|ev| {
            let payload: Value = ev
                .payload_json
                .as_deref()
                .and_then(|s| serde_json::from_str(s).ok())
                .unwrap_or(Value::Null);
            json!({
                "id": ev.id,
                "kind": ev.kind,
                "payload": payload,
                "createdAt": ev.created_at,
            })
        })
        .collect();
    let artifacts: Vec<Value> = state
        .repos
        .work
        .list_artifacts(&company_id, Some(&task.id), 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .iter()
        .map(artifact_view)
        .collect();
    let messages: Vec<Value> = state
        .repos
        .work
        .list_agent_messages_for_task(&company_id, &task.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|m| {
            json!({
                "id": m.id,
                "fromAgent": m.from_agent,
                "toAgent": m.to_agent,
                "kind": m.kind,
                "contentMd": m.content_md,
                "createdAt": m.created_at,
            })
        })
        .collect();

    Ok(Json(json!({
        "task": task_json,
        "events": events,
        "artifacts": artifacts,
        "messages": messages,
    })))
}

async fn review_task(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ReviewBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) = require_task_access(&state.repos, &task_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let (next_status, increment_revision) = match body.decision.as_str() {
        "approve" => ("done", false),
        "request_changes" => ("assigned", true),
        "cancel" => ("cancelled", false),
        _ => {
            return Err(ApiError::from_headers(
                AppError::validation("decision must be 'approve', 'request_changes', or 'cancel'."),
                &headers,
            ))
        }
    };

    let updated = state
        .repos
        .work
        .update_task(
            &task_id,
            &company_id,
            UpdateTaskPatch {
                status: Some(next_status.to_string()),
                result_md: None,
                assignee_agent_def_id: None,
                increment_revision,
            },
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.work.add_task_event(
        &task_id,
        &company_id,
        "reviewed",
        Some(json!({
            "decision": body.decision,
            "note": body.note,
            "userId": user.id,
        })),
    );
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "task.review",
        Some(&task_id),
        Some(json!({ "decision": body.decision })),
    );
    state.events.emit(
        "task.updated",
        &company_id,
        json!({
            "conversationId": updated.conversation_id,
            "taskId": updated.id,
            "title": updated.title,
            "status": updated.status,
        }),
    );

    let defs_by_id: HashMap<String, ma_db::AgentDefRecord> = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect();
    let presets_by_def: HashMap<String, ma_db::AgentPresetRecord> = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();
    let task_json = task_view(&state.repos, &updated, &defs_by_id, &presets_by_def)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "task": task_json,
        "decision": body.decision,
    })))
}

async fn list_artifacts(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<ArtifactListQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let list: Vec<Value> = state
        .repos
        .work
        .list_artifacts(&company_id, q.task_id.as_deref(), q.limit.unwrap_or(100))
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .iter()
        .map(artifact_view)
        .collect();
    Ok(Json(json!({ "artifacts": list })))
}

async fn get_artifact(
    State(state): State<AppState>,
    Path(artifact_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) = require_artifact_access(&state.repos, &artifact_id, &user, &headers)?;
    let art = state
        .repos
        .work
        .find_artifact(&company_id, &artifact_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Artifact not found."), &headers)
        })?;
    Ok(Json(json!({ "artifact": artifact_view(&art) })))
}
