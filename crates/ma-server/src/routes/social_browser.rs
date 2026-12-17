//! Social Browser automation control plane routes (`/api/companies/{company_id}/social-browser*`).
//!
//! Proxies desktop health, mode switches, PNG screenshots, and human keyboard/mouse input
//! to the isolated Playwright `apps/browser-worker` service while enforcing tenant isolation,
//! Origin CSRF checks, and 256 MiB streaming asset uploads.

use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{header, Extensions, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{new_id, AppError};
use ma_tools::assert_browser_worker_origin;

fn browser_asset_path(
    companies_root: &std::path::Path,
    company_id: &str,
    asset_id: &str,
) -> std::path::PathBuf {
    companies_root
        .join(company_id)
        .join("browser-assets")
        .join(asset_id)
}

use crate::http::{
    assert_same_origin_for_config, require_auth_user, require_manage, require_membership, ApiError,
    ApiResult,
};
use crate::state::AppState;

const MAX_BROWSER_ASSET_BYTES: usize = 256 * 1024 * 1024;

/// Registers `/api/companies/{company_id}/social-browser*` routes.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/social-browser";
    Router::new()
        .route(base, get(overview))
        .route(&format!("{base}/desktops"), post(create_desktop))
        .route(
            &format!("{base}/desktops/{{desktop_id}}"),
            patch(update_desktop).delete(delete_desktop),
        )
        .route(
            &format!("{base}/desktops/{{desktop_id}}/test"),
            post(test_desktop),
        )
        .route(
            &format!("{base}/desktops/{{desktop_id}}/mode"),
            post(set_desktop_mode),
        )
        .route(
            &format!("{base}/desktops/{{desktop_id}}/screen"),
            get(get_desktop_screen),
        )
        .route(
            &format!("{base}/desktops/{{desktop_id}}/input"),
            post(send_human_input),
        )
        .route(&format!("{base}/channels"), post(create_channel))
        .route(
            &format!("{base}/channels/{{channel_id}}"),
            patch(update_channel).delete(delete_channel),
        )
        .route(&format!("{base}/contents"), post(create_content))
        .route(
            &format!("{base}/contents/{{content_id}}"),
            patch(update_content).delete(delete_content),
        )
        .route(
            &format!("{base}/contents/{{content_id}}/assets"),
            post(upload_asset).layer(DefaultBodyLimit::max(MAX_BROWSER_ASSET_BYTES + 64 * 1024)),
        )
        .route(
            &format!("{base}/assets/{{asset_id}}"),
            get(download_asset).delete(delete_asset),
        )
        .route(&format!("{base}/jobs"), get(list_jobs).post(create_job))
        .route(&format!("{base}/jobs/{{job_id}}"), get(get_job))
        .route(&format!("{base}/jobs/{{job_id}}/run"), post(run_job))
        .route(
            &format!("{base}/jobs/{{job_id}}/approve"),
            post(approve_job),
        )
        .route(&format!("{base}/jobs/{{job_id}}/cancel"), post(cancel_job))
        .route(&format!("{base}/jobs/{{job_id}}/events"), get(job_events))
}

#[derive(Deserialize)]
struct DesktopBody {
    name: String,
    endpoint: String,
    token: Option<String>,
    region: Option<String>,
}

