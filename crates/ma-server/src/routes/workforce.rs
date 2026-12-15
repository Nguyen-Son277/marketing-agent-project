//! Employee workforce assignment endpoints (`/api/workforce/*`).

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use ma_db::repos::workforce::{WorkforceFilter, WorkforceTaskInput};

use crate::http::{require_auth_user, ApiError, ApiResult};
use crate::state::AppState;

/// Registers all `/api/workforce/*` endpoints (kept intact alongside `WorkforceScreen`).
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/workforce/companies", get(list_companies))
        .route(
            "/api/workforce/employees",
            get(list_employees).post(create_employee),
        )
        .route("/api/workforce/employees/{employee_id}", patch(update_employee))
        .route("/api/workforce/tasks", get(list_tasks).post(create_task))
        .route(
            "/api/workforce/tasks/{task_id}",
            get(task_detail).patch(update_task),
        )
        .route(
            "/api/workforce/tasks/{task_id}/{action}",
            post(task_action_or_report),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateEmployeeBody {
    name: String,
    email: String,
    password: String,
    #[serde(default)]
    company_ids: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateEmployeeBody {
    #[serde(default)]
    company_ids: Vec<String>,
    active: bool,
    #[serde(default)]
    confirm_removal: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WorkforceTaskQuery {
    company_id: Option<String>,
    assignee_id: Option<String>,
    status: Option<String>,
    week: Option<String>,
    day: Option<String>,
    page: Option<usize>,
    page_size: Option<usize>,
}

#[derive(Deserialize)]
struct CreateTaskBody {
    task: WorkforceTaskInput,
    #[serde(default)]
    draft: bool,
}

#[derive(Deserialize)]
struct UpdateTaskBody {
    task: WorkforceTaskInput,
    version: i64,
}

#[derive(Deserialize)]
struct ActionOrReportBody {
    version: i64,
    #[serde(default)]
    note: Option<String>,
    #[serde(default)]
    decision: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    content: Option<String>,
    #[serde(default)]
    links: Vec<String>,
}

async fn list_companies(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let companies = state
        .repos
        .workforce
        .companies(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "companies": companies })))
}

async fn list_employees(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let employees = state
        .repos
        .workforce
        .employees(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "employees": employees })))
}

async fn create_employee(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateEmployeeBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let employee = state
        .repos
        .workforce
        .create_employee(
            &user.id,
            &body.name,
            &body.email,
            &body.password,
            &body.company_ids,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "employee": employee }))))
}

async fn update_employee(
    State(state): State<AppState>,
    Path(employee_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateEmployeeBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let employee = state
        .repos
        .workforce
        .update_employee(
            &user.id,
            &employee_id,
            &body.company_ids,
            body.active,
            body.confirm_removal,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "employee": employee })))
}

async fn list_tasks(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<WorkforceTaskQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let filter = WorkforceFilter {
        company_id: q.company_id,
        assignee_user_id: q.assignee_id,
        status: q.status,
        week: q.week,
        day: q.day,
        overdue: false,
        page: q.page.unwrap_or(1),
        page_size: q.page_size.unwrap_or(20),
    };
    let result = state
        .repos
        .workforce
        .list_tasks(&user.id, &filter)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(result))
}

async fn create_task(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateTaskBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let task = state
        .repos
        .workforce
        .create_task(&user.id, &body.task, body.draft, "manual", None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "task": task }))))
}

async fn task_detail(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let detail = state
        .repos
        .workforce
        .detail(&user.id, &task_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(detail))
}

async fn update_task(
    State(state): State<AppState>,
    Path(task_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateTaskBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let task = state
        .repos
        .workforce
        .update_task(&user.id, &task_id, body.version, &body.task)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "task": task })))
}

async fn task_action_or_report(
    State(state): State<AppState>,
    Path((task_id, action)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ActionOrReportBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    if action == "reports" {
        let kind = body.kind.as_deref().unwrap_or("progress");
        let content = body.content.as_deref().unwrap_or("");
        let detail = state
            .repos
            .workforce
            .add_report(&user.id, &task_id, body.version, kind, content, &body.links)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        return Ok(Json(json!(detail)));
    }
    let effective_action = if action == "review" {
        match body.decision.as_deref() {
            Some("approve") => "approve",
            Some("request_changes") => "request_changes",
            _ => action.as_str(),
        }
    } else {
        action.as_str()
    };
    let task = state
        .repos
        .workforce
        .perform_action(
            &user.id,
            &task_id,
            body.version,
            effective_action,
            body.note.as_deref().unwrap_or(""),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "task": task })))
}
