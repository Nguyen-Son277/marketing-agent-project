//! Black-box offline integration & acceptance tests for the WordPress toolset,
//! preset grants, read-only sub-agent filtering, secret redaction, approval gating,
//! and cross-tenant isolation.

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::{to_bytes, Body};
use axum::extract::State as AxumState;
use axum::http::{header, Method, Request, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{any, get, post};
use axum::{Json, Router};
use base64::Engine;
use serde_json::{json, Value};
use tokio::sync::watch;
use tower::ServiceExt;

use ma_core::{ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_db::repos::auth::CreateUserInput;
use ma_db::repos::llm::{CreateModelInput, CreateProviderInput};
use ma_llm::{LlmMessage, OrchestratorLimits};
use ma_runtime::{run_agent, AgentRunInput};
use ma_server::build_router;
use ma_server::state::AppState;
use ma_tools::{spawn_wordpress_worker, ToolContext, ToolRegistry};

const WP_SECRET_A: &str = "wp-app-pass-super-secret-alpha-9876";
const WP_SECRET_B: &str = "wp-app-pass-super-secret-beta-4321";

#[derive(Clone)]
struct MockWpState {
    secret: String,
    read_hits: Arc<AtomicUsize>,
    mutation_hits: Arc<AtomicUsize>,
    fail_mode: Arc<Mutex<Option<(u16, String)>>>,
}

impl MockWpState {
    fn new(secret: &str) -> Self {
        Self {
            secret: secret.to_string(),
            read_hits: Arc::new(AtomicUsize::new(0)),
            mutation_hits: Arc::new(AtomicUsize::new(0)),
            fail_mode: Arc::new(Mutex::new(None)),
        }
    }

    fn set_fail_mode(&self, mode: Option<(u16, &str)>) {
        *self.fail_mode.lock().unwrap() = mode.map(|(st, msg)| (st, msg.to_string()));
    }
}

async fn spawn_wp_mock(secret: &str) -> (String, MockWpState, tokio::task::JoinHandle<()>) {
    let st = MockWpState::new(secret);
    let st_clone = st.clone();

    let app = Router::new()
        .route(
            "/wp-json/wp/v2/posts",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                if let Some((code, body)) = s.fail_mode.lock().unwrap().clone() {
                    return (
                        StatusCode::from_u16(code).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                        body,
                    )
                        .into_response();
                }
                Json(json!([
                    {
                        "id": 101,
                        "title": { "rendered": "WP Launch Guide" },
                        "slug": "wp-launch-guide",
                        "status": "publish",
                        "link": "https://example.test/wp-launch-guide"
                    }
                ]))
                .into_response()
            }),
        )
        .route(
            "/wp-json/wp/v2/pages",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                if let Some((code, body)) = s.fail_mode.lock().unwrap().clone() {
                    return (
                        StatusCode::from_u16(code).unwrap_or(StatusCode::UNAUTHORIZED),
                        body,
                    )
                        .into_response();
                }
                Json(json!([
                    {
                        "id": 202,
                        "title": { "rendered": "Pricing Page" },
                        "slug": "pricing",
                        "status": "publish",
                        "link": "https://example.test/pricing"
                    }
                ]))
                .into_response()
            }),
        )
        .route(
            "/wp-json/wp/v2/templates",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                Json(json!([
                    {
                        "id": "twentytwentyfive//single",
                        "slug": "single",
                        "theme": "twentytwentyfive",
                        "title": { "rendered": "Single Posts" },
                        "status": "publish"
                    }
                ]))
                .into_response()
            }),
        )
        .route(
            "/wp-json/wp/v2/users/me",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                if let Some((code, body)) = s.fail_mode.lock().unwrap().clone() {
                    return (
                        StatusCode::from_u16(code).unwrap_or(StatusCode::UNAUTHORIZED),
                        body,
                    )
                        .into_response();
                }
                Json(json!({ "id": 1, "name": "WP Admin" })).into_response()
            }),
        )
        .route(
            "/wp-json/marketing-agent/v1/capabilities",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                Json(json!({
                    "version": "1.2.0",
                    "seoPlugin": "yoast",
                    "features": ["content", "seo", "admin", "restore"]
                }))
                .into_response()
            }),
        )
        .route(
            "/robots.txt",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                "User-agent: *\nAllow: /\nSitemap: /sitemap_index.xml\n".into_response()
            }),
        )
        .route(
            "/",
            get(|AxumState(s): AxumState<MockWpState>| async move {
                s.read_hits.fetch_add(1, Ordering::SeqCst);
                (
                    StatusCode::OK,
                    [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
                    "<html><head><title>Marketing Agent WP Audit Fixture Page</title>\
                     <meta name=\"description\" content=\"Comprehensive offline WordPress audit target with sufficient description length.\" />\
                     <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\" />\
                     </head><body><h1>Welcome to WP</h1></body></html>",
                )
                    .into_response()
            }),
        )
        .route(
            "/wp-json/marketing-agent/v1/{*rest}",
            any(|AxumState(s): AxumState<MockWpState>| async move {
                s.mutation_hits.fetch_add(1, Ordering::SeqCst);
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    Json(json!({ "error": format!("unexpected mutation call; secret={}", s.secret) })),
                )
            }),
        )
        .fallback(any(|method: Method, AxumState(s): AxumState<MockWpState>| async move {
            if method != Method::GET && method != Method::HEAD {
                s.mutation_hits.fetch_add(1, Ordering::SeqCst);
            }
            (StatusCode::NOT_FOUND, Json(json!({ "error": "not found" })))
        }))
        .with_state(st_clone);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind WP mock to 127.0.0.1:0");
    let addr = listener.local_addr().unwrap();
    let origin = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (origin, st, handle)
}

