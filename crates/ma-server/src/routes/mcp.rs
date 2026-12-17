//! Model Context Protocol (MCP) external server management, OAuth PKCE flow,
//! and inbound JSON-RPC 2.0 MCP server endpoints (`/mcp/{company_id}`).

use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{Path, Query, State};
use axum::http::{header, Extensions, HeaderMap, Method, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{random_token, sha256_base64url, AppError};
use ma_db::repos::mcp::{CreateMcpServerInput, MCP_ACCESS_SCOPES};
use ma_tools::probe_mcp_server;

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::services::inbound_mcp::{
    build_client_configs, build_skill_zip, handle_json_rpc, inbound_tool_catalog,
    render_company_skill_md, McpRpcOutcome, SUPPORTED_PROTOCOL_VERSIONS,
};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/mcp-servers*`, `/api/companies/{company_id}/mcp-tokens*`,
/// `/api/companies/{company_id}/mcp/*` skill/setup routes, and inbound `/mcp/{company_id}` routes.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/mcp-servers";
    let tokens = "/api/companies/{company_id}/mcp-tokens";
    Router::new()
        .route(base, get(list_servers).post(create_server))
        .route(
            &format!("{base}/{{server_id}}"),
            patch(update_server).delete(delete_server),
        )
        .route(&format!("{base}/{{server_id}}/test"), post(test_server))
        .route(
            &format!("{base}/{{server_id}}/oauth/start"),
            get(mcp_oauth_start),
        )
        .route(
            &format!("{base}/{{server_id}}/oauth/callback"),
            get(mcp_oauth_callback),
        )
        .route(tokens, get(list_access_tokens).post(create_access_token))
        .route(
            &format!("{tokens}/{{token_id}}/revoke"),
            post(revoke_access_token),
        )
        .route(
            &format!("{tokens}/{{token_id}}"),
            delete(delete_access_token),
        )
        .route("/api/companies/{company_id}/mcp/setup", get(mcp_setup))
        .route(
            "/api/companies/{company_id}/mcp/skill.md",
            get(download_skill_md),
        )
        .route(
            "/api/companies/{company_id}/mcp/skill.zip",
            get(download_skill_zip),
        )
        .route(
            "/mcp/{company_id}",
            post(inbound_mcp)
                .get(inbound_mcp_get)
                .delete(inbound_mcp_delete),
        )
        .route(
            "/mcp/{company_id}/sse",
            post(inbound_mcp)
                .get(inbound_mcp_get)
                .delete(inbound_mcp_delete),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateMcpBody {
    name: String,
    transport: String,
    endpoint: Option<String>,
    command: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default = "default_auth_type")]
    auth_type: String,
    auth_config: Option<Value>,
    env: Option<Value>,
    #[serde(default = "default_true")]
    enabled: bool,
}

fn default_auth_type() -> String {
    "none".to_string()
}

fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateMcpBody {
    name: Option<String>,
    endpoint: Option<String>,
    command: Option<String>,
    args: Option<Vec<String>>,
    auth_type: Option<String>,
    auth_config: Option<Value>,
    env: Option<Value>,
    enabled: Option<bool>,
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    state: Option<String>,
    code: Option<String>,
}

async fn list_servers(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let servers = state
        .repos
        .mcp
        .list(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "servers": servers })))
}

fn validate_endpoints(
    endpoint: Option<&str>,
    config: Option<&Value>,
    headers: &HeaderMap,
) -> ApiResult<()> {
    for url in [
        endpoint,
        config.and_then(|v| v["authorizationEndpoint"].as_str()),
        config.and_then(|v| v["tokenEndpoint"].as_str()),
    ]
    .into_iter()
    .flatten()
    {
        ma_tools::ssrf::assert_url_syntax_safe(url, false, &[])
            .map_err(|e| ApiError::from_headers(e, headers))?;
    }
    Ok(())
}

async fn create_server(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateMcpBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    if body.transport == "stdio" && body.command.as_deref().unwrap_or("").trim().is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("stdio MCP servers require a command."),
            &headers,
        ));
    }
    if body.transport != "stdio" && body.endpoint.as_deref().unwrap_or("").trim().is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("HTTP/SSE MCP servers require an endpoint URL."),
            &headers,
        ));
    }
    validate_endpoints(
        if body.transport == "stdio" {
            None
        } else {
            body.endpoint.as_deref()
        },
        body.auth_config.as_ref(),
        &headers,
    )?;
    let (server, inbound_key) = state
        .repos
        .mcp
        .create(CreateMcpServerInput {
            company_id: company_id.clone(),
            name: body.name,
            transport: body.transport,
            endpoint: body.endpoint,
            command: body.command,
            args: body.args,
            auth_type: body.auth_type,
            auth_config: body.auth_config,
            env: body.env,
            enabled: body.enabled,
            actor_user_id: Some(user.id.clone()),
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "mcp.server.create",
        Some(&server.id),
        None,
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({ "server": server, "inboundApiKey": inbound_key })),
    ))
}

async fn update_server(
    State(state): State<AppState>,
    Path((company_id, server_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateMcpBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    validate_endpoints(
        body.endpoint.as_deref(),
        body.auth_config.as_ref(),
        &headers,
    )?;
    let server = state
        .repos
        .mcp
        .update(
            &company_id,
            &server_id,
            body.name.as_deref(),
            body.endpoint.as_deref().map(Some),
            body.command.as_deref().map(Some),
            body.args.as_deref(),
            body.auth_type.as_deref(),
            body.auth_config.as_ref(),
            body.env.as_ref(),
            body.enabled,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "server": server })))
}

async fn delete_server(
    State(state): State<AppState>,
    Path((company_id, server_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .mcp
        .delete(&company_id, &server_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "deleted": true })))
}

async fn test_server(
    State(state): State<AppState>,
    Path((company_id, server_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let server = state
        .repos
        .mcp
        .find(&company_id, &server_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("MCP server not found."), &headers)
        })?;
    let (auth_cfg, _env) = state
        .repos
        .mcp
        .decrypt_secrets(&company_id, &server_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    match probe_mcp_server(&state.client, &server, auth_cfg.as_ref()).await {
        Ok(caps) => {
            let _ = state.repos.mcp.update_check_status(
                &company_id,
                &server_id,
                "connected",
                Some(&caps),
                None,
            );
            Ok(Json(json!({ "ok": true, "capabilities": caps })))
        }
        Err(err) => {
            let _ = state.repos.mcp.update_check_status(
                &company_id,
                &server_id,
                "error",
                None,
                Some(&err.to_string()),
            );
            Ok(Json(json!({ "ok": false, "message": err.to_string() })))
        }
    }
}

async fn mcp_oauth_start(
    State(state): State<AppState>,
    Path((company_id, server_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Redirect> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let (auth_cfg, _) = state
        .repos
        .mcp
        .decrypt_secrets(&company_id, &server_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let auth_endpoint = auth_cfg
        .as_ref()
        .and_then(|v| v.get("authorizationEndpoint").and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::validation("MCP OAuth is missing authorizationEndpoint."),
                &headers,
            )
        })?;
    let client_id = auth_cfg
        .as_ref()
        .and_then(|v| v.get("clientId").and_then(Value::as_str))
        .unwrap_or("");
    let base = match state
        .config
        .oauth_callback_base_url
        .as_deref()
        .or(state.config.public_base_url.as_deref())
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
    {
        Some(url) => url,
        None if state.config.is_production => {
            return Err(ApiError::from_headers(
                AppError::needs_configuration(
                    "PUBLIC_BASE_URL or OAUTH_CALLBACK_BASE_URL must be configured for MCP OAuth in production.",
                ),
                &headers,
            ));
        }
        None => resolve_public_base(&state, &headers),
    };
    let redirect_uri =
        format!("{base}/api/companies/{company_id}/mcp-servers/{server_id}/oauth/callback");
    let verifier = random_token(32);
    let challenge = sha256_base64url(verifier.as_bytes());
    let raw_state = random_token(24);
    state
        .repos
        .mcp
        .create_oauth_state(
            &raw_state,
            &company_id,
            &server_id,
            &user.id,
            &verifier,
            &redirect_uri,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut url =
        ma_tools::ssrf::assert_url_syntax_safe(auth_endpoint, state.config.is_production, &[])
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("response_type", "code");
        qp.append_pair("client_id", client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("state", &raw_state);
        qp.append_pair("code_challenge", &challenge);
        qp.append_pair("code_challenge_method", "S256");
    }
    Ok(Redirect::temporary(url.as_str()))
}

async fn mcp_oauth_callback(
    State(state): State<AppState>,
    Path((company_id, server_id)): Path<(String, String)>,
    headers: HeaderMap,
    Query(q): Query<OAuthCallbackQuery>,
) -> ApiResult<Redirect> {
    let raw_state = q.state.unwrap_or_default();
    let (
        consumed_company_id,
        consumed_server_id,
        _consumed_user_id,
        consumed_verifier,
        consumed_redirect_uri,
    ) = state
        .repos
        .mcp
        .consume_oauth_state(&raw_state)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::unauthorized("MCP OAuth state is invalid or expired."),
                &headers,
            )
        })?;
    if consumed_company_id != company_id || consumed_server_id != server_id {
        return Err(ApiError::from_headers(
            AppError::unauthorized("MCP OAuth state mismatch."),
            &headers,
        ));
    }
    let (auth_cfg, _) = state
        .repos
        .mcp
        .decrypt_secrets(&consumed_company_id, &server_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut cfg_map = auth_cfg
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let token_endpoint = cfg_map
        .get("tokenEndpoint")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let client_id = cfg_map
        .get("clientId")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let code = q.code.unwrap_or_default();
    if !token_endpoint.is_empty() && !code.is_empty() {
        let params = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("client_id", client_id.as_str()),
            ("redirect_uri", consumed_redirect_uri.as_str()),
            ("code_verifier", consumed_verifier.as_str()),
        ];
        ma_tools::assert_public_url(&token_endpoint, state.config.is_production)
            .await
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        if let Ok(resp) = state
            .client
            .post(&token_endpoint)
            .form(&params)
            .send()
            .await
        {
            if let Ok(tokens) = resp.json::<Value>().await {
                if let Some(at) = tokens.get("access_token").and_then(Value::as_str) {
                    cfg_map.insert("token".into(), json!(at));
                    cfg_map.insert("access_token".into(), json!(at));
                    let next_cfg = Value::Object(cfg_map);
                    let _ = state.repos.mcp.update(
                        &consumed_company_id,
                        &server_id,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&next_cfg),
                        None,
                        None,
                    );
                }
            }
        }
    }
    let base = state.config.public_base_url.as_deref().unwrap_or("");
    Ok(Redirect::temporary(&format!(
        "{base}/#/cai-dat?tab=mcp&mcp_oauth=success"
    )))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateAccessTokenBody {
    name: String,
    #[serde(default)]
    scopes: Vec<String>,
    expires_in_days: Option<i64>,
}

fn resolve_public_base(state: &AppState, headers: &HeaderMap) -> String {
    if let Some(ref pub_url) = state.config.public_base_url {
        let trimmed = pub_url.trim().trim_end_matches('/');
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if state.config.trust_proxy_headers {
        let proto = headers
            .get("x-forwarded-proto")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(str::trim)
            .filter(|s| matches!(*s, "http" | "https"));
        let host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.split(',').next())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        if let (Some(proto), Some(host)) = (proto, host) {
            return format!("{proto}://{host}");
        }
    }
    if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) {
        let trimmed = origin.trim().trim_end_matches('/');
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            return trimmed.to_string();
        }
    }
    if let Some(host) = headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let proto = if state.config.is_production {
            "https"
        } else {
            "http"
        };
        return format!("{proto}://{host}");
    }
    format!("http://{}:{}", state.config.host, state.config.port)
}

async fn list_access_tokens(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let tokens = state
        .repos
        .mcp
        .list_access_tokens(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "tokens": tokens })))
}

async fn create_access_token(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateAccessTokenBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let scopes = if body.scopes.is_empty() {
        MCP_ACCESS_SCOPES.iter().map(|s| (*s).to_string()).collect()
    } else {
        body.scopes
    };
    let (token_view, raw_token) = state
        .repos
        .mcp
        .create_access_token(
            &company_id,
            &body.name,
            &scopes,
            &user.id,
            body.expires_in_days,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "mcp.token.create",
        Some(&token_view.id),
        Some(json!({ "name": token_view.name, "scopes": token_view.scopes })),
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "token": token_view,
            "plainToken": raw_token,
        })),
    ))
}

async fn revoke_access_token(
    State(state): State<AppState>,
    Path((company_id, token_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let revoked = state
        .repos
        .mcp
        .revoke_access_token(&company_id, &token_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "mcp.token.revoke",
        Some(&token_id),
        None,
    );
    Ok(Json(json!({ "token": revoked })))
}

async fn delete_access_token(
    State(state): State<AppState>,
    Path((company_id, token_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .mcp
        .delete_access_token(&company_id, &token_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "mcp.token.delete",
        Some(&token_id),
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn mcp_setup(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let company = state
        .repos
        .auth
        .find_company_by_id(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company not found."), &headers)
        })?;
    let base = resolve_public_base(&state, &headers);
    let endpoint_url = format!("{base}/mcp/{company_id}");
    let enabled_roles = state
        .orchestrator
        .available_roles(&company_id)
        .unwrap_or_default();
    let skill_md =
        render_company_skill_md(&company.name, &company.id, &endpoint_url, &enabled_roles);
    let client_configs = build_client_configs(&company.slug, &endpoint_url, "<YOUR_MCP_TOKEN>");
    let catalog = inbound_tool_catalog();
    let tools_summary: Vec<Value> = catalog
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "scope": t.scope,
                "group": t.group,
                "description": t.description,
                "readOnly": t.read_only,
            })
        })
        .collect();
    Ok(Json(json!({
        "companyId": company.id,
        "companyName": company.name,
        "companySlug": company.slug,
        "endpointUrl": endpoint_url,
        "protocolVersions": SUPPORTED_PROTOCOL_VERSIONS,
        "availableScopes": MCP_ACCESS_SCOPES,
        "toolCount": tools_summary.len(),
        "tools": tools_summary,
        "skillMd": skill_md,
        "clientConfigs": client_configs,
    })))
}

async fn download_skill_md(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let company = state
        .repos
        .auth
        .find_company_by_id(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company not found."), &headers)
        })?;
    let base = resolve_public_base(&state, &headers);
    let endpoint_url = format!("{base}/mcp/{company_id}");
    let enabled_roles = state
        .orchestrator
        .available_roles(&company_id)
        .unwrap_or_default();
    let skill_md =
        render_company_skill_md(&company.name, &company.id, &endpoint_url, &enabled_roles);
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/markdown; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"SKILL.md\"",
            ),
            (header::CACHE_CONTROL, "no-store, private"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        skill_md,
    )
        .into_response())
}

async fn download_skill_zip(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let company = state
        .repos
        .auth
        .find_company_by_id(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company not found."), &headers)
        })?;
    let base = resolve_public_base(&state, &headers);
    let endpoint_url = format!("{base}/mcp/{company_id}");
    let enabled_roles = state
        .orchestrator
        .available_roles(&company_id)
        .unwrap_or_default();
    let skill_md =
        render_company_skill_md(&company.name, &company.id, &endpoint_url, &enabled_roles);
    let bytes = build_skill_zip(&skill_md).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "application/zip"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"marketing-agent-mcp.zip\"",
            ),
            (header::CACHE_CONTROL, "no-store, private"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response())
}

fn extract_mcp_token(headers: &HeaderMap) -> String {
    headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| {
                    s.strip_prefix("Bearer ")
                        .or_else(|| s.strip_prefix("bearer "))
                })
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

fn authenticate_inbound_mcp(
    state: &AppState,
    company_id: &str,
    headers: &HeaderMap,
) -> Option<ma_db::repos::mcp::VerifiedMcpPrincipal> {
    let presented = extract_mcp_token(headers);
    if presented.is_empty() {
        return None;
    }
    let mut principal = state
        .repos
        .mcp
        .verify_inbound_principal(company_id, &presented)
        .ok()
        .flatten()?;

    // Enforce live user approval and active company membership on every MCP request.
    let user = state
        .repos
        .auth
        .find_user_by_id(&principal.actor_user_id)
        .ok()
        .flatten()?;
    if user.approval_status != "approved" {
        return None;
    }
    let effective_role = if let Some(m) = state
        .repos
        .auth
        .membership(company_id, &user.id)
        .ok()
        .flatten()
    {
        m.role
    } else if let Some(agency_role) = state
        .repos
        .campaign
        .agency_role_for_company(company_id, &user.id)
        .ok()
        .flatten()
    {
        match agency_role.as_str() {
            "owner" | "admin" => "admin".to_string(),
            "operator" => "member".to_string(),
            _ => "viewer".to_string(),
        }
    } else {
        return None;
    };

    // Role ceiling: viewers can never exercise write/management scopes even if listed on a token.
    if effective_role == "viewer" {
        principal
            .scopes
            .retain(|s| matches!(s.as_str(), "kb:read" | "tasks:read"));
    }
    Some(principal)
}

async fn inbound_mcp_get(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    let Some(_principal) = authenticate_inbound_mcp(&state, &company_id, &headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "unauthorized", "message": "Invalid or revoked MCP access token." } })),
        )
            .into_response();
    };
    let accept = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if accept.contains("text/event-stream") {
        let stream = futures_util::stream::pending::<Result<Event, Infallible>>();
        return Sse::new(stream)
            .keep_alive(
                KeepAlive::new()
                    .interval(Duration::from_secs(20))
                    .text("ping"),
            )
            .into_response();
    }
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(header::ALLOW, "POST, DELETE")],
        Json(json!({
            "error": {
                "code": "method_not_allowed",
                "message": "Send JSON-RPC 2.0 requests via HTTP POST to this MCP Streamable HTTP endpoint."
            }
        })),
    )
        .into_response()
}

async fn inbound_mcp_delete(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    headers: HeaderMap,
) -> Response {
    if authenticate_inbound_mcp(&state, &company_id, &headers).is_none() {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "unauthorized", "message": "Invalid or revoked MCP access token." } })),
        )
            .into_response();
    }
    StatusCode::NO_CONTENT.into_response()
}

/// Inbound JSON-RPC 2.0 MCP Streamable HTTP endpoint (`/mcp/{company_id}`).
async fn inbound_mcp(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    method: Method,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> Response {
    let _ = method;
    let Some(principal) = authenticate_inbound_mcp(&state, &company_id, &headers) else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "unauthorized", "message": "Invalid or revoked MCP access token." } })),
        )
            .into_response();
    };
    let base = resolve_public_base(&state, &headers);
    let endpoint_url = format!("{base}/mcp/{company_id}");
    let req = body.map(|b| b.0).unwrap_or_else(|| json!({}));

    match handle_json_rpc(&state, &principal, &endpoint_url, req).await {
        McpRpcOutcome::AcceptedNotification => StatusCode::ACCEPTED.into_response(),
        McpRpcOutcome::JsonResponse(payload) => {
            let negotiated_version = payload
                .get("result")
                .and_then(|r| r.get("protocolVersion"))
                .and_then(Value::as_str)
                .unwrap_or(SUPPORTED_PROTOCOL_VERSIONS[0])
                .to_string();
            (
                StatusCode::OK,
                [("mcp-protocol-version", negotiated_version)],
                Json(payload),
            )
                .into_response()
        }
    }
}