#[derive(Deserialize)]
struct ModeBody {
    mode: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChannelBody {
    desktop_id: String,
    platform: String,
    name: String,
    entry_url: String,
    #[serde(default)]
    allowed_hosts: Vec<String>,
    #[serde(default)]
    instructions: Option<String>,
    #[serde(default)]
    can_post: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContentBody {
    title: String,
    #[serde(alias = "body")]
    caption: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JobBody {
    channel_id: String,
    content_id: Option<String>,
    #[serde(alias = "kind")]
    action: String,
    #[serde(default, alias = "instructions")]
    prompt: Option<String>,
    #[serde(default)]
    idempotency_key: Option<String>,
}

async fn overview(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let desktops = state
        .repos
        .social_browser
        .list_desktops(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let channels = state
        .repos
        .social_browser
        .list_channels(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let contents = state
        .repos
        .social_browser
        .list_contents(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let jobs = state
        .repos
        .social_browser
        .list_jobs(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "desktops": desktops,
            "channels": channels,
            "contents": contents,
            "jobs": jobs,
            "canManage": matches!(role.as_str(), "owner" | "admin"),
        })),
    ))
}

async fn create_desktop(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<DesktopBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    assert_browser_worker_origin(&body.endpoint, &state.config.browser_worker_allowed_origins)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let token = body.token.as_deref().unwrap_or("");
    let desktop = state
        .repos
        .social_browser
        .create_desktop(
            &company_id,
            &body.name,
            &body.endpoint,
            token,
            body.region.as_deref().unwrap_or("default"),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "browser.desktop.create",
        Some(&desktop.id),
        None,
    );
    Ok((StatusCode::CREATED, Json(json!({ "desktop": desktop }))))
}

async fn update_desktop(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<DesktopBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    assert_browser_worker_origin(&body.endpoint, &state.config.browser_worker_allowed_origins)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let desktop = state
        .repos
        .social_browser
        .update_desktop(
            &company_id,
            &desktop_id,
            Some(&body.name),
            Some(&body.endpoint),
            body.token.as_deref(),
            body.region.as_deref(),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "desktop": desktop })))
}

async fn test_desktop(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let health = state
        .tools
        .browser_worker
        .health(&state.repos, &company_id, &desktop_id)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(health))
}

async fn set_desktop_mode(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ModeBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let _ = state
        .tools
        .browser_worker
        .set_mode(&state.repos, &company_id, &desktop_id, &body.mode)
        .await;
    let updated = state
        .repos
        .social_browser
        .set_desktop_mode(&company_id, &desktop_id, &body.mode, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "desktop": updated })))
}

async fn get_desktop_screen(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let png = state
        .tools
        .browser_worker
        .screen(&state.repos, &company_id, &desktop_id)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/png"),
            (header::CACHE_CONTROL, "no-store, private"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::REFERRER_POLICY, "no-referrer"),
        ],
        png,
    )
        .into_response())
}

async fn send_human_input(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    state
        .tools
        .browser_worker
        .send_human_input(&state.repos, &company_id, &desktop_id, &body)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "ok": true })))
}

async fn create_channel(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ChannelBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let channel = state
        .repos
        .social_browser
        .create_channel(
            &company_id,
            &body.desktop_id,
            &body.name,
            &body.platform,
            &body.entry_url,
            &body.allowed_hosts,
            body.instructions.as_deref().unwrap_or(""),
            body.can_post.unwrap_or(false),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "channel": channel }))))
}

async fn update_channel(
    State(state): State<AppState>,
    Path((company_id, channel_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ChannelBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let channel = state
        .repos
        .social_browser
        .update_channel(
            &company_id,
            &channel_id,
            Some(&body.desktop_id),
            Some(&body.name),
            Some(&body.platform),
            Some(&body.entry_url),
            Some(&body.allowed_hosts),
            body.instructions.as_deref(),
            body.can_post,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "channel": channel })))
}

async fn create_content(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ContentBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let content = state
        .repos
        .social_browser
        .create_content(&company_id, &body.title, &body.caption)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "content": content }))))
}

async fn update_content(
    State(state): State<AppState>,
    Path((company_id, content_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ContentBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let content = state
        .repos
        .social_browser
        .update_content(
            &company_id,
            &content_id,
            Some(&body.title),
            Some(&body.caption),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "content": content })))
}