async fn spawn_psi_mock() -> (String, Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_bg = Arc::clone(&hits);
    let app = Router::new().route(
        "/pagespeedonline/v5/runPagespeed",
        get(move || {
            let hits_req = Arc::clone(&hits_bg);
            async move {
                hits_req.fetch_add(1, Ordering::SeqCst);
                Json(json!({
                    "lighthouseResult": {
                        "categories": {
                            "performance": { "score": 0.93 },
                            "seo": { "score": 0.98 },
                            "accessibility": { "score": 0.95 },
                            "best-practices": { "score": 0.92 }
                        },
                        "audits": {}
                    }
                }))
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind PSI mock to 127.0.0.1:0");
    let addr = listener.local_addr().unwrap();
    let origin = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (origin, hits, handle)
}

async fn spawn_llm_mock() -> (String, Arc<Mutex<Vec<Value>>>, tokio::task::JoinHandle<()>) {
    let recorded: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_bg = Arc::clone(&recorded);

    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |Json(payload): Json<Value>| {
            let rec = Arc::clone(&recorded_bg);
            async move {
                rec.lock().unwrap().push(payload.clone());
                let messages = payload["messages"].as_array().cloned().unwrap_or_default();
                let user_first = messages
                    .get(1)
                    .and_then(|m| m["content"].as_str())
                    .unwrap_or("");
                let last_msg = messages.last().cloned().unwrap_or(Value::Null);
                let last_role = last_msg["role"].as_str().unwrap_or("");
                let last_content = last_msg["content"].as_str().unwrap_or("");

                if user_first.contains("SCENARIO_READ_ONLY_DENY") {
                    if last_role == "user" {
                        return Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_ro_deny",
                                        "type": "function",
                                        "function": {
                                            "name": "wordpress_content",
                                            "arguments": "{\"siteId\":\"ignored\",\"action\":\"create\",\"title\":\"Blocked\"}"
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 50, "completion_tokens": 15 }
                        }));
                    }
                    return Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": format!("Tool outcome: {last_content}")
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 60, "completion_tokens": 15 }
                    }));
                }

                if let Some(site_id) = user_first.strip_prefix("SCENARIO_READ_POSTS:") {
                    let site_id = site_id.trim();
                    if last_role == "user" {
                        let args = json!({ "siteId": site_id, "resource": "posts" }).to_string();
                        return Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_wp_read_posts",
                                        "type": "function",
                                        "function": {
                                            "name": "wordpress_read",
                                            "arguments": args
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 60, "completion_tokens": 20 }
                        }));
                    }
                    return Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": format!("Read posts complete: {last_content}")
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 80, "completion_tokens": 20 }
                    }));
                }

                if let Some(site_id) = user_first.strip_prefix("SCENARIO_MUTATE_CONTENT:") {
                    let site_id = site_id.trim();
                    if last_role == "user" {
                        let args = json!({
                            "siteId": site_id,
                            "action": "create",
                            "resource": "posts",
                            "title": "Runtime Queued Draft",
                            "status": "draft",
                            "idempotencyKey": "runtime-wp-content-1"
                        })
                        .to_string();
                        return Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_wp_content_runtime",
                                        "type": "function",
                                        "function": {
                                            "name": "wordpress_content",
                                            "arguments": args
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 70, "completion_tokens": 25 }
                        }));
                    }
                    return Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": format!("Queued pending approval: {last_content}")
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 90, "completion_tokens": 20 }
                    }));
                }

                if let Some(site_id) = user_first.strip_prefix("SCENARIO_CONCURRENT_CONTENT:") {
                    let site_id = site_id.trim();
                    if last_role == "user" {
                        let args = json!({
                            "siteId": site_id,
                            "action": "create",
                            "resource": "posts",
                            "title": "Concurrent Draft",
                            "status": "draft",
                            "idempotencyKey": "concurrent-wp-content-1"
                        })
                        .to_string();
                        let calls: Vec<Value> = (0..6)
                            .map(|idx| {
                                json!({
                                    "id": format!("call_wp_conc_{idx}"),
                                    "type": "function",
                                    "function": {
                                        "name": "wordpress_content",
                                        "arguments": args
                                    }
                                })
                            })
                            .collect();
                        return Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": calls
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 70, "completion_tokens": 40 }
                        }));
                    }
                    return Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Concurrent queuing done"
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 90, "completion_tokens": 20 }
                    }));
                }

                Json(json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": "ok" },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 20, "completion_tokens": 5 }
                }))
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind LLM mock to 127.0.0.1:0");
    let addr = listener.local_addr().unwrap();
    let origin = format!("http://{addr}");
    let handle = tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (origin, recorded, handle)
}

fn build_test_state(
    llm_origin: Option<String>,
    wp_origin: Option<String>,
    psi_origin: Option<String>,
) -> AppState {
    let tmp_dir = std::env::temp_dir().join(format!("ma-wp-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        host: Some("127.0.0.1".to_string()),
        port: Some(0),
        database_path: Some(":memory:".to_string()),
        companies_root: Some(tmp_dir.join("companies")),
        web_dist: Some(None),
        app_secret: Some("wp-integration-test-secret-0123456789".to_string()),
        admin_email: Some("admin@wp-test.local".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        ..Default::default()
    })
    .expect("load test config");

    if let Some(llm) = llm_origin {
        cfg.llm_allowed_private_origins = vec![llm];
    }

    let mut state = AppState::build(cfg).expect("build AppState");
    if let Some(wp) = wp_origin {
        state.tools = state.tools.with_wordpress_allowed_origins(vec![wp]);
    }
    if let Some(psi) = psi_origin {
        state.tools = state.tools.with_pagespeed_base_url(psi);
    }
    state
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    let req = if let Some(b) = body {
        builder
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap()
    } else {
        builder.body(Body::empty()).unwrap()
    };
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, val)
}

