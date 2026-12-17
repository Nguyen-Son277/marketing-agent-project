//! Company LLM providers, API keys, model catalog/import/purge, tier routes,
//! external integrations, and budget/concurrency limits routes.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use axum::extract::{Path, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::AppError;
use ma_db::repos::llm::{
    CreateModelInput, CreateProviderInput, UpdateModelPatch, UpdateProviderPatch,
};
use ma_llm::{
    probe_provider_models, read_company_limits, write_company_limits, OrchestratorLimits,
};

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::services::view_mappers::{
    integration_view, limits_view, model_option_view, provider_view,
};
use crate::state::AppState;

/// Registers `/providers*`, `/models*`, `/routes`, `/integrations*`, and `/limits`.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}";
    Router::new()
        .route(
            &format!("{base}/providers"),
            get(list_providers).post(create_provider),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}"),
            patch(update_provider).delete(delete_provider),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/test"),
            post(test_provider),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/keys"),
            get(list_provider_keys).post(create_provider_key),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/keys/{{key_id}}"),
            patch(update_provider_key).delete(delete_provider_key),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/keys/{{key_id}}/test"),
            post(test_provider_key),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/fetch-models"),
            post(fetch_models),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/import-models"),
            post(import_models),
        )
        .route(
            &format!("{base}/providers/{{provider_id}}/purge-models"),
            post(purge_models),
        )
        .route(&format!("{base}/models"), post(create_model))
        .route(
            &format!("{base}/models/{{model_id}}"),
            patch(update_model).delete(delete_model),
        )
        .route(
            &format!("{base}/routes"),
            get(list_routes).post(upsert_route),
        )
        .route(
            &format!("{base}/integrations"),
            get(list_integrations).post(upsert_integration),
        )
        .route(
            &format!("{base}/integrations/{{integration_id}}"),
            delete(delete_integration),
        )
        .route(
            &format!("{base}/integrations/{{integration_id}}/test"),
            post(test_integration),
        )
        .route(
            &format!("{base}/limits"),
            get(get_limits).patch(update_limits),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProviderBody {
    name: String,
    kind: String,
    base_url: String,
    api_key: Option<String>,
    api_key_label: Option<String>,
    key_usage_mode: Option<String>,
    extra: Option<Value>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProviderBody {
    name: Option<String>,
    kind: Option<String>,
    base_url: Option<String>,
    key_usage_mode: Option<String>,
    extra: Option<Value>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OptionalKeyIdBody {
    key_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateProviderKeyBody {
    label: String,
    api_key: String,
    priority: Option<i64>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateProviderKeyBody {
    label: Option<String>,
    api_key: Option<String>,
    priority: Option<i64>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportModelItem {
    model_id: String,
    label: Option<String>,
    context_window: Option<i64>,
    max_output: Option<i64>,
    supports_tools: Option<bool>,
    supports_vision: Option<bool>,
    cost_in_per_mtok: Option<f64>,
    cost_out_per_mtok: Option<f64>,
}

#[derive(Deserialize)]
struct ImportModelsBody {
    models: Vec<ImportModelItem>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateModelBody {
    provider_id: String,
    model_id: String,
    label: String,
    context_window: Option<i64>,
    max_output: Option<i64>,
    supports_tools: Option<bool>,
    supports_vision: Option<bool>,
    cost_in_per_mtok: Option<f64>,
    cost_out_per_mtok: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateModelBody {
    label: Option<String>,
    enabled: Option<bool>,
    context_window: Option<i64>,
    max_output: Option<i64>,
    supports_tools: Option<bool>,
    supports_vision: Option<bool>,
    cost_in_per_mtok: Option<f64>,
    cost_out_per_mtok: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpsertRouteBody {
    agent_def_id: String,
    tier: String,
    model_fk: String,
    reasoning_effort: Option<String>,
    max_tokens: Option<i64>,
    priority: Option<i64>,
}

#[derive(Deserialize)]
struct UpsertIntegrationBody {
    kind: String,
    name: String,
    config: Value,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateLimitsBody {
    daily_cost_usd: Option<f64>,
    task_cost_usd: Option<f64>,
    max_steps_per_run: Option<usize>,
    max_peer_rounds: Option<usize>,
    max_revisions_per_task: Option<usize>,
    max_parallel_tasks: Option<usize>,
}

fn ensure_provider_readable(
    state: &AppState,
    company_id: &str,
    provider_id: &str,
    headers: &HeaderMap,
) -> Result<ma_db::LlmProviderRecord, ApiError> {
    let p = state
        .repos
        .llm
        .find_provider(provider_id)
        .map_err(|e| ApiError::from_headers(e, headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Provider not found."), headers)
        })?;
    if let Some(ref owner_cid) = p.company_id {
        if owner_cid != company_id {
            return Err(ApiError::from_headers(
                AppError::not_found("Provider not found."),
                headers,
            ));
        }
    }
    Ok(p)
}

fn ensure_provider_writable(
    state: &AppState,
    company_id: &str,
    provider_id: &str,
    headers: &HeaderMap,
) -> ApiResult<ma_db::LlmProviderRecord> {
    let p = ensure_provider_readable(state, company_id, provider_id, headers)?;
    if p.company_id.as_deref() != Some(company_id) {
        return Err(ApiError::from_headers(
            AppError::not_found("Provider not found."),
            headers,
        ));
    }
    Ok(p)
}
fn ensure_key(
    state: &AppState,
    provider_id: &str,
    key_id: &str,
    headers: &HeaderMap,
) -> ApiResult<()> {
    if !state
        .repos
        .llm
        .list_provider_keys(provider_id, true)
        .map_err(|e| ApiError::from_headers(e, headers))?
        .iter()
        .any(|k| k.id == key_id)
    {
        return Err(ApiError::from_headers(
            AppError::not_found("Provider key not found."),
            headers,
        ));
    }
    Ok(())
}
async fn list_providers(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let list = state
        .repos
        .llm
        .list_providers(&company_id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut views = Vec::with_capacity(list.len());
    for p in &list {
        views
            .push(provider_view(&state.repos, p).map_err(|e| ApiError::from_headers(e, &headers))?);
    }
    Ok(Json(json!({ "providers": views })))
}

async fn create_provider(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateProviderBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let url = &body.base_url;
    ma_tools::ssrf::assert_url_syntax_safe(url, false, &state.config.llm_allowed_private_origins)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let provider = state
        .repos
        .llm
        .create_provider(CreateProviderInput {
            company_id: Some(company_id.clone()),
            name: body.name,
            kind: body.kind,
            base_url: body.base_url,
            key_usage_mode: body.key_usage_mode,
            extra: body.extra,
            enabled: Some(body.enabled.unwrap_or(true)),
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    if let Some(ref api_key) = body.api_key {
        if !api_key.trim().is_empty() {
            let label = body
                .api_key_label
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Default");
            state
                .repos
                .llm
                .create_provider_key(&provider.id, label, api_key.trim(), 0, true)
                .map_err(|e| ApiError::from_headers(e, &headers))?;
        }
    }
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "provider.create",
        Some(&provider.id),
        None,
    );
    let view =
        provider_view(&state.repos, &provider).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "provider": view }))))
}

async fn update_provider(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateProviderBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    if let Some(url) = &body.base_url {
        ma_tools::ssrf::assert_url_syntax_safe(
            url,
            false,
            &state.config.llm_allowed_private_origins,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    let updated = state
        .repos
        .llm
        .update_provider(
            &provider_id,
            UpdateProviderPatch {
                name: body.name,
                kind: body.kind,
                base_url: body.base_url,
                key_usage_mode: body.key_usage_mode,
                extra: body.extra,
                enabled: body.enabled,
            },
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view =
        provider_view(&state.repos, &updated).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "provider": view })))
}

async fn delete_provider(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    state
        .repos
        .llm
        .delete_provider(&provider_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test_provider(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<OptionalKeyIdBody>>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let provider = ensure_provider_readable(&state, &company_id, &provider_id, &headers)?;
    let key_id = body.and_then(|b| b.0.key_id);
    if let Some(id) = &key_id {
        ensure_key(&state, &provider_id, id, &headers)?;
    }
    Ok(Json(
        run_provider_probe(&state, &provider, key_id.as_deref()).await,
    ))
}

async fn list_provider_keys(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let _ = ensure_provider_readable(&state, &company_id, &provider_id, &headers)?;
    let keys: Vec<Value> = state
        .repos
        .llm
        .list_provider_keys(&provider_id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|k| {
            json!({
                "id": k.id,
                "label": k.label,
                "hint": k.hint,
                "priority": k.priority,
                "enabled": k.enabled,
            })
        })
        .collect();
    Ok(Json(json!({ "keys": keys })))
}

async fn create_provider_key(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateProviderKeyBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    let key = state
        .repos
        .llm
        .create_provider_key(
            &provider_id,
            &body.label,
            &body.api_key,
            body.priority.unwrap_or(0),
            body.enabled.unwrap_or(true),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "key": {
                "id": key.id,
                "label": key.label,
                "hint": key.hint,
                "priority": key.priority,
                "enabled": key.enabled,
            }
        })),
    ))
}

async fn update_provider_key(
    State(state): State<AppState>,
    Path((company_id, provider_id, key_id)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateProviderKeyBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    ensure_key(&state, &provider_id, &key_id, &headers)?;
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    let key = state
        .repos
        .llm
        .update_provider_key(
            &key_id,
            body.label,
            body.api_key,
            body.priority,
            body.enabled,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "key": {
            "id": key.id,
            "label": key.label,
            "hint": key.hint,
            "priority": key.priority,
            "enabled": key.enabled,
        }
    })))
}

async fn delete_provider_key(
    State(state): State<AppState>,
    Path((company_id, provider_id, key_id)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    ensure_key(&state, &provider_id, &key_id, &headers)?;
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    state
        .repos
        .llm
        .delete_provider_key(&key_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test_provider_key(
    State(state): State<AppState>,
    Path((company_id, provider_id, key_id)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    ensure_key(&state, &provider_id, &key_id, &headers)?;
    let provider = ensure_provider_readable(&state, &company_id, &provider_id, &headers)?;
    Ok(Json(
        run_provider_probe(&state, &provider, Some(&key_id)).await,
    ))
}

async fn run_provider_probe(
    state: &AppState,
    provider: &ma_db::LlmProviderRecord,
    key_id: Option<&str>,
) -> Value {
    let start = Instant::now();
    let api_key = match key_id {
        Some(kid) => match state.repos.llm.decrypt_provider_key(kid) {
            Ok(k) => k.api_key,
            Err(e) => {
                return json!({
                    "ok": false,
                    "message": e.to_string(),
                    "latencyMs": start.elapsed().as_millis() as i64,
                });
            }
        },
        None => match state.repos.llm.select_provider_key(provider, &[]) {
            Ok(Some(k)) => k.api_key,
            Ok(None) => String::new(),
            Err(e) => {
                return json!({
                    "ok": false,
                    "message": e.to_string(),
                    "latencyMs": start.elapsed().as_millis() as i64,
                });
            }
        },
    };
    match probe_provider_models(&state.llm_client, provider, &api_key).await {
        Ok((models, latency_ms)) => json!({
            "ok": true,
            "message": format!("Connected successfully ({} models discovered).", models.len()),
            "latencyMs": latency_ms,
            "modelsSeen": models.len(),
        }),
        Err(e) => json!({
            "ok": false,
            "message": e.to_string(),
            "latencyMs": start.elapsed().as_millis() as i64,
        }),
    }
}

async fn fetch_models(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<OptionalKeyIdBody>>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let provider = ensure_provider_readable(&state, &company_id, &provider_id, &headers)?;

    let start = Instant::now();
    let key_id = body.and_then(|b| b.0.key_id);
    if let Some(id) = &key_id {
        ensure_key(&state, &provider_id, id, &headers)?;
    }
    let api_key = match key_id {
        Some(kid) => {
            state
                .repos
                .llm
                .decrypt_provider_key(&kid)
                .map_err(|e| ApiError::from_headers(e, &headers))?
                .api_key
        }
        None => state
            .repos
            .llm
            .select_provider_key(&provider, &[])
            .map_err(|e| ApiError::from_headers(e, &headers))?
            .map(|k| k.api_key)
            .unwrap_or_default(),
    };
    let existing: HashSet<String> = state
        .repos
        .llm
        .list_models_for_provider(&provider.id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|m| m.model_id)
        .collect();

    match probe_provider_models(&state.llm_client, &provider, &api_key).await {
        Ok((remote, latency_ms)) => {
            let models: Vec<Value> = remote
                .into_iter()
                .map(|m| {
                    json!({
                        "modelId": m.model_id,
                        "label": m.label,
                        "alreadyAdded": existing.contains(&m.model_id),
                    })
                })
                .collect();
            Ok(Json(json!({
                "ok": true,
                "message": format!("Discovered {} models.", models.len()),
                "latencyMs": latency_ms,
                "models": models,
            })))
        }
        Err(e) => Ok(Json(json!({
            "ok": false,
            "message": e.to_string(),
            "latencyMs": start.elapsed().as_millis() as i64,
            "models": [],
        }))),
    }
}

async fn import_models(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ImportModelsBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let provider = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;

    let existing: HashSet<String> = state
        .repos
        .llm
        .list_models_for_provider(&provider.id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|m| m.model_id)
        .collect();
    let mut created = Vec::new();
    let mut skipped = Vec::new();
    for item in body.models {
        if existing.contains(&item.model_id) {
            skipped.push(item.model_id);
            continue;
        }
        let label = item.label.unwrap_or_else(|| item.model_id.clone());
        match state.repos.llm.create_model(CreateModelInput {
            provider_id: provider.id.clone(),
            model_id: item.model_id.clone(),
            label,
            context_window: item.context_window.unwrap_or(128_000),
            max_output: item.max_output.unwrap_or(8_192),
            supports_tools: item.supports_tools.unwrap_or(true),
            supports_vision: item.supports_vision.unwrap_or(false),
            cost_in_per_mtok: item.cost_in_per_mtok.unwrap_or(0.0),
            cost_out_per_mtok: item.cost_out_per_mtok.unwrap_or(0.0),
            enabled: true,
        }) {
            Ok(m) => {
                if let Ok(v) = model_option_view(&state.repos, &m, &provider.name) {
                    created.push(v);
                }
            }
            Err(_) => skipped.push(item.model_id),
        }
    }
    Ok((
        StatusCode::CREATED,
        Json(json!({ "created": created, "skipped": skipped })),
    ))
}

async fn purge_models(
    State(state): State<AppState>,
    Path((company_id, provider_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let _ = ensure_provider_writable(&state, &company_id, &provider_id, &headers)?;
    let deleted = state
        .repos
        .llm
        .purge_unused_models(&provider_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "deleted": deleted })))
}

async fn create_model(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateModelBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let provider = ensure_provider_writable(&state, &company_id, &body.provider_id, &headers)?;
    let model = state
        .repos
        .llm
        .create_model(CreateModelInput {
            provider_id: provider.id,
            model_id: body.model_id,
            label: body.label,
            context_window: body.context_window.unwrap_or(128_000),
            max_output: body.max_output.unwrap_or(8_192),
            supports_tools: body.supports_tools.unwrap_or(true),
            supports_vision: body.supports_vision.unwrap_or(false),
            cost_in_per_mtok: body.cost_in_per_mtok.unwrap_or(0.0),
            cost_out_per_mtok: body.cost_out_per_mtok.unwrap_or(0.0),
            enabled: true,
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = model_option_view(&state.repos, &model, &provider.name)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "model": view }))))
}

async fn update_model(
    State(state): State<AppState>,
    Path((company_id, model_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateModelBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let existing = state
        .repos
        .llm
        .find_model(&model_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Model not found."), &headers))?;
    let provider = ensure_provider_writable(&state, &company_id, &existing.provider_id, &headers)?;
    let updated = state
        .repos
        .llm
        .update_model(
            &model_id,
            UpdateModelPatch {
                label: body.label,
                enabled: body.enabled,
                context_window: body.context_window,
                max_output: body.max_output,
                supports_tools: body.supports_tools,
                supports_vision: body.supports_vision,
                cost_in_per_mtok: body.cost_in_per_mtok,
                cost_out_per_mtok: body.cost_out_per_mtok,
            },
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = model_option_view(&state.repos, &updated, &provider.name)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "model": view })))
}

async fn delete_model(
    State(state): State<AppState>,
    Path((company_id, model_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let existing = state
        .repos
        .llm
        .find_model(&model_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Model not found."), &headers))?;
    let _ = ensure_provider_writable(&state, &company_id, &existing.provider_id, &headers)?;
    state
        .repos
        .llm
        .delete_model(&model_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_routes(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let defs: HashMap<String, String> = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|d| (d.id, d.role))
        .collect();
    let models: HashMap<String, String> = state
        .repos
        .llm
        .list_models_for_company(&company_id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|m| (m.id, m.label))
        .collect();
    let routes: Vec<Value> = state
        .repos
        .llm
        .list_routes(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|r| {
            json!({
                "id": r.id,
                "agentDefId": r.agent_def_id,
                "role": defs.get(&r.agent_def_id).cloned().unwrap_or_default(),
                "tier": r.tier,
                "modelFk": r.model_fk,
                "modelLabel": models.get(&r.model_fk).cloned().unwrap_or_default(),
                "reasoningEffort": r.reasoning_effort,
                "maxTokens": r.max_tokens,
                "priority": r.priority,
            })
        })
        .collect();
    Ok(Json(json!({ "routes": routes })))
}

async fn upsert_route(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpsertRouteBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let r = state
        .repos
        .llm
        .upsert_route(
            &company_id,
            &body.agent_def_id,
            &body.tier,
            &body.model_fk,
            body.reasoning_effort,
            body.max_tokens,
            body.priority.unwrap_or(0),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let def_role = state
        .repos
        .team
        .find_agent_def_by_id(&r.agent_def_id)
        .ok()
        .flatten()
        .map(|d| d.role)
        .unwrap_or_default();
    let model_label = state
        .repos
        .llm
        .find_model(&r.model_fk)
        .ok()
        .flatten()
        .map(|m| m.label)
        .unwrap_or_default();
    Ok(Json(json!({
        "route": {
            "id": r.id,
            "agentDefId": r.agent_def_id,
            "role": def_role,
            "tier": r.tier,
            "modelFk": r.model_fk,
            "modelLabel": model_label,
            "reasoningEffort": r.reasoning_effort,
            "maxTokens": r.max_tokens,
            "priority": r.priority,
        }
    })))
}

async fn list_integrations(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let list: Vec<Value> = state
        .repos
        .accounting
        .list_integrations(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .iter()
        .map(integration_view)
        .collect();
    Ok(Json(json!({ "integrations": list })))
}

async fn upsert_integration(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpsertIntegrationBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    if body.kind == "email-imap" {
        ma_tools::ImapConfig::from_json(&body.config)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    let rec = state
        .repos
        .accounting
        .upsert_integration(
            &company_id,
            &body.kind,
            &body.name,
            &body.config,
            "configured",
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "integration.upsert",
        Some(&rec.kind),
        None,
    );
    Ok(Json(json!({ "integration": integration_view(&rec) })))
}

async fn delete_integration(
    State(state): State<AppState>,
    Path((company_id, integration_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .accounting
        .delete_integration(&company_id, &integration_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn test_integration(
    State(state): State<AppState>,
    Path((company_id, integration_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let start = Instant::now();
    let rec = state
        .repos
        .accounting
        .find_integration(&company_id, &integration_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Integration not found."), &headers)
        })?;
    let cfg = state
        .repos
        .accounting
        .decrypt_integration_config(&rec)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    if rec.kind == "email-imap" {
        let Some(cfg_val) = cfg.as_ref() else {
            let _ = state
                .repos
                .accounting
                .set_integration_status(&company_id, &rec.id, "error");
            return Ok(Json(json!({
                "ok": false,
                "message": "IMAP configuration is empty.",
                "status": "error",
                "latencyMs": start.elapsed().as_millis() as i64,
            })));
        };
        let parsed = match ma_tools::ImapConfig::from_json(cfg_val) {
            Ok(c) => c,
            Err(err) => {
                let _ =
                    state
                        .repos
                        .accounting
                        .set_integration_status(&company_id, &rec.id, "error");
                return Ok(Json(json!({
                    "ok": false,
                    "message": err.message,
                    "status": "error",
                    "latencyMs": start.elapsed().as_millis() as i64,
                })));
            }
        };
        return match ma_tools::verify_imap_connection(&parsed).await {
            Ok(info) => {
                let _ = state.repos.accounting.set_integration_status(
                    &company_id,
                    &rec.id,
                    "connected",
                );
                Ok(Json(json!({
                    "ok": true,
                    "message": format!(
                        "IMAP connected (read-only EXAMINE {} — {} messages).",
                        info.folder, info.exists
                    ),
                    "status": "connected",
                    "latencyMs": start.elapsed().as_millis() as i64,
                })))
            }
            Err(err) => {
                let _ =
                    state
                        .repos
                        .accounting
                        .set_integration_status(&company_id, &rec.id, "error");
                Ok(Json(json!({
                    "ok": false,
                    "message": ma_tools::redact_secret(&err.message, &parsed.password),
                    "status": "error",
                    "latencyMs": start.elapsed().as_millis() as i64,
                })))
            }
        };
    }

    let ok = cfg
        .as_ref()
        .and_then(Value::as_object)
        .map(|o| !o.is_empty())
        .unwrap_or(false);
    let status = if ok { "connected" } else { "error" };
    let _ = state
        .repos
        .accounting
        .set_integration_status(&company_id, &rec.id, status);
    Ok(Json(json!({
        "ok": ok,
        "message": if ok {
            "Integration credentials decrypted and verified."
        } else {
            "Integration configuration is empty."
        },
        "status": status,
        "latencyMs": start.elapsed().as_millis() as i64,
    })))
}

async fn get_limits(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let view =
        limits_view(&state.repos, &company_id).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(view))
}

async fn update_limits(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateLimitsBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let cur = read_company_limits(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let next = OrchestratorLimits {
        daily_cost_usd: body.daily_cost_usd.unwrap_or(cur.daily_cost_usd).max(0.0),
        task_cost_usd: body.task_cost_usd.unwrap_or(cur.task_cost_usd).max(0.0),
        max_steps_per_run: body
            .max_steps_per_run
            .unwrap_or(cur.max_steps_per_run)
            .clamp(1, 50),
        max_peer_rounds: body
            .max_peer_rounds
            .unwrap_or(cur.max_peer_rounds)
            .clamp(0, 10),
        max_revisions_per_task: body
            .max_revisions_per_task
            .unwrap_or(cur.max_revisions_per_task)
            .clamp(0, 10),
        max_parallel_tasks: body
            .max_parallel_tasks
            .unwrap_or(cur.max_parallel_tasks)
            .clamp(1, 10),
    };
    write_company_limits(&state.repos, &company_id, &next)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view =
        limits_view(&state.repos, &company_id).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(view))
}
