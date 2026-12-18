//! View mappers translating database records into canonical JSON API payloads
//! matching `packages/shared/src/api.ts`.

use std::collections::{BTreeMap, HashMap};

use serde_json::{json, Value};

use ma_core::{AppResult, KB_CATEGORIES};
use ma_db::{
    AgentDefRecord, AgentPresetRecord, ArtifactRecord, ConversationRecord, IntegrationRecord,
    KbDocumentRecord, LlmModelRecord, LlmProviderRecord, MessageRecord, Repos, RunRecord,
    TaskRecord,
};
use ma_llm::{read_company_limits, OrchestratorLimits};
use ma_orchestrator::{check_brief, parse_brief};

/// Builds a `ProviderView` JSON object including safe API key hints (never raw secrets) and models.
pub fn provider_view(repos: &Repos, provider: &LlmProviderRecord) -> AppResult<Value> {
    let keys = repos.llm.list_provider_keys(&provider.id, true)?;
    let models = repos.llm.list_models_for_provider(&provider.id, true)?;
    let key_views: Vec<Value> = keys
        .iter()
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
    let model_views: Vec<Value> = models
        .iter()
        .map(|m| model_option_view(repos, m, &provider.name))
        .collect::<AppResult<Vec<_>>>()?;
    let primary_hint = keys
        .iter()
        .find(|k| k.enabled)
        .or_else(|| keys.first())
        .and_then(|k| k.hint.clone());

    Ok(json!({
        "id": provider.id,
        "name": provider.name,
        "kind": provider.kind,
        "baseUrl": provider.base_url,
        "keyUsageMode": provider.key_usage_mode,
        "enabled": provider.enabled,
        "isGlobal": provider.company_id.is_none(),
        "apiKeyConfigured": !keys.is_empty(),
        "apiKeyHint": primary_hint,
        "keys": key_views,
        "models": model_views,
    }))
}

/// Builds a `ModelOptionView` JSON object with active reference count (`usedByAgentCount`).
pub fn model_option_view(
    repos: &Repos,
    model: &LlmModelRecord,
    provider_name: &str,
) -> AppResult<Value> {
    let used_by = repos.llm.count_model_references(&model.id)?;
    Ok(json!({
        "id": model.id,
        "modelId": model.model_id,
        "label": model.label,
        "providerId": model.provider_id,
        "providerName": provider_name,
        "enabled": model.enabled,
        "contextWindow": model.context_window,
        "supportsTools": model.supports_tools,
        "supportsVision": model.supports_vision,
        "costInPerMtok": model.cost_in_per_mtok,
        "costOutPerMtok": model.cost_out_per_mtok,
        "usedByAgentCount": used_by,
    }))
}

/// Resolves the effective primary model and provider name for an agent preset.
pub fn resolve_preset_model_summary(
    repos: &Repos,
    company_id: &str,
    def: &AgentDefRecord,
    preset: &AgentPresetRecord,
) -> (Option<LlmModelRecord>, Option<String>) {
    let mut model_opt = preset
        .model_fk
        .as_deref()
        .and_then(|fk| repos.llm.find_model(fk).ok().flatten());
    if model_opt.is_none() {
        if let Ok(Some(route)) = repos.llm.find_route(company_id, &def.id, &preset.tier) {
            model_opt = repos.llm.find_model(&route.model_fk).ok().flatten();
        }
    }
    let provider_name = model_opt.as_ref().and_then(|m| {
        repos
            .llm
            .find_provider(&m.provider_id)
            .ok()
            .flatten()
            .map(|p| p.name)
    });
    (model_opt, provider_name)
}

