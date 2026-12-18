//! 3D AI Office layout, agent workstation metadata, activity derivation, and desk inspection.
//!
//! Mirrors `packages/shared/src/office.ts` and `apps/server/src/services/office-*.ts`
//! so `AiOfficeScreen` renders all 11 department rooms, live task statuses, and
//! inter-agent interaction pulses identically.

use std::collections::{HashMap, HashSet};

use serde::Serialize;
use serde_json::{json, Value};

use ma_core::{vietnam_date, AppError, AppResult, AGENT_ROLES};
use ma_db::{AgentDefRecord, AgentPresetRecord, Repos, TaskRecord};
use ma_orchestrator::WorkflowActiveRun;

/// Department room layout descriptor for the isometric 3D office campus.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeRoom {
    pub id: &'static str,
    pub role: &'static str,
    pub department: &'static str,
    pub name_vi: &'static str,
    pub name_en: &'static str,
    pub description_vi: &'static str,
    pub description_en: &'static str,
    pub theme_color: &'static str,
    pub grid_x: i64,
    pub grid_y: i64,
    pub width: i64,
    pub height: i64,
}

/// The 11 department rooms matching `OFFICE_ROOMS` in `packages/shared/src/office.ts`.
pub const OFFICE_ROOMS: &[OfficeRoom] = &[
    OfficeRoom {
        id: "marketing-leader",
        role: "marketing-leader",
        department: "marketing-leader",
        name_vi: "Phòng Điều hành & Lãnh đạo",
        name_en: "Executive Suite",
        description_vi: "Điều hành chiến lược, phân bổ công việc và kiểm soát chất lượng.",
        description_en: "Leads strategy, task allocation, and quality control.",
        theme_color: "#E0AAFF",
        grid_x: 500,
        grid_y: 100,
        width: 320,
        height: 220,
    },
    OfficeRoom {
        id: "market-research",
        role: "market-research",
        department: "market-research",
        name_vi: "Viện Nghiên cứu Thị trường",
        name_en: "Market Intel Lab",
        description_vi: "Nghiên cứu thị trường, khách hàng và đối thủ cạnh tranh.",
        description_en: "Researches markets, customers, and competitors.",
        theme_color: "#A8DADC",
        grid_x: 150,
        grid_y: 120,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "content-writer",
        role: "content-writer",
        department: "content-writer",
        name_vi: "Xưởng Sáng tạo Nội dung",
        name_en: "Content Hub",
        description_vi: "Lên ý tưởng và sản xuất nội dung đa kênh.",
        description_en: "Plans and produces multi-channel content.",
        theme_color: "#FFD166",
        grid_x: 850,
        grid_y: 120,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "seo-technical",
        role: "seo-technical",
        department: "seo-technical",
        name_vi: "Trạm Kỹ thuật SEO & Web",
        name_en: "SEO & Technical Pod",
        description_vi: "Tối ưu SEO kỹ thuật, website và khả năng hiển thị tìm kiếm.",
        description_en: "Optimizes technical SEO, websites, and search visibility.",
        theme_color: "#06D6A0",
        grid_x: 120,
        grid_y: 360,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "web-technical",
        role: "web-technical",
        department: "web-technical",
        name_vi: "Phòng Kỹ thuật Web & IT",
        name_en: "Web & IT Pod",
        description_vi: "Quản trị website, sửa nội dung web, triển khai kỹ thuật và mã tracking.",
        description_en: "Manages websites, updates web content, deploys tracking and tech tasks.",
        theme_color: "#0EA5E9",
        grid_x: 500,
        grid_y: 640,
        width: 320,
        height: 200,
    },
    OfficeRoom {
        id: "social-media",
        role: "social-media",
        department: "social-media",
        name_vi: "Studio Mạng xã hội",
        name_en: "Social Media Studio",
        description_vi: "Lập kế hoạch và quản lý hoạt động trên mạng xã hội.",
        description_en: "Plans and manages social media activity.",
        theme_color: "#FF9EAA",
        grid_x: 880,
        grid_y: 360,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "paid-media",
        role: "paid-media",
        department: "paid-media",
        name_vi: "Phòng Chiến dịch Ads",
        name_en: "Paid Ads War Room",
        description_vi: "Thiết lập, tối ưu và theo dõi các chiến dịch quảng cáo trả phí.",
        description_en: "Launches, optimizes, and monitors paid advertising campaigns.",
        theme_color: "#F77F00",
        grid_x: 500,
        grid_y: 400,
        width: 320,
        height: 200,
    },
    OfficeRoom {
        id: "email-crm",
        role: "email-crm",
        department: "email-crm",
        name_vi: "Trạm Chăm sóc & CRM",
        name_en: "CRM & Retention Lounge",
        description_vi: "Nuôi dưỡng khách hàng tiềm năng và tăng khả năng giữ chân.",
        description_en: "Nurtures leads and improves customer retention.",
        theme_color: "#90E0EF",
        grid_x: 150,
        grid_y: 600,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "design-video",
        role: "design-video",
        department: "design-video",
        name_vi: "Studio Thiết kế & Video",
        name_en: "Design & Motion Hub",
        description_vi: "Tạo thiết kế hình ảnh, video và nội dung chuyển động.",
        description_en: "Creates visual design, video, and motion content.",
        theme_color: "#DDA15E",
        grid_x: 850,
        grid_y: 600,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "analytics",
        role: "analytics",
        department: "analytics",
        name_vi: "Trung tâm Dữ liệu & Báo cáo",
        name_en: "Data Analytics Center",
        description_vi: "Phân tích hiệu suất và xây dựng báo cáo marketing.",
        description_en: "Analyzes performance and builds marketing reports.",
        theme_color: "#B5E48C",
        grid_x: 800,
        grid_y: 820,
        width: 280,
        height: 200,
    },
    OfficeRoom {
        id: "community-care",
        role: "community-care",
        department: "community-care",
        name_vi: "Trạm Hỗ trợ Cộng đồng",
        name_en: "Community Care Pod",
        description_vi: "Hỗ trợ cộng đồng và phản hồi tương tác của khách hàng.",
        description_en: "Supports the community and responds to customer engagement.",
        theme_color: "#F8B4D9",
        grid_x: 200,
        grid_y: 820,
        width: 280,
        height: 200,
    },
];