fn create_approved_user_and_cookie(state: &AppState, email: &str, name: &str) -> (String, String) {
    let user = state
        .repos
        .auth
        .create_user(CreateUserInput {
            email: email.to_string(),
            password: "StrongTestPassword123!".to_string(),
            name: name.to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .expect("create user");
    let sess = state
        .repos
        .auth
        .create_session(&user.id, 14)
        .expect("create session");
    (user.id, format!("ma_session={}", sess.token))
}

fn configure_mock_llm_for_company(
    state: &AppState,
    company_id: &str,
    llm_origin: &str,
    roles: &[&str],
) {
    let provider = state
        .repos
        .llm
        .create_provider(CreateProviderInput {
            company_id: Some(company_id.to_string()),
            name: "Mock OpenAI".to_string(),
            kind: "openai_compatible".to_string(),
            base_url: format!("{llm_origin}/v1"),
            key_usage_mode: Some("failover".to_string()),
            extra: None,
            enabled: Some(true),
        })
        .expect("create provider");
    let model = state
        .repos
        .llm
        .create_model(CreateModelInput {
            provider_id: provider.id,
            model_id: "mock-wp-model".to_string(),
            label: "Mock WP Model".to_string(),
            context_window: 32_000,
            max_output: 4_000,
            supports_tools: true,
            supports_vision: false,
            cost_in_per_mtok: 1.0,
            cost_out_per_mtok: 2.0,
            enabled: true,
        })
        .expect("create model");

    for role in roles {
        let def = state
            .repos
            .team
            .find_agent_def_by_role(role)
            .expect("find agent def")
            .expect("agent def exists");
        state
            .repos
            .team
            .update_preset(
                company_id,
                &def.id,
                ma_db::repos::team::UpdatePresetPatch {
                    model_fk: Some(Some(model.id.clone())),
                    enabled: Some(true),
                    ..Default::default()
                },
            )
            .expect("attach model to preset");
    }
}

#[tokio::test]
async fn presets_grants_sync_and_read_only_mode_filtering() {
    let (llm_origin, llm_requests, llm_task) = spawn_llm_mock().await;
    let state = build_test_state(Some(llm_origin.clone()), None, None);

    let (owner_id, _) =
        create_approved_user_and_cookie(&state, "grants-owner@example.com", "Grants Owner");
    let company = state
        .repos
        .auth
        .create_company("Grants Co", &owner_id)
        .expect("create company");
    ma_seed::provision_company_defaults(&state.repos, &company.id).expect("provision defaults");

    let expected_leader: HashSet<&str> = [
        "kb_search",
        "kb_read",
        "content_tracker_read",
        "content_tracker_propose_edit",
        "gsc_query",
        "gsc_opportunities",
        "wordpress_sites",
        "wordpress_read",
        "wordpress_audit",
        "email_inbox_list",
        "email_inbox_read",
        "artifact_publish",
        "agent_ask",
        "blocker_report",
    ]
    .into_iter()
    .collect();
    let expected_seo: HashSet<&str> = [
        "kb_search",
        "kb_read",
        "kb_write",
        "content_tracker_read",
        "content_tracker_propose_edit",
        "gsc_query",
        "gsc_inspect_url",
        "gsc_opportunities",
        "web_search",
        "http_fetch",
        "wordpress_sites",
        "wordpress_read",
        "wordpress_audit",
        "artifact_publish",
        "agent_ask",
        "agent_escalate",
    ]
    .into_iter()
    .collect();
    let expected_web: HashSet<&str> = [
        "kb_search",
        "kb_read",
        "kb_write",
        "content_tracker_read",
        "gsc_query",
        "gsc_opportunities",
        "files_read",
        "files_write",
        "artifact_publish",
        "http_fetch",
        "web_search",
        "web_scrape",
        "wordpress_sites",
        "wordpress_read",
        "wordpress_content",
        "wordpress_seo",
        "wordpress_admin",
        "wordpress_audit",
        "wordpress_optimize",
        "wordpress_restore",
        "agent_ask",
        "agent_escalate",
    ]
    .into_iter()
    .collect();

    for (role, expected) in [
        ("marketing-leader", &expected_leader),
        ("seo-technical", &expected_seo),
        ("web-technical", &expected_web),
    ] {
        let resolved = state
            .repos
            .team
            .resolve_agent(&company.id, role)
            .expect("resolve agent");
        let actual: HashSet<&str> = resolved.tool_names.iter().map(String::as_str).collect();
        assert_eq!(
            actual, *expected,
            "role {role} must have exact expected tool grants"
        );
    }

    // Simulate an existing company created before the WordPress tool grants were introduced
    // by removing wordpress_* grants via set_preset_tools and verifying sync_all_companies_defaults restores them.
    configure_mock_llm_for_company(&state, &company.id, &llm_origin, &["web-technical"]);
    let web_def = state
        .repos
        .team
        .find_agent_def_by_role("web-technical")
        .unwrap()
        .unwrap();
    let web_preset = state
        .repos
        .team
        .find_preset(&company.id, &web_def.id)
        .unwrap()
        .unwrap();
    let custom_model_fk = web_preset.model_fk.clone();
    assert!(custom_model_fk.is_some());

    let non_wp_tools: Vec<String> = expected_web
        .iter()
        .filter(|t| !t.starts_with("wordpress_"))
        .map(|s| (*s).to_string())
        .collect();
    state
        .repos
        .team
        .set_preset_tools(&web_preset.id, &company.id, &non_wp_tools)
        .unwrap();
    assert!(
        !state
            .repos
            .team
            .resolve_agent(&company.id, "web-technical")
            .unwrap()
            .tool_names
            .iter()
            .any(|t| t.starts_with("wordpress_")),
        "wordpress_* tools should be absent before sync"
    );

    let synced = ma_seed::sync_all_companies_defaults(&state.repos).expect("sync all companies");
    assert_eq!(synced.len(), 1);
    assert_eq!(synced[0].tools_added, 8);

    let restored_web = state
        .repos
        .team
        .resolve_agent(&company.id, "web-technical")
        .unwrap();
    let restored_set: HashSet<&str> = restored_web.tool_names.iter().map(String::as_str).collect();
    assert_eq!(restored_set, expected_web);
    assert_eq!(
        restored_web.preset.model_fk, custom_model_fk,
        "sync_all_companies_defaults must preserve custom model assignment"
    );

    // Verify tools_for_agent + ToolRegistry::is_read_only_tool keeps the 3 read-only WP tools
    // and strips all 5 mutating WP tools.
    let all_web_tools = state.tools.tools_for_agent(&restored_web);
    let ro_names: HashSet<String> = all_web_tools
        .into_iter()
        .filter(ToolRegistry::is_read_only_tool)
        .map(|t| t.name)
        .collect();
    for ro in ["wordpress_sites", "wordpress_read", "wordpress_audit"] {
        assert!(ro_names.contains(ro), "read-only mode must allow {ro}");
    }
    for rw in [
        "wordpress_content",
        "wordpress_seo",
        "wordpress_admin",
        "wordpress_optimize",
        "wordpress_restore",
    ] {
        assert!(!ro_names.contains(rw), "read-only mode must strip {rw}");
    }

    // Verify runtime enforcement in `ma_runtime::run_agent` for both `read_only_tools = true`
    // and `call_depth = 1` (nested sub-agent mode).
    for (label, call_depth, read_only_tools) in [
        ("read_only_tools_flag", 0u8, true),
        ("nested_call_depth", 1u8, false),
    ] {
        llm_requests.lock().unwrap().clear();
        let res = run_agent(
            &state.repos,
            &state.tools,
            &state.llm_client,
            AgentRunInput {
                company_id: company.id.clone(),
                actor_user_id: Some(owner_id.clone()),
                conversation_id: None,
                task_id: None,
                agent: restored_web.clone(),
                initial_messages: vec![LlmMessage::text("user", "SCENARIO_READ_ONLY_DENY")],
                allow_tools: true,
                max_steps: Some(4),
                limits: Some(OrchestratorLimits::default()),
                call_depth,
                read_only_tools,
            },
            None,
        )
        .await
        .expect("run_agent in read-only mode");

        let reqs = llm_requests.lock().unwrap();
        let sent_tools: HashSet<&str> = reqs[0]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|t| t["function"]["name"].as_str())
            .collect();
        for ro in ["wordpress_sites", "wordpress_read", "wordpress_audit"] {
            assert!(
                sent_tools.contains(ro),
                "[{label}] LLM tools must contain {ro}: {sent_tools:?}"
            );
        }
        for rw in [
            "wordpress_content",
            "wordpress_seo",
            "wordpress_admin",
            "wordpress_optimize",
            "wordpress_restore",
        ] {
            assert!(
                !sent_tools.contains(rw),
                "[{label}] LLM tools must NOT contain {rw}: {sent_tools:?}"
            );
        }
        assert_eq!(res.tool_calls.len(), 1);
        assert!(
            !res.tool_calls[0].ok,
            "[{label}] calling stripped wordpress_content must fail"
        );
        assert!(
            res.tool_calls[0]
                .output_preview
                .contains("not permitted in this execution mode"),
            "[{label}] unexpected error: {}",
            res.tool_calls[0].output_preview
        );
    }

    llm_task.abort();
}

#[tokio::test]
async fn wordpress_read_audit_and_zero_secret_leakage_on_errors() {
    let (wp_origin, wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let (psi_origin, psi_hits, psi_task) = spawn_psi_mock().await;
    let (llm_origin, _llm_reqs, llm_task) = spawn_llm_mock().await;

    let state = build_test_state(
        Some(llm_origin.clone()),
        Some(wp_origin.clone()),
        Some(psi_origin.clone()),
    );
    let app = build_router(state.clone());

    let (owner_id, owner_cookie) =
        create_approved_user_and_cookie(&state, "read-owner@example.com", "Read Owner");
    let company = state
        .repos
        .auth
        .create_company("Read Audit Co", &owner_id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();
    configure_mock_llm_for_company(&state, &company.id, &llm_origin, &["seo-technical"]);

    let site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Mock WP Site",
            &wp_origin,
            "production",
            "wpadmin",
            WP_SECRET_A,
            None,
            Some("yoast"),
        )
        .unwrap();

    // Seed a local job & event so `wordpress_read` for `jobs` and `events` returns real records.
    let seeded_job = state
        .repos
        .wordpress
        .create_job(
            &company.id,
            &site.id,
            &owner_id,
            "update",
            &json!({ "resource": "posts", "resourceId": 101 }),
            "idem-seeded-read-1",
        )
        .unwrap();
    state
        .repos
        .wordpress
        .add_event(
            &company.id,
            &site.id,
            Some(&seeded_job.id),
            "update",
            &json!({ "ok": true, "postId": 101 }),
        )
        .unwrap();

    let seo_agent = state
        .repos
        .team
        .resolve_agent(&company.id, "seo-technical")
        .unwrap();
    let ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id.clone()),
        agent: seo_agent.clone(),
        task_id: None,
        conversation_id: None,
    };

    // 1. wordpress_sites
    let sites_out = state
        .tools
        .execute("wordpress_sites", &json!({}), &ctx)
        .await;
    assert!(!sites_out.is_error, "{}", sites_out.content);
    assert!(!sites_out.content.contains("active external integration"));
    let sites_arr = sites_out.data.as_ref().unwrap().as_array().unwrap();
    assert_eq!(sites_arr.len(), 1);
    assert_eq!(sites_arr[0]["id"], json!(site.id));
    assert!(!sites_out.content.contains(WP_SECRET_A));

    // 2. wordpress_read for posts, pages, templates, capabilities, jobs, events
    for (resource, check) in [
        (
            "posts",
            Box::new(|d: &Value| assert_eq!(d["items"][0]["id"], json!(101)))
                as Box<dyn Fn(&Value)>,
        ),
        (
            "pages",
            Box::new(|d: &Value| assert_eq!(d["items"][0]["id"], json!(202))),
        ),
        (
            "templates",
            Box::new(|d: &Value| {
                assert_eq!(d["items"][0]["id"], json!("twentytwentyfive//single"))
            }),
        ),
        (
            "capabilities",
            Box::new(|d: &Value| {
                assert_eq!(d["restOk"], json!(true));
                assert_eq!(d["bridgeInstalled"], json!(true));
                assert_eq!(d["bridge"]["seoPlugin"], json!("yoast"));
            }),
        ),
        (
            "jobs",
            Box::new(|d: &Value| assert_eq!(d["jobs"][0]["id"], json!(seeded_job.id))),
        ),
        (
            "events",
            Box::new(|d: &Value| assert_eq!(d["events"][0]["action"], json!("update"))),
        ),
    ] {
        let out = state
            .tools
            .execute(
                "wordpress_read",
                &json!({ "siteId": site.id, "resource": resource }),
                &ctx,
            )
            .await;
        assert!(
            !out.is_error,
            "wordpress_read({resource}) failed: {}",
            out.content
        );
        assert!(
            !out.content.contains("active external integration"),
            "fallback string returned for {resource}: {}",
            out.content
        );
        assert!(!out.content.contains(WP_SECRET_A));
        let data = out.data.as_ref().expect("tool data");
        check(data);
    }

    // 3. wordpress_audit against mock WP HTML/robots + mock PSI
    let audit_out = state
        .tools
        .execute("wordpress_audit", &json!({ "siteId": site.id }), &ctx)
        .await;
    assert!(!audit_out.is_error, "audit failed: {}", audit_out.content);
    assert!(!audit_out.content.contains("active external integration"));
    let audit_data = audit_out.data.as_ref().unwrap();
    assert_eq!(
        audit_data["summary"]["avgLighthouseMobilePerformance"],
        json!(93)
    );
    assert_eq!(audit_data["robotsTxt"]["found"], json!(true));
    assert_eq!(psi_hits.load(Ordering::SeqCst), 2);
    assert!(!audit_out.content.contains(WP_SECRET_A));

    // Also exercise wordpress_read via ma_runtime::run_agent
    let rt_res = run_agent(
        &state.repos,
        &state.tools,
        &state.llm_client,
        AgentRunInput {
            company_id: company.id.clone(),
            actor_user_id: Some(owner_id.clone()),
            conversation_id: None,
            task_id: None,
            agent: seo_agent,
            initial_messages: vec![LlmMessage::text(
                "user",
                format!("SCENARIO_READ_POSTS:{}", site.id),
            )],
            allow_tools: true,
            max_steps: Some(4),
            limits: Some(OrchestratorLimits::default()),
            call_depth: 0,
            read_only_tools: false,
        },
        None,
    )
    .await
    .expect("run_agent wordpress_read");
    assert_eq!(rt_res.tool_calls.len(), 1);
    assert!(rt_res.tool_calls[0].ok);
    assert!(rt_res.output.contains("WP Launch Guide"));
    assert!(!rt_res.output.contains(WP_SECRET_A));

    // 4. Secret leakage check on HTTP 401 and HTTP 500 error paths
    for (status_code, resource) in [
        (401u16, "pages"),
        (500u16, "posts"),
        (401u16, "capabilities"),
    ] {
        wp_mock.set_fail_mode(Some((
            status_code,
            &format!(
                "{{\"code\":\"wp_err\",\"message\":\"Auth failed for token {WP_SECRET_A} on backend\"}}"
            ),
        )));
        let err_out = state
            .tools
            .execute(
                "wordpress_read",
                &json!({ "siteId": site.id, "resource": resource }),
                &ctx,
            )
            .await;
        assert!(
            err_out.is_error,
            "HTTP {status_code} on {resource} must produce ToolOutput.is_error=true"
        );
        assert!(
            !err_out.content.contains(WP_SECRET_A),
            "WP secret leaked in ToolOutput.content on HTTP {status_code}: {}",
            err_out.content
        );
        assert!(
            !format!("{:?}", err_out.data).contains(WP_SECRET_A),
            "WP secret leaked in ToolOutput.data on HTTP {status_code}"
        );
    }
    wp_mock.set_fail_mode(None);

    // Check HTTP API responses and DB logs/events never expose WP_SECRET_A
    for uri in [
        format!("/api/companies/{}/wordpress/sites", company.id),
        format!("/api/companies/{}/wordpress/jobs", company.id),
        format!(
            "/api/companies/{}/wordpress/sites/{}/events",
            company.id, site.id
        ),
        format!("/api/companies/{}/audit", company.id),
    ] {
        let (st, body) = send(&app, Method::GET, &uri, Some(&owner_cookie), None).await;
        assert_eq!(st, StatusCode::OK, "GET {uri}");
        assert!(
            !body.to_string().contains(WP_SECRET_A),
            "WP secret leaked in HTTP response for {uri}"
        );
    }
    let runs_json = serde_json::to_string(
        &state
            .repos
            .accounting
            .list_runs(&company.id, None, 100)
            .unwrap(),
    )
    .unwrap();
    assert!(!runs_json.contains(WP_SECRET_A));
    assert_eq!(wp_mock.mutation_hits.load(Ordering::SeqCst), 0);

    wp_task.abort();
    psi_task.abort();
    llm_task.abort();
}