/// Builds a `TeamMemberView` JSON object combining agent definition, preset, skills, tools, and KB ACL.
pub fn team_member_view(
    repos: &Repos,
    company_id: &str,
    def: &AgentDefRecord,
    preset: &AgentPresetRecord,
) -> AppResult<Value> {
    let (model, provider_name) = resolve_preset_model_summary(repos, company_id, def, preset);
    let fallbacks: Vec<_> = repos
        .llm
        .list_agent_fallbacks(company_id, &def.id)?
        .into_iter()
        .map(|fallback| fallback.model_fk)
        .collect();
    let skill_names = repos.team.list_preset_skill_names(&preset.id)?;
    let all_skills: HashMap<String, ma_db::AgentSkillRecord> = repos
        .team
        .list_skills()?
        .into_iter()
        .map(|s| (s.name.clone(), s))
        .collect();
    let skills: Vec<Value> = skill_names
        .iter()
        .map(|name| {
            let s = all_skills.get(name);
            json!({
                "name": name,
                "description": s.map(|x| x.description.as_str()).unwrap_or(""),
                "category": s.map(|x| x.category.as_str()).unwrap_or("general"),
            })
        })
        .collect();
    let tools = repos.team.list_preset_tool_names(&preset.id)?;
    let acl = repos.team.list_knowledge_acl(company_id, &def.id)?;
    let knowledge: Vec<Value> = acl
        .into_iter()
        .map(|a| {
            json!({
                "category": a.category,
                "canRead": a.can_read,
                "canWrite": a.can_write,
            })
        })
        .collect();

    Ok(json!({
        "agentDefId": def.id,
        "role": def.role,
        "name": def.name,
        "displayName": preset.display_name.clone().unwrap_or_else(|| def.name.clone()),
        "description": def.description,
        "enabled": preset.enabled,
        "isLeader": def.is_leader,
        "tier": preset.tier,
        "modelFk": preset.model_fk,
        "modelId": model.as_ref().map(|m| &m.model_id),
        "modelLabel": model.as_ref().map(|m| &m.label),
        "providerName": provider_name,
        "fallbackModelFks": fallbacks,
        "reasoningEffort": preset.reasoning_effort,
        "maxTokens": preset.max_tokens,
        "contextBudgetTokens": preset.context_budget_tokens,
        "requireApproval": preset.require_approval,
        "skills": skills,
        "tools": tools,
        "knowledge": knowledge,
    }))
}

/// Builds a `ConversationView` JSON object with derived brief status and conversation cost.
pub fn conversation_view(repos: &Repos, conv: &ConversationRecord) -> AppResult<Value> {
    let check = check_brief(parse_brief(conv.brief_json.as_deref()).as_ref());
    let (_, _, cost_usd, _) = repos
        .accounting
        .conversation_usage(&conv.company_id, &conv.id)?;
    Ok(json!({
        "id": conv.id,
        "title": conv.title,
        "language": conv.language,
        "phase": conv.phase,
        "briefComplete": check.complete,
        "missingFields": check.missing,
        "createdAt": conv.created_at,
        "updatedAt": conv.updated_at,
        "costUsd": cost_usd,
    }))
}

/// Builds a `MessageView` JSON object, exposing validated `clarify` and attachments.
pub fn message_view(msg: &MessageRecord) -> Value {
    let meta: Value = msg
        .meta_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(msg.id));
    obj.insert("role".into(), json!(msg.role));
    obj.insert("authorKind".into(), json!(msg.author_kind));
    obj.insert("authorAgent".into(), json!(msg.author_agent));
    obj.insert("contentMd".into(), json!(msg.content_md));
    if let Some(att) = meta.get("attachments").filter(|v| v.is_array()) {
        obj.insert("attachments".into(), att.clone());
    }
    if let Some(clarify) = meta.get("clarify").filter(|v| v.is_object()) {
        obj.insert("clarify".into(), clarify.clone());
    }
    obj.insert("meta".into(), meta);
    obj.insert("tokensIn".into(), json!(msg.tokens_in));
    obj.insert("tokensOut".into(), json!(msg.tokens_out));
    obj.insert("costUsd".into(), json!(msg.cost_usd));
    obj.insert("createdAt".into(), json!(msg.created_at));
    Value::Object(obj)
}