fn persona_name_for_role(role: &str) -> &'static str {
    match role {
        "marketing-leader" => "Minh",
        "market-research" => "Linh",
        "content-writer" => "An",
        "seo-technical" => "Khoa",
        "web-technical" => "Nam",
        "social-media" => "Vy",
        "paid-media" => "Quân",
        "email-crm" => "Mai",
        "design-video" => "Duy",
        "analytics" => "Huy",
        "community-care" => "Nhi",
        _ => "Agent",
    }
}

fn room_for_role(role: &str) -> &'static OfficeRoom {
    OFFICE_ROOMS
        .iter()
        .find(|r| r.role == role)
        .unwrap_or(&OFFICE_ROOMS[0])
}

fn workstation_json(role: &str) -> Value {
    let (desk, chair, equipment, decor): (&str, &str, &[&str], &[&str]) = match role {
        "marketing-leader" => (
            "executive",
            "leather",
            &["dual_monitors", "laptop", "whiteboard"],
            &["plant", "desk_lamp", "bookshelf"],
        ),
        "design-video" => (
            "studio",
            "ergonomic",
            &["dual_monitors", "drawing_tablet", "ring_light"],
            &["plant", "desk_lamp"],
        ),
        "seo-technical" | "web-technical" => (
            "standing",
            "ergonomic",
            &["dual_monitors", "server_rack", "laptop"],
            &["desk_lamp", "coffee_machine"],
        ),
        "social-media" => (
            "creative",
            "ergonomic",
            &["laptop", "ring_light"],
            &["plant", "sofa"],
        ),
        _ => (
            "standard",
            "ergonomic",
            &["dual_monitors", "laptop"],
            &["plant", "desk_lamp"],
        ),
    };
    json!({
        "deskType": desk,
        "chairType": chair,
        "equipment": equipment,
        "decor": decor,
        "decorations": decor,
    })
}

