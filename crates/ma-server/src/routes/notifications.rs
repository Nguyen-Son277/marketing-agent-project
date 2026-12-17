//! Company notifications feed, unread badge count, settings-action logging, and preferences.

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::json;

use ma_core::AppError;

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::state::AppState;

/// Registers notification and preference endpoints under `/api/companies/{company_id}`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/companies/{company_id}/notifications",
            get(list_notifications),
        )
        .route(
            "/api/companies/{company_id}/notifications/unread-count",
            get(unread_count),
        )
        .route(
            "/api/companies/{company_id}/notifications/settings",
            post(record_settings_notification),
        )
        .route(
            "/api/companies/{company_id}/notifications/read-all",
            post(read_all),
        )
        .route(
            "/api/companies/{company_id}/notifications/{notification_id}/read",
            post(mark_read),
        )
        .route(
            "/api/companies/{company_id}/notification-preferences",
            get(get_preferences).put(save_preferences),
        )
}

#[derive(Deserialize)]
struct ListQuery {
    limit: Option<usize>,
    cursor: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ReadAllBody {
    through: String,
    #[serde(default)]
    through_ids: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SettingsNotificationBody {
    operation_id: String,
    operation: String,
    status: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreferencesPatchBody {
    agent: Option<bool>,
    action_required: Option<bool>,
    budget: Option<bool>,
}

async fn list_notifications(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(query): Query<ListQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let (items, next_cursor) = state
        .repos
        .notifications
        .list(
            &company_id,
            &user.id,
            query.limit.unwrap_or(30),
            query.cursor.as_deref(),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "items": items,
        "nextCursor": next_cursor,
    })))
}

async fn unread_count(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let count = state
        .repos
        .notifications
        .unread_count(&company_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "count": count })))
}

async fn record_settings_notification(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SettingsNotificationBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let item = state
        .repos
        .notifications
        .record_settings_result(
            &company_id,
            &user.id,
            &body.operation,
            &body.operation_id,
            &body.status,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "item": item })))
}

async fn read_all(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ReadAllBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let parsed = DateTime::parse_from_rfc3339(&body.through).map_err(|_| {
        ApiError::from_headers(
            AppError::validation("through must be a valid ISO-8601 timestamp."),
            &headers,
        )
    })?;
    if parsed.with_timezone(&Utc) > Utc::now() {
        return Err(ApiError::from_headers(
            AppError::validation("through cannot be in the future."),
            &headers,
        ));
    }
    state
        .repos
        .notifications
        .mark_all_read(
            &company_id,
            &user.id,
            &body.through,
            body.through_ids.as_deref(),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "ok": true })))
}

async fn mark_read(
    State(state): State<AppState>,
    Path((company_id, notification_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    state
        .repos
        .notifications
        .mark_read(&company_id, &user.id, &notification_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "ok": true })))
}

async fn get_preferences(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let prefs = state
        .repos
        .notifications
        .preferences(&company_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(prefs))
}

async fn save_preferences(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PreferencesPatchBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    if body.agent.is_none() && body.action_required.is_none() && body.budget.is_none() {
        return Err(ApiError::from_headers(
            AppError::validation("At least one preference field is required."),
            &headers,
        ));
    }
    let saved = state
        .repos
        .notifications
        .save_preferences(
            &company_id,
            &user.id,
            body.agent,
            body.action_required,
            body.budget,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(saved))
}