/// Builds a `TaskView` JSON object including dependency edges and artifact IDs.
pub fn task_view(
    repos: &Repos,
    task: &TaskRecord,
    defs_by_id: &HashMap<String, AgentDefRecord>,
    presets_by_def: &HashMap<String, AgentPresetRecord>,
) -> AppResult<Value> {
    let (depends_on, blocks) = repos.work.task_edges(&task.id)?;
    let artifact_ids: Vec<String> = repos
        .work
        .list_artifacts(&task.company_id, Some(&task.id), 50)?
        .into_iter()
        .map(|a| a.id)
        .collect();
    let def = task
        .assignee_agent_def_id
        .as_deref()
        .and_then(|id| defs_by_id.get(id));
    let preset = task
        .assignee_agent_def_id
        .as_deref()
        .and_then(|id| presets_by_def.get(id));
    let assignee_name = preset
        .and_then(|p| p.display_name.clone())
        .or_else(|| def.map(|d| d.name.clone()));

    Ok(json!({
        "id": task.id,
        "title": task.title,
        "briefMd": task.brief_md,
        "status": task.status,
        "priority": task.priority,
        "assigneeRole": def.map(|d| &d.role),
        "assigneeName": assignee_name,
        "dependsOn": depends_on,
        "blocks": blocks,
        "resultMd": task.result_md,
        "deliverableSpec": task.deliverable_spec,
        "revisionCount": task.revision_count,
        "deadline": task.deadline,
        "artifactIds": artifact_ids,
        "createdAt": task.created_at,
        "updatedAt": task.updated_at,
    }))
}

/// Builds an `ArtifactView` JSON object.
pub fn artifact_view(a: &ArtifactRecord) -> Value {
    let meta: Value = a
        .meta_json
        .as_deref()
        .and_then(|s| serde_json::from_str(s).ok())
        .unwrap_or(Value::Null);
    json!({
        "id": a.id,
        "taskId": a.task_id,
        "name": a.name,
        "kind": a.kind,
        "content": a.content,
        "path": a.path,
        "meta": meta,
        "createdAt": a.created_at,
    })
}

/// Builds a `RunView` JSON object.
pub fn run_view(r: &RunRecord) -> Value {
    json!({
        "id": r.id,
        "taskId": r.task_id,
        "agentDefId": r.agent_def_id,
        "modelId": r.model_id,
        "status": r.status,
        "tokensIn": r.tokens_in,
        "tokensOut": r.tokens_out,
        "costUsd": r.cost_usd,
        "latencyMs": r.latency_ms,
        "steps": r.steps,
        "error": r.error,
        "createdAt": r.created_at,
    })
}

/// Builds an `IntegrationView` JSON object (never exposing decrypted credentials).
pub fn integration_view(i: &IntegrationRecord) -> Value {
    json!({
        "id": i.id,
        "kind": i.kind,
        "name": i.name,
        "status": i.status,
        "configured": i.config_enc.is_some(),
        "lastCheckAt": i.last_check_at,
    })
}

/// Builds a `LimitsView` JSON object including 24-hour spent cost (`usedTodayUsd`).
pub fn limits_view(repos: &Repos, company_id: &str) -> AppResult<Value> {
    let limits: OrchestratorLimits = read_company_limits(repos, company_id)?;
    let used_today = repos.accounting.daily_cost_usd(company_id)?;
    Ok(json!({
        "dailyCostUsd": limits.daily_cost_usd,
        "taskCostUsd": limits.task_cost_usd,
        "maxStepsPerRun": limits.max_steps_per_run,
        "maxPeerRounds": limits.max_peer_rounds,
        "maxRevisionsPerTask": limits.max_revisions_per_task,
        "maxParallelTasks": limits.max_parallel_tasks,
        "usedTodayUsd": used_today,
    }))
}

