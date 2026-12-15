//! Costs/usage rollups, run logs, audit history, live agent team diagram, and company dashboard routes.

use std::collections::{BTreeMap, HashMap};

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{AppError, KB_CATEGORIES};
use ma_llm::read_company_limits;

use crate::http::{require_auth_user, require_membership, ApiError, ApiResult};
use crate::services::view_mappers::{resolve_preset_model_summary, run_view};
use crate::state::AppState;

/// Registers `/costs`, `/runs`, `/audit`, `/diagram`, and `/dashboard` endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/companies/{company_id}/costs", get(costs))
        .route("/api/companies/{company_id}/runs", get(runs))
        .route("/api/companies/{company_id}/audit", get(audit))
        .route("/api/companies/{company_id}/diagram", get(diagram))
        .route("/api/companies/{company_id}/dashboard", get(dashboard))
}

#[derive(Deserialize)]
struct CostsQuery {
    from: Option<String>,
    to: Option<String>,
}

async fn costs(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<CostsQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let daily = state
        .repos
        .accounting
        .list_usage_daily(&company_id, q.from.as_deref(), q.to.as_deref())
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let runs_raw = state
        .repos
        .accounting
        .list_runs(&company_id, None, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let mut total_in = 0i64;
    let mut total_out = 0i64;
    let mut total_cost = 0.0f64;
    let mut total_runs = 0i64;
    let mut by_agent_map: BTreeMap<String, (f64, i64, i64)> = BTreeMap::new();

    for row in &daily {
        total_in += row.tokens_in;
        total_out += row.tokens_out;
        total_cost += row.cost_usd;
        total_runs += row.runs;
        let entry = by_agent_map
            .entry(row.agent_def_id.clone())
            .or_insert((0.0, 0, 0));
        entry.0 += row.cost_usd;
        entry.1 += row.runs;
        entry.2 += row.tokens_in + row.tokens_out;
    }

    let daily_json: Vec<Value> = daily
        .iter()
        .map(|d| {
            json!({
                "day": d.day,
                "agentDefId": d.agent_def_id,
                "modelId": d.model_id,
                "tokensIn": d.tokens_in,
                "tokensOut": d.tokens_out,
                "costUsd": d.cost_usd,
                "runs": d.runs,
            })
        })
        .collect();
    let by_agent: Vec<Value> = by_agent_map
        .into_iter()
        .map(|(agent_def_id, (cost_usd, runs, tokens))| {
            json!({
                "agentDefId": agent_def_id,
                "costUsd": cost_usd,
                "runs": runs,
                "tokens": tokens,
            })
        })
        .collect();
    let runs_json: Vec<Value> = runs_raw.iter().map(run_view).collect();

    Ok(Json(json!({
        "totals": {
            "tokensIn": total_in,
            "tokensOut": total_out,
            "costUsd": total_cost,
            "runs": total_runs,
        },
        "daily": daily_json,
        "byAgent": by_agent,
        "runs": runs_json,
    })))
}

async fn runs(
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
        .list_runs(&company_id, None, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .iter()
        .map(run_view)
        .collect();
    Ok(Json(json!({ "runs": list })))
}

async fn audit(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let entries = state
        .repos
        .accounting
        .list_audit(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "audit": entries })))
}

fn role_layer(role: &str) -> &'static str {
    match role {
        "marketing-leader" => "leader",
        "market-research" => "research",
        "content-writer" | "seo-technical" | "design-video" => "content",
        "web-technical" | "social-media" | "paid-media" | "email-crm" => "channel",
        _ => "measure",
    }
}

