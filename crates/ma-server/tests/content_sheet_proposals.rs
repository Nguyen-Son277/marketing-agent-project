//! Offline end-to-end HTTP integration tests for AI-proposed, approval-gated
//! Google Sheets editing on the SEO Content Plan:
//! - Agent tool `content_tracker_propose_edit` (`update_cells` & `append_row`)
//! - `GET /api/companies/{id}/content-proposals`
//! - `POST /api/companies/{id}/content-proposals/{proposal_id}/approve` (with conflict guard + force + auto-refresh)
//! - `POST /api/companies/{id}/content-proposals/{proposal_id}/rollback` (restores beforeValue + auto-refresh)
//! - `POST /api/companies/{id}/content-proposals/{proposal_id}/reject`
//! - Viewer `403` and cross-tenant `404` isolation.

use std::sync::{Arc, Mutex};

use axum::body::{to_bytes, Body};
use axum::extract::State as AxumState;
use axum::http::{header, Method, Request, StatusCode};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tower::ServiceExt;

use ma_core::{new_id, now_iso, ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_db::repos::auth::CreateUserInput;
use ma_db::repos::content::Source;
use ma_server::build_router;
use ma_server::state::AppState;
use ma_tools::ToolContext;

#[derive(Clone)]
struct MockSheetsState {
    rows: Arc<Mutex<Vec<Vec<String>>>>,
    last_input_options: Arc<Mutex<Vec<String>>>,
}

async fn mock_get_sheet(AxumState(st): AxumState<MockSheetsState>) -> Json<Value> {
    let rows = st.rows.lock().unwrap().clone();
    let row_data: Vec<Value> = rows
        .iter()
        .map(|cells| {
            let values: Vec<Value> = cells
                .iter()
                .map(|c| json!({ "formattedValue": c }))
                .collect();
            json!({ "values": values })
        })
        .collect();
    Json(json!({
        "sheets": [
            {
                "properties": { "title": "Blog Master", "sheetId": 0, "hidden": false },
                "data": [{ "rowData": row_data }]
            }
        ]
    }))
}

async fn mock_batch_update(
    AxumState(st): AxumState<MockSheetsState>,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let opt = body
        .get("valueInputOption")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    st.last_input_options.lock().unwrap().push(opt);

    let mut rows = st.rows.lock().unwrap();
    let mut updated_cells = 0usize;
    if let Some(entries) = body.get("data").and_then(Value::as_array) {
        for entry in entries {
            let range = entry.get("range").and_then(Value::as_str).unwrap_or("");
            let cell_part = range.split('!').nth(1).unwrap_or("");
            let col_letters: String = cell_part
                .chars()
                .take_while(|c| c.is_ascii_alphabetic())
                .collect();
            let row_str: String = cell_part
                .chars()
                .skip_while(|c| c.is_ascii_alphabetic())
                .collect();
            let row_num: usize = row_str.parse().unwrap_or(0);
            let mut col_idx: usize = 0;
            for ch in col_letters.chars() {
                col_idx = col_idx * 26 + ((ch.to_ascii_uppercase() as u8 - b'A') as usize + 1);
            }
            if row_num >= 1 && col_idx >= 1 {
                let r = row_num - 1;
                let c = col_idx - 1;
                if r >= rows.len() {
                    rows.resize(r + 1, Vec::new());
                }
                if c >= rows[r].len() {
                    rows[r].resize(c + 1, String::new());
                }
                let val = entry["values"][0][0]
                    .as_str()
                    .unwrap_or_default()
                    .to_string();
                rows[r][c] = val;
                updated_cells += 1;
            }
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "totalUpdatedCells": updated_cells })),
    )
}

async fn mock_append(
    AxumState(st): AxumState<MockSheetsState>,
    axum::extract::RawQuery(raw_query): axum::extract::RawQuery,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    let q = raw_query.unwrap_or_default();
    if q.contains("valueInputOption=RAW") {
        st.last_input_options
            .lock()
            .unwrap()
            .push("RAW".to_string());
    }
    let mut rows = st.rows.lock().unwrap();
    let mut appended = 0usize;
    if let Some(values) = body.get("values").and_then(Value::as_array) {
        for row in values {
            if let Some(arr) = row.as_array() {
                rows.push(
                    arr.iter()
                        .map(|v| v.as_str().unwrap_or_default().to_string())
                        .collect(),
                );
                appended += 1;
            }
        }
    }
    (
        StatusCode::OK,
        Json(json!({ "updates": { "updatedRows": appended } })),
    )
}

