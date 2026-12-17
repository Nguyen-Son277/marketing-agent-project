//! System administrator account approval endpoints (`/api/admin/users/*`).

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use ma_core::AppError;

use crate::http::{assert_same_origin_for_config, require_system_admin, ApiError, ApiResult};
use crate::state::AppState;

/// Registers admin approval endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/admin/users", get(list_users))
        .route("/api/admin/users/{user_id}/approve", post(approve_user))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AdminListQuery {
    status: Option<String>,
    q: Option<String>,
    page: Option<usize>,
    page_size: Option<usize>,
}

async fn list_users(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Query(query): Query<AdminListQuery>,
) -> ApiResult<impl IntoResponse> {
    let _admin = require_system_admin(&ext, &headers)?;
    let status = query.status.as_deref().unwrap_or("pending");
    if status != "pending" && status != "approved" {
        return Err(ApiError::from_headers(
            AppError::validation("Status must be 'pending' or 'approved'."),
            &headers,
        ));
    }
    let page = query.page.unwrap_or(1);
    let page_size = query.page_size.unwrap_or(20);
    let q = query.q.as_deref().unwrap_or("").trim();
    if page == 0 || page > 1_000_000 || page_size == 0 || page_size > 100 || q.chars().count() > 120
    {
        return Err(ApiError::from_headers(
            AppError::validation("Invalid pagination or search query."),
            &headers,
        ));
    }
    let (users, total) = state
        .repos
        .auth
        .list_users_for_admin(
            Some(status),
            if q.is_empty() { None } else { Some(q) },
            page,
            page_size,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "users": users,
        "total": total,
        "page": page,
        "pageSize": page_size,
    })))
}

async fn approve_user(
    State(state): State<AppState>,
    Path(user_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let admin = require_system_admin(&ext, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let (user, changed) = state
        .repos
        .auth
        .approve_user(&admin.id, &user_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    if changed {
        let _ = state.repos.accounting.write_audit(
            None,
            Some(&admin.id),
            "user.approve",
            Some(&user.id),
            None,
        );
    }
    Ok(Json(json!({
        "user": user,
        "changed": changed,
    })))
}