struct DerivedActivity {
    status: &'static str,
    activity_state: &'static str,
    screen_mode: &'static str,
    action_vi: String,
    action_en: String,
}

fn derive_activity(
    task: Option<&TaskRecord>,
    queued_task: Option<&TaskRecord>,
    live_run: Option<&WorkflowActiveRun>,
    task_by_id: &HashMap<String, &TaskRecord>,
    enabled: bool,
) -> DerivedActivity {
    if !enabled {
        return DerivedActivity {
            status: "offline",
            activity_state: "offline",
            screen_mode: "off",
            action_vi: "Đang tạm tắt".to_string(),
            action_en: "Offline".to_string(),
        };
    }

    // 1. Live in-process LLM/tool execution always takes precedence so users see what is running right now.
    if let Some(run) = live_run {
        let run_task_title = run
            .task_id
            .as_deref()
            .and_then(|tid| task_by_id.get(tid))
            .map(|t| t.title.as_str())
            .or_else(|| task.map(|t| t.title.as_str()));
        let live_tool = run.tools.first().map(|t| t.name.as_str());
        let (action_vi, action_en) = match (run_task_title, live_tool) {
            (Some(title), Some(tool)) => (
                format!("Đang làm: {title} · gọi {tool}"),
                format!("Working on: {title} · running {tool}"),
            ),
            (Some(title), None) => (
                format!("Đang thực thi: {title}"),
                format!("Working on: {title}"),
            ),
            (None, Some(tool)) => (
                format!("Đang chạy công cụ: {tool}"),
                format!("Running tool: {tool}"),
            ),
            (None, None) => (
                "Đang xử lý yêu cầu AI…".to_string(),
                "Processing AI request…".to_string(),
            ),
        };
        return DerivedActivity {
            status: "working",
            activity_state: "typing",
            screen_mode: "active",
            action_vi,
            action_en,
        };
    }

    // 2. Persisted active task states (strictly excluding unstarted `assigned` tasks from "working").
    if let Some(t) = task {
        return match t.status.as_str() {
            "in_progress" => DerivedActivity {
                status: "working",
                activity_state: "typing",
                screen_mode: "active",
                action_vi: format!("Đang thực thi: {}", t.title),
                action_en: format!("Working on: {}", t.title),
            },
            "review" => DerivedActivity {
                status: "reviewing",
                activity_state: "inspecting",
                screen_mode: "active",
                action_vi: format!("Chờ bạn duyệt: {}", t.title),
                action_en: format!("Awaiting your review: {}", t.title),
            },
            "blocked" => DerivedActivity {
                status: "blocked",
                activity_state: "calling",
                screen_mode: "error",
                action_vi: format!("Đang bị chặn: {}", t.title),
                action_en: format!("Blocked: {}", t.title),
            },
            _ => DerivedActivity {
                status: "idle",
                activity_state: "idle",
                screen_mode: "idle",
                action_vi: "Sẵn sàng nhận việc".to_string(),
                action_en: "Ready for assignments".to_string(),
            },
        };
    }

    // 3. Unstarted planned (`assigned`) tasks show as ready/idle with a clear queued hint instead of fake "working".
    if let Some(q) = queued_task {
        return DerivedActivity {
            status: "idle",
            activity_state: "idle",
            screen_mode: "idle",
            action_vi: format!("Chờ chạy kế hoạch: {}", q.title),
            action_en: format!("Queued for execution: {}", q.title),
        };
    }

    DerivedActivity {
        status: "idle",
        activity_state: "idle",
        screen_mode: "idle",
        action_vi: "Sẵn sàng nhận việc".to_string(),
        action_en: "Ready for assignments".to_string(),
    }
}

