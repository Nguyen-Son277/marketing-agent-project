//! Offline integration tests for Brainstorm / Consultation chat mode,
//! Growth Ideas Hub CRUD & AI generation (`POST /ideas/generate`),
//! role permissions, and strict cross-tenant isolation.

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
use ma_tools::imap::{FetchedImapMessage, ImapFetchBatch};
use ma_tools::persist_fetched_batch;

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
            model_id: "mock-gpt-ideation".to_string(),
            label: "Mock GPT Ideation".to_string(),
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
                    ..Default::default()
                },
            )
            .unwrap();
    }
}

#[tokio::test]
async fn brainstorm_mode_skips_brief_gate_uses_tools_and_agent_ask_while_campaign_mode_preserved() {
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(payload): axum::Json<Value>| async move {
            let messages = payload["messages"].as_array().cloned().unwrap_or_default();
            let sys = messages
                .first()
                .and_then(|m| m["content"].as_str())
                .unwrap_or("");
            let user_first = messages
                .get(1)
                .and_then(|m| m["content"].as_str())
                .unwrap_or("");
            let last_msg = messages.last().cloned().unwrap_or(Value::Null);
            let last_role = last_msg["role"].as_str().unwrap_or("");

            let tool_names: Vec<&str> = payload["tools"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| t["function"]["name"].as_str())
                        .collect()
                })
                .unwrap_or_default();

            // 1. Sub-agent `market-research` answering Leader's `agent_ask` during brainstorm.
            if sys.contains("Technical role: `market-research`")
                && user_first.contains("is asking you a focused question")
            {
                assert!(
                    tool_names.contains(&"email_inbox_list"),
                    "market-research must have email_inbox_list: {tool_names:?}"
                );
                assert!(
                    tool_names.contains(&"gsc_opportunities"),
                    "market-research must have gsc_opportunities: {tool_names:?}"
                );
                assert!(
                    !tool_names.contains(&"agent_ask"),
                    "nested sub-agent must not have agent_ask: {tool_names:?}"
                );
                assert!(
                    !tool_names.contains(&"kb_write"),
                    "nested sub-agent must not have kb_write: {tool_names:?}"
                );
                return axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Khách hàng SME đang hỏi nhiều về gói triển khai nhanh 7 ngày; đối thủ chưa có gói minh bạch giá."
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 110, "completion_tokens": 35 }
                }));
            }

            // 2. Leader in Brainstorm mode: step 1 calls `email_inbox_list` + `agent_ask` -> `market-research`.
            if sys.contains("Technical role: `marketing-leader`")
                && user_first.contains("Mode: Brainstorm & Strategic Consultation")
            {
                assert!(
                    sys.contains("Active Session Mode Override: Brainstorm & Strategic Consultation"),
                    "Brainstorm system prompt must explicitly disable BriefGate: {sys}"
                );
                assert!(
                    !sys.contains("### brief-intake ("),
                    "Brainstorm system prompt must omit brief-intake skill: {sys}"
                );
                assert!(
                    tool_names.contains(&"email_inbox_list"),
                    "Brainstorm leader should retain email_inbox_list: {tool_names:?}"
                );
                assert!(
                    tool_names.contains(&"agent_ask"),
                    "Brainstorm leader should retain agent_ask: {tool_names:?}"
                );
                assert!(
                    !tool_names.contains(&"blocker_report"),
                    "Brainstorm leader must not expose blocker_report: {tool_names:?}"
                );
                assert!(
                    !tool_names.contains(&"artifact_publish"),
                    "Brainstorm leader must not expose artifact_publish: {tool_names:?}"
                );

                if last_role == "user" {
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "",
                                "tool_calls": [
                                    {
                                        "id": "call_inbox_1",
                                        "type": "function",
                                        "function": {
                                            "name": "email_inbox_list",
                                            "arguments": "{\"limit\":5}"
                                        }
                                    },
                                    {
                                        "id": "call_ask_mr",
                                        "type": "function",
                                        "function": {
                                            "name": "agent_ask",
                                            "arguments": "{\"toRole\":\"market-research\",\"question\":\"Đối thủ có khoảng trống gì cho gói triển khai nhanh?\"}"
                                        }
                                    }
                                ]
                            },
                            "finish_reason": "tool_calls"
                        }],
                        "usage": { "prompt_tokens": 180, "completion_tokens": 45 }
                    }));
                }

                // Step 2: synthesize after receiving tool + specialist responses.
                let tool_context: String = messages
                    .iter()
                    .filter(|m| m["role"].as_str() == Some("tool"))
                    .filter_map(|m| m["content"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(
                    tool_context.contains("goi trien khai 7 ngay"),
                    "Leader must receive actual customer email from email_inbox_list: {tool_context}"
                );
                assert!(
                    tool_context.contains("gói triển khai nhanh 7 ngày"),
                    "Leader must receive market-research reply: {tool_context}"
                );

                return axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "### 1. Ý tưởng nội dung\n- Viết bài giải đáp bảng giá triển khai 7 ngày (nguồn: email khách hàng).\n\n### 2. Ý tưởng sản phẩm / offer\n- Ra mắt gói Triển khai nhanh 7 ngày minh bạch giá (nguồn: market-research + email)."
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 240, "completion_tokens": 80 }
                }));
            }

            // 3. Default mock response for campaign BriefGate extraction / rewrite.
            axum::Json(json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": "{}"
                    },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 60, "completion_tokens": 10 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_origin = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let tmp = std::env::temp_dir().join(format!("ma-brainstorm-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("test.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());

    let (co_id, _uid, cookie) =
        create_authed_company(&state, "lead@brainstorm.vn", "Brainstorm Co");
    attach_mock_model(
        &state,
        &co_id,
        &format!("{mock_origin}/v1"),
        &["marketing-leader", "market-research"],
    );

    // Seed an IMAP integration + one customer email so `email_inbox_list` returns real data.
    let (st_int, int_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/integrations"),
        &cookie,
        Some(json!({
            "kind": "email-imap",
            "name": "Support IMAP",
            "config": {
                "host": "imap.example.com",
                "port": 993,
                "user": "support@brainstorm.vn",
                "password": "secret-password",
                "folder": "INBOX",
                "secure": true,
                "pollIntervalMinutes": 5
            }
        })),
    )
    .await;
    assert_eq!(st_int, StatusCode::OK);
    let integration_id = int_body["integration"]["id"].as_str().unwrap().to_string();

    let raw_mail = b"From: Minh <minh@customer.vn>\r\n\
                     To: support@brainstorm.vn\r\n\
                     Subject: Hoi ve goi trien khai 7 ngay\r\n\
                     Date: Thu, 17 Dec 2026 09:00:00 +0700\r\n\
                     Message-ID: <m1@customer.vn>\r\n\
                     Content-Type: text/plain; charset=utf-8\r\n\r\n\
                     Ben ban co goi trien khai 7 ngay khong? Cho minh xin bang gia chi tiet.";
    persist_fetched_batch(
        &state.repos,
        &co_id,
        &integration_id,
        "INBOX",
        &ImapFetchBatch {
            uid_validity: 1,
            highest_uid: 1,
            messages: vec![FetchedImapMessage {
                uid: 1,
                internal_date: None,
                raw_bytes: raw_mail.to_vec(),
            }],
        },
    )
    .unwrap();

    // Create conversation.
    let (st_conv, conv_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/conversations"),
        &cookie,
        Some(json!({ "title": "Tu van tang truong", "language": "vi" })),
    )
    .await;
    assert_eq!(st_conv, StatusCode::CREATED);
    let conv_id = conv_body["conversation"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 1. Invalid mode -> 400.
    let (st_bad_mode, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        &cookie,
        Some(json!({ "content": "Hi", "mode": "invalid_mode" })),
    )
    .await;
    assert_eq!(st_bad_mode, StatusCode::BAD_REQUEST);

    // 2. Empty content in brainstorm mode -> 400.
    let (st_empty, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        &cookie,
        Some(json!({ "content": "   ", "mode": "brainstorm" })),
    )
    .await;
    assert_eq!(st_empty, StatusCode::BAD_REQUEST);

    // 3. Brainstorm mode -> skips BriefGate, returns direct answer with toolCalls & consultedRoles.
    let (st_bs, bs_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        &cookie,
        Some(json!({
            "content": "Gợi ý giúp tôi ý tưởng nội dung và gói sản phẩm mới từ email khách hàng",
            "mode": "brainstorm"
        })),
    )
    .await;
    assert_eq!(st_bs, StatusCode::OK, "brainstorm response: {bs_body}");
    assert!(bs_body["clarify"].is_null());
    assert_eq!(bs_body["phase"], "intake");
    assert!(bs_body["reply"]["contentMd"]
        .as_str()
        .unwrap()
        .contains("Ý tưởng sản phẩm"));
    assert_eq!(bs_body["reply"]["meta"]["mode"], "brainstorm");
    assert!(bs_body["reply"]["meta"]["toolCalls"].as_u64().unwrap() >= 2);
    let consulted = bs_body["reply"]["meta"]["consultedRoles"]
        .as_array()
        .unwrap();
    assert!(consulted.iter().any(|r| r == "market-research"));

    // 4. Campaign mode in the same or new conversation still triggers BriefGate 6-field clarify.
    let (st_camp, camp_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        &cookie,
        Some(json!({
            "content": "Lập chiến dịch tăng doanh số",
            "mode": "campaign"
        })),
    )
    .await;
    assert_eq!(st_camp, StatusCode::OK, "campaign response: {camp_body}");
    assert_eq!(camp_body["briefComplete"], false);
    assert_eq!(camp_body["phase"], "clarify");
    assert!(camp_body["clarify"].is_object());
}

#[tokio::test]
async fn ideas_hub_generate_crud_permissions_and_cross_tenant_isolation() {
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
            let tool_names: Vec<&str> = payload["tools"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|t| t["function"]["name"].as_str())
                        .collect()
                })
                .unwrap_or_default();

            // `POST /ideas/generate` selects `market-research` in read-only mode.
            assert!(
                sys.contains("Technical role: `market-research`"),
                "expected market-research to be selected, got: {sys}"
            );
            assert!(
                tool_names.contains(&"kb_search")
                    && tool_names.contains(&"gsc_opportunities")
                    && tool_names.contains(&"email_inbox_list"),
                "market-research should have read-only evidence tools: {tool_names:?}"
            );
            assert!(
                !tool_names.contains(&"kb_write") && !tool_names.contains(&"agent_ask"),
                "ideas/generate must enforce read_only_tools=true: {tool_names:?}"
            );

            if last_role == "user" {
                return axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "",
                            "tool_calls": [{
                                "id": "call_kb_1",
                                "type": "function",
                                "function": {
                                    "name": "kb_search",
                                    "arguments": "{\"query\":\"sản phẩm\"}"
                                }
                            }]
                        },
                        "finish_reason": "tool_calls"
                    }],
                    "usage": { "prompt_tokens": 140, "completion_tokens": 30 }
                }));
            }

            let ideas_json = json!({
                "ideas": [
                    {
                        "title": "Series bài so sánh chi phí triển khai",
                        "category": "content",
                        "summary": "Xuất bản 3 bài phân tích ROI thực tế cho khách hàng SME.",
                        "rationale": "Truy vấn có lượt hiển thị cao nhưng chưa có trang đích chuyên sâu.",
                        "evidenceSources": ["GSC: chi phi trien khai", "00-cong-ty/company.md"],
                        "impact": "high",
                        "effort": "low",
                        "targetAudience": "Chủ doanh nghiệp SME",
                        "firstStep": "Lập outline 3 bài theo khung Decision-First",
                        "suggestedBrief": "Mục tiêu: tăng 30% organic leads | KPI: 40 lead/tháng"
                    },
                    {
                        "title": "Gói Onboarding 7 ngày trọn gói",
                        "category": "product_offer",
                        "summary": "Đóng gói dịch vụ cài đặt nhanh kèm đào tạo 1-1.",
                        "rationale": "Nhiều email khách hàng hỏi thời gian lên sóng nhanh.",
                        "evidenceSources": ["Email: Hoi ve goi trien khai 7 ngay"],
                        "impact": "high",
                        "effort": "medium",
                        "targetAudience": "Khách hàng mới chuyển hệ thống",
                        "firstStep": "Thiết kế bảng giá thử nghiệm 3 mức gói",
                        "suggestedBrief": "Mục tiêu: ra mắt offer Onboarding 7 ngày"
                    },
                    {
                        "title": "Chương trình giới thiệu đại lý kế toán",
                        "category": "growth_channel",
                        "summary": "Hợp tác chia sẻ hoa hồng với các đơn vị dịch vụ kế toán.",
                        "rationale": "Cùng tệp khách hàng SME cần tự động hoá vận hành.",
                        "evidenceSources": ["20-thi-truong/partners.md"],
                        "impact": "medium",
                        "effort": "high",
                        "targetAudience": "Đơn vị kế toán dịch vụ",
                        "firstStep": "Lập danh sách 20 đối tác tiềm năng đầu tiên",
                        "suggestedBrief": "Mục tiêu: ký 5 đối tác referral trong Q2"
                    }
                ]
            });

            axum::Json(json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": format!("```json\n{}\n```", serde_json::to_string_pretty(&ideas_json).unwrap())
                    },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 220, "completion_tokens": 180 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_origin = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let tmp = std::env::temp_dir().join(format!("ma-ideas-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("test.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());

    let (co_a, _ua, cookie_a) = create_authed_company(&state, "owner-a@ideas.vn", "Alpha Ideas Co");
    let (co_b, _ub, cookie_b) = create_authed_company(&state, "owner-b@ideas.vn", "Beta Ideas Co");
    attach_mock_model(
        &state,
        &co_a,
        &format!("{mock_origin}/v1"),
        &["marketing-leader", "market-research"],
    );

    // Add a viewer user to co_a.
    let viewer = state
        .repos
        .auth
        .create_user(CreateUserInput {
            email: "viewer-a@ideas.vn".into(),
            password: "strong-password-123".into(),
            name: "Viewer".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    state
        .repos
        .auth
        .add_membership(&co_a, &viewer.id, "viewer")
        .unwrap();
    let viewer_sess = state.repos.auth.create_session(&viewer.id, 7).unwrap();
    let cookie_viewer = format!("ma_session={}", viewer_sess.token);

    // 1. Validation on generate params.
    let (st_bad_cnt, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas/generate"),
        &cookie_a,
        Some(json!({ "count": 99 })),
    )
    .await;
    assert_eq!(st_bad_cnt, StatusCode::BAD_REQUEST);

    let (st_bad_cat, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas/generate"),
        &cookie_a,
        Some(json!({ "category": "invalid_cat" })),
    )
    .await;
    assert_eq!(st_bad_cat, StatusCode::BAD_REQUEST);

    // 2. Generate 3 ideas via AI (`market-research`).
    let (st_gen, gen_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas/generate"),
        &cookie_a,
        Some(json!({
            "focus": "tăng lead SME và gói triển khai nhanh",
            "category": "all",
            "count": 3
        })),
    )
    .await;
    assert_eq!(st_gen, StatusCode::OK, "generate body: {gen_body}");
    assert_eq!(gen_body["count"], 3);
    assert_eq!(gen_body["agentRole"], "market-research");
    let ideas = gen_body["ideas"].as_array().unwrap();
    assert_eq!(ideas.len(), 3);
    let first_id = ideas[0]["id"].as_str().unwrap().to_string();

    // 3. GET /ideas returns items + category/status counts.
    let (st_list, list_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_a}/ideas"),
        &cookie_a,
        None,
    )
    .await;
    assert_eq!(st_list, StatusCode::OK);
    assert_eq!(list_body["total"], 3);
    assert_eq!(list_body["counts"]["byCategory"]["content"], 1);
    assert_eq!(list_body["counts"]["byCategory"]["productOffer"], 1);
    assert_eq!(list_body["counts"]["byCategory"]["growthChannel"], 1);
    assert_eq!(list_body["counts"]["byStatus"]["new"], 3);

    // Filter by category + impact.
    let (st_filt, filt_body) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_a}/ideas?category=product_offer&impact=high"),
        &cookie_a,
        None,
    )
    .await;
    assert_eq!(st_filt, StatusCode::OK);
    assert_eq!(filt_body["total"], 1);
    assert_eq!(
        filt_body["items"][0]["title"],
        "Gói Onboarding 7 ngày trọn gói"
    );

    // 4. PATCH updates status & explicitly clears an optional field without wiping others.
    let (st_patch, patch_body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_a}/ideas/{first_id}"),
        &cookie_a,
        Some(json!({
            "status": "approved",
            "targetAudience": null
        })),
    )
    .await;
    assert_eq!(st_patch, StatusCode::OK);
    assert_eq!(patch_body["idea"]["status"], "approved");
    assert!(patch_body["idea"]["targetAudience"].is_null());
    assert!(patch_body["idea"]["firstStep"].is_string());

    // 5. Manual POST /ideas works and rejects cross-tenant sourceConvId with 404.
    let (_, conv_b_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_b}/conversations"),
        &cookie_b,
        Some(json!({ "title": "Beta Conv" })),
    )
    .await;
    let conv_b_id = conv_b_body["conversation"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (st_cross_conv, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas"),
        &cookie_a,
        Some(json!({
            "title": "Sneaky cross-tenant conv link",
            "category": "content",
            "sourceConvId": conv_b_id
        })),
    )
    .await;
    assert_eq!(st_cross_conv, StatusCode::NOT_FOUND);

    let (st_manual, manual_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas"),
        &cookie_a,
        Some(json!({
            "title": "Webinar khách hàng định kỳ",
            "category": "growth_channel",
            "summary": "Tổ chức webinar hỏi đáp hàng tháng.",
            "impact": "medium",
            "effort": "low"
        })),
    )
    .await;
    assert_eq!(st_manual, StatusCode::CREATED);
    let manual_id = manual_body["idea"]["id"].as_str().unwrap().to_string();

    // 6. Viewer can read GET /ideas, but receives 403 on write/generate/delete.
    let (st_v_get, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_a}/ideas"),
        &cookie_viewer,
        None,
    )
    .await;
    assert_eq!(st_v_get, StatusCode::OK);

    let (st_v_post, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas"),
        &cookie_viewer,
        Some(json!({ "title": "No", "category": "content" })),
    )
    .await;
    assert_eq!(st_v_post, StatusCode::FORBIDDEN);

    let (st_v_gen, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/ideas/generate"),
        &cookie_viewer,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_v_gen, StatusCode::FORBIDDEN);

    // 7. Cross-tenant PATCH / DELETE from company B must return 404 (anti-enumeration).
    let (st_cross_patch, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_b}/ideas/{first_id}"),
        &cookie_b,
        Some(json!({ "status": "done" })),
    )
    .await;
    assert_eq!(st_cross_patch, StatusCode::NOT_FOUND);

    let (st_cross_del, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/companies/{co_b}/ideas/{first_id}"),
        &cookie_b,
        None,
    )
    .await;
    assert_eq!(st_cross_del, StatusCode::NOT_FOUND);

    // 8. DELETE within owning company removes the idea.
    let (st_del, del_body) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/companies/{co_a}/ideas/{manual_id}"),
        &cookie_a,
        None,
    )
    .await;
    assert_eq!(st_del, StatusCode::OK);
    assert_eq!(del_body["deleted"], true);

    let (st_del_again, _) = send_json(
        &app,
        Method::DELETE,
        &format!("/api/companies/{co_a}/ideas/{manual_id}"),
        &cookie_a,
        None,
    )
    .await;
    assert_eq!(st_del_again, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn brainstorm_attachment_and_ideas_generate_fallback_and_unparseable_handling() {
    let slow_started = std::sync::Arc::new(tokio::sync::Notify::new());
    let slow_release = std::sync::Arc::new(tokio::sync::Notify::new());
    let slow_started_srv = slow_started.clone();
    let slow_release_srv = slow_release.clone();

    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(payload): axum::Json<Value>| {
            let slow_started_srv = slow_started_srv.clone();
            let slow_release_srv = slow_release_srv.clone();
            async move {
                let messages = payload["messages"].as_array().cloned().unwrap_or_default();
                let sys = messages
                    .first()
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("");
                let user_first = messages
                    .get(1)
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("");

                // 0. Controlled slow attachment brainstorm turn for testing concurrency lock.
                if user_first.contains("Mode: Brainstorm & Strategic Consultation")
                    && user_first.contains("slow-lock.txt")
                {
                    slow_started_srv.notify_one();
                    slow_release_srv.notified().await;
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Finished slow-lock analysis."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 100, "completion_tokens": 20 }
                    }));
                }

                // 1. Brainstorm turn with attached document text.
                if user_first.contains("Mode: Brainstorm & Strategic Consultation")
                    && user_first.contains("competitor-pricing.txt")
                {
                    assert!(
                        user_first.contains("Competitor charges 990k/month"),
                        "brainstorm prompt must include extracted attachment text: {user_first}"
                    );
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Dựa trên tệp competitor-pricing.txt (990k/tháng), ta nên ra gói 690k kèm onboarding."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 130, "completion_tokens": 40 }
                    }));
                }

                // 2. Ideas generate with unparseable focus trigger -> non-JSON reply -> expect 409.
                if user_first.contains("TRIGGER_UNPARSEABLE") {
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Xin lỗi, tôi chưa có định dạng JSON ngay lúc này."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 90, "completion_tokens": 20 }
                    }));
                }

                // 3. Fallback to `marketing-leader` when `market-research` is disabled.
                // Also wrap with realistic [2025] / ["GSC"] prose noise before JSON to verify parser resilience.
                assert!(
                    sys.contains("Technical role: `marketing-leader`"),
                    "expected fallback to marketing-leader when market-research is disabled"
                );
                assert!(
                    sys.contains("Active Mode Override: Growth Ideas Hub JSON Generator"),
                    "fallback leader system prompt must enable JSON generator override"
                );
                assert!(
                    !sys.contains("### brief-intake ("),
                    "ideas generator system prompt must omit brief-intake skill"
                );
                axum::Json(json!({
                    "choices": [{
                        "message": {
                            "role": "assistant",
                            "content": "Dựa trên báo cáo [2025] và nguồn [\"GSC\"]:\n{\"ideas\":[{\"title\":\"Fallback Leader Idea\",\"category\":\"content\",\"summary\":\"Generated via leader fallback.\",\"rationale\":\"KB\",\"evidenceSources\":[\"00-cong-ty/company.md\"],\"impact\":\"medium\",\"effort\":\"low\"}]}"
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 100, "completion_tokens": 50 }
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

    let tmp = std::env::temp_dir().join(format!("ma-ideas-edge-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("test.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());

    let (co_id, uid, cookie) = create_authed_company(&state, "edge@ideas.vn", "Edge Ideas Co");
    attach_mock_model(
        &state,
        &co_id,
        &format!("{mock_origin}/v1"),
        &["marketing-leader"],
    );

    // Disable `market-research` so `/ideas/generate` must fall back to `marketing-leader`.
    let mr_def = state
        .repos
        .team
        .find_agent_def_by_role("market-research")
        .unwrap()
        .unwrap();
    state
        .repos
        .team
        .update_preset(
            &co_id,
            &mr_def.id,
            UpdatePresetPatch {
                enabled: Some(false),
                ..Default::default()
            },
        )
        .unwrap();

    // 1. Brainstorm with an attachment (empty text + attachment_id).
    let conv = state
        .repos
        .work
        .create_conversation(&co_id, &uid, "Brainstorm File", "vi")
        .unwrap();
    let att = state
        .repos
        .chat_attachments
        .create(
            &co_id,
            &conv.id,
            &uid,
            "competitor-pricing.txt",
            "text/plain",
            b"Competitor charges 990k/month without onboarding.",
            Some("Competitor charges 990k/month without onboarding."),
        )
        .unwrap();

    let (st_bs_att, bs_att_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{}/messages", conv.id),
        &cookie,
        Some(json!({
            "content": "",
            "mode": "brainstorm",
            "attachmentIds": [att.id]
        })),
    )
    .await;
    assert_eq!(st_bs_att, StatusCode::OK, "body: {bs_att_body}");
    assert!(bs_att_body["clarify"].is_null());
    assert!(bs_att_body["reply"]["contentMd"]
        .as_str()
        .unwrap()
        .contains("690k"));
    assert_eq!(bs_att_body["reply"]["meta"]["mode"], "brainstorm");

    // Verify deterministic [user, assistant] ordering even when inserted within the same ms.
    let stored_msgs = state.repos.work.list_messages(&co_id, &conv.id).unwrap();
    assert_eq!(stored_msgs.len(), 2);
    assert_eq!(stored_msgs[0].role, "user");
    assert_eq!(stored_msgs[1].role, "assistant");

    // 1b. Concurrent Brainstorm attachment lock returns 409 Conflict, then releases cleanly.
    let att_slow1 = state
        .repos
        .chat_attachments
        .create(
            &co_id,
            &conv.id,
            &uid,
            "slow-lock.txt",
            "text/plain",
            b"Hold lock test 1",
            Some("Hold lock test 1"),
        )
        .unwrap();
    let att_slow2 = state
        .repos
        .chat_attachments
        .create(
            &co_id,
            &conv.id,
            &uid,
            "competitor-pricing.txt",
            "text/plain",
            b"Competitor charges 990k/month without onboarding.",
            Some("Competitor charges 990k/month without onboarding."),
        )
        .unwrap();

    let app_clone = app.clone();
    let conv_id_clone = conv.id.clone();
    let cookie_clone = cookie.clone();
    let att_slow1_id = att_slow1.id.clone();
    let first_task = tokio::spawn(async move {
        send_json(
            &app_clone,
            Method::POST,
            &format!("/api/conversations/{conv_id_clone}/messages"),
            &cookie_clone,
            Some(json!({
                "content": "Analyze slow file",
                "mode": "brainstorm",
                "attachmentIds": [att_slow1_id]
            })),
        )
        .await
    });

    slow_started.notified().await;
    let (st_conflict, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{}/messages", conv.id),
        &cookie,
        Some(json!({
            "content": "Second concurrent attachment",
            "mode": "brainstorm",
            "attachmentIds": [att_slow2.id]
        })),
    )
    .await;
    assert_eq!(st_conflict, StatusCode::CONFLICT);

    slow_release.notify_one();
    let (st_first_done, _) = first_task.await.unwrap();
    assert_eq!(st_first_done, StatusCode::OK);

    // Once released, att_slow2 can now be processed cleanly.
    let (st_after_release, after_release_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/conversations/{}/messages", conv.id),
        &cookie,
        Some(json!({
            "content": "Retry after release",
            "mode": "brainstorm",
            "attachmentIds": [att_slow2.id]
        })),
    )
    .await;
    assert_eq!(
        st_after_release,
        StatusCode::OK,
        "body: {after_release_body}"
    );
    assert!(after_release_body["reply"]["contentMd"]
        .as_str()
        .unwrap()
        .contains("690k"));

    // 2. Fallback to `marketing-leader` on `/ideas/generate` (with noisy [2025] / ["GSC"] prose).
    let (st_fb, fb_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/ideas/generate"),
        &cookie,
        Some(json!({ "category": "content", "count": 1 })),
    )
    .await;
    assert_eq!(st_fb, StatusCode::OK, "fallback body: {fb_body}");
    assert_eq!(fb_body["agentRole"], "marketing-leader");
    assert_eq!(fb_body["count"], 1);
    assert_eq!(fb_body["ideas"][0]["title"], "Fallback Leader Idea");

    // 3. Unparseable AI output returns 409 Conflict and persists zero garbage ideas.
    let (st_bad, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/ideas/generate"),
        &cookie,
        Some(json!({ "focus": "TRIGGER_UNPARSEABLE", "count": 2 })),
    )
    .await;
    assert_eq!(st_bad, StatusCode::CONFLICT);
    let (_, list_after) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_id}/ideas"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(list_after["total"], 1);

    // 4. Daily budget exhaustion returns 429 Too Many Requests (`budget_exceeded`).
    let (st_lim, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_id}/limits"),
        &cookie,
        Some(json!({ "dailyCostUsd": 0.00001 })),
    )
    .await;
    assert_eq!(st_lim, StatusCode::OK);

    let (st_budget, budget_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/ideas/generate"),
        &cookie,
        Some(json!({ "category": "content", "count": 1 })),
    )
    .await;
    assert_eq!(
        st_budget,
        StatusCode::TOO_MANY_REQUESTS,
        "body: {budget_body}"
    );
    assert_eq!(budget_body["error"]["code"], "budget_exceeded");
}
