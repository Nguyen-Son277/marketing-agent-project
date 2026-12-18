//! 3D AI Office overview, desk inspection, direct task dispatch, ping, and SSE stream routes.

use std::collections::HashMap;
use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::json;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use ma_core::{now_iso, AppError};
use ma_db::repos::work::{CreateTaskInput, UpdateTaskPatch};

use crate::http::{require_auth_user, require_member, require_membership, ApiError, ApiResult};
use crate::services::office::{get_agent_desk_detail, get_office_overview};
use crate::services::view_mappers::task_view;
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/office/*` routes.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/companies/{company_id}/office/overview", get(overview))
        .route(
            "/api/companies/{company_id}/office/desks/{role}",
            get(desk_detail),
        )
        .route(
            "/api/companies/{company_id}/office/desks/{role}/ping",
            post(ping_desk),
        )
        .route(
            "/api/companies/{company_id}/office/tasks",
            get(office_tasks),
        )
        .route(
            "/api/companies/{company_id}/office/dispatch",
            post(dispatch_task),
        )
        .route(
            "/api/companies/{company_id}/office/stream",
            get(office_stream),
        )
}

#[derive(Deserialize)]
struct OfficeTasksQuery {
    role: Option<String>,
    status: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DispatchBody {
    assignee_role: String,
    title: String,
    brief_md: String,
    #[serde(default = "default_priority")]
    priority: i64,
    deadline: Option<String>,
}

fn default_priority() -> i64 {
    3
}

#[derive(Deserialize)]
struct PingBody {
    message: Option<String>,
}

async fn overview(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let active_runs = state.events.company_activity(&company_id);
    let data = get_office_overview(&company_id, &state.repos, active_runs)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(data))
}

async fn desk_detail(
    State(state): State<AppState>,
    Path((company_id, role)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _member_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let active_runs = state.events.company_activity(&company_id);
    let data = get_agent_desk_detail(&company_id, &role, &state.repos, &active_runs)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(data))
}

async fn office_tasks(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<OfficeTasksQuery>,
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
    let role_filter_def = q.role.as_deref().filter(|r| !r.is_empty()).and_then(|r| {
        defs_by_id
            .values()
            .find(|d| d.role == r)
            .map(|d| d.id.clone())
    });

    let tasks = state
        .repos
        .work
        .list_tasks(&company_id, q.status.as_deref(), None, 200)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut views = Vec::new();
    for t in tasks {
        if let Some(ref def_id) = role_filter_def {
            if t.assignee_agent_def_id.as_deref() != Some(def_id.as_str()) {
                continue;
            }
        }
        views.push(
            task_view(&state.repos, &t, &defs_by_id, &presets_by_def)
                .map_err(|e| ApiError::from_headers(e, &headers))?,
        );
    }
    let counts = state
        .repos
        .work
        .count_tasks_by_status(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "tasks": views,
        "counts": counts,
    })))
}

async fn dispatch_task(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<DispatchBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let def = state
        .repos
        .team
        .find_agent_def_by_role(&body.assignee_role)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Agent role not found."), &headers)
        })?;
    if body.title.trim().is_empty() || body.brief_md.trim().is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("Task title and brief are required."),
            &headers,
        ));
    }

    // Validate agent enabled, model configured, and budget cap synchronously before accepting dispatch.
    state
        .orchestrator
        .preflight_agent_dispatch(&company_id, &def.role)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let task = state
        .repos
        .work
        .create_task(CreateTaskInput {
            company_id: company_id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: body.title.trim().to_string(),
            brief_md: body.brief_md.trim().to_string(),
            assignee_agent_def_id: Some(def.id.clone()),
            status: Some("assigned".to_string()),
            priority: body.priority.clamp(1, 10),
            deadline: body.deadline,
            deliverable_spec: None,
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.work.add_task_event(
        &task.id,
        &company_id,
        "created",
        Some(json!({ "source": "office", "assigneeRole": def.role })),
    );
    state.events.emit(
        "office.task.dispatched",
        &company_id,
        json!({
            "taskId": task.id,
            "title": task.title,
            "assigneeRole": def.role,
        }),
    );

    // Kick off asynchronous specialist execution in the background.
    let orch = state.orchestrator.clone();
    let repos = state.repos.clone();
    let events = state.events.clone();
    let cid = company_id.clone();
    let tid = task.id.clone();
    let uid = user.id.clone();
    let task_title = task.title.clone();
    let assignee_role = def.role.clone();
    tokio::spawn(async move {
        if let Err(err) = orch.dispatch_task(&cid, &tid, Some(&uid)).await {
            tracing::warn!(company_id = %cid, task_id = %tid, error = %err, "Background office task dispatch failed");
            let msg = err.to_string();
            let _ = repos.work.update_task(
                &tid,
                &cid,
                UpdateTaskPatch {
                    status: Some("failed".to_string()),
                    result_md: Some(Some(format!("Error: {msg}"))),
                    ..Default::default()
                },
            );
            let _ = repos
                .work
                .add_task_event(&tid, &cid, "error", Some(json!({ "message": msg })));
            events.emit(
                "task.updated",
                &cid,
                json!({
                    "conversationId": null,
                    "taskId": tid,
                    "title": task_title,
                    "assigneeRole": assignee_role,
                    "status": "failed",
                    "reason": msg,
                }),
            );
        }
    });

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
    let active_runs = state.events.company_activity(&company_id);
    let desk = get_agent_desk_detail(&company_id, &def.role, &state.repos, &active_runs)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let agent_state = desk.get("agent").cloned().unwrap_or(json!({}));

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "task": task_json,
            "agentState": agent_state,
        })),
    ))
}

async fn ping_desk(
    State(state): State<AppState>,
    Path((company_id, role)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PingBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _member_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let def = state
        .repos
        .team
        .find_agent_def_by_role(&role)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Agent role not found."), &headers)
        })?;
    let msg = body
        .message
        .unwrap_or_else(|| "Ping from 3D AI Office".to_string());
    let timestamp = now_iso();
    state.events.emit(
        "office.ping",
        &company_id,
        json!({
            "role": def.role,
            "message": msg,
            "userId": user.id,
            "timestamp": timestamp,
        }),
    );
    Ok(Json(json!({
        "ok": true,
        "role": def.role,
        "message": msg,
        "timestamp": timestamp,
    })))
}

async fn office_stream(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let rx = state.events.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(move |item| {
        let ev = item.ok()?;
        if ev.company_id != company_id {
            return None;
        }
        let data = serde_json::to_string(&ev).ok()?;
        Some(Ok(Event::default().event(ev.event_type).data(data)))
    });

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    ))
}