fn active_task_for_agent<'a>(tasks: &'a [TaskRecord], def_id: &str) -> Option<&'a TaskRecord> {
    let priority = |status: &str| -> u8 {
        match status {
            "in_progress" => 3,
            "blocked" => 2,
            "review" => 1,
            _ => 0,
        }
    };
    tasks
        .iter()
        .filter(|t| {
            t.assignee_agent_def_id.as_deref() == Some(def_id)
                && matches!(t.status.as_str(), "in_progress" | "review" | "blocked")
        })
        .max_by(|a, b| {
            priority(&a.status)
                .cmp(&priority(&b.status))
                .then_with(|| a.updated_at.cmp(&b.updated_at))
        })
}

fn queued_task_for_agent<'a>(tasks: &'a [TaskRecord], def_id: &str) -> Option<&'a TaskRecord> {
    tasks
        .iter()
        .filter(|t| t.assignee_agent_def_id.as_deref() == Some(def_id) && t.status == "assigned")
        .max_by(|a, b| a.updated_at.cmp(&b.updated_at))
}

fn live_run_for_role<'a>(
    active_runs: &'a [WorkflowActiveRun],
    role: &str,
) -> Option<&'a WorkflowActiveRun> {
    active_runs.iter().find(|run| run.agent_role == role)
}

fn resolve_persona(def: &AgentDefRecord, preset: Option<&AgentPresetRecord>) -> String {
    if let Some(custom) = preset
        .and_then(|p| p.display_name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != def.name.trim())
    {
        return custom.to_string();
    }
    persona_name_for_role(&def.role).to_string()
}

