//! End-to-end HTTP integration tests exercising the full Axum router, account-access
//! middleware, tenant anti-enumeration, daily-reports removal, and all major API domains.

use std::path::PathBuf;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use ma_core::{ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_server::build_router;
use ma_server::state::AppState;

fn test_state() -> AppState {
    let tmp_dir = std::env::temp_dir().join(format!("ma-srv-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let cfg = ServerConfig::load(ConfigOverrides {
        host: Some("127.0.0.1".to_string()),
        port: Some(0),
        database_path: Some(":memory:".to_string()),
        companies_root: Some(tmp_dir.join("companies")),
        web_dist: Some(None),
        app_secret: Some("integration-test-secret-0123456789".to_string()),
        admin_email: Some("admin@example.com".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        ..Default::default()
    })
    .expect("load test config");
    AppState::build(cfg).expect("build test AppState")
}

async fn send(
    app: &axum::Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    lang: Option<&str>,
    body: Option<Value>,
) -> (StatusCode, Option<String>, Value) {
    let mut builder = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        builder = builder.header(header::COOKIE, c);
    }
    if let Some(l) = lang {
        builder = builder.header(header::ACCEPT_LANGUAGE, l);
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
    if std::env::var("NODE_ENV").as_deref() == Ok("production") {
        if let Some(cookie) = resp.headers().get(header::SET_COOKIE) {
            assert!(cookie.to_str().unwrap().contains("; Secure"));
        }
    }
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").to_string());
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
    };
    (status, set_cookie, val)
}

#[tokio::test]
async fn health_auth_approval_isolation_and_daily_reports_removed() {
    let state = test_state();
    let app = build_router(state.clone());

    // 1. Health & system status confirm catalog ready and migration 0031 applied.
    let (st, _, body) = send(&app, Method::GET, "/healthz", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(body["ok"], json!(true));

    let (st, _, status_body) =
        send(&app, Method::GET, "/api/system/status", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(status_body["ready"], json!(true));
    assert_eq!(status_body["catalog"]["agentDefs"], json!(11));
    assert_eq!(status_body["catalog"]["skills"], json!(39));
    let migrations = status_body["appliedMigrations"].as_array().unwrap();
    assert!(migrations
        .iter()
        .any(|m| m.as_str() == Some("0031_drop_daily_reports")));

    // 2. Register a regular user (starts pending).
    let (st, user_cookie, reg) = send(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        None,
        Some(json!({
            "email": "alice@example.com",
            "password": "super-secret-password",
            "name": "Alice"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(reg["user"]["approvalStatus"], json!("pending"));
    let user_cookie = user_cookie.expect("session cookie");
    assert_eq!(
        send(
            &app,
            Method::GET,
            "/oauth/google/start",
            Some(&user_cookie),
            None,
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    let alice_id = reg["user"]["id"].as_str().unwrap().to_string();

    // Pending user gets 403 localized in English via Accept-Language.
    let (st, _, err_body) = send(
        &app,
        Method::GET,
        "/api/companies",
        Some(&user_cookie),
        Some("en-US,en;q=0.9"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(
        err_body["error"]["messageKey"],
        json!("errors.auth.accountPending")
    );
    assert_eq!(
        err_body["error"]["message"],
        json!("Your account is awaiting admin approval.")
    );

    // 3. Register and log in as ADMIN_EMAIL -> promoted to system admin.
    let (st, _, _) = send(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        None,
        Some(json!({
            "email": "admin@example.com",
            "password": "admin-secret-password",
            "name": "Admin"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);

    let (st, admin_cookie, login_admin) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({
            "email": "admin@example.com",
            "password": "admin-secret-password"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(login_admin["user"]["isAdmin"], json!(true));
    let admin_cookie = admin_cookie.expect("admin session cookie");

    // Admin is isolated to `/api/admin/*` and blocked from `/api/companies`.
    let (st, _, err_admin) = send(
        &app,
        Method::GET,
        "/api/companies",
        Some(&admin_cookie),
        Some("en"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);
    assert_eq!(
        err_admin["error"]["messageKey"],
        json!("errors.auth.adminOnlyApproval")
    );

    // Admin lists pending users and approves Alice.
    let (st, _, pending_list) = send(
        &app,
        Method::GET,
        "/api/admin/users?status=pending&page=1",
        Some(&admin_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pending_list["total"], json!(1));

    let (st, _, approved) = send(
        &app,
        Method::POST,
        &format!("/api/admin/users/{alice_id}/approve"),
        Some(&admin_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(approved["changed"], json!(true));
    assert_eq!(approved["user"]["approvalStatus"], json!("approved"));

    // 4. Approved Alice creates a company.
    let (st, _, created_co) = send(
        &app,
        Method::POST,
        "/api/companies",
        Some(&user_cookie),
        None,
        Some(json!({ "name": "Acme Marketing" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let company_id = created_co["company"]["id"].as_str().unwrap().to_string();
    assert_eq!(created_co["presets"], json!(11));

    // 5. Deleted daily-reports routes MUST return 404.
    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{company_id}/daily-reports"),
        Some(&user_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    let (st, _, _) = send(
        &app,
        Method::GET,
        "/api/public/daily-reports/some-token",
        None,
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    let (st, _, _) = send(
        &app,
        Method::GET,
        "/api/public/daily-reports/some-token",
        Some(&user_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // 6. Second approved user (Bob) cannot enumerate Alice's company (must get 404, never 403).
    let (_, bob_cookie, reg_bob) = send(
        &app,
        Method::POST,
        "/api/auth/register",
        None,
        None,
        Some(json!({
            "email": "bob@example.com",
            "password": "bob-secret-password",
            "name": "Bob"
        })),
    )
    .await;
    let bob_id = reg_bob["user"]["id"].as_str().unwrap();
    let _ = send(
        &app,
        Method::POST,
        &format!("/api/admin/users/{bob_id}/approve"),
        Some(&admin_cookie),
        None,
        Some(json!({})),
    )
    .await;
    let bob_cookie = bob_cookie.unwrap();

    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{company_id}/dashboard"),
        Some(&bob_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn core_domain_routes_team_settings_kb_chat_office_skills_campaign() {
    let state = test_state();
    let app = build_router(state.clone());

    // Create an approved user + company directly via repo for fast domain setup.
    let user = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "owner@acme.test".into(),
            password: "owner-password-123".into(),
            name: "Owner".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let sess = state.repos.auth.create_session(&user.id, 14).unwrap();
    let cookie = format!("ma_session={}", sess.token);

    let (st, _, co) = send(
        &app,
        Method::POST,
        "/api/companies",
        Some(&cookie),
        None,
        Some(json!({ "name": "Growth Co" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cid = co["company"]["id"].as_str().unwrap().to_string();

    verify_security_boundaries(&state, &app, &cid, &cookie, &user.id).await;
    // Team returns all 11 agent roles + available skills & tools.
    let (st, _, team) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/team"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(team["members"].as_array().unwrap().len(), 11);
    assert!(team["availableSkills"].as_array().unwrap().len() >= 39);

    // Settings: create provider + encrypted key + model + update limits.
    let (st, _, prov) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/providers"),
        Some(&cookie),
        None,
        Some(json!({
            "name": "OpenAI Test",
            "kind": "openai_compatible",
            "baseUrl": "https://api.openai.com/v1",
            "apiKey": "sk-test-secret-9999"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(prov["provider"]["apiKeyConfigured"], json!(true));
    assert!(prov["provider"]["apiKeyHint"]
        .as_str()
        .unwrap()
        .ends_with("9999"));
    let pid = prov["provider"]["id"].as_str().unwrap();

    let (st, _, mdl) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/models"),
        Some(&cookie),
        None,
        Some(json!({
            "providerId": pid,
            "modelId": "gpt-4o-mini",
            "label": "GPT-4o Mini",
            "supportsTools": true,
            "supportsVision": true
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(mdl["model"]["label"], json!("GPT-4o Mini"));

    verify_team_models(&app, &cookie, &cid, &team, pid, &mdl["model"]["id"]).await;

    // Knowledge Base: upsert doc + list + stats.
    let (st, _, kb) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/knowledge"),
        Some(&cookie),
        None,
        Some(json!({
            "path": "00-cong-ty/overview.md",
            "title": "Company Overview",
            "category": "00-cong-ty",
            "tags": ["brand", "overview"],
            "content": "# Growth Co\nWe build B2B SaaS marketing automation tools."
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(kb["stats"]["documents"], json!(1));

    // Chat: create conversation, send incomplete brief -> Tier-1 deterministic clarification card.
    let (st, _, conv) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/conversations"),
        Some(&cookie),
        None,
        Some(json!({ "title": "New conversation", "language": "en" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let conv_id = conv["conversation"]["id"].as_str().unwrap();

    let (st, _, turn) = send(
        &app,
        Method::POST,
        &format!("/api/conversations/{conv_id}/messages"),
        Some(&cookie),
        None,
        Some(json!({ "content": "Objective: Increase B2B trial signups by 30%" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(turn["briefComplete"], json!(false));
    assert_eq!(turn["phase"], json!("clarify"));
    assert!(!turn["clarify"]["questions"].as_array().unwrap().is_empty());

    // Workflow snapshot works cleanly on the conversation.
    let (st, _, wf) = send(
        &app,
        Method::GET,
        &format!("/api/conversations/{conv_id}/workflow"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(wf["schemaVersion"], json!(1));
    assert_eq!(wf["graphEligible"], json!(true));

    // 3D AI Office overview & desk inspection & ping.
    let (st, _, office) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/office/overview"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(office["rooms"].as_array().unwrap().len(), 11);
    assert_eq!(office["agents"].as_array().unwrap().len(), 11);

    let (st, _, ping) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/office/desks/marketing-leader/ping"),
        Some(&cookie),
        None,
        Some(json!({ "message": "Hello Minh!" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ping["ok"], json!(true));

    // Versioned skills: create custom draft -> publish v1.0 -> assign role.
    let (st, _, sk) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/skills"),
        Some(&cookie),
        None,
        Some(json!({
            "name": "landing-page-cro",
            "draft": {
                "title": "Landing Page CRO",
                "description": "Audit hero copy and conversion funnels",
                "category": "conversion",
                "bodyMd": "# CRO Checklist\n1. Clear value prop above the fold.",
                "files": []
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(sk["draft"], json!(true));
    let rev = sk["revision"].as_i64().unwrap();

    let (st, _, pub_sk) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/skills/landing-page-cro/publish"),
        Some(&cookie),
        None,
        Some(json!({ "revision": rev, "major": true, "note": "Initial release" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(pub_sk["version"], json!("1.0"));

    // Diagram, Dashboard, and CampaignLoop overview.
    let (st, _, diag) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/diagram"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(diag["nodes"].as_array().unwrap().len(), 11);

    let (st, _, dash) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/dashboard"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dash["counts"]["documents"], json!(1));

    verify_svg(
        &app,
        &cookie,
        &format!("/api/companies/{cid}/knowledge/upload"),
        "document",
    )
    .await;
    verify_svg(
        &app,
        &cookie,
        &format!("/api/conversations/{conv_id}/attachments"),
        "attachment",
    )
    .await;
    let (st, _, camp) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/campaign-loop"),
        Some(&cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(camp["policy"]["enabled"], json!(false));

    for path in ["/api/workforce/tasks", "/api/workforce/employees"] {
        let (st, _, _) = send(&app, Method::GET, path, Some(&cookie), None, None).await;
        assert_eq!(st, StatusCode::NOT_FOUND);
    }

    // Retired accounts cannot sign in or use a previously issued session.
    let employee = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "designer@acme.test".into(),
            password: "temp-password-1234".into(),
            name: "Designer".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "employee".into(),
            must_change_password: false,
        })
        .unwrap();
    let session = state.repos.auth.create_session(&employee.id, 1).unwrap();
    assert!(state
        .repos
        .auth
        .resolve_session(&session.token)
        .unwrap()
        .is_none());

    let (st, emp_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({
            "email": "designer@acme.test",
            "password": "temp-password-1234"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert!(emp_cookie.is_none());

    // Clean up temporary directory.
    let _ = std::fs::remove_dir_all(PathBuf::from(state.config.companies_root.parent().unwrap()));
}

async fn verify_team_models(
    app: &axum::Router,
    cookie: &str,
    cid: &str,
    original: &Value,
    provider: &str,
    primary: &Value,
) {
    let auth = Some(cookie);
    let path = format!("/api/companies/{cid}/team");
    let mut backups = Vec::new();
    for name in ["backup-b", "backup-a"] {
        let (status, _, result) = send(
            app,
            Method::POST,
            &format!("/api/companies/{cid}/models"),
            auth,
            None,
            Some(json!({"providerId": provider, "modelId": name, "label": name})),
        )
        .await;
        assert_eq!(status, StatusCode::CREATED);
        backups.push(result["model"]["id"].as_str().unwrap().to_owned());
    }
    let members = original["members"].as_array().unwrap();
    let endpoints: Vec<_> = members
        .iter()
        .map(|member| format!("{path}/{}", member["role"].as_str().unwrap()))
        .collect();
    let requests = endpoints.iter().map(|url| {
        send(
            app,
            Method::PATCH,
            url,
            auth,
            None,
            Some(json!({"modelFk": primary, "fallbackModelFks": backups})),
        )
    });
    for (status, _, result) in futures_util::future::join_all(requests).await {
        assert_eq!(status, StatusCode::OK, "{result}");
        assert_eq!(result["member"]["modelFk"], *primary);
        assert_eq!(result["member"]["fallbackModelFks"], json!(backups));
    }
    let (status, _, team) = send(app, Method::GET, &path, auth, None, None).await;
    assert_eq!(status, StatusCode::OK);
    let stored = team["members"].as_array().unwrap();
    assert_eq!(stored.len(), 11);
    for (before, after) in members.iter().zip(stored) {
        assert_eq!(after["modelFk"], *primary);
        assert_eq!(after["fallbackModelFks"], json!(backups));
        for field in ["role", "skills", "tools", "knowledge", "enabled", "tier"] {
            assert_eq!(before[field], after[field]);
        }
    }

    let patch = |body| send(app, Method::PATCH, &endpoints[0], auth, None, Some(body));
    let (status, _, _) = patch(json!({"modelFk": null, "fallbackModelFks": ["missing"]})).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _, reply) = patch(json!({"fallbackModelFks": []})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["member"]["modelFk"], *primary);
    assert_eq!(reply["member"]["fallbackModelFks"], json!([]));
    let (status, _, reply) = patch(json!({"modelFk": null})).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(reply["member"]["modelFk"], Value::Null);

    let (status, _, company) = send(
        app,
        Method::POST,
        "/api/companies",
        auth,
        None,
        Some(json!({"name": "Other team"})),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED);
    let other = company["company"]["id"].as_str().unwrap();
    let other_path = format!("/api/companies/{other}/team");
    let (_, _, before) = send(app, Method::GET, &other_path, auth, None, None).await;
    for body in [
        json!({"modelFk": primary}),
        json!({"fallbackModelFks": backups}),
    ] {
        let (status, _, _) = send(
            app,
            Method::PATCH,
            &endpoints[0].replace(cid, other),
            auth,
            None,
            Some(body),
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    let (_, _, after) = send(app, Method::GET, &other_path, auth, None, None).await;
    assert_eq!(before["members"], after["members"]);
}

async fn verify_security_boundaries(
    state: &AppState,
    app: &axum::Router,
    cid: &str,
    cookie: &str,
    user: &str,
) {
    let provider = state
        .repos
        .llm
        .create_provider(ma_db::repos::llm::CreateProviderInput {
            company_id: None,
            name: "Shared".into(),
            kind: "openai_compatible".into(),
            base_url: "https://example.org".into(),
            enabled: None,
            extra: None,
            key_usage_mode: None,
        })
        .unwrap();
    for method in [Method::PATCH, Method::DELETE] {
        let url = format!("/api/companies/{cid}/providers/{}", provider.id);
        assert_eq!(
            send(
                app,
                method,
                &url,
                Some(cookie),
                None,
                Some(json!({"name":"changed"}))
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
    }
    let mut agent = state
        .repos
        .team
        .resolve_agent(cid, "marketing-leader")
        .unwrap();
    agent.tool_names.push("email_send".into());
    agent.preset.require_approval = true;
    let ctx = ma_tools::ToolContext {
        company_id: cid.into(),
        agent,
        actor_user_id: Some(user.into()),
        task_id: None,
        conversation_id: None,
    };
    let draft = state
        .tools
        .execute(
            "email_send",
            &json!({"send":true,"to":"reader@example.org","subject":"test","body":"draft"}),
            &ctx,
        )
        .await;
    assert!(draft.data.unwrap()["draftArtifactId"].is_string());
    state
        .repos
        .oauth
        .create_state(
            "test-state",
            cid,
            user,
            "google",
            "https://example.org",
            None,
        )
        .unwrap();
    let res = app
        .clone()
        .oneshot(
            Request::get("/oauth/google/callback?state=test-state&error=foo%0D%0Abar")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(res.headers()[header::LOCATION]
        .to_str()
        .unwrap()
        .contains("foo%0D%0Abar"));
    let (server, _) = state
        .repos
        .mcp
        .create(ma_db::repos::mcp::CreateMcpServerInput {
            company_id: cid.into(),
            name: "Test MCP".into(),
            transport: "streamable_http".into(),
            endpoint: Some("https://example.org".into()),
            command: None,
            args: vec![],
            auth_type: "none".into(),
            auth_config: None,
            env: None,
            enabled: true,
            actor_user_id: Some(user.into()),
        })
        .unwrap();
    state
        .repos
        .mcp
        .create_oauth_state(
            "test-mcp",
            cid,
            &server.id,
            user,
            "verifier",
            "https://example.org",
        )
        .unwrap();
    assert_eq!(
        send(
            app,
            Method::GET,
            &format!("/api/companies/{cid}/mcp-servers/wrong/oauth/callback?state=test-mcp"),
            None,
            None,
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
}
async fn verify_svg(app: &axum::Router, cookie: &str, url: &str, kind: &str) {
    let body="--fixture\r\nContent-Disposition: form-data; name=\"file\"; filename=\"image.svg\"\r\nContent-Type: image/svg+xml\r\n\r\n<svg/>\r\n--fixture--\r\n";
    let req = Request::post(url)
        .header(header::COOKIE, cookie)
        .header(
            header::CONTENT_TYPE,
            "multipart/form-data; boundary=fixture",
        )
        .body(Body::from(body))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status();
    let value: Value =
        serde_json::from_slice(&to_bytes(res.into_body(), 100000).await.unwrap()).unwrap();
    assert_eq!(status, StatusCode::CREATED, "{value}");
    let id = value[kind]["id"].as_str().unwrap();
    let path = if let Some(base) = url.strip_suffix("/upload") {
        format!("{base}/{id}/original")
    } else {
        format!("{url}/{id}")
    };
    let res = app
        .clone()
        .oneshot(
            Request::get(path)
                .header(header::COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(res.headers()[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .starts_with("attachment;"));
    assert_eq!(
        res.headers()[header::CONTENT_SECURITY_POLICY],
        "default-src 'none'; sandbox"
    );
}
#[tokio::test]
async fn middleware_security_limits() {
    let mut state = test_state();
    let config = std::sync::Arc::make_mut(&mut state.config);
    config.max_body_bytes = 1024;
    config.is_production = true;
    let app = build_router(state);
    let url = "/api/auth/login";
    let res = app
        .clone()
        .oneshot(
            Request::post(url)
                .header(header::HOST, "app.test")
                .header(header::ORIGIN, "https://other.test")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::FORBIDDEN);
    assert_eq!(res.headers()[header::X_FRAME_OPTIONS], "DENY");
    assert_eq!(res.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        res.headers()[header::REFERRER_POLICY],
        "strict-origin-when-cross-origin"
    );
    assert!(res
        .headers()
        .contains_key(header::STRICT_TRANSPORT_SECURITY));
    assert_eq!(
        send(
            &app,
            Method::POST,
            url,
            None,
            None,
            Some(json!({"email":"a".repeat(1025)}))
        )
        .await
        .0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    for i in 0..21 {
        let status = send(
            &app,
            Method::POST,
            url,
            None,
            None,
            Some(json!({"email":"unknown@example.org","password":"wrong-password"})),
        )
        .await
        .0;
        assert_eq!(status == StatusCode::TOO_MANY_REQUESTS, i == 20);
    }
}
#[test]
fn skill_import_rejects_excess_expansion() {
    use base64::Engine;
    use std::io::{Cursor, Write};
    let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "SKILL.md",
        zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated),
    )
    .unwrap();
    for _ in 0..16 {
        zip.write_all(&vec![b'x'; 1024 * 1024]).unwrap();
    }
    let data = base64::engine::general_purpose::STANDARD.encode(zip.finish().unwrap().into_inner());
    let err = ma_server::services::skills::unpack_uploaded_files(
        &json!([{"path":"skill.zip","data":data}]),
    )
    .unwrap_err();
    assert!(err.to_string().contains("15 MiB"));
}

#[tokio::test]
async fn phase1_onboarding_readiness_change_password_office_preflight_task_rerun_and_costs_filter()
{
    let state = test_state();
    let app = build_router(state.clone());

    // Create two approved users: Alice (owner of Company A) and Bob (owner of Company B).
    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "phase1-alice@example.com".to_string(),
            password: "initial-password-123".to_string(),
            name: "Alice Phase1".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: true,
        })
        .unwrap();
    let bob = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "phase1-bob@example.com".to_string(),
            password: "bob-password-12345".to_string(),
            name: "Bob Phase1".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let company_a = state
        .repos
        .auth
        .create_company("Phase1 Alpha Co", &alice.id)
        .unwrap();
    state
        .repos
        .team
        .ensure_presets_for_company(&company_a.id)
        .unwrap();
    let company_b = state
        .repos
        .auth
        .create_company("Phase1 Beta Co", &bob.id)
        .unwrap();
    state
        .repos
        .team
        .ensure_presets_for_company(&company_b.id)
        .unwrap();

    // 1. Login as Alice (must_change_password = true), then change password and verify companies are returned.
    let (st, alice_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({
            "email": "phase1-alice@example.com",
            "password": "initial-password-123"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let alice_cookie = alice_cookie.expect("alice session");

    let (st, new_alice_cookie, changed) = send(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(&alice_cookie),
        None,
        Some(json!({
            "currentPassword": "initial-password-123",
            "newPassword": "rotated-password-456"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(changed["user"]["mustChangePassword"], json!(false));
    let returned_companies = changed["companies"].as_array().expect("companies array");
    assert_eq!(returned_companies.len(), 1);
    assert_eq!(returned_companies[0]["id"], json!(company_a.id));
    let alice_cookie = new_alice_cookie.expect("rotated session cookie");

    // 2. Dashboard initially reports setupReadiness.ready == false.
    let (st, _, dash) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/dashboard", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dash["setupReadiness"]["hasProvider"], json!(false));
    assert_eq!(dash["setupReadiness"]["hasModel"], json!(false));
    assert_eq!(dash["setupReadiness"]["leaderHasModel"], json!(false));
    assert_eq!(dash["setupReadiness"]["ready"], json!(false));

    // 3. Office dispatch fails synchronously with 424 NeedsConfiguration before model is assigned.
    let (st, _, dispatch_err) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{}/office/dispatch", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({
            "assigneeRole": "marketing-leader",
            "title": "Unconfigured dispatch",
            "briefMd": "Should fail preflight synchronously"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::FAILED_DEPENDENCY);
    assert_eq!(dispatch_err["error"]["code"], json!("needs_configuration"));

    // 4. Configure provider + model + assign to marketing-leader -> dashboard becomes ready == true.
    let provider = state
        .repos
        .llm
        .create_provider(ma_db::repos::llm::CreateProviderInput {
            company_id: Some(company_a.id.clone()),
            name: "Local Mock".to_string(),
            kind: "openai_compatible".to_string(),
            base_url: "http://127.0.0.1:19999/v1".to_string(),
            key_usage_mode: Some("failover".to_string()),
            extra: None,
            enabled: Some(true),
        })
        .unwrap();
    let model = state
        .repos
        .llm
        .create_model(ma_db::repos::llm::CreateModelInput {
            provider_id: provider.id.clone(),
            model_id: "mock-leader-v1".to_string(),
            label: "Mock Leader V1".to_string(),
            context_window: 32_000,
            max_output: 4_000,
            supports_tools: true,
            supports_vision: false,
            cost_in_per_mtok: 1.0,
            cost_out_per_mtok: 2.0,
            enabled: true,
        })
        .unwrap();
    let (st, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/companies/{}/team/marketing-leader", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "modelFk": model.id, "enabled": true })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, dash_ready) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/dashboard", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dash_ready["setupReadiness"]["hasProvider"], json!(true));
    assert_eq!(dash_ready["setupReadiness"]["hasModel"], json!(true));
    assert_eq!(dash_ready["setupReadiness"]["leaderHasModel"], json!(true));
    assert_eq!(dash_ready["setupReadiness"]["ready"], json!(true));

    // 5. Task re-run endpoint checks tenant isolation, terminal status rejection, and queues assigned tasks.
    let leader_def = state
        .repos
        .team
        .find_agent_def_by_role("marketing-leader")
        .unwrap()
        .unwrap();
    let task = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Standalone office task".to_string(),
            brief_md: "Draft launch outline".to_string(),
            assignee_agent_def_id: Some(leader_def.id.clone()),
            status: Some("review".to_string()),
            priority: 3,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();

    // Bob (another tenant) receives 404 anti-enumeration on Alice's task.
    let (_, bob_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({
            "email": "phase1-bob@example.com",
            "password": "bob-password-12345"
        })),
    )
    .await;
    let bob_cookie = bob_cookie.expect("bob session");
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/tasks/{}/run", task.id),
        Some(&bob_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Alice requests changes -> task becomes assigned -> POST /api/tasks/{id}/run returns 202 Accepted.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/tasks/{}/review", task.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "decision": "request_changes", "note": "Add KPI numbers" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, rerun_body) = send(
        &app,
        Method::POST,
        &format!("/api/tasks/{}/run", task.id),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    assert_eq!(rerun_body["queued"], json!(true));

    // Terminal task (`done`) cannot be re-run (409 Conflict).
    let done_task = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Finished task".to_string(),
            brief_md: "Done".to_string(),
            assignee_agent_def_id: Some(leader_def.id.clone()),
            status: Some("done".to_string()),
            priority: 2,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/tasks/{}/run", done_task.id),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // 6. Costs endpoint returns human-readable agentName/agentRole, limits, and filters runs by date.
    let run = state
        .repos
        .accounting
        .open_run(
            &company_a.id,
            Some(&done_task.id),
            None,
            &leader_def.id,
            Some(&provider.id),
            Some("mock-leader-v1"),
        )
        .unwrap();
    state
        .repos
        .accounting
        .finish_run(
            &run.id,
            "succeeded",
            500,
            250,
            0.05,
            120,
            1,
            None,
            Some(&provider.id),
            Some("mock-leader-v1"),
        )
        .unwrap();

    let (st, _, costs_all) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/costs", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        costs_all["byAgent"][0]["agentRole"],
        json!("marketing-leader")
    );
    assert!(!costs_all["byAgent"][0]["agentName"]
        .as_str()
        .unwrap()
        .is_empty());
    assert_eq!(costs_all["runs"][0]["agentRole"], json!("marketing-leader"));
    assert!(costs_all["limits"]["dailyCostUsd"].is_number());

    // Filtering to an empty historical date range must filter out today's runs too.
    let (st, _, costs_empty) = send(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/costs?from=2000-01-01&to=2000-01-02",
            company_a.id
        ),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(costs_empty["runs"].as_array().unwrap().len(), 0);
}

#[tokio::test]
async fn phase2_members_notifications_action_inbox_and_kb_image_description() {
    let state = test_state();
    let app = build_router(state.clone());

    // 1. Seed users: Alice (owner of A), Bob (approved, no company yet), Charlie (pending),
    //    Outsider (owner of B).
    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "alice.p2@example.com".into(),
            password: "alice-password-123".into(),
            name: "Alice Owner".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let bob = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "bob.p2@example.com".into(),
            password: "bob-password-12345".into(),
            name: "Bob Member".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let _charlie_pending = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "charlie.p2@example.com".into(),
            password: "charlie-password-12".into(),
            name: "Charlie Pending".into(),
            is_admin: false,
            approval_status: "pending".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let outsider = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "outsider.p2@example.com".into(),
            password: "outsider-pass-1234".into(),
            name: "Outsider".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();

    let company_a = state
        .repos
        .auth
        .create_company("Phase2 Co A", &alice.id)
        .unwrap();
    let _company_b = state
        .repos
        .auth
        .create_company("Phase2 Co B", &outsider.id)
        .unwrap();

    let login = |email: &'static str, password: &'static str| {
        let app = app.clone();
        async move {
            let (st, cookie, _) = send(
                &app,
                Method::POST,
                "/api/auth/login",
                None,
                None,
                Some(json!({ "email": email, "password": password })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            cookie.expect("login cookie")
        }
    };
    let alice_cookie = login("alice.p2@example.com", "alice-password-123").await;
    let bob_cookie = login("bob.p2@example.com", "bob-password-12345").await;
    let outsider_cookie = login("outsider.p2@example.com", "outsider-pass-1234").await;

    // 2. Member CRUD + tenant isolation + last-owner protection.
    // Anti-enumeration: outsider gets 404 on Company A members.
    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/members", company_a.id),
        Some(&outsider_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Pending user cannot be added.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{}/members", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "email": "charlie.p2@example.com", "role": "member" })),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    // Unknown user returns 404.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{}/members", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "email": "nobody@example.com", "role": "member" })),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Owner Alice adds approved Bob as `member`.
    let (st, _, added) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{}/members", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "email": "bob.p2@example.com", "role": "member" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(added["members"].as_array().unwrap().len(), 2);

    // Regular `member` Bob gets 403 trying to manage members.
    let (st, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/companies/{}/members/{}", company_a.id, alice.id),
        Some(&bob_cookie),
        None,
        Some(json!({ "role": "viewer" })),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Last-owner protection: Alice cannot demote or remove herself while she is the sole owner.
    let (st, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/companies/{}/members/{}", company_a.id, alice.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    let (st, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/companies/{}/members/{}", company_a.id, alice.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // Alice promotes Bob to `admin`; `admin` Bob still cannot modify/remove `owner` Alice (403).
    let (st, _, patched) = send(
        &app,
        Method::PATCH,
        &format!("/api/companies/{}/members/{}", company_a.id, bob.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "role": "admin" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let bob_row = patched["members"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["userId"] == json!(bob.id))
        .unwrap();
    assert_eq!(bob_row["role"], json!("admin"));

    let (st, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/companies/{}/members/{}", company_a.id, alice.id),
        Some(&bob_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Alice removes Bob cleanly.
    let (st, _, after_remove) = send(
        &app,
        Method::DELETE,
        &format!("/api/companies/{}/members/{}", company_a.id, bob.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(after_remove["members"].as_array().unwrap().len(), 1);

    // 3. Seed attention items across tasks, WordPress, Browser, and daily budget + verify
    //    Dashboard `actionItems` & deduplicated `ActionRequired` notifications.
    let leader_def = state
        .repos
        .team
        .list_agent_defs()
        .unwrap()
        .into_iter()
        .find(|d| d.role == "marketing-leader")
        .unwrap();
    let review_task = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Approve launch post".into(),
            brief_md: "Review copy".into(),
            assignee_agent_def_id: Some(leader_def.id.clone()),
            status: Some("review".into()),
            priority: 1,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    let blocked_task = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Blocked ad sync".into(),
            brief_md: "Missing token".into(),
            assignee_agent_def_id: Some(leader_def.id.clone()),
            status: Some("blocked".into()),
            priority: 1,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();

    // WordPress job awaiting approval.
    let wp_site = state
        .repos
        .wordpress
        .create_site(
            &company_a.id,
            "Prod Site",
            "https://example.com",
            "production",
            "wpadmin",
            "app-pass-123",
            None,
            None,
        )
        .unwrap();
    let wp_job = state
        .repos
        .wordpress
        .create_job(
            &company_a.id,
            &wp_site.id,
            &alice.id,
            "delete_post",
            &json!({ "id": 99 }),
            "idem-wp-1",
        )
        .unwrap();
    state
        .repos
        .wordpress
        .finish_job(
            &wp_job.id,
            "awaiting_approval",
            None,
            None,
            None,
            Some("hash1"),
        )
        .unwrap();

    // Browser job paused for human action (update_job_status also triggers notification!).
    let desktop = state
        .repos
        .social_browser
        .create_desktop(
            &company_a.id,
            "VN Chrome",
            "http://127.0.0.1:4999",
            "tok-secret-1234",
            "VN",
        )
        .unwrap();
    let channel = state
        .repos
        .social_browser
        .create_channel(
            &company_a.id,
            &desktop.id,
            "FB Page",
            "facebook",
            "https://facebook.com",
            &["facebook.com".to_string()],
            "Login required",
            true,
        )
        .unwrap();
    let browser_job = state
        .repos
        .social_browser
        .create_job(
            &company_a.id,
            &channel.id,
            None,
            "publish",
            "Publish post",
            "idem-br-1",
            &alice.id,
        )
        .unwrap();
    state
        .repos
        .social_browser
        .update_job_status(
            &company_a.id,
            &browser_job.id,
            "waiting_human",
            None,
            Some("2FA checkpoint"),
        )
        .unwrap();

    // Budget >= 80% of daily limit.
    let (st, _, _) = send(
        &app,
        Method::PATCH,
        &format!("/api/companies/{}/limits", company_a.id),
        Some(&alice_cookie),
        None,
        Some(json!({ "dailyCostUsd": 1.0 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let run = state
        .repos
        .accounting
        .open_run(&company_a.id, None, None, &leader_def.id, None, Some("m1"))
        .unwrap();
    state
        .repos
        .accounting
        .finish_run(
            &run.id,
            "succeeded",
            100,
            100,
            0.9,
            50,
            1,
            None,
            None,
            Some("m1"),
        )
        .unwrap();

    // Emit task & WP notifications twice to verify dedupe_key prevents duplicates.
    for _ in 0..2 {
        state
            .repos
            .notifications
            .observe_task_attention(&company_a.id, &review_task.id, &review_task.title, "review")
            .unwrap();
        state
            .repos
            .notifications
            .observe_task_attention(
                &company_a.id,
                &blocked_task.id,
                &blocked_task.title,
                "blocked",
            )
            .unwrap();
        state
            .repos
            .notifications
            .observe_wordpress_attention(
                &company_a.id,
                &wp_site.id,
                &wp_job.id,
                &wp_job.action,
                "awaiting_approval",
            )
            .unwrap();
    }

    let (st, _, dash) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/dashboard", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let items = dash["actionItems"].as_array().unwrap();
    let kinds: Vec<&str> = items.iter().filter_map(|i| i["kind"].as_str()).collect();
    assert!(kinds.contains(&"task_review"));
    assert!(kinds.contains(&"task_blocked"));
    assert!(kinds.contains(&"wordpress_approval"));
    assert!(kinds.contains(&"browser_human"));
    assert!(kinds.contains(&"budget_alert"));

    // Notifications list contains all 4 deduplicated ActionRequired items (review, blocked, WP, browser).
    let (st, _, notifs) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/notifications", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let action_types: Vec<&str> = notifs["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["type"].as_str())
        .filter(|t| {
            matches!(
                *t,
                "task_review" | "task_blocked" | "wordpress_approval" | "browser_waiting_human"
            )
        })
        .collect();
    assert_eq!(action_types.len(), 4);

    // 4. KB image upload persists optional multipart `description`.
    // Minimal valid 1x1 PNG binary.
    let png_bytes: Vec<u8> = vec![
        0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, b'I', b'H', b'D',
        b'R', 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, b'I', b'D', b'A', b'T', 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB4, 0x00, 0x00, 0x00,
        0x00, b'I', b'E', b'N', b'D', 0xAE, 0x42, 0x60, 0x82,
    ];
    let boundary = "----ma-phase2-boundary";
    let mut multipart_body = Vec::new();
    multipart_body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"product\"\r\n\r\nSerum Vitamin C\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"brand\"\r\n\r\nGlowLab\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"description\"\r\n\r\n30ml amber glass bottle with dropper\r\n\
             --{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"serum.png\"\r\nContent-Type: image/png\r\n\r\n"
        )
        .as_bytes(),
    );
    multipart_body.extend_from_slice(&png_bytes);
    multipart_body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let req = Request::builder()
        .method(Method::POST)
        .uri(format!("/api/companies/{}/knowledge/upload", company_a.id))
        .header(header::COOKIE, &alice_cookie)
        .header(
            header::CONTENT_TYPE,
            format!("multipart/form-data; boundary={boundary}"),
        )
        .body(Body::from(multipart_body))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let resp_bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let upload_json: Value = serde_json::from_slice(&resp_bytes).unwrap();
    assert_eq!(
        upload_json["document"]["imageProduct"],
        json!("Serum Vitamin C")
    );
    assert_eq!(upload_json["document"]["imageBrand"], json!("GlowLab"));
    assert_eq!(
        upload_json["document"]["imageDescription"],
        json!("30ml amber glass bottle with dropper")
    );
}

#[tokio::test]
async fn phase3_browser_jobs_delete_guards_and_wordpress_resource_validation() {
    let state = test_state();
    let app = build_router(state.clone());

    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "alice.p3@example.com".into(),
            password: "alice-password-123".into(),
            name: "Alice P3".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let bob = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "bob.p3@example.com".into(),
            password: "bob-password-12345".into(),
            name: "Bob Member".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let outsider = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "outsider.p3@example.com".into(),
            password: "outsider-pass-1234".into(),
            name: "Outsider P3".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();

    let company_a = state
        .repos
        .auth
        .create_company("Phase3 Co A", &alice.id)
        .unwrap();
    state
        .repos
        .auth
        .add_membership(&company_a.id, &bob.id, "member")
        .unwrap();
    let _company_b = state
        .repos
        .auth
        .create_company("Phase3 Co B", &outsider.id)
        .unwrap();

    let login = |email: &'static str, password: &'static str| {
        let app = app.clone();
        async move {
            let (st, cookie, _) = send(
                &app,
                Method::POST,
                "/api/auth/login",
                None,
                None,
                Some(json!({ "email": email, "password": password })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            cookie.expect("login cookie")
        }
    };
    let alice_cookie = login("alice.p3@example.com", "alice-password-123").await;
    let bob_cookie = login("bob.p3@example.com", "bob-password-12345").await;
    let outsider_cookie = login("outsider.p3@example.com", "outsider-pass-1234").await;

    // 1. Seed browser desktop (starts in `human` mode), channel, content, and queued job.
    let desktop = state
        .repos
        .social_browser
        .create_desktop(
            &company_a.id,
            "Desktop P3",
            "http://127.0.0.1:4999",
            "tok-secret-p3",
            "VN",
        )
        .unwrap();
    let channel = state
        .repos
        .social_browser
        .create_channel(
            &company_a.id,
            &desktop.id,
            "TikTok Studio",
            "tiktok",
            "https://www.tiktok.com/tiktokstudio/upload",
            &["tiktok.com".to_string()],
            "Upload video",
            true,
        )
        .unwrap();
    let content = state
        .repos
        .social_browser
        .create_content(&company_a.id, "Launch Video", "Caption text")
        .unwrap();
    let job = state
        .repos
        .social_browser
        .create_job(
            &company_a.id,
            &channel.id,
            Some(&content.id),
            "publish",
            "Post launch video",
            "idem-p3-1",
            &alice.id,
        )
        .unwrap();

    // GET .../jobs & GET .../jobs/{id} work for tenant members and 404 for outsiders.
    let (st, _, jobs_res) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/social-browser/jobs", company_a.id),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(jobs_res["jobs"].as_array().unwrap().len(), 1);

    let (st, _, job_detail) = send(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/social-browser/jobs/{}",
            company_a.id, job.id
        ),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(job_detail["job"]["id"], json!(job.id));
    assert!(job_detail["events"].is_array());

    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{}/social-browser/jobs", company_a.id),
        Some(&outsider_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // POST .../jobs/{id}/run rejects `member` with 403 and rejects `human` mode desktop with 409.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/social-browser/jobs/{}/run",
            company_a.id, job.id
        ),
        Some(&bob_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/social-browser/jobs/{}/run",
            company_a.id, job.id
        ),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::CONFLICT);

    // DELETE guards: cannot delete desktop with channel, channel with queued job, or content with queued job.
    for path in [
        format!(
            "/api/companies/{}/social-browser/desktops/{}",
            company_a.id, desktop.id
        ),
        format!(
            "/api/companies/{}/social-browser/channels/{}",
            company_a.id, channel.id
        ),
        format!(
            "/api/companies/{}/social-browser/contents/{}",
            company_a.id, content.id
        ),
    ] {
        let (st, _, _) = send(&app, Method::DELETE, &path, Some(&alice_cookie), None, None).await;
        assert_eq!(st, StatusCode::CONFLICT, "expected 409 for {path}");
        let (st, _, _) = send(
            &app,
            Method::DELETE,
            &path,
            Some(&outsider_cookie),
            None,
            None,
        )
        .await;
        assert_eq!(
            st,
            StatusCode::NOT_FOUND,
            "expected 404 for outsider on {path}"
        );
    }

    // Cancel queued job, then delete content -> channel -> desktop cleanly.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/social-browser/jobs/{}/cancel",
            company_a.id, job.id
        ),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    for path in [
        format!(
            "/api/companies/{}/social-browser/contents/{}",
            company_a.id, content.id
        ),
        format!(
            "/api/companies/{}/social-browser/channels/{}",
            company_a.id, channel.id
        ),
        format!(
            "/api/companies/{}/social-browser/desktops/{}",
            company_a.id, desktop.id
        ),
    ] {
        let (st, _, _) = send(&app, Method::DELETE, &path, Some(&alice_cookie), None, None).await;
        assert_eq!(st, StatusCode::NO_CONTENT, "expected 204 for {path}");
    }

    // 2. WordPress resources endpoint validates allowed resource names and enforces tenant 404.
    let wp_site = state
        .repos
        .wordpress
        .create_site(
            &company_a.id,
            "Blog Site",
            "https://example.com",
            "staging",
            "wpadmin",
            "app-pass-1234",
            None,
            None,
        )
        .unwrap();
    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/wordpress/sites/{}/resources?resource=users",
            company_a.id, wp_site.id
        ),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);

    let (st, _, _) = send(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/wordpress/sites/{}/resources?resource=posts",
            company_a.id, wp_site.id
        ),
        Some(&outsider_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn agent_qa_real_peer_inquiry_two_tier_escalation_and_blocked_task_resume() {
    use std::sync::{Arc, Mutex};

    // Spin up a local deterministic OpenAI-compatible mock server on 127.0.0.1:0.
    let recorded_requests: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let recorded_clone = recorded_requests.clone();

    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(payload): axum::Json<Value>| {
            let recorded = recorded_clone.clone();
            async move {
                recorded.lock().unwrap().push(payload.clone());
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
                let last_content = last_msg["content"].as_str().unwrap_or("");

                // 1. Peer inquiry responder (`seo-technical` answering `content-writer`).
                if sys.contains("Technical role: `seo-technical`")
                    && user_first.contains("is asking you a focused question")
                {
                    let tool_names: Vec<&str> = payload["tools"]
                        .as_array()
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|t| t["function"]["name"].as_str())
                                .collect()
                        })
                        .unwrap_or_default();
                    assert!(
                        !tool_names.contains(&"agent_ask"),
                        "nested sub-agent must not receive agent_ask: {tool_names:?}"
                    );
                    assert!(
                        !tool_names.contains(&"agent_escalate"),
                        "nested sub-agent must not receive agent_escalate: {tool_names:?}"
                    );
                    assert!(
                        !tool_names.contains(&"kb_write"),
                        "nested sub-agent must not receive kb_write: {tool_names:?}"
                    );
                    assert!(
                        tool_names.contains(&"kb_search"),
                        "nested sub-agent should retain read-only kb_search: {tool_names:?}"
                    );
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Primary SEO keyword is 'phan mem ban hang spa' (source: 30-kenh/seo-plan.md)."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 120, "completion_tokens": 30 }
                    }));
                }

                // 2. Leader Tier-1 blocker triage.
                if sys.contains("Technical role: `marketing-leader`")
                    && user_first.contains("TIER-1 BLOCKER TRIAGE")
                {
                    let reply = if user_first.contains("discount rule") {
                        "RESOLVED: Maximum promotional discount is 15% per 00-cong-ty/policy.md."
                    } else {
                        "NEED_USER:\n1. Ngân sách ra mắt Q4 là bao nhiêu?"
                    };
                    return axum::Json(json!({
                        "choices": [{
                            "message": { "role": "assistant", "content": reply },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 150, "completion_tokens": 25 }
                    }));
                }

                // 3. Task 1 (`content-writer`): asks `seo-technical`, then tries a 2nd ask (blocked by max_peer_rounds=1), then completes.
                if user_first.contains("SCENARIO_PEER_ASK") {
                    if last_role == "user" {
                        return axum::Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_ask_1",
                                        "type": "function",
                                        "function": {
                                            "name": "agent_ask",
                                            "arguments": "{\"toRole\":\"seo-technical\",\"question\":\"What is our primary SEO keyword?\"}"
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 100, "completion_tokens": 20 }
                        }));
                    }
                    if last_role == "tool" && last_content.contains("phan mem ban hang spa") {
                        // Attempt a 2nd ask to the same peer to verify `max_peer_rounds = 1` enforcement.
                        return axum::Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_ask_2",
                                        "type": "function",
                                        "function": {
                                            "name": "agent_ask",
                                            "arguments": "{\"toRole\":\"seo-technical\",\"question\":\"Any secondary keyword?\"}"
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 140, "completion_tokens": 20 }
                        }));
                    }
                    assert!(
                        last_content.contains("Peer inquiry limit reached"),
                        "expected max_peer_rounds guard message, got: {last_content}"
                    );
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Completed SEO article targeting 'phan mem ban hang spa' (source: 30-kenh/seo-plan.md)."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 160, "completion_tokens": 30 }
                    }));
                }

                // 4. Task 2 (`content-writer`): escalates discount rule -> Leader resolves internally -> task finishes done.
                if user_first.contains("SCENARIO_ESCALATE_RESOLVED") {
                    if last_role == "user" {
                        return axum::Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "",
                                    "tool_calls": [{
                                        "id": "call_esc_1",
                                        "type": "function",
                                        "function": {
                                            "name": "agent_escalate",
                                            "arguments": "{\"reason\":\"Need brand discount rule before writing promo copy\",\"questions\":[\"What is the maximum allowed discount?\"]}"
                                        }
                                    }]
                                },
                                "finish_reason": "tool_calls"
                            }],
                            "usage": { "prompt_tokens": 100, "completion_tokens": 20 }
                        }));
                    }
                    assert!(
                        last_content.contains("15%"),
                        "expected Leader's RESOLVED answer in tool output, got: {last_content}"
                    );
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Drafted promo copy using 15% maximum discount (source: 00-cong-ty/policy.md)."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 150, "completion_tokens": 25 }
                    }));
                }

                // 5. Task 3 (`content-writer`): escalates Q4 budget -> Leader returns NEED_USER -> blocks;
                //    when resumed after user clarification ("50 triệu VND"), completes cleanly!
                if user_first.contains("SCENARIO_ESCALATE_NEED_USER") {
                    if user_first.contains("50 triệu VND") {
                        return axum::Json(json!({
                            "choices": [{
                                "message": {
                                    "role": "assistant",
                                    "content": "Completed Q4 campaign plan within 50 triệu VND budget (source: user clarification)."
                                },
                                "finish_reason": "stop"
                            }],
                            "usage": { "prompt_tokens": 140, "completion_tokens": 25 }
                        }));
                    }
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "",
                                "tool_calls": [{
                                    "id": "call_esc_2",
                                    "type": "function",
                                    "function": {
                                        "name": "agent_escalate",
                                        "arguments": "{\"reason\":\"Missing Q4 launch budget\",\"questions\":[\"What is the Q4 launch budget?\"]}"
                                    }
                                }]
                            },
                            "finish_reason": "tool_calls"
                        }],
                        "usage": { "prompt_tokens": 100, "completion_tokens": 20 }
                    }));
                }

                // 6. Task 4 (`seo-technical` downstream): expects Task 3's output in Upstream Task Results.
                if user_first.contains("SCENARIO_DOWNSTREAM_TASK") {
                    assert!(
                        user_first.contains("50 triệu VND"),
                        "downstream resumed task must receive completed upstream output: {user_first}"
                    );
                    return axum::Json(json!({
                        "choices": [{
                            "message": {
                                "role": "assistant",
                                "content": "Downstream SEO plan aligned with 50 triệu VND Q4 campaign (source: upstream task)."
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 130, "completion_tokens": 25 }
                    }));
                }

                axum::Json(json!({
                    "choices": [{
                        "message": { "role": "assistant", "content": "Default mock output." },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 50, "completion_tokens": 10 }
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

    let tmp_dir = std::env::temp_dir().join(format!("ma-qa-test-{}", ma_core::new_id()));
    std::fs::create_dir_all(&tmp_dir).unwrap();
    let mut cfg = ServerConfig::load(ConfigOverrides {
        host: Some("127.0.0.1".to_string()),
        port: Some(0),
        database_path: Some(":memory:".to_string()),
        companies_root: Some(tmp_dir.join("companies")),
        web_dist: Some(None),
        app_secret: Some("agent-qa-test-secret-0123456789".to_string()),
        admin_email: Some("admin@example.com".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        ..Default::default()
    })
    .unwrap();
    cfg.llm_allowed_private_origins = vec![mock_origin.clone()];
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());

    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "qa-alice@example.com".to_string(),
            password: "qa-password-12345".to_string(),
            name: "Alice QA".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let victor = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "qa-viewer@example.com".to_string(),
            password: "qa-password-12345".to_string(),
            name: "Victor Viewer".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let outsider = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "qa-outsider@example.com".to_string(),
            password: "qa-password-12345".to_string(),
            name: "Bob Outsider".to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let company_a = state
        .repos
        .auth
        .create_company("QA Alpha Co", &alice.id)
        .unwrap();
    state
        .repos
        .auth
        .add_membership(&company_a.id, &victor.id, "viewer")
        .unwrap();
    let company_b = state
        .repos
        .auth
        .create_company("QA Beta Co", &outsider.id)
        .unwrap();
    state
        .repos
        .team
        .ensure_presets_for_company(&company_a.id)
        .unwrap();
    state
        .repos
        .team
        .ensure_presets_for_company(&company_b.id)
        .unwrap();

    // Configure local mock LLM provider + model for content-writer, seo-technical, marketing-leader.
    let provider = state
        .repos
        .llm
        .create_provider(ma_db::repos::llm::CreateProviderInput {
            company_id: Some(company_a.id.clone()),
            name: "Mock OpenAI".to_string(),
            kind: "openai_compatible".to_string(),
            base_url: format!("{mock_origin}/v1"),
            key_usage_mode: Some("failover".to_string()),
            extra: None,
            enabled: Some(true),
        })
        .unwrap();
    let model = state
        .repos
        .llm
        .create_model(ma_db::repos::llm::CreateModelInput {
            provider_id: provider.id.clone(),
            model_id: "mock-qa-model".to_string(),
            label: "Mock QA Model".to_string(),
            context_window: 32_000,
            max_output: 4_000,
            supports_tools: true,
            supports_vision: false,
            cost_in_per_mtok: 1.0,
            cost_out_per_mtok: 2.0,
            enabled: true,
        })
        .unwrap();

    // Limit `max_peer_rounds = 1` so we can verify round-cap enforcement in Scenario A.
    let limits = ma_llm::OrchestratorLimits {
        max_peer_rounds: 1,
        ..Default::default()
    };
    ma_llm::write_company_limits(&state.repos, &company_a.id, &limits).unwrap();

    let (_, alice_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({ "email": "qa-alice@example.com", "password": "qa-password-12345" })),
    )
    .await;
    let alice_cookie = alice_cookie.unwrap();
    let (_, viewer_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({ "email": "qa-viewer@example.com", "password": "qa-password-12345" })),
    )
    .await;
    let viewer_cookie = viewer_cookie.unwrap();
    let (_, outsider_cookie, _) = send(
        &app,
        Method::POST,
        "/api/auth/login",
        None,
        None,
        Some(json!({ "email": "qa-outsider@example.com", "password": "qa-password-12345" })),
    )
    .await;
    let outsider_cookie = outsider_cookie.unwrap();

    for role in ["marketing-leader", "content-writer", "seo-technical"] {
        let (st, _, _) = send(
            &app,
            Method::PATCH,
            &format!("/api/companies/{}/team/{role}", company_a.id),
            Some(&alice_cookie),
            None,
            Some(json!({ "modelFk": model.id, "enabled": true })),
        )
        .await;
        assert_eq!(st, StatusCode::OK);
    }

    let writer_def = state
        .repos
        .team
        .find_agent_def_by_role("content-writer")
        .unwrap()
        .unwrap();
    let seo_def = state
        .repos
        .team
        .find_agent_def_by_role("seo-technical")
        .unwrap()
        .unwrap();

    // Scenario A: Real peer inquiry (`agent_ask`) + metadata-only SSE + `max_peer_rounds` cap.
    let mut rx = state.events.subscribe();
    let task1 = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Peer Ask SEO Article".to_string(),
            brief_md: "SCENARIO_PEER_ASK Write landing copy.".to_string(),
            assignee_agent_def_id: Some(writer_def.id.clone()),
            status: Some("assigned".to_string()),
            priority: 2,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    let out1 = state
        .orchestrator
        .dispatch_task(&company_a.id, &task1.id, Some(&alice.id))
        .await
        .unwrap();
    assert_eq!(out1.status, "done");
    assert!(out1.result_md.contains("phan mem ban hang spa"));

    let msgs1 = state
        .repos
        .work
        .list_agent_messages_for_task(&company_a.id, &task1.id)
        .unwrap();
    assert!(msgs1.iter().any(|m| m.from_agent == "content-writer"
        && m.to_agent == "seo-technical"
        && m.kind == "request"));
    assert!(msgs1.iter().any(|m| m.from_agent == "seo-technical"
        && m.to_agent == "content-writer"
        && m.kind == "reply"
        && m.content_md.contains("phan mem ban hang spa")));

    let mut peer_events = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if ev.event_type == "agent.message"
            && ev.payload.get("taskId").and_then(Value::as_str) == Some(task1.id.as_str())
        {
            assert!(
                ev.payload.get("contentMd").is_none(),
                "SSE agent.message must never leak message body"
            );
            peer_events.push(ev);
        }
    }
    let req_ev = peer_events
        .iter()
        .find(|e| e.payload["kind"] == json!("request"))
        .expect("request SSE");
    let rep_ev = peer_events
        .iter()
        .find(|e| e.payload["kind"] == json!("reply"))
        .expect("reply SSE");
    assert_eq!(
        rep_ev.payload["replyToMessageId"],
        req_ev.payload["messageId"]
    );

    // Scenario B: `agent_escalate` Tier 1 resolved internally by Marketing Leader.
    let task2 = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Promo Copy Discount Check".to_string(),
            brief_md: "SCENARIO_ESCALATE_RESOLVED Write promo copy.".to_string(),
            assignee_agent_def_id: Some(writer_def.id.clone()),
            status: Some("assigned".to_string()),
            priority: 2,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    let out2 = state
        .orchestrator
        .dispatch_task(&company_a.id, &task2.id, Some(&alice.id))
        .await
        .unwrap();
    assert_eq!(out2.status, "done");
    assert!(out2.result_md.contains("15%"));

    // Scenario C: `agent_escalate` Tier 2 -> blocks Task 3, fires notification bell,
    // then `POST /api/tasks/{id}/respond` resumes Task 3 AND auto-resumes downstream Task 4.
    let task3 = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Q4 Launch Campaign Plan".to_string(),
            brief_md: "SCENARIO_ESCALATE_NEED_USER Plan Q4 launch.".to_string(),
            assignee_agent_def_id: Some(writer_def.id.clone()),
            status: Some("assigned".to_string()),
            priority: 1,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    let task4 = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a.id.clone(),
            conversation_id: None,
            parent_task_id: None,
            title: "Downstream Q4 SEO Alignment".to_string(),
            brief_md: "SCENARIO_DOWNSTREAM_TASK Align SEO with Q4 plan.".to_string(),
            assignee_agent_def_id: Some(seo_def.id.clone()),
            status: Some("blocked".to_string()),
            priority: 2,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();
    state.repos.work.add_task_dep(&task4.id, &task3.id).unwrap();

    let out3 = state
        .orchestrator
        .dispatch_task(&company_a.id, &task3.id, Some(&alice.id))
        .await
        .unwrap();
    assert_eq!(out3.status, "blocked");
    assert!(out3.result_md.contains("Ngân sách ra mắt Q4"));

    // Verify notification bell was alerted for the blocked task.
    let (notifs, _) = state
        .repos
        .notifications
        .list(&company_a.id, &alice.id, 20, None)
        .unwrap();
    assert!(
        notifs.iter().any(|n| n
            .link
            .as_deref()
            .map(|h| h.contains(&task3.id))
            .unwrap_or(false)),
        "expected ActionRequired notification for blocked task3"
    );

    // Access control & validation checks on POST /api/tasks/{id}/respond.
    let respond_url = format!("/api/tasks/{}/respond", task3.id);
    assert_eq!(
        send(
            &app,
            Method::POST,
            &respond_url,
            Some(&outsider_cookie),
            None,
            Some(json!({ "answer": "x" }))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            &respond_url,
            Some(&viewer_cookie),
            None,
            Some(json!({ "answer": "x" }))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            &respond_url,
            Some(&alice_cookie),
            None,
            Some(json!({ "answer": "   " }))
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    let (st, _, resp_body) = send(
        &app,
        Method::POST,
        &respond_url,
        Some(&alice_cookie),
        None,
        Some(json!({ "answer": "Ngân sách Q4 là 50 triệu VND.", "resumeDownstream": true })),
    )
    .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    assert_eq!(resp_body["queued"], json!(true));
    assert_eq!(resp_body["downstreamCount"], json!(1));

    // Poll briefly until background dispatch finishes Task 3 and cascades to Task 4.
    let mut t3_done = false;
    let mut t4_done = false;
    for _ in 0..40 {
        let t3 = state
            .repos
            .work
            .find_task(&company_a.id, &task3.id)
            .unwrap()
            .unwrap();
        let t4 = state
            .repos
            .work
            .find_task(&company_a.id, &task4.id)
            .unwrap()
            .unwrap();
        t3_done = t3.status == "done";
        t4_done = t4.status == "done";
        if t3_done && t4_done {
            assert!(t3.result_md.unwrap_or_default().contains("50 triệu VND"));
            assert!(t4.result_md.unwrap_or_default().contains("50 triệu VND"));
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(t3_done, "task3 should finish done after user clarification");
    assert!(
        t4_done,
        "downstream task4 should auto-resume and finish done"
    );

    // Responding to an already-done task must fail with 409 Conflict.
    assert_eq!(
        send(
            &app,
            Method::POST,
            &respond_url,
            Some(&alice_cookie),
            None,
            Some(json!({ "answer": "extra" }))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert!(!recorded_requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn mcp_inbound_tokens_tools_resources_prompts_and_skill_bundle() {
    use std::io::Read as _;

    let state = test_state();
    let app = build_router(state.clone());

    // Confirm migration 0035_mcp_access_tokens is applied.
    let (st, _, status_body) =
        send(&app, Method::GET, "/api/system/status", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    let migrations = status_body["appliedMigrations"].as_array().unwrap();
    assert!(migrations
        .iter()
        .any(|m| m.as_str() == Some("0035_mcp_access_tokens")));

    // Bootstrap owner Alice (Company A), member Bob (Company A), and outsider Carol (Company B).
    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "alice-mcp@example.com".into(),
            password: "secret-password-1".into(),
            name: "Alice".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let bob = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "bob-mcp@example.com".into(),
            password: "secret-password-2".into(),
            name: "Bob".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let carol = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "carol-mcp@example.com".into(),
            password: "secret-password-3".into(),
            name: "Carol".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();

    let login = |email: &'static str, password: &'static str| {
        let app = app.clone();
        async move {
            let (st, cookie, _) = send(
                &app,
                Method::POST,
                "/api/auth/login",
                None,
                None,
                Some(json!({ "email": email, "password": password })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            cookie.expect("login cookie")
        }
    };
    let alice_cookie = login("alice-mcp@example.com", "secret-password-1").await;
    let bob_cookie = login("bob-mcp@example.com", "secret-password-2").await;
    let carol_cookie = login("carol-mcp@example.com", "secret-password-3").await;

    let (st, _, comp_a_res) = send(
        &app,
        Method::POST,
        "/api/companies",
        Some(&alice_cookie),
        None,
        Some(json!({ "name": "Acme MCP Co" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let company_a_id = comp_a_res["company"]["id"].as_str().unwrap().to_string();

    let (st, _, comp_b_res) = send(
        &app,
        Method::POST,
        "/api/companies",
        Some(&carol_cookie),
        None,
        Some(json!({ "name": "Other Tenant Co" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let company_b_id = comp_b_res["company"]["id"].as_str().unwrap().to_string();

    // Add Bob as regular `member` of Company A.
    state
        .repos
        .auth
        .add_membership(&company_a_id, &bob.id, "member")
        .unwrap();
    let _ = (&alice, &carol);

    // Access control on token management: member -> 403, outsider -> 404.
    let tokens_url = format!("/api/companies/{company_a_id}/mcp-tokens");
    assert_eq!(
        send(
            &app,
            Method::POST,
            &tokens_url,
            Some(&bob_cookie),
            None,
            Some(json!({ "name": "Member attempt" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &app,
            Method::GET,
            &tokens_url,
            Some(&carol_cookie),
            None,
            None,
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );

    // Owner Alice creates a read-only token and a full-access token.
    let (st, _, ro_created) = send(
        &app,
        Method::POST,
        &tokens_url,
        Some(&alice_cookie),
        None,
        Some(json!({
            "name": "ReadOnly Monitor",
            "scopes": ["kb:read", "tasks:read"],
            "expiresInDays": 30
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let ro_plain = ro_created["plainToken"].as_str().unwrap().to_string();
    assert!(ro_plain.starts_with("ma_mcp_"));
    let ro_id = ro_created["token"]["id"].as_str().unwrap().to_string();

    let (st, _, full_created) = send(
        &app,
        Method::POST,
        &tokens_url,
        Some(&alice_cookie),
        None,
        Some(json!({ "name": "Full External Agent" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let full_plain = full_created["plainToken"].as_str().unwrap().to_string();
    assert!(full_plain.starts_with("ma_mcp_"));
    let full_id = full_created["token"]["id"].as_str().unwrap().to_string();

    // Listing tokens NEVER exposes plaintext secrets or token hashes.
    let (st, _, listed) = send(
        &app,
        Method::GET,
        &tokens_url,
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let listed_str = listed.to_string();
    assert!(!listed_str.contains(&ro_plain));
    assert!(!listed_str.contains(&full_plain));
    assert_eq!(listed["tokens"].as_array().unwrap().len(), 2);

    // Helper for raw inbound MCP calls.
    let call_mcp = |method: Method, path: &str, token: Option<&str>, body: Option<Value>| {
        let app_clone = app.clone();
        let path = path.to_string();
        let token = token.map(str::to_string);
        async move {
            let mut builder = Request::builder().method(method).uri(&path);
            if let Some(tok) = token {
                builder = builder.header(header::AUTHORIZATION, format!("Bearer {tok}"));
            }
            let req = if let Some(b) = body {
                builder
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(b.to_string()))
                    .unwrap()
            } else {
                builder.body(Body::empty()).unwrap()
            };
            let resp = app_clone.oneshot(req).await.unwrap();
            let status = resp.status();
            let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
            let val = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes).unwrap_or(Value::Null)
            };
            (status, val)
        }
    };

    let mcp_a = format!("/mcp/{company_a_id}");
    let mcp_b = format!("/mcp/{company_b_id}");

    // Unauthenticated or wrong-company token -> 401.
    assert_eq!(
        call_mcp(
            Method::POST,
            &mcp_a,
            None,
            Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call_mcp(
            Method::POST,
            &mcp_b,
            Some(&full_plain),
            Some(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );

    // Streamable HTTP lifecycle: initialize (2025-03-26), notifications/initialized (202), ping, GET (405), DELETE (204).
    let (st, init_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "protocolVersion": "2025-03-26", "capabilities": {}, "clientInfo": { "name": "test", "version": "1.0" } }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(init_res["result"]["protocolVersion"], json!("2025-03-26"));
    assert!(init_res["result"]["capabilities"]["tools"].is_object());
    assert!(init_res["result"]["capabilities"]["resources"].is_object());
    assert!(init_res["result"]["capabilities"]["prompts"].is_object());

    assert_eq!(
        call_mcp(
            Method::POST,
            &mcp_a,
            Some(&full_plain),
            Some(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })),
        )
        .await
        .0,
        StatusCode::ACCEPTED
    );
    let (st, ping_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({ "jsonrpc": "2.0", "id": 2, "method": "ping" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(ping_res["result"], json!({}));
    assert_eq!(
        call_mcp(Method::GET, &mcp_a, Some(&full_plain), None)
            .await
            .0,
        StatusCode::METHOD_NOT_ALLOWED
    );
    assert_eq!(
        call_mcp(Method::DELETE, &mcp_a, Some(&full_plain), None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );

    // Read-only token sees only kb:read + tasks:read tools and is rejected on kb_upsert.
    let (st, ro_tools) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&ro_plain),
        Some(json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/list" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let ro_names: Vec<&str> = ro_tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(ro_names.contains(&"kb_list"));
    assert!(ro_names.contains(&"dashboard_summary"));
    assert!(!ro_names.contains(&"kb_upsert"));
    assert!(!ro_names.contains(&"leader_send_message"));
    assert!(!ro_names.contains(&"task_review"));

    let (st, denied_write) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&ro_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "kb_upsert",
                "arguments": {
                    "category": "00-cong-ty",
                    "title": "Blocked Doc",
                    "content": "Should fail"
                }
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        denied_write["error"].is_object() || denied_write["result"]["isError"] == json!(true),
        "read-only token must be blocked from kb_upsert: {denied_write}"
    );

    // Full-scope token exposes all 26 tools (including 3 GSC tools).
    let (st, full_tools) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/list" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(full_tools["result"]["tools"].as_array().unwrap().len(), 26);

    // Full KB lifecycle via MCP: kb_upsert -> kb_list -> kb_search -> kb_read -> resources/read(marketing://kb/...) -> kb_delete.
    let (st, upsert_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "kb_upsert",
                "arguments": {
                    "category": "00-cong-ty",
                    "path": "00-cong-ty/mcp-brand-guide.md",
                    "title": "MCP Brand Guide",
                    "content": "# Acme Tone\nAlways clear, friendly, and data-backed for B2B SaaS.",
                    "tags": ["brand", "mcp"]
                }
            }
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(upsert_res["result"]["isError"], json!(false));
    let upserted_doc_id = upsert_res["result"]["structuredContent"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (_, kb_list_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": { "name": "kb_list", "arguments": { "category": "00-cong-ty" } }
        })),
    )
    .await;
    assert!(kb_list_res["result"]["structuredContent"]["documents"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["path"] == json!("00-cong-ty/mcp-brand-guide.md")));

    let (_, kb_search_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": { "name": "kb_search", "arguments": { "query": "data-backed B2B SaaS" } }
        })),
    )
    .await;
    assert_eq!(kb_search_res["result"]["isError"], json!(false));

    let (_, kb_read_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": { "name": "kb_read", "arguments": { "path": "00-cong-ty/mcp-brand-guide.md" } }
        })),
    )
    .await;
    assert!(kb_read_res["result"]["structuredContent"]["content"]
        .as_str()
        .unwrap()
        .contains("Acme Tone"));

    let (_, res_kb) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "resources/read",
            "params": { "uri": "marketing://kb/00-cong-ty/mcp-brand-guide.md" }
        })),
    )
    .await;
    assert!(res_kb["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Acme Tone"));

    let (_, kb_del_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": { "name": "kb_delete", "arguments": { "id": upserted_doc_id } }
        })),
    )
    .await;
    assert_eq!(
        kb_del_res["result"]["structuredContent"]["deleted"],
        json!(true)
    );

    // Team, dashboard, conversations, tasks (create task in DB, inspect & approve via MCP).
    let (_, team_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": { "name": "team_list_agents", "arguments": {} }
        })),
    )
    .await;
    assert_eq!(
        team_res["result"]["structuredContent"]["agents"]
            .as_array()
            .unwrap()
            .len(),
        11
    );

    let (_, conv_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 13,
            "method": "tools/call",
            "params": { "name": "conversation_create", "arguments": { "title": "Q4 MCP Campaign", "language": "vi" } }
        })),
    )
    .await;
    let conv_id = conv_res["result"]["structuredContent"]["conversation"]["id"]
        .as_str()
        .unwrap()
        .to_string();

    let (_, conv_list_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 14,
            "method": "tools/call",
            "params": { "name": "conversation_list", "arguments": {} }
        })),
    )
    .await;
    assert!(
        conv_list_res["result"]["structuredContent"]["conversations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["id"] == json!(conv_id))
    );

    let leader_def = state
        .repos
        .team
        .list_agent_defs()
        .unwrap()
        .into_iter()
        .find(|d| d.role == "marketing-leader")
        .unwrap();
    let sample_task = state
        .repos
        .work
        .create_task(ma_db::repos::work::CreateTaskInput {
            company_id: company_a_id.clone(),
            conversation_id: Some(conv_id.clone()),
            parent_task_id: None,
            title: "Review Q4 Landing Copy".to_string(),
            brief_md: "Draft copy for review".to_string(),
            assignee_agent_def_id: Some(leader_def.id.clone()),
            status: Some("review".to_string()),
            priority: 1,
            deadline: None,
            deliverable_spec: None,
        })
        .unwrap();

    let (_, task_get_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 15,
            "method": "tools/call",
            "params": { "name": "task_get", "arguments": { "taskId": sample_task.id } }
        })),
    )
    .await;
    assert_eq!(
        task_get_res["result"]["structuredContent"]["task"]["status"],
        json!("review")
    );

    let (_, task_rev_res) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 16,
            "method": "tools/call",
            "params": { "name": "task_review", "arguments": { "taskId": sample_task.id, "decision": "approve", "note": "Looks great" } }
        })),
    )
    .await;
    assert_eq!(
        task_rev_res["result"]["structuredContent"]["task"]["status"],
        json!("done")
    );

    // Resources (marketing://skill, marketing://status) & Prompts (prompts/list, prompts/get).
    let (_, res_skill) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 17,
            "method": "resources/read",
            "params": { "uri": "marketing://skill" }
        })),
    )
    .await;
    let skill_text = res_skill["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(skill_text.contains("Acme MCP Co"));
    assert!(!skill_text.contains("{{COMPANY_NAME}}"));

    let (_, res_status) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 18,
            "method": "resources/read",
            "params": { "uri": "marketing://status" }
        })),
    )
    .await;
    assert!(res_status["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Acme MCP Co"));

    let (_, prompts_list) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({ "jsonrpc": "2.0", "id": 19, "method": "prompts/list" })),
    )
    .await;
    assert_eq!(
        prompts_list["result"]["prompts"].as_array().unwrap().len(),
        4
    );

    let (_, prompt_get) = call_mcp(
        Method::POST,
        &mcp_a,
        Some(&full_plain),
        Some(json!({
            "jsonrpc": "2.0",
            "id": 20,
            "method": "prompts/get",
            "params": { "name": "marketing_brief", "arguments": { "goal": "Grow B2B leads 2x" } }
        })),
    )
    .await;
    assert!(prompt_get["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap()
        .contains("Grow B2B leads 2x"));

    // Setup JSON, SKILL.md, and SKILL.zip download endpoints (accessible to member Bob as well).
    let (st, _, setup_body) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{company_a_id}/mcp/setup"),
        Some(&bob_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(setup_body["toolCount"], json!(26));
    assert_eq!(setup_body["clientConfigs"].as_array().unwrap().len(), 5);
    assert!(setup_body["skillMd"]
        .as_str()
        .unwrap()
        .contains("Acme MCP Co"));

    let skill_md_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/companies/{company_a_id}/mcp/skill.md"))
        .header(header::COOKIE, &bob_cookie)
        .body(Body::empty())
        .unwrap();
    let skill_md_resp = app.clone().oneshot(skill_md_req).await.unwrap();
    assert_eq!(skill_md_resp.status(), StatusCode::OK);
    let skill_md_bytes = to_bytes(skill_md_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let skill_md_str = String::from_utf8(skill_md_bytes.to_vec()).unwrap();
    assert!(skill_md_str.contains("Acme MCP Co"));
    assert!(!skill_md_str.contains("{{ENDPOINT_URL}}"));

    let skill_zip_req = Request::builder()
        .method(Method::GET)
        .uri(format!("/api/companies/{company_a_id}/mcp/skill.zip"))
        .header(header::COOKIE, &bob_cookie)
        .body(Body::empty())
        .unwrap();
    let skill_zip_resp = app.clone().oneshot(skill_zip_req).await.unwrap();
    assert_eq!(skill_zip_resp.status(), StatusCode::OK);
    let zip_bytes = to_bytes(skill_zip_resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip_bytes.to_vec())).unwrap();
    assert_eq!(archive.len(), 2);
    let mut zipped_skill = String::new();
    archive
        .by_name("marketing-agent-mcp/SKILL.md")
        .unwrap()
        .read_to_string(&mut zipped_skill)
        .unwrap();
    assert!(zipped_skill.contains("Acme MCP Co"));
    assert!(!zipped_skill.contains("{{COMPANY_ID}}"));
    let mut zipped_ref = String::new();
    archive
        .by_name("marketing-agent-mcp/references/tools-reference.md")
        .unwrap()
        .read_to_string(&mut zipped_ref)
        .unwrap();
    assert!(zipped_ref.contains("office_dispatch_task"));

    // Revoking full token immediately causes 401 Unauthorized on /mcp/{company_a_id}.
    let (st, _, _) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{company_a_id}/mcp-tokens/{full_id}/revoke"),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(
        call_mcp(
            Method::POST,
            &mcp_a,
            Some(&full_plain),
            Some(json!({ "jsonrpc": "2.0", "id": 21, "method": "ping" }))
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );

    // Deleting read-only token removes it cleanly.
    let (st, _, _) = send(
        &app,
        Method::DELETE,
        &format!("/api/companies/{company_a_id}/mcp-tokens/{ro_id}"),
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let (_, _, listed_after) = send(
        &app,
        Method::GET,
        &tokens_url,
        Some(&alice_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(listed_after["tokens"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn gsc_oauth_refresh_multi_project_sync_opportunities_inspect_kb_and_mcp() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    let state = test_state();
    let app = build_router(state.clone());

    // Verify migration 0036_gsc_properties_and_snapshots is applied.
    let (st, _, status_body) =
        send(&app, Method::GET, "/api/system/status", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert!(status_body["appliedMigrations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|m| m.as_str() == Some("0036_gsc_properties_and_snapshots")));

    // Spin up an offline mock Google OAuth + Search Console API server on an ephemeral local port.
    let refresh_hits = Arc::new(AtomicUsize::new(0));
    let refresh_hits_srv = refresh_hits.clone();

    let mock_google = axum::Router::new()
        .route(
            "/oauth2/token",
            axum::routing::post(move || {
                let hits = refresh_hits_srv.clone();
                async move {
                    hits.fetch_add(1, Ordering::SeqCst);
                    axum::Json(json!({
                        "access_token": "fresh-gsc-access-token",
                        "expires_in": 3600,
                        "token_type": "Bearer"
                    }))
                }
            }),
        )
        .route(
            "/webmasters/v3/sites",
            axum::routing::get(|headers: axum::http::HeaderMap| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth != "Bearer fresh-gsc-access-token" {
                    return (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({ "error": { "message": "Token expired" } })),
                    );
                }
                (
                    StatusCode::OK,
                    axum::Json(json!({
                        "siteEntry": [
                            { "siteUrl": "sc-domain:acme.vn", "permissionLevel": "siteOwner" },
                            { "siteUrl": "https://blog.acme.vn/", "permissionLevel": "siteFullUser" },
                            { "siteUrl": "https://unverified.acme.vn/", "permissionLevel": "siteUnverifiedUser" }
                        ]
                    })),
                )
            }),
        )
        .route(
            "/webmasters/v3/sites/{site}/searchAnalytics/query",
            axum::routing::post(|headers: axum::http::HeaderMap, axum::Json(body): axum::Json<Value>| async move {
                let auth = headers
                    .get(header::AUTHORIZATION)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or("");
                if auth != "Bearer fresh-gsc-access-token" {
                    return (
                        StatusCode::UNAUTHORIZED,
                        axum::Json(json!({ "error": { "message": "Unauthorized" } })),
                    );
                }
                let dims: Vec<&str> = body
                    .get("dimensions")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let start = body.get("startDate").and_then(Value::as_str).unwrap_or("");
                let (cur_start, _, _, _) =
                    ma_tools::gsc::compute_comparison_windows(chrono::Utc::now().date_naive(), 28);
                let is_current = start == cur_start;

                let rows = match dims.as_slice() {
                    ["date"] => {
                        if is_current {
                            json!([
                                { "keys": [cur_start], "clicks": 80, "impressions": 2000, "ctr": 0.04, "position": 6.5 }
                            ])
                        } else {
                            json!([
                                { "keys": [start], "clicks": 60, "impressions": 1600, "ctr": 0.0375, "position": 7.5 }
                            ])
                        }
                    }
                    ["query"] => {
                        if is_current {
                            json!([
                                // Striking distance (pos 7.2, 400 imp)
                                { "keys": ["crm cho spa"], "clicks": 14, "impressions": 400, "ctr": 0.035, "position": 7.2 },
                                // Content gap (pos 17.5, 350 imp, landing on homepage)
                                { "keys": ["bang gia phan mem spa"], "clicks": 3, "impressions": 350, "ctr": 0.0085, "position": 17.5 }
                            ])
                        } else {
                            json!([
                                { "keys": ["crm cho spa"], "clicks": 10, "impressions": 300, "ctr": 0.033, "position": 8.4 },
                                { "keys": ["bang gia phan mem spa"], "clicks": 2, "impressions": 250, "ctr": 0.008, "position": 19.0 }
                            ])
                        }
                    }
                    ["page"] => {
                        if is_current {
                            json!([
                                // Low CTR at pos 2.4 (2% < 8%) AND content decay (50 -> 20 clicks)
                                { "keys": ["https://acme.vn/crm-spa"], "clicks": 20, "impressions": 1000, "ctr": 0.02, "position": 2.4 },
                                { "keys": ["https://acme.vn/"], "clicks": 15, "impressions": 500, "ctr": 0.03, "position": 14.0 }
                            ])
                        } else {
                            json!([
                                { "keys": ["https://acme.vn/crm-spa"], "clicks": 50, "impressions": 1100, "ctr": 0.045, "position": 1.9 },
                                { "keys": ["https://acme.vn/"], "clicks": 14, "impressions": 450, "ctr": 0.031, "position": 14.5 }
                            ])
                        }
                    }
                    ["query", "page"] => {
                        json!([
                            { "keys": ["crm cho spa", "https://acme.vn/crm-spa"], "clicks": 14, "impressions": 400, "ctr": 0.035, "position": 7.2 },
                            { "keys": ["bang gia phan mem spa", "https://acme.vn/"], "clicks": 3, "impressions": 350, "ctr": 0.0085, "position": 17.5 },
                            // Cannibalization: same query split across 2 URLs
                            { "keys": ["phan mem quan ly spa", "https://acme.vn/crm-spa"], "clicks": 12, "impressions": 300, "ctr": 0.04, "position": 6.0 },
                            { "keys": ["phan mem quan ly spa", "https://acme.vn/blog/spa-app"], "clicks": 7, "impressions": 200, "ctr": 0.035, "position": 8.0 }
                        ])
                    }
                    ["device"] => {
                        json!([
                            { "keys": ["MOBILE"], "clicks": 50, "impressions": 1300, "ctr": 0.038, "position": 6.4 },
                            { "keys": ["DESKTOP"], "clicks": 30, "impressions": 700, "ctr": 0.042, "position": 6.8 }
                        ])
                    }
                    _ => json!([]),
                };
                (StatusCode::OK, axum::Json(json!({ "rows": rows })))
            }),
        )
        .route(
            "/v1/urlInspection/index:inspect",
            axum::routing::post(|axum::Json(body): axum::Json<Value>| async move {
                let inspected = body.get("inspectionUrl").and_then(Value::as_str).unwrap_or("");
                (
                    StatusCode::OK,
                    axum::Json(json!({
                        "inspectionResult": {
                            "inspectionResultLink": "https://search.google.com/search-console/inspect",
                            "indexStatusResult": {
                                "verdict": "PASS",
                                "coverageState": "Submitted and indexed",
                                "indexingState": "INDEXING_ALLOWED",
                                "robotsTxtState": "ALLOWED",
                                "pageFetchState": "SUCCESSFUL",
                                "googleCanonical": inspected,
                                "userCanonical": inspected,
                                "lastCrawlTime": "2026-12-15T10:00:00Z",
                                "crawledAs": "MOBILE"
                            },
                            "mobileUsabilityResult": { "verdict": "PASS" }
                        }
                    })),
                )
            }),
        );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_google).await;
    });
    let mock_base = format!("http://{addr}");
    std::env::set_var("GSC_API_BASE_URL", &mock_base);
    std::env::set_var("GSC_OAUTH_TOKEN_URL", format!("{mock_base}/oauth2/token"));

    // Create owner Alice (Company A), member Bob (Company A), and outsider Carol (Company B).
    let alice = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "alice-gsc@example.com".into(),
            password: "secret-password-1".into(),
            name: "Alice GSC".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let bob = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "bob-gsc@example.com".into(),
            password: "secret-password-2".into(),
            name: "Bob GSC".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let _carol = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "carol-gsc@example.com".into(),
            password: "secret-password-3".into(),
            name: "Carol GSC".into(),
            is_admin: false,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();

    let login = |email: &'static str, password: &'static str| {
        let app = app.clone();
        async move {
            let (st, cookie, _) = send(
                &app,
                Method::POST,
                "/api/auth/login",
                None,
                None,
                Some(json!({ "email": email, "password": password })),
            )
            .await;
            assert_eq!(st, StatusCode::OK);
            cookie.expect("cookie")
        }
    };
    let alice_cookie = login("alice-gsc@example.com", "secret-password-1").await;
    let bob_cookie = login("bob-gsc@example.com", "secret-password-2").await;
    let carol_cookie = login("carol-gsc@example.com", "secret-password-3").await;

    let (st, _, comp_res) = send(
        &app,
        Method::POST,
        "/api/companies",
        Some(&alice_cookie),
        None,
        Some(json!({ "name": "Acme GSC Co" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let cid = comp_res["company"]["id"].as_str().unwrap().to_string();
    state
        .repos
        .auth
        .add_membership(&cid, &bob.id, "member")
        .unwrap();

    // Seed a matching WordPress site so adding `sc-domain:acme.vn` auto-links it.
    let wp_site = state
        .repos
        .wordpress
        .create_site(
            &cid,
            "Acme WP Prod",
            "https://www.acme.vn",
            "production",
            "wpadmin",
            "app-pass-123",
            None,
            None,
        )
        .unwrap();

    // Seed OAuth integration with an EXPIRED access token to prove auto-refresh works end-to-end.
    state
        .repos
        .accounting
        .upsert_integration(
            &cid,
            "google-search-console",
            "Google Search Console",
            &json!({
                "authMode": "oauth",
                "clientId": "test-client-id",
                "clientSecret": "test-client-secret",
                "accessToken": "expired-token",
                "refreshToken": "valid-refresh-token"
            }),
            "connected",
        )
        .unwrap();

    // Tenant anti-enumeration (outsider -> 404) and RBAC (member -> 403 on write).
    assert_eq!(
        send(
            &app,
            Method::GET,
            &format!("/api/companies/{cid}/gsc/status"),
            Some(&carol_cookie),
            None,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("/api/companies/{cid}/gsc/properties"),
            Some(&bob_cookie),
            None,
            Some(json!({ "siteUrl": "sc-domain:acme.vn" })),
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Invalid Service Account JSON is rejected cleanly with 400.
    assert_eq!(
        send(
            &app,
            Method::POST,
            &format!("/api/companies/{cid}/gsc/service-account"),
            Some(&alice_cookie),
            None,
            Some(json!({ "serviceAccountJson": "{\"type\":\"service_account\",\"client_email\":\"x@y.com\",\"private_key\":\"bad\"}" })),
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );

    // Discover properties: expired token triggers 401 -> automatic refresh -> returns 2 verified sites (skips unverified).
    let (st, _, disc) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties/discover"),
        Some(&alice_cookie),
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(refresh_hits.load(Ordering::SeqCst), 1);
    let disc_sites = disc["sites"].as_array().unwrap();
    assert_eq!(disc_sites.len(), 2);

    // Bind 2 properties (multi-project!) and verify auto-link to matching WordPress site.
    let (st, _, p1_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties"),
        Some(&alice_cookie),
        None,
        Some(json!({ "siteUrl": "sc-domain:acme.vn", "label": "Acme Main", "permissionLevel": "siteOwner" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let p1_id = p1_res["property"]["id"].as_str().unwrap().to_string();
    assert_eq!(p1_res["property"]["isDefault"], json!(true));
    assert_eq!(p1_res["property"]["wordpressSiteId"], json!(wp_site.id));

    let (st, _, p2_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties"),
        Some(&alice_cookie),
        None,
        Some(json!({ "siteUrl": "https://blog.acme.vn/", "label": "Acme Blog" })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(p2_res["property"]["isDefault"], json!(false));

    // Sync 28d snapshot as regular member Bob -> computes 2-period KPIs & all 5 SEO opportunity types!
    let (st, _, sync_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties/{p1_id}/sync"),
        Some(&bob_cookie),
        None,
        Some(json!({ "rangeDays": 28 })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let snap = &sync_res["snapshot"];
    assert_eq!(snap["summary"]["clicks"], json!(80.0));
    assert_eq!(snap["summary"]["prevClicks"], json!(60.0));
    let opp_kinds: Vec<&str> = snap["opportunities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|o| o["kind"].as_str())
        .collect();
    assert!(opp_kinds.contains(&"striking_distance"));
    assert!(opp_kinds.contains(&"low_ctr"));
    assert!(opp_kinds.contains(&"content_decay"));
    assert!(opp_kinds.contains(&"content_gap"));
    assert!(opp_kinds.contains(&"cannibalization"));

    // Cached analytics endpoint returns the synced snapshot.
    let (st, _, analytics_res) = send(
        &app,
        Method::GET,
        &format!("/api/companies/{cid}/gsc/properties/{p1_id}/analytics?rangeDays=28"),
        Some(&bob_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(analytics_res["snapshot"]["summary"]["clicks"], json!(80.0));

    // URL Inspection API returns live PASS verdict.
    let (st, _, insp_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties/{p1_id}/inspect-url"),
        Some(&bob_cookie),
        None,
        Some(json!({ "url": "https://acme.vn/crm-spa" })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(insp_res["inspection"]["verdict"], json!("PASS"));
    assert_eq!(
        insp_res["inspection"]["googleCanonical"],
        json!("https://acme.vn/crm-spa")
    );

    // Export GSC report to Knowledge Base (40-du-lieu).
    let (st, _, kb_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/gsc/properties/{p1_id}/export-kb"),
        Some(&bob_cookie),
        None,
        Some(json!({ "rangeDays": 28 })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(kb_res["document"]["category"], json!("40-du-lieu"));
    assert!(kb_res["document"]["path"]
        .as_str()
        .unwrap()
        .starts_with("40-du-lieu/gsc-"));

    // Real agent tools (`gsc_query`, `gsc_inspect_url`, `gsc_opportunities`) work for `seo-technical`.
    let seo_agent = state
        .repos
        .team
        .resolve_agent(&cid, "seo-technical")
        .unwrap();
    let tool_ctx = ma_tools::ToolContext {
        company_id: cid.clone(),
        actor_user_id: Some(alice.id.clone()),
        agent: seo_agent,
        task_id: None,
        conversation_id: None,
    };
    let q_out = state
        .tools
        .execute("gsc_query", &json!({ "dimensions": ["query"] }), &tool_ctx)
        .await;
    assert!(!q_out.is_error, "gsc_query failed: {}", q_out.content);
    assert!(q_out.content.contains("crm cho spa"));

    let i_out = state
        .tools
        .execute(
            "gsc_inspect_url",
            &json!({ "url": "https://acme.vn/crm-spa" }),
            &tool_ctx,
        )
        .await;
    assert!(!i_out.is_error, "gsc_inspect_url failed: {}", i_out.content);
    assert!(i_out.content.contains("PASS"));

    let o_out = state
        .tools
        .execute("gsc_opportunities", &json!({ "rangeDays": 28 }), &tool_ctx)
        .await;
    assert!(
        !o_out.is_error,
        "gsc_opportunities failed: {}",
        o_out.content
    );
    assert!(o_out.content.contains("striking_distance"));

    // External agents via Inbound MCP can list properties, query GSC, and inspect opportunities.
    let (_, _, tok_res) = send(
        &app,
        Method::POST,
        &format!("/api/companies/{cid}/mcp-tokens"),
        Some(&alice_cookie),
        None,
        Some(json!({ "name": "GSC MCP Reader", "scopes": ["tasks:read"] })),
    )
    .await;
    let plain_tok = tok_res["plainToken"].as_str().unwrap().to_string();

    for (id, tool_name, args) in [
        (1, "gsc_list_properties", json!({})),
        (2, "gsc_query", json!({ "dimensions": ["query"] })),
        (3, "gsc_opportunities", json!({ "rangeDays": 28 })),
    ] {
        let req = Request::builder()
            .method(Method::POST)
            .uri(format!("/mcp/{cid}"))
            .header(header::AUTHORIZATION, format!("Bearer {plain_tok}"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "method": "tools/call",
                    "params": { "name": tool_name, "arguments": args }
                })
                .to_string(),
            ))
            .unwrap();
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::OK);
        let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
        let val: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            val["result"]["isError"],
            json!(false),
            "MCP {tool_name} failed: {val}"
        );
    }

    std::env::remove_var("GSC_API_BASE_URL");
    std::env::remove_var("GSC_OAUTH_TOKEN_URL");
}

#[tokio::test]
async fn production_proxy_rate_limit_csrf_error_masking_and_static_spa() {
    use axum::extract::ConnectInfo;
    use axum::routing::get;
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    let tmp_dir = std::env::temp_dir().join(format!("ma-prod-test-{}", ma_core::new_id()));
    let web_dist = tmp_dir.join("web-dist");
    std::fs::create_dir_all(web_dist.join("assets")).unwrap();
    std::fs::write(
        web_dist.join("index.html"),
        "<!doctype html><html><head><script src=\"/theme-init.js\"></script></head><body>ok</body></html>",
    )
    .unwrap();
    std::fs::write(
        web_dist.join("theme-init.js"),
        "(function(){document.documentElement.setAttribute('data-theme','dark')})()",
    )
    .unwrap();
    std::fs::write(web_dist.join("assets/app.js.map"), "{\"version\":3}").unwrap();

    // Weak placeholder APP_SECRET must be rejected in production mode.
    let weak_cfg = ServerConfig::load(ConfigOverrides {
        is_production: Some(true),
        app_secret: Some("doi-thanh-mot-chuoi-ngau-nhien-dai-it-nhat-32-ky-tu".to_string()),
        database_path: Some(":memory:".to_string()),
        ..Default::default()
    });
    assert!(weak_cfg.is_err());

    let cfg = ServerConfig::load(ConfigOverrides {
        host: Some("0.0.0.0".to_string()),
        port: Some(0),
        database_path: Some(tmp_dir.join("prod.db").to_string_lossy().to_string()),
        companies_root: Some(tmp_dir.join("company-files")),
        kb_root: Some(tmp_dir.join("companies")),
        web_dist: Some(Some(web_dist.clone())),
        app_secret: Some(
            "9f3a8c1e7b2d4056a1f9c8e2b7d4036e91c4a2f8e7d6b50123456789abcdef01".to_string(),
        ),
        is_production: Some(true),
        trust_proxy_headers: Some(true),
        public_base_url: Some(Some("https://agent.example.com".to_string())),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        ..Default::default()
    })
    .expect("load production config");

    let state = AppState::build(cfg).expect("build production AppState");
    assert!(tmp_dir.join("company-files").is_dir());
    assert!(tmp_dir.join("companies").is_dir());

    let app = build_router(state.clone());

    // 1. Static SPA serves index.html + /theme-init.js with CSP & HSTS, and blocks .map in prod.
    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .contains_key(header::STRICT_TRANSPORT_SECURITY));
    assert!(resp.headers().contains_key(header::CONTENT_SECURITY_POLICY));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/theme-init.js")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    assert!(resp
        .headers()
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("javascript"));

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/assets/app.js.map")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::NOT_FOUND);

    // 2. Behind private Traefik peer, CSRF accepts X-Forwarded-Host and sets Secure cookie.
    let mut reg_req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/register")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, "https://agent.example.com")
        .header(header::HOST, "marketing-agent:3000")
        .header("x-forwarded-host", "agent.example.com:443")
        .header("x-forwarded-for", "203.0.113.10")
        .body(Body::from(
            json!({
                "email": "prod-user@example.com",
                "password": "StrongPassword!2026",
                "name": "Prod User"
            })
            .to_string(),
        ))
        .unwrap();
    reg_req.extensions_mut().insert(ConnectInfo(SocketAddr::new(
        IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
        51234,
    )));
    let resp = app.clone().oneshot(reg_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::CREATED);
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(set_cookie.contains("; Secure"));

    // Cross-origin attacker is blocked with 403 even with trusted proxy headers.
    let evil_req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, "https://evil.example.com")
        .header(header::HOST, "agent.example.com:443")
        .body(Body::from(
            json!({ "email": "prod-user@example.com", "password": "wrong" }).to_string(),
        ))
        .unwrap();
    let resp = app.clone().oneshot(evil_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::FORBIDDEN);

    // 3. Rate limiter behind Traefik isolates distinct client IPs via X-Forwarded-For.
    for i in 0..20 {
        let mut req = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-forwarded-for", "203.0.113.10")
            .body(Body::from(
                json!({ "email": format!("user-{i}@example.com"), "password": "wrong-password-123" })
                    .to_string(),
            ))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51235,
        )));
        let resp = app.clone().oneshot(req).await.unwrap();
        assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);
    }

    // 21st request from IP A is rate-limited (429).
    let mut blocked_req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", "203.0.113.10")
        .body(Body::from(
            json!({ "email": "another@example.com", "password": "wrong-password-123" }).to_string(),
        ))
        .unwrap();
    blocked_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51236,
        )));
    let resp = app.clone().oneshot(blocked_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::TOO_MANY_REQUESTS);

    // Different user IP B behind the SAME Traefik IP is NOT blocked (receives 401, not 429).
    let mut other_ip_req = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(header::CONTENT_TYPE, "application/json")
        .header("x-forwarded-for", "203.0.113.99")
        .body(Body::from(
            json!({ "email": "other@example.com", "password": "wrong-password-123" }).to_string(),
        ))
        .unwrap();
    other_ip_req
        .extensions_mut()
        .insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::new(172, 18, 0, 2)),
            51237,
        )));
    let resp = app.clone().oneshot(other_ip_req).await.unwrap();
    assert_eq!(resp.status(), StatusCode::UNAUTHORIZED);

    // 4. Production security middleware masks internal 500 error details.
    let boom_router = axum::Router::new()
        .route(
            "/boom",
            get(|| async {
                Result::<(), ma_server::http::ApiError>::Err(
                    ma_server::http::ApiError::with_locale(
                        ma_core::AppError::internal("SQLite secret path /data/internal.db failed")
                            .with_details(json!({ "sql": "SELECT * FROM secrets" })),
                        ma_core::Locale::En,
                    ),
                )
            }),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ma_server::http::middleware::security_headers_middleware,
        ));
    let boom_resp = boom_router
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/boom")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(boom_resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let boom_body: Value =
        serde_json::from_slice(&to_bytes(boom_resp.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(boom_body["error"]["code"], json!("internal"));
    assert_eq!(
        boom_body["error"]["message"],
        json!("System error. Please try again.")
    );
    assert!(boom_body["error"].get("details").is_none());

    // 4b. Security middleware sets anti-buffering headers on SSE responses for Cloudflare Tunnel.
    let sse_router = axum::Router::new()
        .route(
            "/sse-check",
            get(|| async {
                axum::response::sse::Sse::new(futures_util::stream::empty::<
                    Result<axum::response::sse::Event, std::convert::Infallible>,
                >())
            }),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ma_server::http::middleware::security_headers_middleware,
        ));
    let sse_resp = sse_router
        .oneshot(
            Request::builder()
                .method(Method::GET)
                .uri("/sse-check")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    assert_eq!(
        sse_resp
            .headers()
            .get("x-accel-buffering")
            .and_then(|v| v.to_str().ok()),
        Some("no")
    );
    assert_eq!(
        sse_resp
            .headers()
            .get(header::CACHE_CONTROL)
            .and_then(|v| v.to_str().ok()),
        Some("no-cache, no-transform")
    );

    // 5. WAL checkpoint on file-backed DB completes cleanly.
    state
        .repos
        .db
        .checkpoint_truncate()
        .expect("checkpoint production db");
    drop(state);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}