#[tokio::test]
async fn mutating_tools_queue_awaiting_approval_via_runtime_and_approve_via_http() {
    let (wp_origin, wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let (llm_origin, _llm_reqs, llm_task) = spawn_llm_mock().await;

    let state = build_test_state(Some(llm_origin.clone()), Some(wp_origin.clone()), None);
    let app = build_router(state.clone());

    let (owner_id, owner_cookie) =
        create_approved_user_and_cookie(&state, "mut-owner@example.com", "Mut Owner");
    let (viewer_id, viewer_cookie) =
        create_approved_user_and_cookie(&state, "mut-viewer@example.com", "Mut Viewer");
    let company = state
        .repos
        .auth
        .create_company("Mutate Approval Co", &owner_id)
        .unwrap();
    state
        .repos
        .auth
        .add_membership(&company.id, &viewer_id, "viewer")
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();
    configure_mock_llm_for_company(&state, &company.id, &llm_origin, &["web-technical"]);

    let site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Prod Site",
            &wp_origin,
            "production",
            "wpadmin",
            WP_SECRET_A,
            None,
            Some("yoast"),
        )
        .unwrap();

    // Seed a prior succeeded job with snapshot & result so `wordpress_restore` can queue a rollback.
    let prior_job = state
        .repos
        .wordpress
        .create_job(
            &company.id,
            &site.id,
            &owner_id,
            "update",
            &json!({ "resource": "pages", "resourceId": 88, "data": { "title": "Updated" } }),
            "idem-prior-ok-1",
        )
        .unwrap();
    state
        .repos
        .wordpress
        .finish_job(
            &prior_job.id,
            "succeeded",
            Some(&json!({ "title": { "raw": "Original Title" } })),
            Some(&json!({ "ok": true })),
            None,
            None,
        )
        .unwrap();

    let web_agent = state
        .repos
        .team
        .resolve_agent(&company.id, "web-technical")
        .unwrap();
    let web_ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id.clone()),
        agent: web_agent.clone(),
        task_id: None,
        conversation_id: None,
    };

    // 1. Execute `wordpress_content` through `ma_runtime::run_agent` as `web-technical`.
    let rt_res = run_agent(
        &state.repos,
        &state.tools,
        &state.llm_client,
        AgentRunInput {
            company_id: company.id.clone(),
            actor_user_id: Some(owner_id.clone()),
            conversation_id: None,
            task_id: None,
            agent: web_agent,
            initial_messages: vec![LlmMessage::text(
                "user",
                format!("SCENARIO_MUTATE_CONTENT:{}", site.id),
            )],
            allow_tools: true,
            max_steps: Some(4),
            limits: Some(OrchestratorLimits::default()),
            call_depth: 0,
            read_only_tools: false,
        },
        None,
    )
    .await
    .expect("run_agent wordpress_content");
    assert_eq!(rt_res.tool_calls.len(), 1);
    assert!(rt_res.tool_calls[0].ok);
    let content_data = rt_res.tool_calls[0].data.as_ref().unwrap().clone();
    assert_eq!(content_data["status"], json!("awaiting_approval"));

    // 2. Execute the remaining 4 mutating tools via `state.tools.execute`.
    let seo_out = state
        .tools
        .execute(
            "wordpress_seo",
            &json!({
                "siteId": site.id,
                "resource": "posts",
                "resourceId": 101,
                "title": "New SEO Title",
                "description": "Updated SEO meta description."
            }),
            &web_ctx,
        )
        .await;
    assert!(!seo_out.is_error, "{}", seo_out.content);

    let admin_out = state
        .tools
        .execute(
            "wordpress_admin",
            &json!({
                "siteId": site.id,
                "operation": "plugin_activate",
                "target": "wordpress-seo/wp-seo.php"
            }),
            &web_ctx,
        )
        .await;
    assert!(!admin_out.is_error, "{}", admin_out.content);

    let optimize_out = state
        .tools
        .execute(
            "wordpress_optimize",
            &json!({
                "siteId": site.id,
                "resourceId": 44,
                "max_width": 1200,
                "quality": 85
            }),
            &web_ctx,
        )
        .await;
    assert!(!optimize_out.is_error, "{}", optimize_out.content);

    let restore_out = state
        .tools
        .execute(
            "wordpress_restore",
            &json!({
                "siteId": site.id,
                "sourceJobId": prior_job.id
            }),
            &web_ctx,
        )
        .await;
    assert!(!restore_out.is_error, "{}", restore_out.content);

    // Zero HTTP requests reached the WP mock server at all!
    assert_eq!(wp_mock.read_hits.load(Ordering::SeqCst), 0);
    assert_eq!(wp_mock.mutation_hits.load(Ordering::SeqCst), 0);

    // All 5 newly queued jobs exist in SQLite scoped to company_id with status=awaiting_approval and non-empty approval_hash.
    let mut pending_jobs = Vec::new();
    for data in [
        content_data.clone(),
        seo_out.data.unwrap(),
        admin_out.data.unwrap(),
        optimize_out.data.unwrap(),
        restore_out.data.unwrap(),
    ] {
        let jid = data["jobId"].as_str().unwrap().to_string();
        let hash = data["approvalHash"].as_str().unwrap().to_string();
        assert!(!hash.is_empty());
        let db_job = state
            .repos
            .wordpress
            .find_job(&company.id, &jid)
            .unwrap()
            .expect("job persisted in SQLite");
        assert_eq!(db_job.company_id, company.id);
        assert_eq!(db_job.status, "awaiting_approval");
        assert_eq!(db_job.approval_hash.as_deref(), Some(hash.as_str()));
        pending_jobs.push((jid, hash));
    }

    // Worker must NOT claim any unapproved job.
    assert!(
        state.repos.wordpress.claim_next_job().unwrap().is_none(),
        "claim_next_job must return None while jobs are awaiting_approval"
    );

    // Dashboard Action Inbox & Notifications reflect `wordpress_approval`.
    let (st, dash) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/dashboard", company.id),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let action_items = dash["actionItems"].as_array().unwrap();
    assert!(
        action_items
            .iter()
            .any(|item| item["kind"] == json!("wordpress_approval")),
        "dashboard actionItems must contain wordpress_approval: {action_items:?}"
    );

    let (st, notifs) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/notifications", company.id),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let notif_items = notifs["items"].as_array().unwrap();
    let wp_notif_count = notif_items
        .iter()
        .filter(|n| n["type"] == json!("wordpress_approval"))
        .count();
    assert_eq!(
        wp_notif_count, 5,
        "all 5 awaiting_approval jobs should emit wordpress_approval notifications"
    );

    // Viewer cannot approve (403); mismatched hash returns 409.
    let (first_job_id, first_hash) = &pending_jobs[0];
    let (st, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}/approve",
            company.id, first_job_id
        ),
        Some(&viewer_cookie),
        Some(json!({ "hash": first_hash })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}/approve",
            company.id, first_job_id
        ),
        Some(&owner_cookie),
        Some(json!({ "hash": "invalid-hash-000" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Owner approves the first job with its approval_hash -> transitions to `queued`.
    let (st, approve_resp) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}/approve",
            company.id, first_job_id
        ),
        Some(&owner_cookie),
        Some(json!({ "hash": first_hash })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(approve_resp["job"]["status"], json!("queued"));
    assert_eq!(approve_resp["job"]["approvedBy"], json!(owner_id));

    // Dashboard actionItems no longer includes the approved job.
    let (st, dash_after) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/dashboard", company.id),
        Some(&owner_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let expected_removed_id = format!("wp:{first_job_id}");
    assert!(
        !dash_after["actionItems"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["id"] == json!(expected_removed_id)),
        "approved job should leave awaiting_approval actionItems"
    );

    // Worker can now claim the approved job (and only that approved job).
    let claimed = state
        .repos
        .wordpress
        .claim_next_job()
        .unwrap()
        .expect("approved job should be claimed");
    assert_eq!(claimed.id, *first_job_id);
    assert_eq!(claimed.status, "running");

    assert_eq!(wp_mock.mutation_hits.load(Ordering::SeqCst), 0);
    wp_task.abort();
    llm_task.abort();
}

#[tokio::test]
async fn cross_tenant_isolation_returns_404_and_not_found() {
    let (wp_origin, wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let state = build_test_state(None, Some(wp_origin.clone()), None);
    let app = build_router(state.clone());

    let (alice_id, _alice_cookie) =
        create_approved_user_and_cookie(&state, "iso-alice@example.com", "Alice");
    let (bob_id, bob_cookie) =
        create_approved_user_and_cookie(&state, "iso-bob@example.com", "Bob");

    let company_a = state
        .repos
        .auth
        .create_company("Tenant A", &alice_id)
        .unwrap();
    let company_b = state
        .repos
        .auth
        .create_company("Tenant B", &bob_id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company_a.id).unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company_b.id).unwrap();

    let site_a = state
        .repos
        .wordpress
        .create_site(
            &company_a.id,
            "Tenant A Site",
            &wp_origin,
            "production",
            "alice_wp",
            WP_SECRET_A,
            None,
            None,
        )
        .unwrap();
    let site_b = state
        .repos
        .wordpress
        .create_site(
            &company_b.id,
            "Tenant B Site",
            &wp_origin,
            "production",
            "bob_wp",
            WP_SECRET_B,
            None,
            None,
        )
        .unwrap();

    let (job_a, _) = state
        .repos
        .wordpress
        .create_pending_approval_job(
            &company_a.id,
            &site_a.id,
            &alice_id,
            "create",
            &json!({ "resource": "posts", "data": { "title": "Secret A" } }),
            "iso-idem-a",
            "hash-a",
        )
        .unwrap();
    let succeeded_job_a = state
        .repos
        .wordpress
        .create_job(
            &company_a.id,
            &site_a.id,
            &alice_id,
            "update",
            &json!({ "resource": "posts", "resourceId": 12 }),
            "iso-succ-a",
        )
        .unwrap();
    state
        .repos
        .wordpress
        .finish_job(
            &succeeded_job_a.id,
            "succeeded",
            Some(&json!({ "title": { "raw": "Before A" } })),
            Some(&json!({ "ok": true })),
            None,
            None,
        )
        .unwrap();

    // 1. Cross-tenant HTTP routes must all return 404 (never 403/200).
    for (method, uri, body) in [
        (
            Method::GET,
            format!("/api/companies/{}/wordpress/sites", company_a.id),
            None,
        ),
        (
            Method::PATCH,
            format!(
                "/api/companies/{}/wordpress/sites/{}",
                company_a.id, site_a.id
            ),
            Some(json!({ "name": "Hijacked" })),
        ),
        (
            Method::DELETE,
            format!(
                "/api/companies/{}/wordpress/sites/{}",
                company_a.id, site_a.id
            ),
            None,
        ),
        (
            Method::POST,
            format!(
                "/api/companies/{}/wordpress/sites/{}/test",
                company_a.id, site_a.id
            ),
            Some(json!({})),
        ),
        (
            Method::GET,
            format!(
                "/api/companies/{}/wordpress/sites/{}/events",
                company_a.id, site_a.id
            ),
            None,
        ),
        (
            Method::GET,
            format!(
                "/api/companies/{}/wordpress/sites/{}/resources?resource=posts",
                company_a.id, site_a.id
            ),
            None,
        ),
        (
            Method::GET,
            format!("/api/companies/{}/wordpress/jobs", company_a.id),
            None,
        ),
        (
            Method::GET,
            format!(
                "/api/companies/{}/wordpress/jobs/{}",
                company_a.id, job_a.id
            ),
            None,
        ),
        (
            Method::POST,
            format!(
                "/api/companies/{}/wordpress/jobs/{}/approve",
                company_a.id, job_a.id
            ),
            Some(json!({ "hash": "hash-a" })),
        ),
        (
            Method::POST,
            format!(
                "/api/companies/{}/wordpress/jobs/{}/cancel",
                company_a.id, job_a.id
            ),
            Some(json!({})),
        ),
    ] {
        let (st, _) = send(&app, method.clone(), &uri, Some(&bob_cookie), body).await;
        assert_eq!(
            st,
            StatusCode::NOT_FOUND,
            "cross-tenant {method} {uri} must return 404"
        );
    }

    // Also test Bob calling Bob's company path with Tenant A's siteId / jobId.
    let (st, _) = send(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}",
            company_b.id, job_a.id
        ),
        Some(&bob_cookie),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}/approve",
            company_b.id, job_a.id
        ),
        Some(&bob_cookie),
        Some(json!({ "hash": "hash-a" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    let (st, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/sites/{}/test",
            company_b.id, site_a.id
        ),
        Some(&bob_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK); // test_site returns { ok: false, message: "...not found..." }
    let (st, test_body) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/sites/{}/test",
            company_b.id, site_a.id
        ),
        Some(&bob_cookie),
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(test_body["ok"], json!(false));
    assert!(test_body["message"]
        .as_str()
        .unwrap()
        .to_lowercase()
        .contains("not found"));

    // 2. Cross-tenant wordpress_* tool invocations using Bob's ToolContext against Tenant A's site_a.
    let bob_web_agent = state
        .repos
        .team
        .resolve_agent(&company_b.id, "web-technical")
        .unwrap();
    let bob_ctx = ToolContext {
        company_id: company_b.id.clone(),
        actor_user_id: Some(bob_id.clone()),
        agent: bob_web_agent,
        task_id: None,
        conversation_id: None,
    };

    // wordpress_sites for Bob must only list site_b, never site_a.
    let bob_sites = state
        .tools
        .execute("wordpress_sites", &json!({}), &bob_ctx)
        .await;
    assert!(!bob_sites.is_error);
    let bob_sites_arr = bob_sites.data.unwrap();
    let bob_site_ids: Vec<&str> = bob_sites_arr
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|s| s["id"].as_str())
        .collect();
    assert_eq!(bob_site_ids, vec![site_b.id.as_str()]);

    for (tool, args) in [
        (
            "wordpress_read",
            json!({ "siteId": site_a.id, "resource": "posts" }),
        ),
        ("wordpress_audit", json!({ "siteId": site_a.id })),
        (
            "wordpress_content",
            json!({ "siteId": site_a.id, "action": "create", "title": "Cross" }),
        ),
        (
            "wordpress_seo",
            json!({ "siteId": site_a.id, "resourceId": 1, "title": "Cross" }),
        ),
        (
            "wordpress_admin",
            json!({ "siteId": site_a.id, "operation": "purge_cache" }),
        ),
        (
            "wordpress_optimize",
            json!({ "siteId": site_a.id, "resourceId": 1, "quality": 80 }),
        ),
        (
            "wordpress_restore",
            json!({ "siteId": site_a.id, "sourceJobId": succeeded_job_a.id }),
        ),
        // Cross-tenant sourceJobId even when using Bob's own site_b!
        (
            "wordpress_restore",
            json!({ "siteId": site_b.id, "sourceJobId": succeeded_job_a.id }),
        ),
    ] {
        let out = state.tools.execute(tool, &args, &bob_ctx).await;
        assert!(out.is_error, "{tool} must reject cross-tenant access");
        assert!(
            out.content.to_lowercase().contains("not found"),
            "{tool} must return not_found error, got: {}",
            out.content
        );
    }

    assert_eq!(wp_mock.read_hits.load(Ordering::SeqCst), 0);
    assert_eq!(wp_mock.mutation_hits.load(Ordering::SeqCst), 0);
    wp_task.abort();
}