async fn diagram(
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
    let id_by_role: HashMap<String, String> =
        defs.iter().map(|d| (d.role.clone(), d.id.clone())).collect();

    let mut nodes = Vec::new();
    let mut roles_by_cat: HashMap<String, Vec<String>> = HashMap::new();

    for def in &defs {
        let Some(preset) = state
            .repos
            .team
            .find_preset(&company_id, &def.id)
            .map_err(|e| ApiError::from_headers(e, &headers))?
        else {
            continue;
        };
        let (model, _) = resolve_preset_model_summary(&state.repos, &company_id, def, &preset);
        let skills = state
            .repos
            .team
            .list_preset_skill_names(&preset.id)
            .unwrap_or_default();
        let tools = state
            .repos
            .team
            .list_preset_tool_names(&preset.id)
            .unwrap_or_default();
        let acl = state
            .repos
            .team
            .list_knowledge_acl(&company_id, &def.id)
            .unwrap_or_default();
        let mut kb_read = Vec::new();
        let mut kb_write = Vec::new();
        for a in acl {
            if a.can_read {
                kb_read.push(a.category.clone());
                roles_by_cat
                    .entry(a.category.clone())
                    .or_default()
                    .push(def.role.clone());
            }
            if a.can_write {
                kb_write.push(a.category);
            }
        }
        nodes.push(json!({
            "id": def.id,
            "role": def.role,
            "label": preset.display_name.unwrap_or_else(|| def.name.clone()),
            "layer": role_layer(&def.role),
            "enabled": preset.enabled,
            "modelLabel": model.map(|m| m.label),
            "tier": preset.tier,
            "skills": skills,
            "tools": tools,
            "knowledgeRead": kb_read,
            "knowledgeWrite": kb_write,
        }));
    }

    let mut edges: Vec<Value> = Vec::new();
    if let Some(leader_id) = id_by_role.get("marketing-leader") {
        for def in &defs {
            if &def.id != leader_id {
                edges.push(json!({ "from": leader_id, "to": def.id, "kind": "delegates" }));
            }
        }
    }
    const HANDOFFS: &[(&str, &str)] = &[
        ("market-research", "content-writer"),
        ("content-writer", "seo-technical"),
        ("content-writer", "web-technical"),
        ("content-writer", "social-media"),
        ("design-video", "web-technical"),
        ("design-video", "social-media"),
        ("seo-technical", "web-technical"),
        ("web-technical", "analytics"),
        ("social-media", "analytics"),
        ("paid-media", "analytics"),
        ("email-crm", "analytics"),
        ("seo-technical", "analytics"),
        ("community-care", "analytics"),
    ];
    for &(from, to) in HANDOFFS {
        if let (Some(fid), Some(tid)) = (id_by_role.get(from), id_by_role.get(to)) {
            edges.push(json!({ "from": fid, "to": tid, "kind": "hands_off" }));
        }
    }
    const PEERS: &[(&str, &str)] = &[
        ("content-writer", "design-video"),
        ("seo-technical", "web-technical"),
        ("social-media", "paid-media"),
    ];
    for &(from, to) in PEERS {
        if let (Some(fid), Some(tid)) = (id_by_role.get(from), id_by_role.get(to)) {
            edges.push(json!({ "from": fid, "to": tid, "kind": "peer" }));
        }
    }

    let workflow = json!([
        { "id": "intake", "title": "Nhận yêu cầu", "description": "Người dùng mô tả mục tiêu marketing bằng ngôn ngữ tự nhiên." },
        { "id": "clarify", "title": "Chốt brief", "description": "Leader hỏi đúng những trường còn thiếu: mục tiêu, KPI, phạm vi, hạn, ngân sách, ràng buộc." },
        { "id": "plan", "title": "Lập kế hoạch", "description": "Leader chia việc, giao mỗi việc cho một chuyên môn, nêu thứ tự phụ thuộc và đầu ra." },
        { "id": "assign", "title": "Giao việc", "description": "Công việc được ghi vào sổ với người nhận, hạn và đầu ra kiểm chứng được." },
        { "id": "execute", "title": "Thi hành", "description": "Từng chuyên môn chạy, dùng tool và kho kiến thức trong phạm vi được cấp." },
        { "id": "review", "title": "Kiểm tra chất lượng", "description": "Cổng kiểm tra đối chiếu đầu ra với brief trước khi báo cáo." },
        { "id": "report", "title": "Báo cáo", "description": "Tổng hợp bảy mục cố định, kèm chi phí và nguồn số liệu thật." },
    ]);

    let knowledge: Vec<Value> = KB_CATEGORIES
        .iter()
        .map(|cat| {
            let mut owners = roles_by_cat.remove(cat.code).unwrap_or_default();
            owners.sort();
            json!({
                "code": cat.code,
                "label": cat.label,
                "owners": owners,
            })
        })
        .collect();

    Ok(Json(json!({
        "nodes": nodes,
        "edges": edges,
        "workflow": workflow,
        "knowledge": knowledge,
    })))
}

async fn dashboard(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let company = state
        .repos
        .auth
        .find_company_by_id(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company not found."), &headers)
        })?;

    let task_counts = state
        .repos
        .work
        .count_tasks_by_status(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let convs = state
        .repos
        .work
        .list_conversations(&company_id, 500)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let kb_stats = state
        .repos
        .knowledge
        .stats(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let presets = state
        .repos
        .team
        .list_presets(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let agents_enabled = presets.iter().filter(|p| p.enabled).count();
    let agents_total = presets.len();

    let today_cost = state
        .repos
        .accounting
        .daily_cost_usd(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let last_30_cost = state
        .repos
        .accounting
        .recent_cost_usd(&company_id, 30)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let limits = read_company_limits(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let recent_activity: Vec<Value> = state
        .repos
        .accounting
        .list_audit(&company_id, 15)
        .unwrap_or_default()
        .into_iter()
        .map(|a| {
            let summary = match a.target {
                Some(ref t) if !t.is_empty() => format!("{} ({})", a.action, t),
                _ => a.action.clone(),
            };
            json!({
                "at": a.created_at,
                "kind": a.action,
                "summary": summary,
            })
        })
        .collect();

    Ok(Json(json!({
        "company": {
            "id": company.id,
            "name": company.name,
            "slug": company.slug,
            "role": role,
        },
        "counts": {
            "tasks": task_counts,
            "conversations": convs.len(),
            "documents": kb_stats.documents,
            "agentsEnabled": agents_enabled,
            "agentsTotal": agents_total,
        },
        "cost": {
            "today": today_cost,
            "last30Days": last_30_cost,
            "limitPerDay": limits.daily_cost_usd,
        },
        "recentActivity": recent_activity,
    })))
}
