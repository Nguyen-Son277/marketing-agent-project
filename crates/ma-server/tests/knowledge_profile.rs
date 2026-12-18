//! Offline integration tests for the Project Knowledge Profile endpoints:
//! - `GET /api/companies/{id}/knowledge/profile`
//! - `POST /api/companies/{id}/knowledge/profile/digest`
//! - `POST /api/companies/{id}/knowledge/search`
//! - `PATCH /api/companies/{id}/knowledge/{doc_id}/content`
//!
//! Covers 6-pillar aggregation, UTF-8 Vietnamese section slicing, ACL-scoped live
//! retrieval simulation, inline editing of uploaded extracted text while keeping
//! the original binary intact, cached AI digest synthesis + staleness tracking,
//! budget controls, viewer permissions, and strict cross-tenant isolation.

use axum::body::{to_bytes, Body};
use axum::http::{header, Method, Request, StatusCode};
use serde_json::{json, Value};
use tower::ServiceExt;

use ma_core::{new_id, ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_db::repos::auth::CreateUserInput;
use ma_db::repos::knowledge::UpsertDocumentInput;
use ma_db::repos::llm::{CreateModelInput, CreateProviderInput};
use ma_db::repos::team::UpdatePresetPatch;
use ma_db::KbSectionRecord;
use ma_kb::{chunk_markdown, embed_chunks};
use ma_llm::{write_company_limits, OrchestratorLimits};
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

fn create_authed_company(
    state: &AppState,
    email: &str,
    company_name: &str,
) -> (String, String, String) {
    let (uid, cookie) = create_user_and_session(state, email, "Owner");
    let company = state.repos.auth.create_company(company_name, &uid).unwrap();
    ma_seed::provision_company_defaults(&state.repos, &company.id).unwrap();
    (company.id, uid, cookie)
}

fn attach_mock_model(state: &AppState, company_id: &str, mock_base_url: &str, roles: &[&str]) {
    let provider = state
        .repos
        .llm
        .create_provider(CreateProviderInput {
            company_id: Some(company_id.to_string()),
            name: "Mock Digest Provider".to_string(),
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
        .create_provider_key(&provider.id, "Primary", "mock-key-secret-12345", 1, true)
        .unwrap();
    let model = state
        .repos
        .llm
        .create_model(CreateModelInput {
            provider_id: provider.id,
            model_id: "mock-digest-model".to_string(),
            label: "Mock Digest Model".to_string(),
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
async fn knowledge_profile_aggregates_sections_enforces_acl_search_and_inline_upload_fixes() {
    let tmp = std::env::temp_dir().join(format!("ma-kp-profile-test-{}", new_id()));
    std::fs::create_dir_all(&tmp).unwrap();
    let cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(tmp.join("test.db").to_string_lossy().into_owned()),
        app_secret: Some("test-app-secret-0123456789abcdef".to_string()),
        embedding_provider: Some(EmbeddingProviderKind::Local),
        ..Default::default()
    })
    .unwrap();
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());

    let (co_a, uid_a, cookie_a) = create_authed_company(&state, "owner-a@kp.vn", "Alpha Retail");
    let (co_b, _uid_b, cookie_b) = create_authed_company(&state, "owner-b@kp.vn", "Beta Corp");

    // Add a viewer member to company A to test RBAC.
    let (viewer_id, viewer_cookie) = create_user_and_session(&state, "viewer@kp.vn", "Viewer");
    state
        .repos
        .auth
        .add_membership(&co_a, &viewer_id, "viewer")
        .unwrap();

    // 1. Seed a manual doc in 00-cong-ty and an agent-written doc in 40-du-lieu.
    let (st_create, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/knowledge"),
        &cookie_a,
        Some(json!({
            "path": "00-cong-ty/tong-quan.md",
            "title": "Tổng quan Alpha",
            "category": "00-cong-ty",
            "tags": ["tong-quan", "pos"],
            "content": "# Tổng quan Alpha\n\n## Sản phẩm chủ lực\nAlpha POS giúp quản lý tồn kho đa chi nhánh với giá 490.000đ/tháng."
        })),
    )
    .await;
    assert_eq!(st_create, StatusCode::CREATED);

    let agent_content = "# Báo cáo KPI Q4\n\nTỷ lệ chuyển đổi dùng thử đạt 28% và chi phí CAC trung bình là 620.000đ.";
    let agent_chunks = chunk_markdown(agent_content, None, Some("40-du-lieu"));
    let (_, stored_agent_chunks) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: co_a.clone(),
                path: "40-du-lieu/kpi-q4.md".to_string(),
                title: "Báo cáo KPI Q4".to_string(),
                category: "40-du-lieu".to_string(),
                tags: vec!["kpi".to_string()],
                content: agent_content.to_string(),
                source: "agent:analytics".to_string(),
                created_by: Some(uid_a.clone()),
                original_name: None,
                mime_type: Some("text/markdown".to_string()),
                size_bytes: None,
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: Some("none".to_string()),
            },
            &agent_chunks,
        )
        .unwrap();
    let _ = embed_chunks(&state.repos, &state.embeddings, &co_a, &stored_agent_chunks).await;

    // 2. Seed an uploaded document with binary file on disk and multi-byte Vietnamese AI sections across two categories.
    let upload_text = "Định vị thương hiệu: Đơn giản, minh bạch, tận tâm.\nPhân tích đối thủ: Đối thủ X thiếu quản lý chuỗi.";
    let split_at = "Định vị thương hiệu: Đơn giản, minh bạch, tận tâm.\n"
        .chars()
        .count() as i64;
    let total_chars = upload_text.chars().count() as i64;
    let storage_key = format!("{}_brochure.txt", new_id());
    let upload_file_path = state
        .config
        .companies_root
        .join(&co_a)
        .join("uploads")
        .join(&storage_key);
    std::fs::create_dir_all(upload_file_path.parent().unwrap()).unwrap();
    std::fs::write(&upload_file_path, b"ORIGINAL-BINARY-BYTES").unwrap();

    let upload_chunks = chunk_markdown(upload_text, None, Some("10-brand"));
    let (upload_doc, stored_upload_chunks) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: co_a.clone(),
                path: format!("00-cong-ty/uploads/{storage_key}.md"),
                title: "Company Brochure".to_string(),
                category: "00-cong-ty".to_string(),
                tags: vec!["brochure".to_string()],
                content: upload_text.to_string(),
                source: "upload".to_string(),
                created_by: Some(uid_a.clone()),
                original_name: Some("brochure.txt".to_string()),
                mime_type: Some("text/plain".to_string()),
                size_bytes: Some(21),
                storage_key: Some(storage_key.clone()),
                original_checksum: Some("sha-orig-1".to_string()),
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: Some("none".to_string()),
            },
            &upload_chunks,
        )
        .unwrap();
    let _ = embed_chunks(&state.repos, &state.embeddings, &co_a, &stored_upload_chunks).await;

    state
        .repos
        .knowledge
        .replace_sections(
            &co_a,
            &upload_doc.id,
            &[
                KbSectionRecord {
                    id: new_id(),
                    company_id: co_a.clone(),
                    document_id: upload_doc.id.clone(),
                    ordinal: 0,
                    start_offset: 0,
                    end_offset: split_at,
                    title: "Định vị thương hiệu".to_string(),
                    category: "10-brand".to_string(),
                    tags_json: r#"["brand"]"#.to_string(),
                    confidence: 0.94,
                    assignment_source: "ai".to_string(),
                },
                KbSectionRecord {
                    id: new_id(),
                    company_id: co_a.clone(),
                    document_id: upload_doc.id.clone(),
                    ordinal: 1,
                    start_offset: split_at,
                    end_offset: total_chars,
                    title: "Phân tích đối thủ".to_string(),
                    category: "20-thi-truong".to_string(),
                    tags_json: r#"["doi-thu"]"#.to_string(),
                    confidence: 0.89,
                    assignment_source: "ai".to_string(),
                },
            ],
        )
        .unwrap();

    // 3. GET /knowledge/profile returns 6 categories with sections distributed correctly and accurate provenance counts.
    let (st_prof, prof) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_a}/knowledge/profile"),
        &cookie_a,
        None,
    )
    .await;
    assert_eq!(st_prof, StatusCode::OK);
    assert_eq!(prof["companyId"], co_a);
    assert_eq!(prof["overview"]["totalDocuments"], 3);
    assert_eq!(prof["overview"]["totalSections"], 2);
    assert_eq!(prof["overview"]["bySource"]["manual"], 1);
    assert_eq!(prof["overview"]["bySource"]["agent"], 1);
    assert_eq!(prof["overview"]["bySource"]["upload"], 1);
    assert_eq!(prof["categories"].as_array().unwrap().len(), 6);

    let brand_cat = prof["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "10-brand")
        .unwrap();
    assert_eq!(brand_cat["items"].as_array().unwrap().len(), 1);
    assert_eq!(brand_cat["items"][0]["kind"], "section");
    assert!(brand_cat["items"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Định vị thương hiệu: Đơn giản"));

    let market_cat = prof["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "20-thi-truong")
        .unwrap();
    assert_eq!(market_cat["items"].as_array().unwrap().len(), 1);
    assert!(market_cat["items"][0]["content"]
        .as_str()
        .unwrap()
        .contains("Phân tích đối thủ: Đối thủ X"));

    let data_cat = prof["categories"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["code"] == "40-du-lieu")
        .unwrap();
    assert_eq!(data_cat["items"][0]["sourceKind"], "agent");
    assert_eq!(data_cat["items"][0]["sourceAgentRole"], "analytics");

    // Viewer can read profile and run retrieval tests, but cannot edit content.
    let (st_viewer_prof, _) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_a}/knowledge/profile"),
        &viewer_cookie,
        None,
    )
    .await;
    assert_eq!(st_viewer_prof, StatusCode::OK);

    let (st_viewer_edit, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_a}/knowledge/{}/content", upload_doc.id),
        &viewer_cookie,
        Some(json!({ "content": "Unauthorized edit" })),
    )
    .await;
    assert_eq!(st_viewer_edit, StatusCode::FORBIDDEN);

    // Tenant isolation: company B's profile has 0 documents, and patching co_a's doc under co_b returns 404.
    let (st_b, prof_b) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_b}/knowledge/profile"),
        &cookie_b,
        None,
    )
    .await;
    assert_eq!(st_b, StatusCode::OK);
    assert_eq!(prof_b["overview"]["totalDocuments"], 0);

    let (st_cross, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_b}/knowledge/{}/content", upload_doc.id),
        &cookie_b,
        Some(json!({ "content": "Cross-tenant hijack" })),
    )
    .await;
    assert_eq!(st_cross, StatusCode::NOT_FOUND);

    // 4. Retrieval simulator respects ACL per agentRole.
    let writer_def = state
        .repos
        .team
        .find_agent_def_by_role("content-writer")
        .unwrap()
        .unwrap();
    state
        .repos
        .team
        .set_knowledge_acl(
            &co_a,
            &writer_def.id,
            &[
                ("00-cong-ty".into(), true, false),
                ("10-brand".into(), false, false),
                ("20-thi-truong".into(), false, false),
                ("30-kenh".into(), false, false),
                ("40-du-lieu".into(), false, false),
                ("90-ket-qua".into(), false, false),
            ],
        )
        .unwrap();

    let (st_sim_all, sim_all) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/knowledge/search"),
        &viewer_cookie,
        Some(json!({ "query": "620.000đ CAC", "agentRole": "all", "topK": 5 })),
    )
    .await;
    assert_eq!(st_sim_all, StatusCode::OK);
    assert!(sim_all["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["category"] == "40-du-lieu"));

    let (st_sim_writer, sim_writer) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/knowledge/search"),
        &viewer_cookie,
        Some(json!({ "query": "620.000đ CAC", "agentRole": "content-writer", "topK": 5 })),
    )
    .await;
    assert_eq!(st_sim_writer, StatusCode::OK);
    assert_eq!(sim_writer["allowedCategories"], json!(["00-cong-ty"]));
    assert!(sim_writer["hits"]
        .as_array()
        .unwrap()
        .iter()
        .all(|h| h["category"] == "00-cong-ty"));

    // 5. Inline edit of uploaded file updates searchable content immediately while preserving original binary download.
    let (st_edit, edit_body) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_a}/knowledge/{}/content", upload_doc.id),
        &cookie_a,
        Some(json!({
            "title": "Company Brochure Verified",
            "category": "10-brand",
            "tags": ["brand", "verified"],
            "content": "# Định vị thương hiệu mới\n\nSlogan chính thức 2027: Siêu tốc chuẩn xác cho chuỗi bán lẻ.",
            "reclassify": false
        })),
    )
    .await;
    assert_eq!(st_edit, StatusCode::OK);
    assert_eq!(edit_body["document"]["version"], 2);
    assert_eq!(edit_body["document"]["originalName"], "brochure.txt");
    assert_eq!(edit_body["sections"].as_array().unwrap().len(), 0);

    // Search immediately retrieves the corrected text.
    let (st_sim_after, sim_after) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_a}/knowledge/search"),
        &cookie_a,
        Some(json!({ "query": "Slogan chính thức 2027", "agentRole": "all" })),
    )
    .await;
    assert_eq!(st_sim_after, StatusCode::OK);
    assert!(sim_after["hits"]
        .as_array()
        .unwrap()
        .iter()
        .any(|h| h["documentId"] == upload_doc.id));

    // Original binary file download still returns untouched original bytes.
    let dl_req = Request::builder()
        .method(Method::GET)
        .uri(format!(
            "/api/companies/{co_a}/knowledge/{}/download",
            upload_doc.id
        ))
        .header(header::COOKIE, &cookie_a)
        .body(Body::empty())
        .unwrap();
    let dl_resp = app.clone().oneshot(dl_req).await.unwrap();
    assert_eq!(dl_resp.status(), StatusCode::OK);
    let dl_bytes = to_bytes(dl_resp.into_body(), 1024).await.unwrap();
    assert_eq!(&dl_bytes[..], b"ORIGINAL-BINARY-BYTES");

    let _ = std::fs::remove_dir_all(&tmp);
}

