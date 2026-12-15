//! Model Context Protocol (MCP) external server management, OAuth PKCE flow,
//! and inbound JSON-RPC 2.0 MCP server endpoints (`/mcp/{company_id}`).

use axum::extract::{Path, Query, State};
use axum::http::{header, Extensions, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{random_token, sha256_base64url, AppError};
use ma_db::repos::mcp::CreateMcpServerInput;
use ma_tools::{probe_mcp_server, ToolContext};

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/mcp-servers*` and inbound `/mcp/{company_id}` routes.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/mcp-servers";
    Router::new()
        .route(base, get(list_servers).post(create_server))
        .route(
            &format!("{base}/{{server_id}}"),
            patch(update_server).delete(delete_server),
        )
        .route(
            &format!("{base}/{{server_id}}/test"),
            post(test_server),
        )
        .route(
            &format!("{base}/{{server_id}}/oauth/start"),
            get(mcp_oauth_start),
        )
        .route(
            &format!("{base}/{{server_id}}/oauth/callback"),
            get(mcp_oauth_callback),
        )
        .route("/mcp/{company_id}", post(inbound_mcp).get(inbound_mcp))
        .route("/mcp/{company_id}/sse", post(inbound_mcp).get(inbound_mcp))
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
    let base = state
        .config
        .public_base_url
        .as_deref()
        .unwrap_or("http://127.0.0.1:3000")
        .trim_end_matches('/');
    let redirect_uri = format!("{base}/api/companies/{company_id}/mcp-servers/{server_id}/oauth/callback");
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
        ma_tools::assert_public_url(&token_endpoint, false)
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
        "{base}/#/cai-dat?tab=integrations&mcp_oauth=success"
    )))
}

/// Inbound JSON-RPC 2.0 MCP endpoint authenticated by company-scoped MCP inbound API key.
async fn inbound_mcp(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    headers: HeaderMap,
    body: Option<Json<Value>>,
) -> impl IntoResponse {
    let provided_key = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
        .or_else(|| {
            headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .map(str::to_string)
        })
        .unwrap_or_default();

    let actor_opt = if provided_key.is_empty() {
        None
    } else {
        state
            .repos
            .mcp
            .verify_inbound_key(&company_id, &provided_key)
            .ok()
            .flatten()
    };
    let Some(actor_user_id) = actor_opt else {
        return (
            StatusCode::UNAUTHORIZED,
            Json(json!({ "error": { "code": "unauthorized", "message": "Invalid MCP API key." } })),
        );
    };

    let req = body.map(|b| b.0).unwrap_or_else(|| json!({}));
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");

    match method {
        "initialize" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": "2024-11-05",
                    "capabilities": { "tools": {}, "resources": {}, "prompts": {} },
                    "serverInfo": { "name": "marketing-agent", "version": "0.1.0" }
                }
            })),
        ),
        "tools/list" => {
            let tools: Vec<Value> = state
                .tools
                .catalog()
                .iter()
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.parameters,
                    })
                })
                .collect();
            (
                StatusCode::OK,
                Json(json!({ "jsonrpc": "2.0", "id": id, "result": { "tools": tools } })),
            )
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            match state.repos.team.resolve_agent(&company_id, "marketing-leader") {
                Ok(mut agent) => {
                    agent.tool_names = state
                        .tools
                        .catalog()
                        .iter()
                        .map(|t| t.name.clone())
                        .collect();
                    let ctx = ToolContext {
                        company_id: company_id.clone(),
                        actor_user_id: Some(actor_user_id),
                        agent,
                        task_id: None,
                        conversation_id: None,
                    };
                    let out = state.tools.execute(tool_name, &args, &ctx).await;
                    (
                        StatusCode::OK,
                        Json(json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [{ "type": "text", "text": out.content }],
                                "isError": out.is_error,
                            }
                        })),
                    )
                }
                Err(e) => (
                    StatusCode::OK,
                    Json(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": { "code": -32000, "message": e.to_string() }
                    })),
                ),
            }
        }
        "resources/list" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "resources": [{
                        "uri": "marketing://status",
                        "name": "status",
                        "mimeType": "application/json"
                    }]
                }
            })),
        ),
        "prompts/list" => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "prompts": [{
                        "name": "marketing_brief",
                        "description": "Draft a structured 6-field marketing campaign brief"
                    }]
                }
            })),
        ),
        _ => (
            StatusCode::OK,
            Json(json!({
                "jsonrpc": "2.0",
                "id": id,
                "error": { "code": -32601, "message": format!("Unsupported MCP method '{method}'.") }
            })),
        ),
    }
}
