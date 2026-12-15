//! Outbound Model Context Protocol (MCP) JSON-RPC client for capability probing and tool calls.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};

use ma_core::{AppError, AppResult};
use ma_db::repos::mcp::McpServerView;

/// Probes an HTTP/SSE MCP server via JSON-RPC `initialize` and `tools/list`.
pub async fn probe_mcp_server(
    client: &Client,
    server: &McpServerView,
    auth_config: Option<&Value>,
) -> AppResult<Value> {
    if server.transport == "stdio" {
        return Ok(json!({
            "tools": [],
            "resources": [],
            "prompts": [],
            "note": "Stdio transport configured"
        }));
    }
    let endpoint = server
        .endpoint
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| AppError::validation("MCP server endpoint URL is required."))?;

    let init_resp = send_json_rpc(
        client,
        endpoint,
        auth_config,
        &server.auth_type,
        "initialize",
        json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": { "name": "marketing-agent-rs", "version": "0.1.0" }
        }),
    )
    .await?;
    let _ = init_resp;

    let tools_resp = send_json_rpc(
        client,
        endpoint,
        auth_config,
        &server.auth_type,
        "tools/list",
        json!({}),
    )
    .await
    .unwrap_or_else(|_| json!({ "result": { "tools": [] } }));

    let tools = tools_resp
        .get("result")
        .and_then(|r| r.get("tools"))
        .cloned()
        .unwrap_or_else(|| json!([]));

    Ok(json!({
        "tools": tools,
        "resources": [],
        "prompts": []
    }))
}

/// Sends a single JSON-RPC 2.0 request to an MCP Streamable HTTP endpoint.
pub async fn send_json_rpc(
    client: &Client,
    endpoint: &str,
    auth_config: Option<&Value>,
    auth_type: &str,
    method: &str,
    params: Value,
) -> AppResult<Value> {
    crate::ssrf::assert_public_url(endpoint, false).await?;
    let mut req = client
        .post(endpoint)
        .timeout(Duration::from_secs(20))
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream")
        .json(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": method,
            "params": params
        }));

    if let Some(cfg) = auth_config {
        match auth_type {
            "bearer" | "oauth2" => {
                if let Some(tok) = cfg
                    .get("accessToken")
                    .or_else(|| cfg.get("token"))
                    .and_then(Value::as_str)
                {
                    req = req.bearer_auth(tok);
                }
            }
            "api_key" => {
                if let Some(key) = cfg.get("apiKey").and_then(Value::as_str) {
                    let header = cfg
                        .get("headerName")
                        .and_then(Value::as_str)
                        .unwrap_or("X-API-Key");
                    req = req.header(header, key);
                }
            }
            _ => {}
        }
    }

    let mut resp = req
        .send()
        .await
        .map_err(|_| AppError::tool_error("MCP request failed."))?;
    let status = resp.status().as_u16();

    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(format!(
            "MCP server returned HTTP {status}"
        )));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| AppError::tool_error("MCP read failed."))?
    {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err(AppError::tool_error("MCP response exceeds 2 MiB."));
        }
        bytes.extend_from_slice(&chunk);
    }
    let body = String::from_utf8_lossy(&bytes);
    if let Ok(parsed) = serde_json::from_str::<Value>(&body) {
        return Ok(parsed);
    }
    // Extract first SSE `data:` frame when the server replies as `text/event-stream`.
    for line in body.lines() {
        if let Some(data) = line.strip_prefix("data:") {
            if let Ok(parsed) = serde_json::from_str::<Value>(data.trim()) {
                return Ok(parsed);
            }
        }
    }
    Ok(json!({ "result": {} }))
}