#[tokio::test]
async fn ai_digest_synthesizes_caches_tracks_staleness_and_enforces_budget() {
    let mock_router = axum::Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move |axum::Json(_payload): axum::Json<Value>| async move {
            let digest_json = json!({
                "summaryMd": "Dự án **Sapa Retail** hiện đã có hồ sơ công ty và KPI mục tiêu 2027, nhưng còn thiếu phân tích đối thủ.",
                "categories": [
                    {
                        "code": "00-cong-ty",
                        "status": "rich",
                        "headline": "Đã mô tả sản phẩm POS và mục tiêu tăng trưởng.",
                        "keyFacts": [
                            {
                                "fact": "Giá gói tiêu chuẩn là 490.000đ/tháng.",
                                "sourcePath": "00-cong-ty/tong-quan.md"
                            }
                        ]
                    }
                ],
                "conflicts": [
                    {
                        "topic": "Mức giá gói tiêu chuẩn",
                        "description": "Tài liệu tổng quan ghi 490.000đ nhưng tài liệu kênh ghi 590.000đ.",
                        "severity": "high",
                        "sources": [
                            { "path": "00-cong-ty/tong-quan.md", "excerpt": "490.000đ/tháng" },
                            { "path": "30-kenh/landing.md", "excerpt": "590.000đ/tháng" }
                        ]
                    }
                ],
                "gaps": [
                    {
                        "category": "20-thi-truong",
                        "title": "Bảng so sánh đối thủ trực tiếp",
                        "reason": "Cần để viết trang so sánh và trả lời khách hàng.",
                        "priority": "high"
                    }
                ]
            });
            axum::Json(json!({
                "choices": [{
                    "message": {
                        "role": "assistant",
                        "content": digest_json.to_string()
                    },
                    "finish_reason": "stop"
                }],
                "usage": { "prompt_tokens": 500, "completion_tokens": 220 }
            }))
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let mock_origin = format!("http://{addr}");
    tokio::spawn(async move {
        let _ = axum::serve(listener, mock_router).await;
    });

    let tmp = std::env::temp_dir().join(format!("ma-kp-digest-test-{}", new_id()));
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

    let (co_id, _uid, cookie) = create_authed_company(&state, "digest@kp.vn", "Sapa Retail");
    attach_mock_model(&state, &co_id, &format!("{mock_origin}/v1"), &["marketing-leader"]);

    // 1. Empty KB rejects digest generation cleanly with 400 (does not waste LLM tokens).
    let (st_empty, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/knowledge/profile/digest"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_empty, StatusCode::BAD_REQUEST);

    // 2. Add two documents so digest has real sources to resolve.
    let (st_d1, d1_res) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/knowledge"),
        &cookie,
        Some(json!({
            "path": "00-cong-ty/tong-quan.md",
            "title": "Tổng quan",
            "category": "00-cong-ty",
            "tags": ["pricing"],
            "content": "# Tổng quan\nGiá gói tiêu chuẩn là 490.000đ/tháng."
        })),
    )
    .await;
    assert_eq!(st_d1, StatusCode::CREATED);
    let doc1_id = d1_res["documents"][0]["id"].as_str().unwrap().to_string();

    let (st_d2, _) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/knowledge"),
        &cookie,
        Some(json!({
            "path": "30-kenh/landing.md",
            "title": "Landing page copy",
            "category": "30-kenh",
            "tags": ["pricing"],
            "content": "# Landing\nGiá gói tiêu chuẩn hiện là 590.000đ/tháng."
        })),
    )
    .await;
    assert_eq!(st_d2, StatusCode::CREATED);

    // 3. Generate AI digest and verify citation resolution + fresh cache state.
    let (st_gen, gen_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/knowledge/profile/digest"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_gen, StatusCode::OK, "body: {gen_body}");
    assert_eq!(gen_body["digest"]["isStale"], false);
    assert_eq!(gen_body["digest"]["categories"].as_array().unwrap().len(), 6);
    assert_eq!(
        gen_body["digest"]["categories"][0]["keyFacts"][0]["documentId"],
        doc1_id
    );
    assert_eq!(gen_body["digest"]["conflicts"].as_array().unwrap().len(), 1);
    assert_eq!(gen_body["digest"]["gaps"].as_array().unwrap().len(), 1);
    assert_eq!(gen_body["digest"]["modelId"], "mock-digest-model");

    // 4. Subsequent GET /profile returns cached digest with isStale = false.
    let (st_p1, p1) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_id}/knowledge/profile"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(st_p1, StatusCode::OK);
    assert_eq!(p1["digest"]["isStale"], false);

    // 5. Editing a document flips cached digest isStale to true.
    let (st_patch, _) = send_json(
        &app,
        Method::PATCH,
        &format!("/api/companies/{co_id}/knowledge/{doc1_id}/content"),
        &cookie,
        Some(json!({
            "content": "# Tổng quan\nĐã thống nhất giá gói tiêu chuẩn là 590.000đ/tháng."
        })),
    )
    .await;
    assert_eq!(st_patch, StatusCode::OK);

    let (st_p2, p2) = send_json(
        &app,
        Method::GET,
        &format!("/api/companies/{co_id}/knowledge/profile"),
        &cookie,
        None,
    )
    .await;
    assert_eq!(st_p2, StatusCode::OK);
    assert_eq!(p2["digest"]["isStale"], true);

    // 6. Enforcing daily budget limit blocks further AI synthesis once exceeded.
    write_company_limits(
        &state.repos,
        &co_id,
        &OrchestratorLimits {
            daily_cost_usd: 0.0001,
            ..Default::default()
        },
    )
    .unwrap();
    let (st_budget, budget_body) = send_json(
        &app,
        Method::POST,
        &format!("/api/companies/{co_id}/knowledge/profile/digest"),
        &cookie,
        Some(json!({})),
    )
    .await;
    assert_eq!(st_budget, StatusCode::TOO_MANY_REQUESTS, "body: {budget_body}");
    assert_eq!(budget_body["error"]["code"], "budget_exceeded");

    let _ = std::fs::remove_dir_all(&tmp);
}
