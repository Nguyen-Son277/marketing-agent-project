//! Offline content access tests through the HTTP router.
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use ma_core::{ConfigOverrides, EmbeddingProviderKind, ServerConfig};
use ma_db::repos::{auth::CreateUserInput, content::Source};
use ma_server::{build_router, state::AppState};
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn content_cache_permissions_and_removal() {
    let cfg = ServerConfig::load(ConfigOverrides {
        database_path: Some(":memory:".into()),
        app_secret: Some("example-application-secret-00000".into()),
        embedding_provider: Some(EmbeddingProviderKind::Hash),
        web_dist: Some(None),
        ..Default::default()
    })
    .unwrap();
    let state = AppState::build(cfg).unwrap();
    let app = build_router(state.clone());
    let repos = &state.repos;
    let user = repos
        .auth
        .create_user(CreateUserInput {
            email: "editor@example.test".into(),
            name: "Editor".into(),
            password: "example-password".into(),
            approval_status: "approved".into(),
            is_admin: false,
            account_type: "user".into(),
            must_change_password: false,
        })
        .unwrap();
    let cookie = format!(
        "ma_session={}",
        repos.auth.create_session(&user.id, 14).unwrap().token
    );
    let company = repos.auth.create_company("First", &user.id).unwrap().id;
    let other = repos.auth.create_company("Second", &user.id).unwrap().id;
    let source = Source {
        id: "example".into(),
        website: "Example".into(),
        sheet_id: "test-sheet-001".into(),
        tab: "Pages".into(),
        kind: "page".into(),
        mapping: [("title".into(), "Name".into())].into(),
        updated: ma_core::now_iso(),
        ymyl: false,
    };
    let data = r#"[{"name":"Pages","headers":["Name"],"gid":"0","rows":[{"number":4,"cells":["Example"]}]}]"#;
    repos.add_content_source(&company, &source, data).unwrap();
    assert!(repos
        .add_content_source(
            &company,
            &Source {
                id: "example2".into(),
                ..repos.content_source(&company, "example").unwrap().0
            },
            data
        )
        .is_err());
    let call_body = |method: &str, tenant: &str, path: &str, payload: &str| {
        let req = Request::builder()
            .method(method)
            .uri(format!("/api/companies/{tenant}/content-sources{path}"))
            .header("cookie", &cookie)
            .header("content-type", "application/json")
            .body(Body::from(payload.to_string()))
            .unwrap();
        app.clone().oneshot(req)
    };
    let call = |method: &str, tenant: &str, path: &str| {
        call_body(method, tenant, path, r#"{"url":"https://example.org/"}"#)
    };
    assert_eq!(
        call("POST", &company, "/preview").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    for (method, path) in [
        ("GET", "/example"),
        ("POST", "/example/refresh"),
        ("DELETE", "/example"),
    ] {
        assert_eq!(
            call(method, &other, path).await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        call_body("PATCH", &other, "/example", r#"{"ymyl":true}"#)
            .await
            .unwrap()
            .status(),
        StatusCode::NOT_FOUND
    );
    assert!(repos.content_sources(&other).unwrap().is_empty());
    repos
        .auth
        .add_membership(&company, &user.id, "member")
        .unwrap();
    for (method, path) in [("POST", "/preview"), ("DELETE", "/example")] {
        assert_eq!(
            call(method, &company, path).await.unwrap().status(),
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call_body("PATCH", &company, "/example", r#"{"ymyl":true}"#)
            .await
            .unwrap()
            .status(),
        StatusCode::FORBIDDEN
    );
    let response = call("GET", &company, "/example").await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(body["tabs"][0]["rows"][0]["number"], json!(4));
    assert_eq!(body["source"]["ymyl"], json!(false));
    repos
        .auth
        .add_membership(&company, &user.id, "admin")
        .unwrap();
    let patched = call_body("PATCH", &company, "/example", r#"{"ymyl":true}"#)
        .await
        .unwrap();
    assert_eq!(patched.status(), StatusCode::OK);
    let patched_body: Value =
        serde_json::from_slice(&to_bytes(patched.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(patched_body["ymyl"], json!(true));
    let after_patch = call("GET", &company, "/example").await.unwrap();
    let after_body: Value =
        serde_json::from_slice(&to_bytes(after_patch.into_body(), 8192).await.unwrap()).unwrap();
    assert_eq!(after_body["source"]["ymyl"], json!(true));
    assert_eq!(
        call("DELETE", &company, "/example").await.unwrap().status(),
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call("GET", &company, "/example").await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}
