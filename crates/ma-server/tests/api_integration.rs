//! End-to-end HTTP integration tests exercising the full Axum router, account-access
//! middleware, tenant anti-enumeration, daily-reports removal, and all major API domains.

use std::path::PathBuf;

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use ma_core::{ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_server::state::AppState;
use ma_server::build_router;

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
    let set_cookie = resp
        .headers()
        .get(header::SET_COOKIE)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.split(';').next().unwrap_or("").to_string());
    let bytes = to_bytes(resp.into_body(), usize::MAX).await.unwrap();
    let val = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).to_string()))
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

    let (st, _, status_body) = send(&app, Method::GET, "/api/system/status", None, None, None).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(status_body["ready"], json!(true));
    assert_eq!(status_body["catalog"]["agentDefs"], json!(11));
    assert_eq!(status_body["catalog"]["skills"], json!(38));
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
    assert_eq!(err_body["error"]["messageKey"], json!("errors.auth.accountPending"));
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
    assert!(team["availableSkills"].as_array().unwrap().len() >= 38);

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
    assert!(prov["provider"]["apiKeyHint"].as_str().unwrap().ends_with("9999"));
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

    // Workforce employee isolation check (kept intact).
    let (st, _, emp_res) = send(
        &app,
        Method::POST,
        "/api/workforce/employees",
        Some(&cookie),
        None,
        Some(json!({
            "name": "Designer Minh",
            "email": "designer@acme.test",
            "password": "temp-password-1234",
            "companyIds": [cid]
        })),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(emp_res["employee"]["mustChangePassword"], json!(true));
    assert_eq!(emp_res["employee"]["approvalStatus"], json!("pending"));
    let emp_id = emp_res["employee"]["id"].as_str().unwrap().to_string();

    // Approve the employee account (matching the admin approval workflow).
    let admin = state
        .repos
        .auth
        .create_user(ma_db::repos::auth::CreateUserInput {
            email: "sysadmin@acme.test".into(),
            password: "admin-password-1234".into(),
            name: "SysAdmin".into(),
            is_admin: true,
            approval_status: "approved".into(),
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    state.repos.auth.approve_user(&admin.id, &emp_id).unwrap();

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
    assert_eq!(st, StatusCode::OK);
    let emp_cookie = emp_cookie.unwrap();

    // Must change password before accessing workforce routes.
    let (st, _, _) = send(
        &app,
        Method::GET,
        "/api/workforce/tasks",
        Some(&emp_cookie),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Change password -> gets new session cookie -> allowed on /api/workforce/tasks, blocked on /api/companies.
    let (st, emp_cookie2, _) = send(
        &app,
        Method::POST,
        "/api/auth/change-password",
        Some(&emp_cookie),
        None,
        Some(json!({
            "currentPassword": "temp-password-1234",
            "newPassword": "new-strong-password-5678"
        })),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let emp_cookie2 = emp_cookie2.unwrap();

    let (st, _, _) = send(
        &app,
        Method::GET,
        "/api/workforce/tasks",
        Some(&emp_cookie2),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    let (st, _, _) = send(
        &app,
        Method::GET,
        "/api/companies",
        Some(&emp_cookie2),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::FORBIDDEN);

    // Clean up temporary directory.
    let _ = std::fs::remove_dir_all(PathBuf::from(state.config.companies_root.parent().unwrap()));
}