#[tokio::test]
async fn concurrent_wordpress_content_and_worker_approval_gate() {
    let (wp_origin, wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let (llm_origin, _llm_reqs, llm_task) = spawn_llm_mock().await;

    let state = build_test_state(Some(llm_origin.clone()), Some(wp_origin.clone()), None);
    let app = build_router(state.clone());

    let (owner_id, owner_cookie) =
        create_approved_user_and_cookie(&state, "conc-owner@example.com", "Conc Owner");
    let company = state
        .repos
        .auth
        .create_company("Concurrent WP Co", &owner_id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();
    configure_mock_llm_for_company(&state, &company.id, &llm_origin, &["web-technical"]);

    let site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Prod Site",
            &wp_origin,
            "production",
            "wpadmin",
            WP_SECRET_A,
            None,
            Some("yoast"),
        )
        .unwrap();

    let web_agent = state
        .repos
        .team
        .resolve_agent(&company.id, "web-technical")
        .unwrap();

    // 1. Concurrent wordpress_content calls with identical idempotencyKey via run_agent
    //    must produce exactly 1 job, 1 wordpress_approval notification, and 1 audit log.
    let res = run_agent(
        &state.repos,
        &state.tools,
        &state.llm_client,
        AgentRunInput {
            company_id: company.id.clone(),
            actor_user_id: Some(owner_id.clone()),
            conversation_id: None,
            task_id: None,
            agent: web_agent,
            initial_messages: vec![LlmMessage::text(
                "user",
                format!("SCENARIO_CONCURRENT_CONTENT:{}", site.id),
            )],
            allow_tools: true,
            max_steps: Some(4),
            limits: Some(OrchestratorLimits::default()),
            call_depth: 0,
            read_only_tools: false,
        },
        None,
    )
    .await
    .expect("concurrent run_agent");

    assert_eq!(res.tool_calls.len(), 6);
    assert!(res.tool_calls.iter().all(|c| c.ok));
    let job_ids: HashSet<String> = res
        .tool_calls
        .iter()
        .map(|c| {
            c.data.as_ref().unwrap()["jobId"]
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
    assert_eq!(job_ids.len(), 1);
    let created_flags = res
        .tool_calls
        .iter()
        .filter(|c| c.data.as_ref().unwrap()["created"] == json!(true))
        .count();
    assert_eq!(created_flags, 1);

    let jobs = state.repos.wordpress.list_jobs(&company.id, 100).unwrap();
    assert_eq!(jobs.len(), 1);
    let approval_hash = jobs[0].approval_hash.clone().unwrap();

    let (notifs, _) = state
        .repos
        .notifications
        .list(&company.id, &owner_id, 100, None)
        .unwrap();
    assert_eq!(
        notifs
            .iter()
            .filter(|n| n.kind == "wordpress_approval")
            .count(),
        1
    );
    let audits = state.repos.accounting.list_audit(&company.id, 100).unwrap();
    assert_eq!(
        audits
            .iter()
            .filter(|a| a.action == "wordpress.job.request_approval")
            .count(),
        1
    );

    // 2. Worker loop never claims awaiting_approval jobs before POST .../approve.
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let worker = spawn_wordpress_worker(state.repos.clone(), reqwest::Client::new(), shutdown_rx);
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let before_approve = state
        .repos
        .wordpress
        .find_job(&company.id, &jobs[0].id)
        .unwrap()
        .unwrap();
    assert_eq!(before_approve.status, "awaiting_approval");
    assert_eq!(wp_mock.read_hits.load(Ordering::SeqCst), 0);
    assert_eq!(wp_mock.mutation_hits.load(Ordering::SeqCst), 0);

    // 3. Approve via HTTP -> worker picks up the queued job (and stops on HTTPS SSRF for http://127.0.0.1).
    let (st, approve_body) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/wordpress/jobs/{}/approve",
            company.id, jobs[0].id
        ),
        Some(&owner_cookie),
        Some(json!({ "hash": approval_hash })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(approve_body["job"]["status"], json!("queued"));
    tokio::time::sleep(Duration::from_millis(1300)).await;
    let after_approve = state
        .repos
        .wordpress
        .find_job(&company.id, &jobs[0].id)
        .unwrap()
        .unwrap();
    assert_ne!(after_approve.status, "awaiting_approval");
    assert_ne!(after_approve.status, "queued");
    let _ = shutdown_tx.send(true);
    let _ = worker.await;

    // 4. SSRF port mismatch, userinfo site URL, and empty/whitespace siteId across all 7 tools.
    let web_ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id.clone()),
        agent: state
            .repos
            .team
            .resolve_agent(&company.id, "web-technical")
            .unwrap(),
        task_id: None,
        conversation_id: None,
    };
    for tool in [
        "wordpress_read",
        "wordpress_audit",
        "wordpress_content",
        "wordpress_seo",
        "wordpress_admin",
        "wordpress_optimize",
        "wordpress_restore",
    ] {
        for bad_site in [json!(""), json!("   "), json!(123)] {
            let out = state
                .tools
                .execute(
                    tool,
                    &json!({ "siteId": bad_site, "action": "create", "operation": "purge_cache", "sourceJobId": "x" }),
                    &web_ctx,
                )
                .await;
            assert!(out.is_error, "{tool} must reject siteId={bad_site}");
        }
    }
    let bad_port_site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Wrong Port",
            "http://127.0.0.1:19999",
            "production",
            "u",
            "p",
            None,
            None,
        )
        .unwrap();
    assert!(
        state
            .tools
            .execute(
                "wordpress_read",
                &json!({ "siteId": bad_port_site.id, "resource": "posts" }),
                &web_ctx
            )
            .await
            .is_error
    );
    let userinfo_site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Userinfo",
            &format!(
                "http://user:pass@{}/",
                wp_origin.trim_start_matches("http://")
            ),
            "production",
            "u",
            "p",
            None,
            None,
        )
        .unwrap();
    assert!(
        state
            .tools
            .execute(
                "wordpress_read",
                &json!({ "siteId": userinfo_site.id, "resource": "posts" }),
                &web_ctx
            )
            .await
            .is_error
    );

    wp_task.abort();
    llm_task.abort();
}