/// Builds a `KnowledgeDocumentView` JSON object including classification & image metadata.
pub fn knowledge_doc_view(
    repos: &Repos,
    doc: &KbDocumentRecord,
    include_uploaded_content: bool,
) -> AppResult<Value> {
    let tags: Vec<String> = serde_json::from_str(&doc.tags_json).unwrap_or_default();
    let indexed = repos.knowledge.is_document_indexed(&doc.id)?;
    let sections = repos.knowledge.list_sections(&doc.company_id, &doc.id)?;
    let chunks = repos.knowledge.list_chunks_for_document(&doc.id)?;
    let cls_job = repos
        .knowledge
        .find_classification_job(&doc.company_id, &doc.id)?;

    let mut categories: Vec<String> = Vec::new();
    if !sections.is_empty() {
        for s in &sections {
            if !categories.contains(&s.category) {
                categories.push(s.category.clone());
            }
        }
    } else {
        categories.push(doc.category.clone());
    }

    let content = if doc.source == "upload" && !include_uploaded_content {
        String::new()
    } else {
        doc.content.clone().unwrap_or_default()
    };

    let mut obj = serde_json::Map::new();
    obj.insert("id".into(), json!(doc.id));
    obj.insert("path".into(), json!(doc.path));
    obj.insert("title".into(), json!(doc.title));
    obj.insert("category".into(), json!(doc.category));
    obj.insert("tags".into(), json!(tags));
    obj.insert("version".into(), json!(doc.version));
    obj.insert("source".into(), json!(doc.source));
    obj.insert("updatedAt".into(), json!(doc.updated_at));
    obj.insert("contentUpdatedAt".into(), json!(doc.content_updated_at));
    if doc.superseded_by.is_some() {
        obj.insert("supersededBy".into(), json!(doc.superseded_by));
    }
    if doc.superseded_at.is_some() {
        obj.insert("supersededAt".into(), json!(doc.superseded_at));
    }
    obj.insert("indexed".into(), json!(indexed));
    obj.insert("content".into(), json!(content));
    obj.insert("categories".into(), json!(categories));
    obj.insert("sectionCount".into(), json!(sections.len()));
    obj.insert("chunkCount".into(), json!(chunks.len()));
    if doc.original_name.is_some() {
        obj.insert("originalName".into(), json!(doc.original_name));
    }
    if doc.mime_type.is_some() {
        obj.insert("mimeType".into(), json!(doc.mime_type));
    }
    if doc.size_bytes.is_some() {
        obj.insert("sizeBytes".into(), json!(doc.size_bytes));
    }
    if doc.image_product.is_some() {
        obj.insert("imageProduct".into(), json!(doc.image_product));
    }
    if doc.image_brand.is_some() {
        obj.insert("imageBrand".into(), json!(doc.image_brand));
    }
    if doc.image_description.is_some() {
        obj.insert("imageDescription".into(), json!(doc.image_description));
    }
    if !doc.image_analysis_status.is_empty() {
        obj.insert(
            "imageAnalysisStatus".into(),
            json!(doc.image_analysis_status),
        );
    }
    if doc.image_analysis_error.is_some() {
        obj.insert("imageAnalysisError".into(), json!(doc.image_analysis_error));
    }
    if let Some(job) = cls_job {
        obj.insert("classificationStatus".into(), json!(job.status));
        obj.insert("classificationError".into(), json!(job.error));
        obj.insert(
            "classificationNextAttemptAt".into(),
            json!(job.next_attempt_at),
        );
    }
    Ok(Value::Object(obj))
}

/// Builds the full `KnowledgeResponse` payload for `GET /api/companies/:cid/knowledge`.
pub fn knowledge_list_response(
    repos: &Repos,
    company_id: &str,
    category: Option<&str>,
    query: Option<&str>,
) -> AppResult<Value> {
    let all_docs = repos.knowledge.list_documents(company_id, None, None)?;
    let mut cat_counts: BTreeMap<String, usize> = KB_CATEGORIES
        .iter()
        .map(|c| (c.code.to_string(), 0))
        .collect();
    for d in &all_docs {
        *cat_counts.entry(d.category.clone()).or_insert(0) += 1;
    }

    let q_lower = query
        .map(|q| q.trim().to_ascii_lowercase())
        .filter(|q| !q.is_empty());
    let filtered: Vec<&KbDocumentRecord> = all_docs
        .iter()
        .filter(|d| category.map(|c| d.category == c).unwrap_or(true))
        .filter(|d| {
            if let Some(ref q) = q_lower {
                d.title.to_ascii_lowercase().contains(q)
                    || d.path.to_ascii_lowercase().contains(q)
                    || d.tags_json.to_ascii_lowercase().contains(q)
                    || d.content
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(q)
            } else {
                true
            }
        })
        .collect();

    let documents: Vec<Value> = filtered
        .into_iter()
        .map(|d| knowledge_doc_view(repos, d, false))
        .collect::<AppResult<Vec<_>>>()?;

    let categories: Vec<Value> = KB_CATEGORIES
        .iter()
        .map(|c| {
            json!({
                "code": c.code,
                "label": c.label,
                "count": cat_counts.get(c.code).copied().unwrap_or(0),
            })
        })
        .collect();

    let stats = repos.knowledge.stats(company_id)?;
    Ok(json!({
        "documents": documents,
        "categories": categories,
        "stats": {
            "documents": stats.documents,
            "chunks": stats.chunks,
            "embedded": stats.embedded,
        }
    }))
}