/// Assembles `OfficeOverviewResponse` for `GET /api/companies/:companyId/office/overview`.
pub fn get_office_overview(
    company_id: &str,
    repos: &Repos,
    active_runs: Vec<WorkflowActiveRun>,
) -> AppResult<Value> {
    let defs = repos.team.list_agent_defs()?;
    let presets = repos.team.list_presets(company_id)?;
    let preset_by_def: HashMap<String, AgentPresetRecord> = presets
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();
    let tasks = repos.work.list_tasks(company_id, None, None, 200)?;
    let task_by_id: HashMap<String, &TaskRecord> =
        tasks.iter().map(|t| (t.id.clone(), t)).collect();
    let today = vietnam_date();
    let usage = repos
        .accounting
        .list_usage_daily(company_id, Some(&today), Some(&today))?;

    let mut agents = Vec::with_capacity(defs.len());
    let mut enabled_count = 0usize;
    let mut busy_count = 0usize;
    let mut completed_today_total = 0usize;

    for def in &defs {
        let preset = preset_by_def.get(&def.id);
        let room = room_for_role(&def.role);
        let task = active_task_for_agent(&tasks, &def.id);
        let queued = queued_task_for_agent(&tasks, &def.id);
        let live_run = live_run_for_role(&active_runs, &def.role);
        let enabled = preset.map(|p| p.enabled).unwrap_or(false);
        let activity = derive_activity(task, queued, live_run, &task_by_id, enabled);
        let tokens: i64 = usage
            .iter()
            .filter(|u| u.agent_def_id == def.id)
            .map(|u| u.tokens_in + u.tokens_out)
            .sum();
        let cost_usd: f64 = usage
            .iter()
            .filter(|u| u.agent_def_id == def.id)
            .map(|u| u.cost_usd)
            .sum();
        let completed_tasks = tasks
            .iter()
            .filter(|t| {
                t.assignee_agent_def_id.as_deref() == Some(def.id.as_str())
                    && t.status == "done"
                    && t.updated_at.get(..10) == Some(today.as_str())
            })
            .count();
        let model_label = preset
            .and_then(|p| p.model_fk.as_deref())
            .and_then(|fk| repos.llm.find_model(fk).ok().flatten())
            .map(|m| m.label);
        let configured_tools = preset
            .map(|p| repos.team.list_preset_tool_names(&p.id).unwrap_or_default())
            .unwrap_or_default();
        // `activeTools` strictly reflects tools executing right now in an active run (never static grants).
        let live_tools: Vec<String> = live_run
            .map(|r| r.tools.iter().map(|t| t.name.clone()).collect())
            .unwrap_or_default();
        let current_task_id = live_run
            .and_then(|r| r.task_id.as_deref())
            .or_else(|| task.map(|t| t.id.as_str()));
        let current_task_title = current_task_id
            .and_then(|tid| task_by_id.get(tid))
            .map(|t| t.title.as_str())
            .or_else(|| task.map(|t| t.title.as_str()));

        if enabled {
            enabled_count += 1;
        }
        if matches!(activity.status, "working" | "reviewing" | "blocked") {
            busy_count += 1;
        }
        completed_today_total += completed_tasks;

        agents.push(json!({
            "agentDefId": def.id,
            "role": def.role,
            "department": room.role,
            "name": def.name,
            "displayName": preset.and_then(|p| p.display_name.clone()).unwrap_or_else(|| def.name.clone()),
            "personaName": resolve_persona(def, preset),
            "isLeader": def.is_leader,
            "enabled": enabled,
            "tier": preset.map(|p| p.tier.as_str()).unwrap_or("standard"),
            "modelLabel": model_label,
            "room": room,
            "status": activity.status,
            "activityState": activity.activity_state,
            "screenMode": activity.screen_mode,
            "currentTaskId": current_task_id,
            "currentTaskTitle": current_task_title,
            "queuedTaskId": queued.map(|t| &t.id),
            "queuedTaskTitle": queued.map(|t| &t.title),
            "currentActionVi": activity.action_vi,
            "currentActionEn": activity.action_en,
            "workstation": workstation_json(&def.role),
            "activeTools": live_tools,
            "configuredTools": configured_tools,
            "preset": preset,
            "deskPosition": {
                "x": room.grid_x + room.width / 2,
                "y": room.grid_y + room.height / 2,
                "z": 0
            },
            "today": {
                "tokens": tokens,
                "costUsd": cost_usd,
                "completedTasks": completed_tasks
            },
            "stats": {
                "tasksCompletedToday": completed_tasks,
                "tokensUsedToday": tokens,
                "costUsdToday": cost_usd
            }
        }));
    }

    let cost_today: f64 = usage.iter().map(|u| u.cost_usd).sum();
    let mut role_map: HashMap<String, String> = HashMap::new();
    for d in &defs {
        role_map.insert(d.id.clone(), d.role.clone());
        role_map.insert(d.role.clone(), d.role.clone());
    }
    let interactions: Vec<Value> = repos
        .work
        .list_recent_agent_messages(company_id, None, 100)?
        .into_iter()
        .filter_map(|m| {
            let from = role_map.get(&m.from_agent)?;
            let to = role_map.get(&m.to_agent)?;
            if !AGENT_ROLES.contains(&from.as_str()) || !AGENT_ROLES.contains(&to.as_str()) {
                return None;
            }
            let linked_task = m.task_id.as_deref().and_then(|tid| task_by_id.get(tid));
            Some(json!({
                "messageId": m.id,
                "createdAt": m.created_at,
                "from": from,
                "to": to,
                "kind": m.kind,
                "taskId": m.task_id,
                "taskTitle": linked_task.map(|t| &t.title),
                "taskStatus": linked_task.map(|t| &t.status),
            }))
        })
        .collect();

    Ok(json!({
        "campus": {
            "width": 1300,
            "height": 1100,
            "rooms": OFFICE_ROOMS,
        },
        "rooms": OFFICE_ROOMS,
        "agents": agents,
        "stats": {
            "totalAgents": defs.len(),
            "activeAgents": enabled_count,
            "enabledAgents": enabled_count,
            "busyAgents": busy_count,
            "workingAgents": busy_count,
            "tasksToday": completed_today_total,
            "tasksCompletedToday": completed_today_total,
            "costUsdToday": cost_today,
            "totalCostTodayUsd": cost_today,
        },
        "recentTasks": tasks.into_iter().take(10).collect::<Vec<_>>(),
        "recentInteractions": interactions,
        "activeRuns": active_runs,
    }))
}