async fn upload_asset(
    State(state): State<AppState>,
    Path((company_id, content_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;

    while let Some(mut field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::from_headers(AppError::validation(e.to_string()), &headers))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field.file_name().unwrap_or("asset.bin").to_string();
        let mime_type = field
            .content_type()
            .unwrap_or("application/octet-stream")
            .to_string();
        let asset_id = new_id();
        let path = browser_asset_path(&state.config.companies_root, &company_id, &asset_id);
        if let Some(parent) = path.parent() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(|e| ApiError::from_headers(AppError::internal(e.to_string()), &headers))?;
        }

        // The random path is unpublished until add_asset succeeds. Clean up on cancellation too.
        struct PendingFile(Option<std::path::PathBuf>);
        impl Drop for PendingFile {
            fn drop(&mut self) {
                if let Some(path) = self.0.take() {
                    let _ = std::fs::remove_file(path);
                }
            }
        }
        use tokio::io::AsyncWriteExt;
        let io_error =
            |e: std::io::Error| ApiError::from_headers(AppError::internal(e.to_string()), &headers);
        let mut file = tokio::fs::File::create_new(&path).await.map_err(io_error)?;
        let mut pending = PendingFile(Some(path));
        let mut size = 0usize;
        while let Some(chunk) = field
            .chunk()
            .await
            .map_err(|e| ApiError::from_headers(AppError::validation(e.to_string()), &headers))?
        {
            size = size.saturating_add(chunk.len());
            if size > MAX_BROWSER_ASSET_BYTES {
                return Err(ApiError::from_headers(
                    AppError::validation("Asset exceeds 256 MiB."),
                    &headers,
                ));
            }
            file.write_all(&chunk).await.map_err(io_error)?;
        }
        file.flush().await.map_err(io_error)?;
        drop(file);
        let asset = state
            .repos
            .social_browser
            .add_asset(
                &company_id,
                &content_id,
                &asset_id,
                &filename,
                &mime_type,
                size as i64,
            )
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        pending.0 = None;
        return Ok((StatusCode::CREATED, Json(json!({ "asset": asset }))));
    }

    Err(ApiError::from_headers(
        AppError::validation("Multipart form is missing 'file'."),
        &headers,
    ))
}

async fn download_asset(
    State(state): State<AppState>,
    Path((company_id, asset_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let asset = state
        .repos
        .social_browser
        .find_asset(&company_id, &asset_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Browser asset not found."), &headers)
        })?;
    let path = browser_asset_path(&state.config.companies_root, &asset.company_id, &asset.id);
    let bytes = tokio::fs::read(&path).await.map_err(|_| {
        ApiError::from_headers(
            AppError::not_found("Asset binary missing on disk."),
            &headers,
        )
    })?;
    let disp = format!(
        "attachment; filename*=UTF-8''{}",
        percent_encoding::utf8_percent_encode(&asset.filename, percent_encoding::NON_ALPHANUMERIC)
    );
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, asset.mime_type),
            (header::CONTENT_DISPOSITION, disp),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        bytes,
    )
        .into_response())
}

async fn delete_asset(
    State(state): State<AppState>,
    Path((company_id, asset_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    state
        .repos
        .social_browser
        .delete_asset(&company_id, &asset_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = tokio::fs::remove_file(browser_asset_path(
        &state.config.companies_root,
        &company_id,
        &asset_id,
    ))
    .await;
    Ok(Json(json!({ "deleted": true })))
}

async fn create_job(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<JobBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let idem = body.idempotency_key.unwrap_or_else(new_id);
    let job = state
        .repos
        .social_browser
        .create_job(
            &company_id,
            &body.channel_id,
            body.content_id.as_deref(),
            &body.action,
            body.prompt.as_deref().unwrap_or(""),
            &idem,
            &user.id,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "job": job }))))
}

async fn approve_job(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let job = state
        .repos
        .social_browser
        .update_job_status(&company_id, &job_id, "approved", None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state
        .repos
        .social_browser
        .add_job_event(&job.id, "approve", "approved");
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
    assert_same_origin_for_config(&headers, &state.config)?;
    let job = state
        .repos
        .social_browser
        .update_job_status(&company_id, &job_id, "cancelled", None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state
        .repos
        .social_browser
        .add_job_event(&job.id, "cancel", "cancelled");
    Ok(Json(json!({ "job": job })))
}

async fn job_events(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let _ = state
        .repos
        .social_browser
        .find_job(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Job not found."), &headers))?;
    let events = state
        .repos
        .social_browser
        .list_job_events(&job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "events": events })))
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
        .social_browser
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
        .social_browser
        .find_job(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Job not found."), &headers))?;
    let events = state
        .repos
        .social_browser
        .list_job_events(&job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "job": job, "events": events })))
}

