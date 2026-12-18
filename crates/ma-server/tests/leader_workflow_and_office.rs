//! Offline integration tests for:
//! 1. Deliverable-typed Leader planning (5-column table -> JSON `deliverable_spec`),
//!    clean re-plan replacement of unstarted tasks, inline `meta.kind = "plan"` &
//!    `"execution-summary"` messages, and non-blocking `POST /run?async=true` (`202 Accepted`).
//! 2. AI Office overview & desk endpoints confirming idle/queued tasks never show as
//!    false `working`, `activeTools` is empty when idle while `configuredTools` retains
//!    preset grants, and `/office/desks/:role` exposes clickable `recentTasks` + `recentMessages.taskId`.
//! 3. Nested `agent_ask` sub-runs (`call_depth > 0`) suppressing noisy `agent_success`
//!    notifications while preserving top-level completion notifications.

use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use ma_core::{ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_db::repos::auth::CreateUserInput;
use ma_db::repos::llm::{CreateModelInput, CreateProviderInput};
use ma_db::repos::team::UpdatePresetPatch;
use ma_server::build_router;
use ma_server::state::AppState;

async fn send_json(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie);
    let req = if let Some(payload) = body {
        builder = builder.header(header::CONTENT_TYPE, "application/json");
        builder
            .body(Body::from(serde_json::to_vec(&payload).unwrap()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), 2 * 1024 * 1024).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

fn create_authed_company(
    state: &AppState,
    email: &str,
    company_name: &str,
) -> (String, String, String) {
    let user = state
        .repos
        .auth
        .create_user(CreateUserInput {
            email: email.to_string(),
            password: "strong-password-123".to_string(),
            name: "Owner".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let company = state
        .repos
        .auth
        .create_company(company_name, &user.id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();
    let sess = state.repos.auth.create_session(&user.id, 14).unwrap();
    let cookie = format!("ma_session={}", sess.token);
    (company.id, user.id, cookie)
}

fn attach_mock_model(state: &AppState, company_id: &str, mock_base_url: &str, roles: &[&str]) {
    let provider = state
        .repos
        .llm
        .create_provider(CreateProviderInput {
            company_id: Some(company_id.to_string()),
            name: "Mock OpenAI".to_string(),
            kind: "openai_compatible".to_string(),
            base_url: mock_base_url.to_string(),
            key_usage_mode: Some("failover".to_string()),
            extra: None,
            enabled: Some(true),
        })
        .unwrap();
    state
        .repos
        .llm
        .create_provider_key(&provider.id, "Primary", "mock-api-key-123456", 1, true)
        .unwrap();
    let model = state
        .repos
        .llm
        .create_model(CreateModelInput {
            provider_id: provider.id,
            model_id: "mock-gpt-workflow".to_string(),
            label: "Mock GPT Workflow".to_string(),
            context_window: 128_000,
            max_output: 8_000,
            supports_tools: true,
            supports_vision: false,
            cost_in_per_mtok: 1.0,
            cost_out_per_mtok: 2.0,
            enabled: true,
        })
        .unwrap();

    for role in roles {
        let def = state
            .repos
            .team
            .find_agent_def_by_role(role)
            .unwrap()
            .unwrap();
        state
            .repos
            .team
            .update_preset(
                company_id,
                &def.id,
                UpdatePresetPatch {
                    enabled: Some(true),
                    model_fk: Some(Some(model.id.clone())),
                    require_approval: Some(false),
                    ..Default::default()
                },
            )
            .unwrap();
    }
}

#[tokio::test]
async fn deliverable_typed_plan_replan_async_execution_and_office_status() {
    let seen_content_template = Arc::new(AtomicUsize::new(0));
    let seen_perf_template = Arc::new(AtomicUsize::new(0));
    let seen_content_clone = seen_content_template.clone();
    let seen_perf_clone = seen_perf_template.clone();

    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(payload): axum::Json<Value>| {
            let seen_content = seen_content_clone.clone();
            let seen_perf = seen_perf_clone.clone();
            async move {
                let messages = payload["messages"].as_array().cloned().unwrap_or_default();
                let sys = messages
                    .first()
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("");
                let user_msg = messages
                    .get(1)
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("");

                // 1. Leader planning request -> 5-column deliverable-typed Markdown table.
                if sys.contains("Technical role: `marketing-leader`")
                    && user_msg.contains("Loại đầu ra")
                {
                    let plan_md = "\
| Công việc | Chuyên môn | Loại đầu ra | Phụ thuộc | Đầu ra cụ thể |
| --- | --- | --- | --- | --- |
| Viết bài ra mắt sản phẩm & lịch đăng tuần | content-writer | content_post | - | 1 bài blog SEO hoàn chỉnh kèm bảng lịch đăng chi tiết |
| Báo cáo hiệu suất tìm kiếm 28 ngày | analytics | performance_report | - | Bảng KPI tổng hợp, xu hướng và khuyến nghị tối ưu |";
                    return axum::Json(json!({
                        "choices": [{
                            "message": { "role": "assistant", "content": plan_md },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 120, "completion_tokens": 90 }
                    }));
                }

                // 2. Specialist `content-writer`: must receive content_post template.
                if sys.contains("Technical role: `content-writer`") {
                    if user_msg.contains("## Required Deliverable Format:")
                        && user_msg.contains("(`content_post`)")
                        && user_msg.contains("Lịch đăng bài đề xuất")
                    {
                        seen_content.fetch_add(1, Ordering::SeqCst);
                    }
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "## 1. Bản nội dung hoàn chỉnh\nTiêu đề: Ra mắt dòng trà hữu cơ 2026\nNội dung chi tiết sẵn sàng đăng tải.\n\n## 2. Lịch đăng chi tiết\n| Ngày | Kênh | Khung giờ | Định dạng | Mục tiêu |\n| --- | --- | --- | --- | --- |\n| Thứ 2 | WordPress | 09:00 | Blog SEO | Organic traffic |"
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 180, "completion_tokens": 110 }
                    }));
                }

                // 3. Specialist `analytics`: must receive performance_report template.
                if sys.contains("Technical role: `analytics`") {
                    if user_msg.contains("## Required Deliverable Format:")
                        && user_msg.contains("(`performance_report`)")
                        && user_msg.contains("Bảng chỉ số KPI thực tế")
                    {
                        seen_perf.fetch_add(1, Ordering::SeqCst);
                    }
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "## 1. Tóm tắt điều hành\nTraffic tăng 18% so với kỳ trước.\n\n## 2. Bảng KPI tổng hợp\n| Chỉ số | Giá trị | So với kỳ trước | Đánh giá |\n| --- | --- | --- | --- |\n| Clicks | 1,420 | +18% | Tốt |"
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 160, "completion_tokens": 95 }
                    }));
                }

                // 4. Leader ReviewGate pass verdict.
                axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "{\"verdict\":\"pass\",\"feedback\":\"Đạt đầy đủ cấu trúc đầu ra.\",\"checklist\":[\"Đúng loại đầu ra\"]}"
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 90, "completion_tokens": 40 }
                }))
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_origin = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let tmp = std::env::temp_dir().join(format!("ma-workflow-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("workflow.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let (company_id, _user_id, cookie) =
        create_authed_company(&state, "owner@workflow.test", "Workflow Co");
    attach_mock_model(
        &state,
        &company_id,
        &format!("{mock_origin}/v1"),
        &["marketing-leader", "content-writer", "analytics"],
    );
    let app = build_router(state.clone());

    // Create conversation and mark brief complete so planning can proceed immediately.
    let (status, created) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{company_id}/conversations"),
        &cookie,
        Some(json!({ "title": "Chiến dịch Q4", "language": "vi" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let conv_id = created["conversation"]["id"].as_str().unwrap().to_string();
    let brief_str = json!({
        "objective": "Tăng đơn hàng Q4",
        "kpi": "50 đơn/tháng",
        "scope": "Blog + Báo cáo hiệu suất",
        "deadline": "30/11",
        "budget": "10 triệu",
        "constraints": "Đúng giọng thương hiệu"
    })
    .to_string();
    state
        .repos
        .work
        .update_conversation(
            &company_id,
            &conv_id,
            None,
            Some("brief"),
            Some(Some(&brief_str)),
            None,
        )
        .unwrap();

    // 1. First plan generation -> 2 deliverable-typed tasks + persisted inline plan message.
    let (plan_status, plan_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/plan"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(plan_status, StatusCode::OK, "plan response: {plan_res}");
    assert_eq!(plan_res["tasks"].as_array().unwrap().len(), 2);

    // 2. Check AI Office BEFORE executing: agents must NOT show as fake `working`!
    let (ov_status, overview) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{company_id}/office/overview"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(ov_status, StatusCode::OK);
    assert_eq!(
        overview["stats"]["workingAgents"].as_u64(),
        Some(0),
        "idle/queued agents must not inflate workingAgents: {overview}"
    );
    let agents = overview["agents"].as_array().unwrap();
    let writer = agents
        .iter()
        .find(|a| a["role"].as_str() == Some("content-writer"))
        .unwrap();
    assert_eq!(
        writer["status"].as_str(),
        Some("idle"),
        "planned assigned task must render agent as idle with queued hint, not working"
    );
    assert!(
        writer["activeTools"].as_array().unwrap().is_empty(),
        "activeTools must be empty when no live run is executing"
    );
    assert!(
        !writer["configuredTools"].as_array().unwrap().is_empty(),
        "configuredTools should still expose static preset tool grants"
    );
    assert!(
        writer["queuedTaskId"].as_str().is_some(),
        "queuedTaskId should point to unstarted assigned task"
    );

    // 3. Re-plan before running -> unstarted tasks are cleanly replaced (no duplicates!).
    let (replan_status, replan_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/plan"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(replan_status, StatusCode::OK);
    assert_eq!(replan_res["tasks"].as_array().unwrap().len(), 2);

    let (detail_status, detail_before_run) = send_json(
        &app,
        Method::GET,
        &format!("/api/conversations/{conv_id}"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(detail_status, StatusCode::OK);
    let tasks = detail_before_run["tasks"].as_array().unwrap();
    assert_eq!(
        tasks.len(),
        2,
        "re-planning must replace unstarted tasks instead of accumulating duplicates"
    );
    let specs: Vec<Value> = tasks
        .iter()
        .map(|t| serde_json::from_str(t["deliverableSpec"].as_str().unwrap()).unwrap())
        .collect();
    assert!(specs.iter().any(|s| s["type"] == "content_post"));
    assert!(specs.iter().any(|s| s["type"] == "performance_report"));
    assert!(
        detail_before_run["messages"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["meta"]["kind"].as_str() == Some("plan")),
        "inline plan message with meta.kind='plan' must be persisted"
    );

    // 4. Async execution (`POST /run?async=true`) returns 202 Accepted immediately.
    let (run_status, run_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/run?async=true"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(run_status, StatusCode::ACCEPTED, "run body: {run_body}");
    assert_eq!(run_body["accepted"].as_bool(), Some(true));

    // Poll until background plan execution completes.
    let mut final_detail = Value::Null;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        let (_, snap) = send_json(
            &app,
            Method::GET,
            &format!("/api/conversations/{conv_id}"),
            &cookie,
            None,
        )
        .await;
        let executing = snap["isExecuting"].as_bool().unwrap_or(false);
        let has_summary = snap["messages"]
            .as_array()
            .map(|arr| {
                arr.iter()
                    .any(|m| m["meta"]["kind"].as_str() == Some("execution-summary"))
            })
            .unwrap_or(false);
        if !executing && has_summary {
            final_detail = snap;
            break;
        }
    }
    assert!(
        final_detail.is_object(),
        "background execution should finish and persist execution-summary message"
    );
    assert_eq!(seen_content_template.load(Ordering::SeqCst), 1);
    assert_eq!(seen_perf_template.load(Ordering::SeqCst), 1);

    let done_tasks = final_detail["tasks"].as_array().unwrap();
    assert!(done_tasks
        .iter()
        .all(|t| t["resultMd"].as_str().is_some_and(|s| !s.is_empty())));

    // 5. AI Office desk endpoint exposes clickable `recentTasks` with `hasResult` and preview.
    let (desk_status, desk) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{company_id}/office/desks/content-writer"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(desk_status, StatusCode::OK);
    let recent_tasks = desk["recentTasks"].as_array().unwrap();
    assert!(
        !recent_tasks.is_empty(),
        "desk detail must include recentTasks"
    );
    assert_eq!(recent_tasks[0]["hasResult"].as_bool(), Some(true));
    assert!(recent_tasks[0]["resultPreview"]
        .as_str()
        .is_some_and(|s| s.contains("Ra mắt dòng trà hữu cơ 2026")));
    assert!(desk["agent"]["activeTools"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn nested_agent_ask_subrun_suppresses_noisy_success_notification() {
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(payload): axum::Json<Value>| async move {
            let messages = payload["messages"].as_array().cloned().unwrap_or_default();
            let sys = messages
                .first()
                .and_then(|m| m["content"].as_str())
                .unwrap_or("");
            let last_role = messages
                .last()
                .and_then(|m| m["role"].as_str())
                .unwrap_or("");

            if sys.contains("Technical role: `market-research`") {
                return axum::Json(json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": "Phản hồi nhanh từ Nghiên cứu thị trường." },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
                }));
            }

            // Top-level Leader calls `agent_ask` once, then summarizes.
            if last_role == "user" {
                return axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": null,
                            "tool_calls": [{
                                "id": "call_sub_1",
                                "type": "function",
                                "function": {
                                    "name": "agent_ask",
                                    "arguments": "{\"toRole\":\"market-research\",\"question\":\"Xu hướng quý 4?\"}"
                                }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": { "prompt_tokens": 60, "completion_tokens": 25 }
                }));
            }

            axum::Json(json!({
                "choices": [{
                    "message": { "role": "assistant", "content": "Tổng hợp ý tưởng xong." },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 80, "completion_tokens": 30 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_origin = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let tmp = std::env::temp_dir().join(format!("ma-notif-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("notif.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let (company_id, user_id, cookie) =
        create_authed_company(&state, "owner@notif.test", "Notif Co");
    attach_mock_model(
        &state,
        &company_id,
        &format!("{mock_origin}/v1"),
        &["marketing-leader", "market-research"],
    );
    let app = build_router(state.clone());

    let (status, created) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{company_id}/conversations"),
        &cookie,
        Some(json!({ "title": "Brainstorm", "language": "vi" })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let conv_id = created["conversation"]["id"].as_str().unwrap().to_string();

    let (msg_status, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        &cookie,
        Some(json!({ "content": "Gợi ý ý tưởng quý 4", "mode": "brainstorm" })),
    )
    .await;
    assert_eq!(msg_status, StatusCode::OK);

    // Inspect notifications for this user: only the top-level Leader run should emit
    // `agent_success`, NEVER the nested `market-research` `agent_ask` sub-run!
    let (items, _) = state
        .repos
        .notifications
        .list(&company_id, &user_id, 50, None)
        .unwrap();
    let success_notifs: Vec<_> = items.iter().filter(|n| n.kind == "agent_success").collect();
    assert_eq!(
        success_notifs.len(),
        1,
        "expected exactly 1 top-level agent_success notification (nested sub-run suppressed), got: {:?}",
        success_notifs
            .iter()
            .map(|n| (&n.title, &n.link))
            .collect::<Vec<_>>()
    );
    assert!(
        success_notifs[0]
            .link
            .as_deref()
            .is_some_and(|l| l.starts_with("/trao-doi?conversation=")),
        "top-level conversation run notification should deep-link to /trao-doi?conversation=..."
    );
}