async fn start_mock_sheets_server(initial_rows: Vec<Vec<String>>) -> (String, MockSheetsState) {
    let mock_state = MockSheetsState {
        rows: Arc::new(Mutex::new(initial_rows)),
        last_input_options: Arc::new(Mutex::new(Vec::new())),
    };
    let router = Router::new()
        .route("/v4/spreadsheets/{sheet_id}", get(mock_get_sheet))
        .route(
            "/v4/spreadsheets/{sheet_id}/values:batchUpdate",
            post(mock_batch_update),
        )
        .route(
            "/v4/spreadsheets/{sheet_id}/values/{range}",
            post(mock_append),
        )
        .with_state(mock_state.clone());
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    (format!("http://{addr}"), mock_state)
}

async fn send_json(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, cookie)
        .header(header::ACCEPT_LANGUAGE, "vi");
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
    let bytes = to_bytes(resp.into_body(), 4 * 1024 * 1024).await.unwrap();
    let json = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, json)
}

fn create_user_and_session(state: &AppState, email: &str, name: &str) -> (String, String) {
    let user = state
        .repos
        .auth
        .create_user(CreateUserInput {
            email: email.to_string(),
            password: "strong-password-123".to_string(),
            name: name.to_string(),
            is_admin: false,
            approval_status: "approved".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .unwrap();
    let sess = state.repos.auth.create_session(&user.id, 14).unwrap();
    (user.id, format!("ma_session={}", sess.token))
}

#[tokio::test]
async fn sheet_proposal_full_lifecycle_auto_refresh_conflict_rollback_and_isolation() {
    let dir = std::env::temp_dir().join(format!("ma-sheet-prop-{}", new_id()));
    std::fs::create_dir_all(&dir).unwrap();

    let (mock_url, mock_sheets) = start_mock_sheets_server(vec![
        vec![
            "Post ID".into(),
            "Tiêu đề".into(),
            "Từ khóa chính".into(),
            "Trạng thái".into(),
        ],
        vec![
            "P-01".into(),
            "Giải pháp CRM cho Spa".into(),
            "crm spa".into(),
            "Planned".into(),
        ],
    ])
    .await;

    let config = ServerConfig::load(ConfigOverrides {
        database_path: Some(dir.join("test.sqlite").to_string_lossy().into_owned()),
        companies_root: Some(dir.join("companies")),
        kb_root: Some(dir.join("kb")),
        app_secret: Some("integration-test-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        ..Default::default()
    })
    .unwrap();

    let mut state = AppState::build(config).unwrap();
    state.client = reqwest::Client::new();
    state.sheets_api_base = Some(mock_url);
    let app = build_router(state.clone());

    let (owner_id, owner_cookie) = create_user_and_session(&state, "owner@acme.test", "Owner");
    let company = state.repos.auth.create_company("Acme", &owner_id).unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();

    let (viewer_id, viewer_cookie) = create_user_and_session(&state, "viewer@acme.test", "Viewer");
    state
        .repos
        .auth
        .add_membership(&company.id, &viewer_id, "viewer")
        .unwrap();

    let (other_uid, other_cookie) = create_user_and_session(&state, "owner@other.test", "Other");
    let other_company = state
        .repos
        .auth
        .create_company("OtherCo", &other_uid)
        .unwrap();
    ma_seed::provision_company_defaults(&state.repos, &other_company.id).unwrap();

    // Seed connected content source matching mock sheet.
    let initial_snapshot = json!([
        {
            "name": "Blog Master",
            "gid": "0",
            "headers": ["Post ID", "Tiêu đề", "Từ khóa chính", "Trạng thái"],
            "rows": [
                { "number": 2, "cells": ["P-01", "Giải pháp CRM cho Spa", "crm spa", "Planned"] }
            ]
        }
    ])
    .to_string();
    let src = Source {
        id: "src-seo-1".into(),
        website: "acme.vn".into(),
        sheet_id: "sheet-mock-1".into(),
        tab: "Blog Master".into(),
        kind: "post".into(),
        mapping: [
            ("id".into(), "Post ID".into()),
            ("title".into(), "Tiêu đề".into()),
            ("keyword".into(), "Từ khóa chính".into()),
            ("status".into(), "Trạng thái".into()),
        ]
        .into(),
        updated: now_iso(),
        ymyl: false,
    };
    state
        .repos
        .add_content_source(&company.id, &src, &initial_snapshot)
        .unwrap();

    let conv = state
        .repos
        .work
        .create_conversation(&company.id, &owner_id, "Sửa kế hoạch SEO", "vi")
        .unwrap();

    // 1. Leader executes `content_tracker_propose_edit` through ToolRegistry (verifying default grant).
    let leader = state
        .repos
        .team
        .resolve_agent(&company.id, "marketing-leader")
        .unwrap();
    assert!(leader
        .tool_names
        .iter()
        .any(|t| t == "content_tracker_propose_edit"));

    let ctx = ToolContext {
        company_id: company.id.clone(),
        actor_user_id: Some(owner_id.clone()),
        agent: leader.clone(),
        task_id: None,
        conversation_id: Some(conv.id.clone()),
    };
    let tool_out = state
        .tools
        .execute(
            "content_tracker_propose_edit",
            &json!({
                "sourceId": "src-seo-1",
                "operation": "update_cells",
                "summary": "Cập nhật trạng thái bài P-01 sang Writing",
                "reason": "Chủ dự án xác nhận ưu tiên bài P-01",
                "updates": [
                    { "postId": "P-01", "column": "status", "value": "Writing" },
                    { "postId": "P-01", "column": "keyword", "value": "phần mềm crm spa tốt nhất" }
                ]
            }),
            &ctx,
        )
        .await;
    assert!(!tool_out.is_error, "tool failed: {}", tool_out.content);
    let proposal_id = tool_out.data.unwrap()["proposalId"]
        .as_str()
        .unwrap()
        .to_string();

    // 2. Listing proposals works for owner & filters by conversationId; other company sees 0 / 404.
    let (st, list_body) = send_json(
        &app,
        Method::GET,
        &format!(
            "/api/companies/{}/content-proposals?conversationId={}",
            company.id, conv.id
        ),
        &owner_cookie,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(list_body["pendingCount"], json!(1));
    assert_eq!(list_body["items"][0]["id"], json!(proposal_id));

    // Cross-tenant attempt to approve returns 404/403 (company access denied or proposal not found).
    let (st_other, _) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            other_company.id, proposal_id
        ),
        &other_cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_other, StatusCode::NOT_FOUND);

    // Viewer cannot approve (403).
    let (st_viewer, _) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            company.id, proposal_id
        ),
        &viewer_cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_viewer, StatusCode::FORBIDDEN);

    // 3. Approve without Google Sheets OAuth connected returns 409 and keeps proposal pending.
    let (st_no_oauth, no_oauth_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            company.id, proposal_id
        ),
        &owner_cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_no_oauth, StatusCode::CONFLICT, "body: {no_oauth_body}");
    assert_eq!(
        state
            .repos
            .find_sheet_proposal(&company.id, &proposal_id)
            .unwrap()
            .unwrap()
            .status,
        "pending"
    );

    // 4. Connect Google Sheets OAuth integration -> simulate external edit conflict -> verify 409 + conflicts payload.
    state
        .repos
        .accounting
        .upsert_integration(
            &company.id,
            "google-sheets",
            "Google Sheets",
            &json!({ "accessToken": "mock-token-123" }),
            "connected",
        )
        .unwrap();

    // Mutate mock sheet externally to trigger optimistic conflict detection.
    mock_sheets.rows.lock().unwrap()[1][3] = "Review".to_string();
    let (st_conflict, conflict_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            company.id, proposal_id
        ),
        &owner_cookie,
        Some(json!({ "force": false })),
    )
    .await;
    assert_eq!(st_conflict, StatusCode::CONFLICT, "body: {conflict_body}");
    assert_eq!(
        conflict_body["error"]["details"]["conflicts"][0]["liveValue"],
        json!("Review")
    );

    // 5. Approve with `force: true` -> writes with RAW option AND auto-refreshes cached snapshot!
    let (st_ok, ok_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            company.id, proposal_id
        ),
        &owner_cookie,
        Some(json!({ "force": true })),
    )
    .await;
    assert_eq!(st_ok, StatusCode::OK, "body: {ok_body}");
    assert_eq!(ok_body["proposal"]["status"], json!("applied"));
    assert_eq!(
        ok_body["workbook"]["tabs"][0]["rows"][0]["cells"][3],
        json!("Writing")
    );
    assert_eq!(
        ok_body["workbook"]["tabs"][0]["rows"][0]["cells"][2],
        json!("phần mềm crm spa tốt nhất")
    );
    assert!(mock_sheets
        .last_input_options
        .lock()
        .unwrap()
        .iter()
        .all(|opt| opt == "RAW"));

    // Verify DB snapshot was automatically refreshed without manual /refresh call.
    let (_, refreshed_snap) = state
        .repos
        .content_source(&company.id, "src-seo-1")
        .unwrap();
    assert!(refreshed_snap.contains("phần mềm crm spa tốt nhất"));
    assert!(refreshed_snap.contains("\"Writing\""));

    // 6. Rollback restores original beforeValues and auto-refreshes snapshot!
    let (st_rb, rb_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/rollback",
            company.id, proposal_id
        ),
        &owner_cookie,
        None,
    )
    .await;
    assert_eq!(st_rb, StatusCode::OK, "body: {rb_body}");
    assert_eq!(rb_body["proposal"]["status"], json!("rolled_back"));
    assert_eq!(
        rb_body["workbook"]["tabs"][0]["rows"][0]["cells"][3],
        json!("Planned")
    );
    assert_eq!(
        rb_body["workbook"]["tabs"][0]["rows"][0]["cells"][2],
        json!("crm spa")
    );

    // 7. Test `append_row` proposal -> approve -> auto-refreshes snapshot with row #3.
    let append_out = state
        .tools
        .execute(
            "content_tracker_propose_edit",
            &json!({
                "sourceId": "src-seo-1",
                "operation": "append_row",
                "summary": "Thêm bài mới P-02 từ khoảng trống GSC",
                "rows": [
                    { "id": "P-02", "title": "Bảng giá phần mềm Spa 2026", "keyword": "gia phan mem spa", "status": "Planned" }
                ]
            }),
            &ctx,
        )
        .await;
    assert!(!append_out.is_error, "append tool failed: {}", append_out.content);
    let append_id = append_out.data.unwrap()["proposalId"]
        .as_str()
        .unwrap()
        .to_string();
    let (st_app, app_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/approve",
            company.id, append_id
        ),
        &owner_cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_app, StatusCode::OK, "body: {app_body}");
    assert_eq!(app_body["proposal"]["status"], json!("applied"));
    assert_eq!(app_body["workbook"]["tabs"][0]["rows"].as_array().unwrap().len(), 2);
    assert_eq!(
        app_body["workbook"]["tabs"][0]["rows"][1]["cells"][0],
        json!("P-02")
    );

    // 8. Test `reject` on a fresh proposal.
    let reject_out = state
        .tools
        .execute(
            "content_tracker_propose_edit",
            &json!({
                "sourceId": "src-seo-1",
                "operation": "update_cells",
                "summary": "Đề xuất sẽ bị từ chối",
                "updates": [{ "postId": "P-02", "column": "status", "value": "Published" }]
            }),
            &ctx,
        )
        .await;
    let reject_id = reject_out.data.unwrap()["proposalId"]
        .as_str()
        .unwrap()
        .to_string();
    let (st_rej, rej_body) = send_json(
        &app,
        Method::POST,
        &format!(
            "/api/companies/{}/content-proposals/{}/reject",
            company.id, reject_id
        ),
        &owner_cookie,
        Some(json!({ "note": "Bài chưa viết xong" })),
    )
    .await;
    assert_eq!(st_rej, StatusCode::OK, "body: {rej_body}");
    assert_eq!(rej_body["proposal"]["status"], json!("rejected"));
    assert_eq!(rej_body["proposal"]["rejectionNote"], json!("Bài chưa viết xong"));

    let _ = std::fs::remove_dir_all(&dir);
}
