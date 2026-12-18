//! Conversation CRUD, chat turns, multipart attachments, workflow snapshot,
//! plan/run/report triggers, and SSE stream routes.

use std::collections::HashMap;
use std::convert::Infallible;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, Multipart, Path, Query, State};
use axum::http::{header, Extensions, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use ma_core::AppError;
use ma_db::repos::chat_attachments::CHAT_ATTACHMENT_MAX_BYTES;
use ma_orchestrator::{ClarificationAnswer, SendMessageInput};

use crate::http::{
    require_auth_user, require_conversation_access, require_member, require_membership, ApiError,
    ApiResult,
};
use crate::services::view_mappers::{conversation_view, message_view, task_view};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/conversations` and `/api/conversations/{conversation_id}/*`.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/companies/{company_id}/conversations",
            get(list_conversations).post(create_conversation),
        )
        .route(
            "/api/conversations/{conversation_id}",
            get(get_conversation)
                .patch(rename_conversation)
                .delete(delete_conversation),
        )
        .route(
            "/api/conversations/{conversation_id}/workflow",
            get(workflow_snapshot),
        )
        .route(
            "/api/conversations/{conversation_id}/messages",
            post(send_message),
        )
        .route(
            "/api/conversations/{conversation_id}/attachments",
            post(upload_attachment).layer(DefaultBodyLimit::max(
                CHAT_ATTACHMENT_MAX_BYTES + 1024 * 1024,
            )),
        )
        .route(
            "/api/conversations/{conversation_id}/attachments/{attachment_id}",
            get(download_attachment).delete(delete_attachment),
        )
        .route(
            "/api/conversations/{conversation_id}/plan",
            post(plan_conversation),
        )
        .route(
            "/api/conversations/{conversation_id}/run",
            post(run_conversation),
        )
        .route(
            "/api/conversations/{conversation_id}/report",
            post(report_conversation),
        )
        .route(
            "/api/conversations/{conversation_id}/stream",
            get(conversation_stream),
        )
}

#[derive(Deserialize)]
struct CreateConversationBody {
    #[serde(default)]
    title: String,
    language: Option<String>,
}

#[derive(Deserialize)]
struct RenameConversationBody {
    title: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DeleteConversationQuery {
    delete_tasks: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendMessageBody {
    #[serde(default)]
    content: String,
    mode: Option<String>,
    #[serde(default)]
    answers: Vec<ClarificationAnswer>,
    #[serde(default)]
    attachment_ids: Vec<String>,
}

async fn list_conversations(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let list = state
        .repos
        .work
        .list_conversations(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut views = Vec::with_capacity(list.len());
    for c in &list {
        views.push(
            conversation_view(&state.repos, c).map_err(|e| ApiError::from_headers(e, &headers))?,
        );
    }
    Ok(Json(json!({ "conversations": views })))
}

async fn create_conversation(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateConversationBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let lang = body.language.as_deref().unwrap_or("vi");
    let conv = state
        .repos
        .work
        .create_conversation(&company_id, &user.id, &body.title, lang)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view =
        conversation_view(&state.repos, &conv).map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "conversation": view }))))
}

async fn get_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    let conv = state
        .repos
        .work
        .find_conversation(&company_id, &conversation_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Conversation not found."), &headers)
        })?;
    let messages: Vec<Value> = state
        .repos
        .work
        .list_messages(&company_id, &conv.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .iter()
        .map(message_view)
        .collect();

    let defs_by_id: HashMap<String, ma_db::AgentDefRecord> = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect();
    let presets_by_def: HashMap<String, ma_db::AgentPresetRecord> = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();
    let tasks_raw = state
        .repos
        .work
        .list_tasks(&company_id, None, Some(&conv.id), 200)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut tasks = Vec::with_capacity(tasks_raw.len());
    for t in &tasks_raw {
        tasks.push(
            task_view(&state.repos, t, &defs_by_id, &presets_by_def)
                .map_err(|e| ApiError::from_headers(e, &headers))?,
        );
    }

    let (tokens_in, tokens_out, cost_usd, runs) = state
        .repos
        .accounting
        .conversation_usage(&company_id, &conv.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let conv_view =
        conversation_view(&state.repos, &conv).map_err(|e| ApiError::from_headers(e, &headers))?;
    let is_executing = state.orchestrator.is_plan_running(&conv.id);

    Ok(Json(json!({
        "conversation": conv_view,
        "messages": messages,
        "tasks": tasks,
        "isExecuting": is_executing,
        "costUsd": cost_usd,
        "usage": {
            "tokensIn": tokens_in,
            "tokensOut": tokens_out,
            "runs": runs,
        }
    })))
}

async fn rename_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<RenameConversationBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let trimmed = body.title.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 200 {
        return Err(ApiError::from_headers(
            AppError::validation("Conversation title must be between 1 and 200 characters."),
            &headers,
        ));
    }
    let updated = state
        .repos
        .work
        .update_conversation(
            &company_id,
            &conversation_id,
            Some(trimmed),
            None,
            None,
            None,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let view = conversation_view(&state.repos, &updated)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "conversation": view })))
}

async fn delete_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<DeleteConversationQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let delete_tasks = q.delete_tasks.as_deref() == Some("true");
    state
        .repos
        .work
        .delete_conversation(&company_id, &conversation_id, delete_tasks)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "deleted": true,
        "conversationId": conversation_id,
        "deleteTasks": delete_tasks,
    })))
}

async fn workflow_snapshot(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    let snap = state
        .orchestrator
        .workflow_snapshot(&company_id, &conversation_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(snap))
}

async fn send_message(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SendMessageBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let mode = match body.mode.as_deref() {
        None | Some("campaign") => "campaign",
        Some("brainstorm") => "brainstorm",
        Some(_) => {
            return Err(ApiError::from_headers(
                AppError::validation("Unsupported chat mode. Expected 'campaign' or 'brainstorm'."),
                &headers,
            ));
        }
    };

    let turn = state
        .orchestrator
        .send_message(SendMessageInput {
            company_id: company_id.clone(),
            conversation_id: conversation_id.clone(),
            user_id: user.id,
            content: body.content,
            mode: mode.to_string(),
            attachment_ids: body.attachment_ids,
            answers: body.answers,
        })
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let conv = state
        .repos
        .work
        .find_conversation(&company_id, &conversation_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Conversation not found."), &headers)
        })?;
    let conv_view =
        conversation_view(&state.repos, &conv).map_err(|e| ApiError::from_headers(e, &headers))?;
    let msgs = state
        .repos
        .work
        .list_messages(&company_id, &conversation_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let reply_view = msgs
        .last()
        .map(message_view)
        .unwrap_or_else(|| json!({ "contentMd": turn.reply }));

    Ok(Json(json!({
        "conversation": conv_view,
        "reply": reply_view,
        "briefComplete": turn.brief_complete,
        "missingFields": turn.missing_fields,
        "phase": turn.phase,
        "costUsd": turn.cost_usd,
        "clarify": turn.clarify,
    })))
}

async fn upload_attachment(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    mut multipart: Multipart,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;

    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|e| ApiError::from_headers(AppError::validation(e.to_string()), &headers))?
    {
        if field.name() != Some("file") {
            continue;
        }
        let filename = field.file_name().unwrap_or("attachment.bin").to_string();
        let mime_type = field
            .content_type()
            .unwrap_or("application/octet-stream")
            .to_string();
        let bytes = field
            .bytes()
            .await
            .map_err(|e| ApiError::from_headers(AppError::validation(e.to_string()), &headers))?;
        let extracted = if !mime_type.starts_with("image/") {
            ma_kb::extract_uploaded_file(&filename, &bytes)
                .ok()
                .and_then(|r| r.text)
        } else {
            None
        };
        let att = state
            .repos
            .chat_attachments
            .create(
                &company_id,
                &conversation_id,
                &user.id,
                &filename,
                &mime_type,
                &bytes,
                extracted.as_deref(),
            )
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        return Ok((StatusCode::CREATED, Json(json!({ "attachment": att }))));
    }

    Err(ApiError::from_headers(
        AppError::validation("Multipart form is missing the 'file' field."),
        &headers,
    ))
}

async fn download_attachment(
    State(state): State<AppState>,
    Path((conversation_id, attachment_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    let rec = state
        .repos
        .chat_attachments
        .find(&company_id, &conversation_id, &attachment_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Attachment not found."), &headers)
        })?;
    let disp = if crate::http::middleware::is_safe_inline_image_mime(&rec.mime_type) {
        "inline".to_string()
    } else {
        format!(
            "attachment; filename*=UTF-8''{}",
            percent_encoding::utf8_percent_encode(
                &rec.filename,
                percent_encoding::NON_ALPHANUMERIC
            )
        )
    };
    Ok((
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, rec.mime_type),
            (header::CONTENT_DISPOSITION, disp),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; sandbox".to_string(),
            ),
            (header::CACHE_CONTROL, "no-store, private".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
        ],
        rec.bytes,
    )
        .into_response())
}

async fn delete_attachment(
    State(state): State<AppState>,
    Path((conversation_id, attachment_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;
    state
        .repos
        .chat_attachments
        .delete_pending(&company_id, &conversation_id, &attachment_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(StatusCode::NO_CONTENT)
}

async fn plan_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let plan = state
        .orchestrator
        .plan(&company_id, &conversation_id)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(plan))
}

#[derive(Deserialize, Default)]
struct RunConversationQuery {
    #[serde(rename = "async", default)]
    async_mode: Option<bool>,
}

async fn run_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    Query(query): Query<RunConversationQuery>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Response> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;

    if query.async_mode.unwrap_or(false) {
        let guard = state
            .orchestrator
            .preflight_run_plan(&company_id, &conversation_id)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.work.update_conversation(
            &company_id,
            &conversation_id,
            None,
            Some("execute"),
            None,
            None,
        );
        state.events.emit(
            "conversation.updated",
            &company_id,
            json!({
                "conversationId": conversation_id,
                "id": conversation_id,
                "phase": "execute",
            }),
        );

        let orchestrator = state.orchestrator.clone();
        let events = state.events.clone();
        let cid = company_id.clone();
        let conv_id = conversation_id.clone();
        let uid = user.id.clone();
        tokio::spawn(async move {
            if let Err(err) = orchestrator
                .run_plan_with_guard(&cid, &conv_id, Some(&uid), guard)
                .await
            {
                events.emit(
                    "execution.failed",
                    &cid,
                    json!({
                        "conversationId": conv_id,
                        "error": err.to_string(),
                        "message": err.to_string(),
                    }),
                );
            }
        });

        return Ok((
            StatusCode::ACCEPTED,
            Json(json!({
                "accepted": true,
                "conversationId": conversation_id,
                "phase": "execute",
            })),
        )
            .into_response());
    }

    let res = state
        .orchestrator
        .run_plan(&company_id, &conversation_id, Some(&user.id))
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(res).into_response())
}

async fn report_conversation(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let res = state
        .orchestrator
        .generate_report(&company_id, &conversation_id, None, None, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(res))
}

async fn conversation_stream(
    State(state): State<AppState>,
    Path(conversation_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let user = require_auth_user(&ext, &headers)?;
    let (company_id, _role) =
        require_conversation_access(&state.repos, &conversation_id, &user, &headers)?;

    let rx = state.events.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(move |item| {
        let ev = item.ok()?;
        if ev.company_id != company_id {
            return None;
        }
        let matches_conv = ev
            .payload
            .get("conversationId")
            .and_then(Value::as_str)
            .map(|c| c == conversation_id)
            .unwrap_or(false);
        if !matches_conv {
            return None;
        }
        let data = serde_json::to_string(&ev).ok()?;
        Some(Ok(Event::default().event(ev.event_type).data(data)))
    });

    Ok(Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(20))
            .text("ping"),
    ))
}