async fn run_job(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;

    let job = state
        .repos
        .social_browser
        .find_job(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Job not found."), &headers))?;
    if job.status != "queued" {
        return Err(ApiError::from_headers(
            AppError::conflict("Only queued browser jobs can be started."),
            &headers,
        ));
    }
    let channel = state
        .repos
        .social_browser
        .find_channel(&company_id, &job.channel_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Channel not found."), &headers)
        })?;
    let desktop = state
        .repos
        .social_browser
        .find_desktop(&company_id, &channel.desktop_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Desktop not found."), &headers)
        })?;
    if desktop.mode != "agent" {
        return Err(ApiError::from_headers(
            AppError::conflict(
                "Switch this browser environment to Agent mode before running jobs.",
            ),
            &headers,
        ));
    }

    let running = state
        .repos
        .social_browser
        .update_job_status(&company_id, &job.id, "running", None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.social_browser.set_desktop_mode(
        &company_id,
        &desktop.id,
        "agent",
        Some(&job.id),
    );
    let _ = state
        .repos
        .social_browser
        .add_job_event(&job.id, "run", "started");

    let bg_state = state.clone();
    let bg_company = company_id.clone();
    let bg_job = running.clone();
    let bg_channel = channel.clone();
    let bg_desktop_id = desktop.id.clone();
    tokio::spawn(async move {
        let nav_payload = json!({
            "operation": "navigate",
            "url": bg_channel.entry_url,
            "allowedHosts": bg_channel.allowed_hosts,
        });
        match bg_state
            .tools
            .browser_worker
            .agent_step(&bg_state.repos, &bg_company, &bg_desktop_id, &nav_payload)
            .await
        {
            Ok(resp) => {
                let _ = bg_state
                    .repos
                    .social_browser
                    .add_job_event(&bg_job.id, "navigate", "ok");
                let summary = resp
                    .get("title")
                    .and_then(Value::as_str)
                    .or_else(|| resp.get("url").and_then(Value::as_str))
                    .unwrap_or("Opened channel page");
                let (next_status, detail) = if bg_job.kind == "read" {
                    ("succeeded", format!("Read page: {summary}"))
                } else {
                    (
                        "waiting_human",
                        format!(
                            "Opened {summary}; human confirmation required to complete publish."
                        ),
                    )
                };
                let _ = bg_state.repos.social_browser.update_job_status(
                    &bg_company,
                    &bg_job.id,
                    next_status,
                    resp.get("url").and_then(Value::as_str),
                    Some(&detail),
                );
            }
            Err(err) => {
                let msg = err.to_string();
                let _ = bg_state
                    .repos
                    .social_browser
                    .add_job_event(&bg_job.id, "navigate", &msg);
                let _ = bg_state.repos.social_browser.update_job_status(
                    &bg_company,
                    &bg_job.id,
                    "failed",
                    None,
                    Some(&msg),
                );
            }
        }
        let _ = bg_state.repos.social_browser.set_desktop_mode(
            &bg_company,
            &bg_desktop_id,
            "agent",
            None,
        );
    });

    Ok((StatusCode::ACCEPTED, Json(json!({ "job": running }))))
}

async fn delete_desktop(
    State(state): State<AppState>,
    Path((company_id, desktop_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    state
        .repos
        .social_browser
        .delete_desktop(&company_id, &desktop_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "browser.desktop.delete",
        Some(&desktop_id),
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_channel(
    State(state): State<AppState>,
    Path((company_id, channel_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    state
        .repos
        .social_browser
        .delete_channel(&company_id, &channel_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "browser.channel.delete",
        Some(&channel_id),
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_content(
    State(state): State<AppState>,
    Path((company_id, content_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;
    let asset_ids = state
        .repos
        .social_browser
        .delete_content(&company_id, &content_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    for asset_id in asset_ids {
        let _ = tokio::fs::remove_file(browser_asset_path(
            &state.config.companies_root,
            &company_id,
            &asset_id,
        ))
        .await;
    }
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "browser.content.delete",
        Some(&content_id),
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}
