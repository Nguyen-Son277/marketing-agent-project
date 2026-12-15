//! Tool catalog and company agent team configuration routes (`/api/companies/{company_id}/{tools,team}`).

use std::collections::HashMap;

use axum::extract::{Path, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::{get, patch};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{AppError, KB_CATEGORY_CODES};
use ma_db::repos::team::UpdatePresetPatch;

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::services::view_mappers::{model_option_view, team_member_view};
use crate::state::AppState;

/// Registers `/tools` and `/team` endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/companies/{company_id}/tools", get(list_tools))
        .route("/api/companies/{company_id}/team", get(get_team))
        .route(
            "/api/companies/{company_id}/team/{role}",
            patch(update_team_member),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct KnowledgeAclInput {
    category: String,
    can_read: bool,
    can_write: bool,
}

// An omitted field preserves the override, whereas JSON null restores tier routing.
fn deserialize_model_override<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdateTeamMemberBody {
    enabled: Option<bool>,
    #[serde(default, deserialize_with = "deserialize_model_override")]
    model_fk: Option<Option<String>>,
    fallback_model_fks: Option<Vec<String>>,
    tier: Option<String>,
    #[serde(default)]
    reasoning_effort: Option<Value>,
    #[serde(default)]
    max_tokens: Option<Value>,
    context_budget_tokens: Option<i64>,
    require_approval: Option<bool>,
    skills: Option<Vec<String>>,
    tools: Option<Vec<String>>,
    knowledge: Option<Vec<KnowledgeAclInput>>,
}

async fn list_tools(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let tools: Vec<Value> = state
        .tools
        .catalog()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "requiresApproval": t.requires_approval,
                "timeoutMs": t.timeout_ms,
            })
        })
        .collect();
    Ok(Json(json!({ "tools": tools })))
}

async fn get_team(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let _ = state.repos.team.ensure_presets_for_company(&company_id);
    let defs = state
        .repos
        .team
        .list_agent_defs()
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let presets = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let preset_by_def: HashMap<String, ma_db::AgentPresetRecord> = presets
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();

    let mut members = Vec::with_capacity(defs.len());
    for def in &defs {
        if let Some(preset) = preset_by_def.get(&def.id) {
            members.push(
                team_member_view(&state.repos, &company_id, def, preset)
                    .map_err(|e| ApiError::from_headers(e, &headers))?,
            );
        }
    }

    let available_skills: Vec<Value> = state
        .repos
        .team
        .list_skills()
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|s| {
            json!({
                "name": s.name,
                "description": s.description,
                "category": s.category,
            })
        })
        .collect();

    let available_tools: Vec<Value> = state
        .tools
        .catalog()
        .iter()
        .map(|t| {
            json!({
                "name": t.name,
                "description": t.description,
                "requiresApproval": t.requires_approval,
            })
        })
        .collect();

    let providers: HashMap<String, String> = state
        .repos
        .llm
        .list_providers(&company_id, true)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .into_iter()
        .map(|p| (p.id, p.name))
        .collect();
    let models_raw = state
        .repos
        .llm
        .list_models_for_company(&company_id, false)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let mut models = Vec::with_capacity(models_raw.len());
    for m in &models_raw {
        let pname = providers
            .get(&m.provider_id)
            .map(String::as_str)
            .unwrap_or("Provider");
        models.push(
            model_option_view(&state.repos, m, pname)
                .map_err(|e| ApiError::from_headers(e, &headers))?,
        );
    }

    Ok(Json(json!({
        "members": members,
        "availableSkills": available_skills,
        "availableTools": available_tools,
        "models": models,
    })))
}

async fn update_team_member(
    State(state): State<AppState>,
    Path((company_id, role)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateTeamMemberBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let member_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&member_role, &headers)?;

    let def = state
        .repos
        .team
        .find_agent_def_by_role(&role)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Agent role not found."), &headers)
        })?;
    let fallbacks = body.fallback_model_fks.as_deref().unwrap_or_default();
    if fallbacks.len() > 5 {
        return Err(ApiError::from_headers(
            AppError::validation("Select at most five fallback models."),
            &headers,
        ));
    }
    let primary = body.model_fk.as_ref().and_then(Option::as_ref);
    if primary.is_some() || !fallbacks.is_empty() {
        let models = state
            .repos
            .llm
            .list_models_for_company(&company_id, true)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
        if primary
            .into_iter()
            .chain(fallbacks)
            .any(|id| !models.iter().any(|model| &model.id == id))
        {
            return Err(ApiError::from_headers(
                AppError::not_found("Selected model not found."),
                &headers,
            ));
        }
    }

    let reasoning_effort = body.reasoning_effort.map(|v| match v {
        Value::Null => None,
        Value::String(s) if !s.trim().is_empty() => Some(s),
        _ => None,
    });
    let max_tokens = body.max_tokens.map(|v| match v {
        Value::Null => None,
        Value::Number(n) => n.as_i64(),
        _ => None,
    });

    let updated = state
        .repos
        .team
        .update_preset(
            &company_id,
            &def.id,
            UpdatePresetPatch {
                display_name: None,
                enabled: body.enabled,
                model_fk: body.model_fk,
                tier: body.tier,
                reasoning_effort,
                max_tokens,
                context_budget_tokens: body.context_budget_tokens,
                system_prompt_override: None,
                require_approval: body.require_approval,
            },
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    if let Some(ref fbs) = body.fallback_model_fks {
        state
            .repos
            .llm
            .set_agent_fallbacks(&company_id, &def.id, fbs)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    if let Some(ref skills) = body.skills {
        state
            .repos
            .team
            .set_preset_skills(&updated.id, &company_id, skills)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    if let Some(ref tools) = body.tools {
        state
            .repos
            .team
            .set_preset_tools(&updated.id, &company_id, tools)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    if let Some(ref knowledge) = body.knowledge {
        let entries: Vec<(String, bool, bool)> = knowledge
            .iter()
            .filter(|k| KB_CATEGORY_CODES.contains(&k.category.as_str()))
            .map(|k| (k.category.clone(), k.can_read, k.can_write))
            .collect();
        state
            .repos
            .team
            .set_knowledge_acl(&company_id, &def.id, &entries)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }

    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "team.member.update",
        Some(&role),
        None,
    );

    let member = team_member_view(&state.repos, &company_id, &def, &updated)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "member": member })))
}
