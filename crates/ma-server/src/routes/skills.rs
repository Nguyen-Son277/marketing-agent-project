//! Versioned company skill library, ZIP/file import, reference file store, and SSE trial routes.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post, put};
use axum::{Json, Router};
use futures_util::stream::Stream;
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{new_id, now_iso, AppError};
use ma_db::{AgentSkillRecord, SkillReference};
use ma_llm::{read_company_limits, LlmMessage};
use ma_runtime::{run_agent, AgentRunInput};

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::services::skills::{
    assign_skill_roles, get_skill_detail, import_skill_packages, list_skill_library,
    prepare_attachment, publish_skill, save_skill_draft, unpack_uploaded_files,
    validate_skill_code, SkillDraft,
};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/skills*` endpoints with a 15 MiB body limit for ZIP imports.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/skills";
    let item = "/api/companies/{company_id}/skills/{name}";
    Router::new()
        .route(base, get(list_skills).post(create_skill))
        .route(&format!("{base}/import/preview"), post(preview_import))
        .route(&format!("{base}/import"), post(commit_import))
        .route(item, get(skill_detail).patch(patch_skill))
        .route(&format!("{item}/versions"), get(skill_versions))
        .route(&format!("{item}/files"), post(upload_skill_file))
        .route(&format!("{item}/files/{{hash}}"), get(get_skill_file))
        .route(&format!("{item}/publish"), post(publish_skill_handler))
        .route(&format!("{item}/restore"), post(restore_skill_version))
        .route(&format!("{item}/agents"), put(assign_agents))
        .route(
            &format!("{item}/test-runs"),
            get(list_test_runs).post(run_skill_trial),
        )
        .route(
            &format!("{item}/test-runs/{{trial_id}}"),
            patch(review_trial),
        )
        .layer(DefaultBodyLimit::max(15 * 1024 * 1024))
}

#[derive(Deserialize)]
struct CreateSkillBody {
    name: String,
    draft: SkillDraft,
}

#[derive(Deserialize)]
struct ImportPreviewBody {
    files: Value,
}

#[derive(Deserialize)]
struct ImportSelection {
    path: String,
    name: String,
    revision: Option<i64>,
}

#[derive(Deserialize)]
struct ImportCommitBody {
    files: Value,
    selection: Vec<ImportSelection>,
}

#[derive(Deserialize)]
struct PatchSkillBody {
    revision: i64,
    draft: Option<SkillDraft>,
    action: Option<String>,
}

#[derive(Deserialize)]
struct PublishBody {
    revision: i64,
    major: bool,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
struct RestoreBody {
    revision: i64,
    version: String,
}

#[derive(Deserialize)]
struct AssignAgentsBody {
    roles: Vec<String>,
    revision: i64,
}

#[derive(Deserialize)]
struct TrialRunBody {
    role: String,
    knowledge: bool,
    prompt: String,
    version: String,
    revision: i64,
}

#[derive(Deserialize)]
struct ReviewTrialBody {
    rating: String,
    #[serde(default)]
    comment: String,
}

async fn list_skills(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let manage = matches!(role.as_str(), "owner" | "admin");
    let lib = list_skill_library(&state.repos, &company_id, manage)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(lib))
}

async fn skill_detail(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let manage = matches!(role.as_str(), "owner" | "admin");
    let detail = get_skill_detail(&state.repos, &company_id, &name, manage)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(detail))
}

async fn skill_versions(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let detail = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(detail.versions))
}

async fn create_skill(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateSkillBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let saved = save_skill_draft(&state.repos, &company_id, &body.name, &body.draft, None)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.create",
        Some(&body.name),
        None,
    );
    Ok((StatusCode::CREATED, Json(saved)))
}

async fn preview_import(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ImportPreviewBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let bundles =
        import_skill_packages(&body.files).map_err(|e| ApiError::from_headers(e, &headers))?;
    let preview: Vec<Value> = bundles
        .into_iter()
        .map(|b| json!({ "path": b.path, "name": b.name, "draft": b.draft }))
        .collect();
    Ok(Json(preview))
}

async fn commit_import(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ImportCommitBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    if body.selection.is_empty() || body.selection.len() > 100 {
        return Err(ApiError::from_headers(
            AppError::validation("Select between 1 and 100 skill bundles to import."),
            &headers,
        ));
    }
    let bundles =
        import_skill_packages(&body.files).map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut imported_names = Vec::new();
    for choice in &body.selection {
        validate_skill_code(&choice.name).map_err(|e| ApiError::from_headers(e, &headers))?;
        let bundle = bundles
            .iter()
            .find(|b| b.path == choice.path)
            .ok_or_else(|| {
                ApiError::from_headers(
                    AppError::validation("Selected SKILL.md not found."),
                    &headers,
                )
            })?;
        for asset in &bundle.assets {
            state
                .repos
                .team
                .upsert_skill_file(
                    &company_id,
                    &asset.file.hash,
                    &asset.data_b64,
                    &asset.content,
                    &asset.mime,
                )
                .map_err(|e| ApiError::from_headers(e, &headers))?;
        }
        let saved = save_skill_draft(
            &state.repos,
            &company_id,
            &choice.name,
            &bundle.draft,
            choice.revision,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.accounting.write_audit(
            Some(&company_id),
            Some(&user.id),
            "skill.import",
            Some(&choice.name),
            None,
        );
        imported_names.push(saved.name);
    }
    Ok((StatusCode::CREATED, Json(imported_names)))
}

async fn upload_skill_file(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let _ = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let entries = unpack_uploaded_files(&Value::Array(vec![body]))
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    if entries.len() != 1 {
        return Err(ApiError::from_headers(
            AppError::validation("Upload exactly one attachment file at a time."),
            &headers,
        ));
    }
    let Some((path, bytes)) = entries.into_iter().next() else {
        return Err(ApiError::from_headers(
            AppError::validation("Upload exactly one attachment file at a time."),
            &headers,
        ));
    };
    let asset =
        prepare_attachment(&path, &bytes).map_err(|e| ApiError::from_headers(e, &headers))?;
    state
        .repos
        .team
        .upsert_skill_file(
            &company_id,
            &asset.file.hash,
            &asset.data_b64,
            &asset.content,
            &asset.mime,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.upload",
        Some(&name),
        None,
    );
    Ok(Json(asset.file))
}

async fn get_skill_file(
    State(state): State<AppState>,
    Path((company_id, name, hash)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let skill = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let linked = skill.content.files.iter().any(|f| f.hash == hash)
        || skill
            .versions
            .iter()
            .any(|v| v.files.iter().any(|f| f.hash == hash));
    if !linked {
        return Err(ApiError::from_headers(
            AppError::not_found("Skill attachment not found."),
            &headers,
        ));
    }
    let file = state
        .repos
        .team
        .find_skill_file(&company_id, &hash)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Skill attachment not found."), &headers)
        })?;
    Ok(Json(file))
}

async fn patch_skill(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PatchSkillBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let skill = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    if let Some(ref draft) = body.draft {
        let saved = save_skill_draft(&state.repos, &company_id, &name, draft, Some(body.revision))
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        let _ = state.repos.accounting.write_audit(
            Some(&company_id),
            Some(&user.id),
            "skill.edit",
            Some(&name),
            None,
        );
        return Ok(Json(saved));
    }

    let action = body.action.as_deref().unwrap_or("");
    let valid_action =
        (action == "default" && skill.builtin) || (action == "archive" && !skill.builtin);
    if !valid_action {
        return Err(ApiError::from_headers(
            AppError::validation("Invalid skill action for this skill type."),
            &headers,
        ));
    }
    if !skill.builtin {
        assign_skill_roles(&state.repos, &company_id, &name, &[])
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    let draft_json = if skill.builtin {
        None
    } else {
        serde_json::to_string(&skill.content).ok()
    };
    state
        .repos
        .team
        .upsert_company_skill(
            &company_id,
            &name,
            body.revision,
            draft_json.as_deref(),
            None,
            !skill.builtin,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        &format!("skill.{action}"),
        Some(&name),
        None,
    );
    let updated = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(updated))
}

async fn publish_skill_handler(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PublishBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let updated = publish_skill(
        &state.repos,
        &company_id,
        &name,
        body.revision,
        body.major,
        &body.note,
        &user.name,
    )
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.publish",
        Some(&format!(
            "{}@{}",
            name,
            updated.version.as_deref().unwrap_or("")
        )),
        None,
    );
    Ok(Json(updated))
}

async fn restore_skill_version(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<RestoreBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let skill = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let snap = skill
        .versions
        .iter()
        .find(|v| v.version == body.version)
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Skill version not found."), &headers)
        })?;
    let restored = SkillDraft {
        title: snap.title.clone(),
        description: snap.description.clone(),
        category: snap.category.clone(),
        body_md: snap.body_md.clone(),
        files: snap.files.clone(),
    };
    let saved = save_skill_draft(
        &state.repos,
        &company_id,
        &name,
        &restored,
        Some(body.revision),
    )
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.restore",
        Some(&name),
        None,
    );
    Ok(Json(saved))
}

async fn assign_agents(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<AssignAgentsBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let skill = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    if skill.version.is_none() && !skill.builtin {
        return Err(ApiError::from_headers(
            AppError::conflict("Publish the skill before assigning it to agents."),
            &headers,
        ));
    }
    let row = state
        .repos
        .team
        .list_company_skills(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .find(|r| r.name == name);
    state
        .repos
        .team
        .upsert_company_skill(
            &company_id,
            &name,
            body.revision,
            row.as_ref().and_then(|r| r.draft.as_deref()),
            row.as_ref().and_then(|r| r.published.as_deref()),
            row.as_ref().map(|r| r.archived).unwrap_or(false),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    assign_skill_roles(&state.repos, &company_id, &name, &body.roles)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.assign",
        Some(&name),
        None,
    );
    let updated = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(updated))
}

async fn list_test_runs(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let trials: Vec<Value> = state
        .repos
        .team
        .list_skill_test_runs(&company_id, &name)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .filter_map(|raw| serde_json::from_str(&raw).ok())
        .collect();
    Ok(Json(trials))
}

async fn review_trial(
    State(state): State<AppState>,
    Path((company_id, name, trial_id)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ReviewTrialBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    if body.rating != "pass" && body.rating != "fail" {
        return Err(ApiError::from_headers(
            AppError::validation("Rating must be 'pass' or 'fail'."),
            &headers,
        ));
    }
    let raw = state
        .repos
        .team
        .find_skill_test_run(&company_id, &name, &trial_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Test run not found."), &headers)
        })?;
    let mut trial: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    if let Some(obj) = trial.as_object_mut() {
        obj.insert("rating".into(), json!(body.rating));
        obj.insert("comment".into(), json!(body.comment));
    }
    state
        .repos
        .team
        .update_skill_test_run(&company_id, &trial_id, &trial.to_string())
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "skill.review",
        Some(&name),
        None,
    );
    Ok(Json(trial))
}

async fn run_skill_trial(
    State(state): State<AppState>,
    Path((company_id, name)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<TrialRunBody>,
) -> ApiResult<Sse<impl Stream<Item = Result<Event, Infallible>>>> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    let skill = get_skill_detail(&state.repos, &company_id, &name, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    if body.revision != skill.revision {
        return Err(ApiError::from_headers(
            AppError::conflict("Skill revision has changed. Reload before testing."),
            &headers,
        ));
    }

    let selected_draft = if body.version == "draft" && skill.draft {
        Some(skill.content.clone())
    } else if body.version == "default" {
        skill.original.clone()
    } else {
        skill
            .versions
            .iter()
            .find(|v| v.version == body.version)
            .map(|v| SkillDraft {
                title: v.title.clone(),
                description: v.description.clone(),
                category: v.category.clone(),
                body_md: v.body_md.clone(),
                files: v.files.clone(),
            })
    }
    .ok_or_else(|| {
        ApiError::from_headers(
            AppError::validation("Selected skill version or content is missing."),
            &headers,
        )
    })?;

    let mut agent = state
        .repos
        .team
        .resolve_agent(&company_id, &body.role)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let mut refs: Vec<SkillReference> = Vec::new();
    for f in &selected_draft.files {
        if let Ok(Some(row)) = state.repos.team.find_skill_file(&company_id, &f.hash) {
            refs.push(SkillReference {
                path: f.path.clone(),
                content: row.content,
            });
        }
    }
    agent.skills = vec![AgentSkillRecord {
        id: format!("trial_{name}"),
        name: name.clone(),
        description: selected_draft.description.clone(),
        category: selected_draft.category.clone(),
        body_md: selected_draft.body_md.clone(),
        origin: "company".to_string(),
        references: if refs.is_empty() { None } else { Some(refs) },
    }];
    if body.knowledge {
        agent
            .tool_names
            .retain(|t| t == "kb_search" || t == "kb_read");
    } else {
        agent.tool_names.clear();
        agent.knowledge_read.clear();
    }
    agent.knowledge_write.clear();

    let limits = read_company_limits(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let prompt_text = body.prompt.trim().to_string();
    let version_label = if body.version == "draft" {
        format!("draft #{}", skill.revision)
    } else {
        body.version.clone()
    };

    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Event, Infallible>>(16);
    tokio::spawn(async move {
        let start = Instant::now();
        let res = run_agent(
            &state.repos,
            &state.tools,
            &state.llm_client,
            AgentRunInput {
                company_id: company_id.clone(),
                actor_user_id: Some(user.id.clone()),
                conversation_id: None,
                task_id: None,
                agent,
                initial_messages: vec![LlmMessage::text("user", prompt_text.clone())],
                allow_tools: body.knowledge,
                max_steps: Some(limits.max_steps_per_run),
                limits: Some(limits),
                call_depth: 0,
                read_only_tools: false,
            },
            None,
        )
        .await;

        match res {
            Ok(run) => {
                let _ = tx
                    .send(Ok(Event::default()
                        .event("delta")
                        .data(json!({ "text": run.output }).to_string())))
                    .await;
                let sources: Vec<String> = run
                    .tool_calls
                    .iter()
                    .filter(|c| c.ok)
                    .map(|c| format!("{} · {}", c.name, c.output_preview))
                    .collect();
                let trial = json!({
                    "id": new_id(),
                    "role": body.role,
                    "knowledge": body.knowledge,
                    "prompt": prompt_text,
                    "version": version_label,
                    "revision": body.revision,
                    "date": now_iso(),
                    "result": run.output,
                    "status": "succeeded",
                    "sources": sources,
                    "model": "",
                    "cost": run.cost_usd,
                    "tokens": run.tokens_in + run.tokens_out,
                    "duration": start.elapsed().as_millis() as i64,
                    "rating": "",
                    "comment": "",
                });
                let _ = state.repos.team.insert_skill_test_run(
                    &company_id,
                    &name,
                    trial.get("id").and_then(Value::as_str).unwrap_or(""),
                    &trial.to_string(),
                );
                let _ = state.repos.accounting.write_audit(
                    Some(&company_id),
                    Some(&user.id),
                    "skill.test",
                    Some(&name),
                    None,
                );
                let _ = tx
                    .send(Ok(Event::default().event("result").data(trial.to_string())))
                    .await;
            }
            Err(_) => {
                let _ = tx
                    .send(Ok(Event::default().event("failed").data(
                        json!({
                            "message": "Skill trial failed. Check model configuration, budget limits, and tool grants."
                        })
                        .to_string(),
                    )))
                    .await;
            }
        }
    });

    Ok(
        Sse::new(tokio_stream::wrappers::ReceiverStream::new(rx)).keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(20))
                .text("ping"),
        ),
    )
}