#[tokio::test]
async fn regression_secret_redaction_truncation_boundary_and_basic_auth() {
    let (wp_origin, wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let state = build_test_state(None, Some(wp_origin.clone()), None);
    let (owner_id, _) = create_approved_user_and_cookie(&state, "sec-reg@example.com", "Sec Owner");
    let company = state
        .repos
        .auth
        .create_company("Sec Reg Co", &owner_id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();

    let special_pw = "p@ss:w0rd/$%^&*!\\\"";
    let site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Sec Site",
            &wp_origin,
            "production",
            "wpadmin",
            special_pw,
            None,
            None,
        )
        .unwrap();
    let ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id),
        agent: state
            .repos
            .team
            .resolve_agent(&company.id, "seo-technical")
            .unwrap(),
        task_id: None,
        conversation_id: None,
    };

    // Bug 1: truncate_str(..., 400) before redact_secret leaks secret prefix across 400-byte boundary
    let boundary_body = format!("{}{}", "X".repeat(392), special_pw);
    for (status, resource) in [(401u16, "capabilities"), (500u16, "posts")] {
        wp_mock.set_fail_mode(Some((status, &boundary_body)));
        let err = state
            .tools
            .execute(
                "wordpress_read",
                &json!({ "siteId": site.id, "resource": resource }),
                &ctx,
            )
            .await;
        assert!(err.is_error);
        assert!(
            !err.content.contains(&special_pw[..6]),
            "leaked password prefix on HTTP {status} {resource}: {}",
            err.content
        );
    }

    // Bug 2: echoed Authorization: Basic <base64(user:pass)> header must also be redacted
    let basic_b64 =
        base64::engine::general_purpose::STANDARD.encode(format!("wpadmin:{special_pw}"));
    wp_mock.set_fail_mode(Some((
        401,
        &format!("Unauthorized: Authorization: Basic {basic_b64}"),
    )));
    let basic_err = state
        .tools
        .execute(
            "wordpress_read",
            &json!({ "siteId": site.id, "resource": "posts" }),
            &ctx,
        )
        .await;
    assert!(basic_err.is_error);
    assert!(
        !basic_err.content.contains(&basic_b64),
        "leaked Basic auth base64 token: {}",
        basic_err.content
    );

    wp_task.abort();
}

