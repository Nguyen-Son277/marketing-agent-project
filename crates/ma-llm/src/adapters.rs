//! Async OpenAI-compatible and Anthropic HTTP/SSE streaming adapters and `/models` prober.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::Client;
use serde_json::{json, Value};

use ma_core::{AppError, AppErrorCode, AppResult};
use ma_db::LlmProviderRecord;

use crate::types::{LlmChatRequest, LlmChatResponse, LlmToolCall, LlmUsage, RemoteModelEntry};

const MAX_SSE_FRAME_BYTES: usize = 8 * 1024 * 1024;
const DEFAULT_ANTHROPIC_MAX_TOKENS: i64 = 4096;

/// Returns `true` when an `AppError` represents a transient upstream provider failure
/// eligible for retry or key rotation (`408`, `409`, `429`, `>= 500`, or network failure).
pub fn is_retryable_provider_error(err: &AppError) -> bool {
    if matches!(err.code, AppErrorCode::RateLimited) {
        return true;
    }
    if err.code != AppErrorCode::ProviderError {
        return false;
    }
    if let Some(status) = err
        .details
        .as_ref()
        .and_then(|d| d.get("status"))
        .and_then(Value::as_u64)
    {
        return matches!(status, 408 | 409 | 429) || status >= 500;
    }
    // Network/transport failures carry no HTTP status code and are retryable.
    true
}

/// Optional text-delta callback invoked as streamed tokens arrive.
pub type TextDeltaCallback<'a> = &'a mut (dyn FnMut(&str) + Send);

/// Executes a chat completion against either an `openai_compatible` or `anthropic` provider.
pub async fn complete_chat(
    client: &crate::outbound::LlmClient,
    provider: &LlmProviderRecord,
    api_key: &str,
    request: &LlmChatRequest,
    on_text_delta: Option<TextDeltaCallback<'_>>,
) -> AppResult<LlmChatResponse> {
    let client = client.for_url(&provider.base_url)?;
    match provider.kind.as_str() {
        "anthropic" => complete_anthropic(client, provider, api_key, request, on_text_delta).await,
        _ => complete_openai_compatible(client, provider, api_key, request, on_text_delta).await,
    }
}

/// Probes `GET {base_url}/models` to verify connectivity and discover available model IDs.
pub async fn probe_provider_models(
    client: &crate::outbound::LlmClient,
    provider: &LlmProviderRecord,
    api_key: &str,
) -> AppResult<(Vec<RemoteModelEntry>, i64)> {
    let url = format!("{}/models", provider.base_url.trim_end_matches('/'));
    let started = Instant::now();
    let mut req = client
        .for_url(&url)?
        .get(&url)
        .timeout(Duration::from_secs(20));
    if !api_key.trim().is_empty() {
        if provider.kind == "anthropic" {
            req = req
                .header("x-api-key", api_key)
                .header("anthropic-version", "2023-06-01");
        } else {
            req = req.bearer_auth(api_key);
        }
    }
    let resp = req
        .send()
        .await
        .map_err(|e| AppError::provider_error(format!("Provider probe request failed: {e}")))?;
    let latency_ms = started.elapsed().as_millis() as i64;
    let status = resp.status().as_u16();
    let body_text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::provider_error(format!(
            "Provider returned HTTP {status}: {body_text}"
        ))
        .with_details(json!({ "status": status })));
    }
    let parsed: Value = serde_json::from_str(&body_text)
        .map_err(|e| AppError::provider_error(format!("Invalid JSON from /models: {e}")))?;
    let mut models = Vec::new();
    if let Some(items) = parsed.get("data").and_then(Value::as_array) {
        for item in items {
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                let label = item
                    .get("display_name")
                    .or_else(|| item.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or(id);
                models.push(RemoteModelEntry {
                    model_id: id.to_string(),
                    label: label.to_string(),
                });
            }
        }
    }
    Ok((models, latency_ms))
}