/// Assembles `OfficeAgentDeskResponse` for `GET /api/companies/:companyId/office/desks/:role`.
pub fn get_agent_desk_detail(
    company_id: &str,
    role: &str,
    repos: &Repos,
    active_runs: &[WorkflowActiveRun],
) -> AppResult<Value> {
    let def = repos
        .team
        .find_agent_def_by_role(role)?
        .ok_or_else(|| AppError::not_found("Agent role not found."))?;
    let preset = repos.team.find_preset(company_id, &def.id)?;
    let tasks = repos.work.list_tasks(company_id, None, None, 500)?;
    let task_by_id: HashMap<String, &TaskRecord> =
        tasks.iter().map(|t| (t.id.clone(), t)).collect();
    let related_task_ids: HashSet<String> = tasks
        .iter()
        .filter(|t| t.assignee_agent_def_id.as_deref() == Some(def.id.as_str()))
        .map(|t| t.id.clone())
        .collect();

    let artifacts: Vec<ma_db::ArtifactRecord> = repos
        .work
        .list_artifacts(company_id, None, 500)?
        .into_iter()
        .filter(|a| {
            a.task_id
                .as_ref()
                .map(|tid| related_task_ids.contains(tid))
                .unwrap_or(false)
        })
        .take(8)
        .collect();

    let refs = [def.id.as_str(), def.role.as_str()];
    let related_messages = repos
        .work
        .list_recent_agent_messages(company_id, Some(&refs), 15)?;

    let room = room_for_role(&def.role);
    let task = active_task_for_agent(&tasks, &def.id);
    let queued = queued_task_for_agent(&tasks, &def.id);
    let live_run = live_run_for_role(active_runs, &def.role);
    let enabled = preset.as_ref().map(|p| p.enabled).unwrap_or(false);
    let activity = derive_activity(task, queued, live_run, &task_by_id, enabled);
    let today = vietnam_date();
    let usage = repos
        .accounting
        .list_usage_daily(company_id, Some(&today), Some(&today))?;
    let tokens: i64 = usage
        .iter()
        .filter(|u| u.agent_def_id == def.id)
        .map(|u| u.tokens_in + u.tokens_out)
        .sum();
    let cost_usd: f64 = usage
        .iter()
        .filter(|u| u.agent_def_id == def.id)
        .map(|u| u.cost_usd)
        .sum();
    let completed_tasks = tasks
        .iter()
        .filter(|t| {
            t.assignee_agent_def_id.as_deref() == Some(def.id.as_str())
                && t.status == "done"
                && t.updated_at.get(..10) == Some(today.as_str())
        })
        .count();

    let model_label = preset
        .as_ref()
        .and_then(|p| p.model_fk.as_deref())
        .and_then(|fk| repos.llm.find_model(fk).ok().flatten())
        .map(|m| m.label);

    let tools = preset
        .as_ref()
        .map(|p| repos.team.list_preset_tool_names(&p.id).unwrap_or_default())
        .unwrap_or_default();
    let skill_names = preset
        .as_ref()
        .map(|p| {
            repos
                .team
                .list_preset_skill_names(&p.id)
                .unwrap_or_default()
        })
        .unwrap_or_default();
    let all_skills: HashMap<String, ma_db::AgentSkillRecord> = repos
        .team
        .list_skills()?
        .into_iter()
        .map(|s| (s.name.clone(), s))
        .collect();
    let skills: Vec<Value> = skill_names
        .iter()
        .map(|n| {
            let s = all_skills.get(n);
            json!({
                "name": n,
                "description": s.map(|x| x.description.as_str()).unwrap_or(""),
                "category": s.map(|x| x.category.as_str()).unwrap_or("general"),
            })
        })
        .collect();
    let knowledge_access = repos.team.list_knowledge_acl(company_id, &def.id)?;
    let knowledge: Vec<Value> = knowledge_access
        .iter()
        .map(|a| {
            json!({
                "category": a.category,
                "canRead": a.can_read,
                "canWrite": a.can_write,
            })
        })
        .collect();
    let ws = workstation_json(&def.role);

    let live_tools: Vec<String> = live_run
        .map(|r| r.tools.iter().map(|t| t.name.clone()).collect())
        .unwrap_or_default();
    let current_task_id = live_run
        .and_then(|r| r.task_id.as_deref())
        .or_else(|| task.map(|t| t.id.as_str()));
    let current_task_title = current_task_id
        .and_then(|tid| task_by_id.get(tid))
        .map(|t| t.title.as_str())
        .or_else(|| task.map(|t| t.title.as_str()));

    let agent_state = json!({
        "id": def.id,
        "agentDefId": def.id,
        "role": def.role,
        "department": room.role,
        "name": def.name,
        "displayName": preset.as_ref().and_then(|p| p.display_name.clone()).unwrap_or_else(|| def.name.clone()),
        "personaName": resolve_persona(&def, preset.as_ref()),
        "isLeader": def.is_leader,
        "enabled": enabled,
        "tier": preset.as_ref().map(|p| p.tier.as_str()).unwrap_or("standard"),
        "modelLabel": model_label,
        "status": activity.status,
        "activityState": activity.activity_state,
        "screenMode": activity.screen_mode,
        "currentTaskId": current_task_id,
        "currentTaskTitle": current_task_title,
        "queuedTaskId": queued.map(|t| &t.id),
        "queuedTaskTitle": queued.map(|t| &t.title),
        "currentActionVi": activity.action_vi,
        "currentActionEn": activity.action_en,
        "deskPosition": {
            "x": room.grid_x + room.width / 2,
            "y": room.grid_y + room.height / 2,
            "z": 0
        },
        "workstation": ws,
        "today": { "tokens": tokens, "costUsd": cost_usd, "completedTasks": completed_tasks },
        "stats": {
            "tasksCompletedToday": completed_tasks,
            "tokensUsedToday": tokens,
            "costUsdToday": cost_usd
        },
        "activeTools": live_tools,
        "configuredTools": tools,
    });

    let mut agent_tasks: Vec<&TaskRecord> = tasks
        .iter()
        .filter(|t| t.assignee_agent_def_id.as_deref() == Some(def.id.as_str()))
        .collect();
    agent_tasks.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    let recent_tasks: Vec<Value> = agent_tasks
        .into_iter()
        .take(10)
        .map(|t| {
            let preview = t
                .result_md
                .as_deref()
                .map(|s| ma_core::truncate_str(s.trim(), 200))
                .filter(|s| !s.is_empty());
            json!({
                "id": t.id,
                "title": t.title,
                "status": t.status,
                "deliverableSpec": t.deliverable_spec,
                "hasResult": preview.is_some(),
                "resultPreview": preview,
                "updatedAt": t.updated_at,
            })
        })
        .collect();

    let recent_artifacts: Vec<Value> = artifacts
        .iter()
        .map(|a| {
            let preview = a
                .content
                .as_deref()
                .map(|s| ma_core::truncate_str(s.trim(), 220))
                .filter(|s| !s.is_empty());
            json!({
                "id": a.id,
                "taskId": a.task_id,
                "name": a.name,
                "kind": a.kind,
                "contentPreview": preview,
                "createdAt": a.created_at,
            })
        })
        .collect();
    let recent_messages: Vec<Value> = related_messages
        .iter()
        .map(|m| {
            let linked_task = m.task_id.as_deref().and_then(|tid| task_by_id.get(tid));
            json!({
                "id": m.id,
                "taskId": m.task_id,
                "taskTitle": linked_task.map(|t| &t.title),
                "taskStatus": linked_task.map(|t| &t.status),
                "kind": m.kind,
                "fromAgent": m.from_agent,
                "toAgent": m.to_agent,
                "contentMd": m.content_md,
                "createdAt": m.created_at,
            })
        })
        .collect();

    Ok(json!({
        "agent": agent_state,
        "workstation": ws,
        "preset": preset,
        "tools": tools,
        "skills": skills,
        "knowledgeAccess": knowledge_access,
        "artifacts": artifacts,
        "messages": related_messages,
        "recentTasks": recent_tasks,
        "recentArtifacts": recent_artifacts,
        "recentMessages": recent_messages,
        "knowledge": knowledge,
    }))
}
