//! Health probes (`/healthz`, `/readyz`), system status (`/api/system/status`), and SPA static asset serving.

use std::path::{Component, PathBuf};

use axum::extract::State;
use axum::http::{header, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use serde_json::json;

use crate::http::ApiError;
use crate::state::AppState;

/// Registers health, readiness, and catalog status endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/api/system/status", get(system_status))
}

async fn healthz() -> impl IntoResponse {
    (StatusCode::OK, Json(json!({ "ok": true, "status": "ok" })))
}

async fn readyz(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let defs = state.repos.team.list_agent_defs()?;
    let skills = state.repos.team.list_skills()?;
    let ready = !defs.is_empty() && !skills.is_empty();
    let status = if ready {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    Ok((
        status,
        Json(json!({
            "ready": ready,
            "status": if ready { "ready" } else { "not_ready" },
            "agentDefs": defs.len(),
            "skills": skills.len(),
        })),
    ))
}

async fn system_status(State(state): State<AppState>) -> Result<impl IntoResponse, ApiError> {
    let defs = state.repos.team.list_agent_defs()?;
    let skills = state.repos.team.list_skills()?;
    let providers = state.repos.llm.list_providers("", false)?;
    let mut model_count = 0usize;
    for p in providers {
        model_count += state
            .repos
            .llm
            .list_models_for_provider(&p.id, false)?
            .len();
    }
    let ready = !defs.is_empty() && !skills.is_empty();
    let applied = state.repos.db.applied_migrations()?;
    let problem = if ready {
        None
    } else {
        Some("Built-in agent definitions or skills catalog is not seeded.")
    };

    Ok(Json(json!({
        "ready": ready,
        "catalog": {
            "ready": ready,
            "agentDefs": defs.len(),
            "skills": skills.len(),
            "models": model_count,
            "problem": problem,
        },
        "appliedMigrations": applied,
    })))
}

/// Fallback handler returning `404` JSON for unknown `/api/*` paths and serving built SPA files
/// from `WEB_DIST` (falling back to `index.html`) for browser navigation requests.
pub async fn spa_or_api_not_found(State(state): State<AppState>, uri: Uri) -> Response {
    let path = uri.path();
    if path.starts_with("/api/") {
        return ApiError::from(
            ma_core::AppError::not_found("This endpoint does not exist.")
                .with_key("errors.generic.endpointNotFound"),
        )
        .into_response();
    }

    let Some(ref web_dist) = state.config.web_dist else {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    };

    let rel = path.trim_start_matches('/');
    if state.config.is_production && rel.to_ascii_lowercase().ends_with(".map") {
        return (StatusCode::NOT_FOUND, "Not Found").into_response();
    }
    if !rel.is_empty() {
        if let Some(candidate) = safe_join(web_dist, rel) {
            if candidate.is_file() {
                if let Ok(bytes) = tokio::fs::read(&candidate).await {
                    let mime = content_type_for_path(&candidate);
                    let cache = if rel.starts_with("assets/") {
                        "public, max-age=31536000, immutable"
                    } else {
                        "no-cache"
                    };
                    return (
                        StatusCode::OK,
                        [
                            (header::CONTENT_TYPE, mime),
                            (header::CACHE_CONTROL, cache),
                            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
                        ],
                        bytes,
                    )
                        .into_response();
                }
            }
        }
    }

    let index_path = web_dist.join("index.html");
    match tokio::fs::read(&index_path).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                (header::CACHE_CONTROL, "no-cache"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, "Not Found").into_response(),
    }
}

fn safe_join(root: &std::path::Path, rel: &str) -> Option<PathBuf> {
    let mut joined = root.to_path_buf();
    for comp in std::path::Path::new(rel).components() {
        match comp {
            Component::Normal(part) => joined.push(part),
            _ => return None,
        }
    }
    Some(joined)
}

fn content_type_for_path(path: &std::path::Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "application/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("ico") => "image/x-icon",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("txt") => "text/plain; charset=utf-8",
        Some("xml") => "application/xml; charset=utf-8",
        Some("webmanifest") => "application/manifest+json; charset=utf-8",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}
