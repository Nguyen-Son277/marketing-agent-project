//! WordPress site management, capability probing, queued job approvals, and event audit routes.

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::AppError;
use ma_tools::{assert_public_url, list_wordpress_resources, probe_wordpress_site};

use crate::http::{
    require_auth_user, require_manage, require_member, require_membership, ApiError, ApiResult,
};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/wordpress/*` endpoints.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/wordpress";
    Router::new()
        .route(&format!("{base}/sites"), get(list_sites).post(create_site))
        .route(
            &format!("{base}/sites/{{site_id}}"),
            patch(update_site).delete(delete_site),
        )
        .route(&format!("{base}/sites/{{site_id}}/test"), post(test_site))
        .route(
            &format!("{base}/sites/{{site_id}}/events"),
            get(site_events),
        )
        .route(
            &format!("{base}/sites/{{site_id}}/resources"),
            get(list_resources),
        )
        .route(&format!("{base}/jobs"), get(list_jobs).post(create_job))
        .route(&format!("{base}/jobs/{{job_id}}"), get(get_job))
        .route(
            &format!("{base}/jobs/{{job_id}}/approve"),
            post(approve_job),
        )
        .route(&format!("{base}/jobs/{{job_id}}/cancel"), post(cancel_job))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateSiteBody {
    name: String,
    url: String,
    username: String,
    application_password: String,
    environment: Option<String>,
    browser_channel_id: Option<String>,
    seo_plugin: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSiteBody {
    name: Option<String>,
    username: Option<String>,
    application_password: Option<String>,
    environment: Option<String>,
    browser_channel_id: Option<Option<String>>,
    seo_plugin: Option<Option<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateJobBody {
    site_id: String,
    action: String,
    resource: String,
    resource_id: Option<Value>,
    data: Value,
    source_job_id: Option<String>,
    urls: Option<Vec<String>>,
    idempotency_key: Option<String>,
}

#[derive(Deserialize)]
struct ResourceListQuery {
    resource: Option<String>,
    search: Option<String>,
}

#[derive(Deserialize)]
struct ApproveJobBody {
    hash: String,
}

async fn list_sites(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let sites = state
        .repos
        .wordpress
        .list_sites(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "sites": sites })))
}

async fn create_site(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateSiteBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let _ = assert_public_url(&body.url, true)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let site = state
        .repos
        .wordpress
        .create_site(
            &company_id,
            &body.name,
            &body.url,
            body.environment.as_deref().unwrap_or("production"),
            &body.username,
            &body.application_password,
            body.browser_channel_id.as_deref(),
            body.seo_plugin.as_deref(),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "wordpress.site.create",
        Some(&site.id),
        None,
    );
    Ok((StatusCode::CREATED, Json(json!({ "site": site }))))
}

async fn update_site(
    State(state): State<AppState>,
    Path((company_id, site_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateSiteBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let bc = body.browser_channel_id.as_ref().map(|o| o.as_deref());
    let sp = body.seo_plugin.as_ref().map(|o| o.as_deref());
    let site = state
        .repos
        .wordpress
        .update_site(
            &company_id,
            &site_id,
            body.name.as_deref(),
            None,
            body.environment.as_deref(),
            body.username.as_deref(),
            body.application_password.as_deref(),
            bc,
            sp,
            None,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "site": site })))
}

async fn delete_site(
    State(state): State<AppState>,
    Path((company_id, site_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .wordpress
        .disable_site(&company_id, &site_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test_site(
    State(state): State<AppState>,
    Path((company_id, site_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    match probe_wordpress_site(&state.client, &state.repos, &company_id, &site_id).await {
        Ok(caps) => {
            let updated = state
                .repos
                .wordpress
                .find_site(&company_id, &site_id)
                .map_err(|e| ApiError::from_headers(e, &headers))?;
            Ok(Json(json!({
                "ok": true,
                "site": updated,
                "capabilities": caps,
            })))
        }
        Err(err) => Ok(Json(json!({
            "ok": false,
            "message": err.to_string(),
        }))),
    }
}

async fn site_events(
    State(state): State<AppState>,
    Path((company_id, site_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let events = state
        .repos
        .wordpress
        .list_events(&company_id, &site_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "events": events })))
}

async fn list_resources(
    State(state): State<AppState>,
    Path((company_id, site_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Query(query): Query<ResourceListQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let resource = query.resource.as_deref().unwrap_or("posts");
    let items = list_wordpress_resources(
        &state.client,
        &state.repos,
        &company_id,
        &site_id,
        resource,
        query.search.as_deref(),
    )
    .await
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "items": items })))
}

async fn list_jobs(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let jobs = state
        .repos
        .wordpress
        .list_jobs(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "jobs": jobs })))
}

async fn get_job(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let job = state
        .repos
        .wordpress
        .find_job(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("WordPress job not found."), &headers)
        })?;
    Ok(Json(json!({ "job": job })))
}

async fn create_job(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateJobBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let payload = json!({
        "resource": body.resource,
        "resourceId": body.resource_id,
        "data": body.data,
        "sourceJobId": body.source_job_id,
        "urls": body.urls,
    });
    let idem = body.idempotency_key.unwrap_or_else(ma_core::new_id);
    let job = state
        .repos
        .wordpress
        .create_job(
            &company_id,
            &body.site_id,
            &user.id,
            &body.action,
            &payload,
            &idem,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "job": job }))))
}

async fn approve_job(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ApproveJobBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let job = state
        .repos
        .wordpress
        .approve_job(&company_id, &job_id, &user.id, Some(&body.hash))
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "job": job })))
}

async fn cancel_job(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let (_status, job) = state
        .repos
        .wordpress
        .cancel_job(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "job": job })))
}