#[tokio::test]
async fn regression_templates_path_traversal_and_input_validation_boundaries() {
    let (wp_origin, _wp_mock, wp_task) = spawn_wp_mock(WP_SECRET_A).await;
    let state = build_test_state(None, Some(wp_origin.clone()), None);
    let (owner_id, _) = create_approved_user_and_cookie(&state, "val-reg@example.com", "Val Owner");
    let company = state
        .repos
        .auth
        .create_company("Val Reg Co", &owner_id)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();

    let site = state
        .repos
        .wordpress
        .create_site(
            &company.id,
            "Val Site",
            &wp_origin,
            "production",
            "wpadmin",
            WP_SECRET_A,
            None,
            None,
        )
        .unwrap();
    let ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id.clone()),
        agent: state
            .repos
            .team
            .resolve_agent(&company.id, "web-technical")
            .unwrap(),
        task_id: None,
        conversation_id: None,
    };

    // Bug 3: `templates` / `template-parts` dot-segment path traversal via `%2E%2E` normalization
    let trav = state
        .tools
        .execute(
            "wordpress_read",
            &json!({
                "siteId": site.id,
                "resource": "templates",
                "resourceId": "twentytwentyfour/../../users/me"
            }),
            &ctx,
        )
        .await;
    assert!(
        trav.is_error,
        "templates dot-segment path traversal must be rejected, got: {}",
        trav.content
    );

    // Bug 4: `wordpress_optimize` must reject out-of-range/wrong-type parameters and SSRF/cross-origin `urls`
    for bad_opt in [
        json!({ "siteId": site.id, "resourceId": 5, "max_width": -100 }),
        json!({ "siteId": site.id, "resourceId": 5, "max_width": 99999 }),
        json!({ "siteId": site.id, "resourceId": 5, "max_width": "wide" }),
        json!({ "siteId": site.id, "resourceId": 5, "quality": -10 }),
        json!({ "siteId": site.id, "resourceId": 5, "quality": 150 }),
        json!({ "siteId": site.id, "resourceId": 5, "quality": 75.5 }),
        json!({ "siteId": site.id, "resourceId": 5, "alt_text": 123 }),
        json!({
            "siteId": site.id,
            "operation": "purge_cache",
            "urls": ["http://169.254.169.254/latest/meta-data", "https://user:pass@evil.com"]
        }),
    ] {
        let out = state
            .tools
            .execute("wordpress_optimize", &bad_opt, &ctx)
            .await;
        assert!(
            out.is_error,
            "wordpress_optimize must reject invalid input {bad_opt}, got: {}",
            out.content
        );
    }

    // Bug 5: `wordpress_restore` must reject succeeded `admin` source jobs even with fallback `resourceId`
    let admin_job = state
        .repos
        .wordpress
        .create_job(
            &company.id,
            &site.id,
            &owner_id,
            "admin",
            &json!({ "resource": "admin", "data": { "operation": "plugin_activate", "target": "x", "values": {} } }),
            "reg-admin-src-1",
        )
        .unwrap();
    state
        .repos
        .wordpress
        .finish_job(
            &admin_job.id,
            "succeeded",
            Some(&json!({ "plugins": {} })),
            Some(&json!({ "verified": true })),
            None,
            None,
        )
        .unwrap();
    let restore_admin = state
        .tools
        .execute(
            "wordpress_restore",
            &json!({ "siteId": site.id, "sourceJobId": admin_job.id, "resourceId": 1 }),
            &ctx,
        )
        .await;
    assert!(
        restore_admin.is_error,
        "wordpress_restore must reject admin source job even with fallback resourceId"
    );

    // Bug 6: `resourceId` must reject floats and negative numbers
    for (tool, args) in [
        (
            "wordpress_content",
            json!({ "siteId": site.id, "action": "update", "resourceId": 1.5, "title": "x" }),
        ),
        (
            "wordpress_content",
            json!({ "siteId": site.id, "action": "update", "resourceId": -5, "title": "x" }),
        ),
        (
            "wordpress_seo",
            json!({ "siteId": site.id, "resourceId": 1.5, "title": "x" }),
        ),
        (
            "wordpress_optimize",
            json!({ "siteId": site.id, "resourceId": 1.5, "quality": 80 }),
        ),
        (
            "wordpress_read",
            json!({ "siteId": site.id, "resource": "posts", "resourceId": 1.5 }),
        ),
    ] {
        let out = state.tools.execute(tool, &args, &ctx).await;
        assert!(
            out.is_error,
            "{tool} must reject non-positive/float resourceId {args}"
        );
    }

    wp_task.abort();
}