async fn complete_openai_compatible(
    client: &Client,
    provider: &LlmProviderRecord,
    api_key: &str,
    request: &LlmChatRequest,
    mut on_text_delta: Option<TextDeltaCallback<'_>>,
) -> AppResult<LlmChatResponse> {
    let url = format!(
        "{}/chat/completions",
        provider.base_url.trim_end_matches('/')
    );
    let extra: Value = provider
        .extra_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let include_stream_usage = extra
        .get("includeStreamUsage")
        .and_then(Value::as_bool)
        .unwrap_or(true);

    let messages: Vec<Value> = request
        .messages
        .iter()
        .map(|m| {
            let mut obj = serde_json::Map::new();
            obj.insert("role".to_string(), Value::String(m.role.clone()));
            if m.images.is_empty() {
                obj.insert("content".to_string(), Value::String(m.content.clone()));
            } else {
                let mut parts = Vec::new();
                if !m.content.is_empty() {
                    parts.push(json!({ "type": "text", "text": m.content }));
                }
                for img in &m.images {
                    parts.push(json!({
                        "type": "image_url",
                        "image_url": {
                            "url": format!("data:{};base64,{}", img.mime_type, img.base64)
                        }
                    }));
                }
                obj.insert("content".to_string(), Value::Array(parts));
            }
            if !m.tool_calls.is_empty() {
                let calls: Vec<Value> = m
                    .tool_calls
                    .iter()
                    .map(|c| {
                        json!({
                            "id": c.id,
                            "type": "function",
                            "function": {
                                "name": c.name,
                                "arguments": c.arguments_json,
                            }
                        })
                    })
                    .collect();
                obj.insert("tool_calls".to_string(), Value::Array(calls));
            }
            if let Some(ref tc_id) = m.tool_call_id {
                obj.insert("tool_call_id".to_string(), Value::String(tc_id.clone()));
            }
            if let Some(ref name) = m.name {
                obj.insert("name".to_string(), Value::String(name.clone()));
            }
            Value::Object(obj)
        })
        .collect();

    let mut payload = json!({
        "model": request.model,
        "messages": messages,
        "stream": true,
    });
    if include_stream_usage {
        payload["stream_options"] = json!({ "include_usage": true });
    }
    if let Some(max_tok) = request.max_tokens {
        payload["max_tokens"] = json!(max_tok);
    }
    if let Some(temp) = request.temperature {
        payload["temperature"] = json!(temp);
    }
    if let Some(ref effort) = request.reasoning_effort {
        if !effort.trim().is_empty() {
            payload["reasoning_effort"] = json!(effort);
        }
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "type": "function",
                    "function": {
                        "name": t.name,
                        "description": t.description,
                        "parameters": t.parameters,
                    }
                })
            })
            .collect();
        payload["tools"] = Value::Array(tools);
    }

    let mut req = client
        .post(&url)
        .timeout(Duration::from_secs(180))
        .json(&payload);
    if !api_key.trim().is_empty() {
        req = req.bearer_auth(api_key);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| AppError::provider_error(format!("LLM request failed: {e}")))?;
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();

    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        let code = if status == 429 {
            AppErrorCode::RateLimited
        } else {
            AppErrorCode::ProviderError
        };
        return Err(
            AppError::new(code, format!("LLM provider returned HTTP {status}: {body}"))
                .with_details(json!({ "status": status })),
        );
    }

    // Handle non-streaming JSON responses transparently (some gateways ignore `stream: true`).
    if content_type.contains("application/json") {
        let body = resp
            .text()
            .await
            .map_err(|e| AppError::provider_error(format!("Failed reading LLM JSON body: {e}")))?;
        return parse_openai_json_response(&body, on_text_delta);
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    let mut raw_sniff = String::new();
    let mut saw_sse_line = false;
    let mut saw_done = false;
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut finish_reason: Option<String> = None;
    let mut usage = LlmUsage::default();
    let mut tool_calls_by_idx: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

    while let Some(chunk_res) = stream.next().await {
        let bytes = chunk_res
            .map_err(|e| AppError::provider_error(format!("LLM stream read failed: {e}")))?;
        let part = String::from_utf8_lossy(&bytes);
        if raw_sniff.len() < 4096 {
            raw_sniff.push_str(&part);
        }
        buffer.push_str(&part);
        if buffer.len() > MAX_SSE_FRAME_BYTES {
            return Err(AppError::provider_error(
                "SSE frame exceeded 8 MiB safety limit.",
            ));
        }

        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim_end_matches('\r').to_string();
            buffer.drain(..=pos);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            saw_sse_line = true;
            let trimmed = data.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == "[DONE]" {
                saw_done = true;
                continue;
            }
            let Ok(frame) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            if let Some(err_obj) = frame.get("error") {
                return Err(AppError::provider_error(format!(
                    "Upstream stream error: {err_obj}"
                )));
            }
            if let Some(u) = frame.get("usage").and_then(Value::as_object) {
                if let Some(pt) = u.get("prompt_tokens").and_then(Value::as_i64) {
                    usage.prompt_tokens = pt;
                }
                if let Some(ct) = u.get("completion_tokens").and_then(Value::as_i64) {
                    usage.completion_tokens = ct;
                }
                if let Some(cached) = u
                    .get("prompt_tokens_details")
                    .and_then(|d| d.get("cached_tokens"))
                    .and_then(Value::as_i64)
                {
                    usage.cached_tokens = cached;
                }
            }
            if let Some(choice) = frame
                .get("choices")
                .and_then(Value::as_array)
                .and_then(|a| a.first())
            {
                if let Some(fr) = choice.get("finish_reason").and_then(Value::as_str) {
                    finish_reason = Some(fr.to_string());
                }
                if let Some(delta) = choice.get("delta") {
                    if let Some(c) = delta.get("content").and_then(Value::as_str) {
                        text.push_str(c);
                        if let Some(cb) = on_text_delta.as_deref_mut() {
                            cb(c);
                        }
                    }
                    if let Some(r) = delta
                        .get("reasoning_content")
                        .or_else(|| delta.get("reasoning"))
                        .and_then(Value::as_str)
                    {
                        reasoning.push_str(r);
                    }
                    if let Some(tcs) = delta.get("tool_calls").and_then(Value::as_array) {
                        for tc in tcs {
                            let idx = tc.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let entry = tool_calls_by_idx
                                .entry(idx)
                                .or_insert_with(|| (String::new(), String::new(), String::new()));
                            if let Some(id) = tc.get("id").and_then(Value::as_str) {
                                entry.0 = id.to_string();
                            }
                            if let Some(func) = tc.get("function") {
                                if let Some(name) = func.get("name").and_then(Value::as_str) {
                                    entry.1.push_str(name);
                                }
                                if let Some(args) = func.get("arguments").and_then(Value::as_str) {
                                    entry.2.push_str(args);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    if !saw_sse_line {
        let full = format!("{raw_sniff}{buffer}");
        if full.trim_start().starts_with('{') {
            return parse_openai_json_response(full.trim(), on_text_delta);
        }
    }

    if !saw_done && finish_reason.is_none() && text.is_empty() && tool_calls_by_idx.is_empty() {
        return Err(AppError::provider_error(
            "Upstream LLM stream terminated prematurely without finish_reason or [DONE].",
        ));
    }

    let tool_calls: Vec<LlmToolCall> = tool_calls_by_idx
        .into_iter()
        .map(|(i, (id, name, arguments_json))| LlmToolCall {
            id: if id.is_empty() {
                format!("call_{i}")
            } else {
                id
            },
            name,
            arguments_json,
        })
        .collect();

    Ok(LlmChatResponse {
        text,
        reasoning,
        tool_calls,
        finish_reason,
        usage,
    })
}

fn parse_openai_json_response(
    body: &str,
    on_text_delta: Option<TextDeltaCallback<'_>>,
) -> AppResult<LlmChatResponse> {
    let val: Value = serde_json::from_str(body)
        .map_err(|e| AppError::provider_error(format!("Invalid JSON response from LLM: {e}")))?;
    if let Some(err) = val.get("error") {
        return Err(AppError::provider_error(format!("LLM error: {err}")));
    }
    let choice = val
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .ok_or_else(|| AppError::provider_error("LLM response missing choices[0]."))?;
    let msg = choice.get("message").unwrap_or(&Value::Null);
    let text = msg
        .get("content")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !text.is_empty() {
        if let Some(cb) = on_text_delta {
            cb(&text);
        }
    }
    let reasoning = msg
        .get("reasoning_content")
        .or_else(|| msg.get("reasoning"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut tool_calls = Vec::new();
    if let Some(tcs) = msg.get("tool_calls").and_then(Value::as_array) {
        for (i, tc) in tcs.iter().enumerate() {
            let id = tc
                .get("id")
                .and_then(Value::as_str)
                .map(str::to_string)
                .unwrap_or_else(|| format!("call_{i}"));
            let func = tc.get("function").unwrap_or(&Value::Null);
            let name = func
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let arguments_json = func
                .get("arguments")
                .and_then(Value::as_str)
                .unwrap_or("{}")
                .to_string();
            tool_calls.push(LlmToolCall {
                id,
                name,
                arguments_json,
            });
        }
    }
    let usage = LlmUsage {
        prompt_tokens: val
            .get("usage")
            .and_then(|u| u.get("prompt_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        completion_tokens: val
            .get("usage")
            .and_then(|u| u.get("completion_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
        cached_tokens: val
            .get("usage")
            .and_then(|u| u.get("prompt_tokens_details"))
            .and_then(|d| d.get("cached_tokens"))
            .and_then(Value::as_i64)
            .unwrap_or(0),
    };
    Ok(LlmChatResponse {
        text,
        reasoning,
        tool_calls,
        finish_reason: choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(str::to_string),
        usage,
    })
}

async fn complete_anthropic(
    client: &Client,
    provider: &LlmProviderRecord,
    api_key: &str,
    request: &LlmChatRequest,
    mut on_text_delta: Option<TextDeltaCallback<'_>>,
) -> AppResult<LlmChatResponse> {
    let url = format!("{}/messages", provider.base_url.trim_end_matches('/'));
    let mut system_parts = Vec::new();
    let mut anthropic_messages: Vec<Value> = Vec::new();

    for msg in &request.messages {
        if msg.role == "system" {
            if !msg.content.trim().is_empty() {
                system_parts.push(msg.content.clone());
            }
            continue;
        }
        if msg.role == "tool" {
            let block = json!({
                "type": "tool_result",
                "tool_use_id": msg.tool_call_id.as_deref().unwrap_or(""),
                "content": msg.content,
            });
            // Merge consecutive tool_result blocks into a single user message as Anthropic requires.
            if let Some(last) = anthropic_messages.last_mut() {
                if last.get("role").and_then(Value::as_str) == Some("user") {
                    if let Some(arr) = last.get_mut("content").and_then(Value::as_array_mut) {
                        arr.push(block);
                        continue;
                    }
                }
            }
            anthropic_messages.push(json!({ "role": "user", "content": [block] }));
            continue;
        }
        if msg.role == "assistant" {
            let mut blocks = Vec::new();
            if !msg.content.is_empty() {
                blocks.push(json!({ "type": "text", "text": msg.content }));
            }
            for tc in &msg.tool_calls {
                let input: Value =
                    serde_json::from_str(&tc.arguments_json).unwrap_or_else(|_| json!({}));
                blocks.push(json!({
                    "type": "tool_use",
                    "id": tc.id,
                    "name": tc.name,
                    "input": input,
                }));
            }
            anthropic_messages.push(json!({ "role": "assistant", "content": blocks }));
            continue;
        }
        // User message with optional base64 images.
        let mut blocks = Vec::new();
        for img in &msg.images {
            blocks.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": img.mime_type,
                    "data": img.base64,
                }
            }));
        }
        if !msg.content.is_empty() || blocks.is_empty() {
            blocks.push(json!({ "type": "text", "text": msg.content }));
        }
        anthropic_messages.push(json!({ "role": "user", "content": blocks }));
    }

    let mut payload = json!({
        "model": request.model,
        "max_tokens": request.max_tokens.unwrap_or(DEFAULT_ANTHROPIC_MAX_TOKENS),
        "messages": anthropic_messages,
        "stream": true,
    });
    if !system_parts.is_empty() {
        payload["system"] = Value::String(system_parts.join("\n\n"));
    }
    if let Some(temp) = request.temperature {
        payload["temperature"] = json!(temp);
    }
    if !request.tools.is_empty() {
        let tools: Vec<Value> = request
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "description": t.description,
                    "input_schema": t.parameters,
                })
            })
            .collect();
        payload["tools"] = Value::Array(tools);
    }

    let resp = client
        .post(&url)
        .timeout(Duration::from_secs(180))
        .header("x-api-key", api_key)
        .header("anthropic-version", "2023-06-01")
        .json(&payload)
        .send()
        .await
        .map_err(|e| AppError::provider_error(format!("Anthropic request failed: {e}")))?;

    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        let body = resp.text().await.unwrap_or_default();
        let code = if status == 429 {
            AppErrorCode::RateLimited
        } else {
            AppErrorCode::ProviderError
        };
        return Err(
            AppError::new(code, format!("Anthropic returned HTTP {status}: {body}"))
                .with_details(json!({ "status": status })),
        );
    }

    let mut stream = resp.bytes_stream();
    let mut buffer = String::new();
    let mut text = String::new();
    let mut reasoning = String::new();
    let mut finish_reason: Option<String> = None;
    let mut usage = LlmUsage::default();
    let mut blocks: BTreeMap<usize, (String, String, String)> = BTreeMap::new();

    while let Some(chunk_res) = stream.next().await {
        let bytes = chunk_res
            .map_err(|e| AppError::provider_error(format!("Anthropic stream error: {e}")))?;
        buffer.push_str(&String::from_utf8_lossy(&bytes));
        while let Some(pos) = buffer.find('\n') {
            let line = buffer[..pos].trim_end_matches('\r').to_string();
            buffer.drain(..=pos);
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let trimmed = data.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(frame) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };
            let event_type = frame.get("type").and_then(Value::as_str).unwrap_or("");
            match event_type {
                "message_start" => {
                    if let Some(u) = frame.get("message").and_then(|m| m.get("usage")) {
                        usage.prompt_tokens =
                            u.get("input_tokens").and_then(Value::as_i64).unwrap_or(0);
                        usage.cached_tokens = u
                            .get("cache_read_input_tokens")
                            .and_then(Value::as_i64)
                            .unwrap_or(0);
                    }
                }
                "content_block_start" => {
                    let idx = frame.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(cb) = frame.get("content_block") {
                        if cb.get("type").and_then(Value::as_str) == Some("tool_use") {
                            let id = cb
                                .get("id")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            let name = cb
                                .get("name")
                                .and_then(Value::as_str)
                                .unwrap_or("")
                                .to_string();
                            blocks.insert(idx, (id, name, String::new()));
                        }
                    }
                }
                "content_block_delta" => {
                    let idx = frame.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if let Some(delta) = frame.get("delta") {
                        match delta.get("type").and_then(Value::as_str).unwrap_or("") {
                            "text_delta" => {
                                if let Some(t) = delta.get("text").and_then(Value::as_str) {
                                    text.push_str(t);
                                    if let Some(cb) = on_text_delta.as_deref_mut() {
                                        cb(t);
                                    }
                                }
                            }
                            "thinking_delta" => {
                                if let Some(t) = delta.get("thinking").and_then(Value::as_str) {
                                    reasoning.push_str(t);
                                }
                            }
                            "input_json_delta" => {
                                if let Some(partial) =
                                    delta.get("partial_json").and_then(Value::as_str)
                                {
                                    if let Some(entry) = blocks.get_mut(&idx) {
                                        entry.2.push_str(partial);
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                "message_delta" => {
                    if let Some(sr) = frame
                        .get("delta")
                        .and_then(|d| d.get("stop_reason"))
                        .and_then(Value::as_str)
                    {
                        finish_reason = Some(sr.to_string());
                    }
                    if let Some(out) = frame
                        .get("usage")
                        .and_then(|u| u.get("output_tokens"))
                        .and_then(Value::as_i64)
                    {
                        usage.completion_tokens = out;
                    }
                }
                "error" => {
                    return Err(AppError::provider_error(format!(
                        "Anthropic stream error: {frame}"
                    )));
                }
                _ => {}
            }
        }
    }

    let tool_calls: Vec<LlmToolCall> = blocks
        .into_values()
        .map(|(id, name, args)| LlmToolCall {
            id,
            name,
            arguments_json: if args.is_empty() {
                "{}".to_string()
            } else {
                args
            },
        })
        .collect();

    Ok(LlmChatResponse {
        text,
        reasoning,
        tool_calls,
        finish_reason,
        usage,
    })
}
