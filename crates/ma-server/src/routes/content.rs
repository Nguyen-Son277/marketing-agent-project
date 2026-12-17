//! Company-scoped content source setup, cached reads and read-only refreshes.
use crate::{
    http::{require_auth_user, require_manage, require_membership, ApiResult},
    services::sheets::{self, Tab},
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::{Extensions, HeaderMap, StatusCode},
    routing::{get, post},
    Json, Router,
};
use ma_core::{new_id, now_iso, AppError, AppResult};
use ma_db::repos::content::Source;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Registers the editorial workspace API.
pub fn routes() -> Router<AppState> {
    let root = "/api/companies/{company}/content-sources";
    Router::new()
        .route(root, get(list).post(add))
        .route(&format!("{root}/preview"), post(preview))
        .route(
            &format!("{root}/{{id}}"),
            get(cached).patch(update_settings).delete(remove),
        )
        .route(&format!("{root}/{{id}}/refresh"), post(refresh))
}

fn authorize(
    state: &AppState,
    company: &str,
    ext: &Extensions,
    headers: &HeaderMap,
    manage: bool,
) -> ApiResult<()> {
    let user = require_auth_user(ext, headers)?;
    let role = require_membership(&state.repos, company, &user, headers)?;
    if manage {
        require_manage(&role, headers)?;
    }
    Ok(())
}
#[derive(Deserialize)]
struct Link {
    url: String,
}
#[derive(Deserialize)]
struct Setup {
    url: String,
    website: String,
    tab: String,
    kind: String,
    mapping: BTreeMap<String, String>,
    #[serde(default)]
    ymyl: bool,
}
#[derive(Deserialize)]
struct PatchSettings {
    ymyl: bool,
}
#[derive(Serialize)]
struct Workbook {
    source: Source,
    tabs: Vec<Tab>,
}

fn mapping_error() -> AppError {
    AppError::validation("Review sheet and column names").with_key("content.mappingError")
}
fn snapshot(s: &Source, tabs: &[Tab]) -> AppResult<String> {
    let main = tabs
        .iter()
        .find(|t| t.name == s.tab)
        .ok_or_else(mapping_error)?;
    if !s.mapping.contains_key("title")
        || s.mapping.iter().any(|(key, value)| {
            !matches!(
                key.as_str(),
                "title"
                    | "id"
                    | "category"
                    | "owner"
                    | "status"
                    | "stage"
                    | "date"
                    | "draft"
                    | "url"
                    | "tags"
                    | "audience"
                    | "keyword"
            ) || value.trim().is_empty()
                || main.headers.iter().filter(|h| *h == value).count() != 1
        })
    {
        return Err(mapping_error());
    }
    serde_json::to_string(tabs).map_err(|_| AppError::internal("Invalid workbook"))
}
async fn list(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Vec<Source>>> {
    authorize(&state, &company, &ext, &headers, false)?;
    Ok(Json(state.repos.content_sources(&company)?))
}
async fn preview(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(link): Json<Link>,
) -> ApiResult<Json<Vec<Tab>>> {
    authorize(&state, &company, &ext, &headers, true)?;
    let id = sheets::sheet_id(&link.url)?;
    Ok(Json(
        sheets::read_for_company(&state.client, &state.repos, &company, &id).await?,
    ))
}
async fn add(
    State(state): State<AppState>,
    Path(company): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<Setup>,
) -> ApiResult<(StatusCode, Json<Workbook>)> {
    authorize(&state, &company, &ext, &headers, true)?;
    let website = body.website.trim();
    if website.is_empty()
        || website.chars().count() > 120
        || !matches!(body.kind.as_str(), "post" | "page")
    {
        return Err(mapping_error().into());
    }
    let id = sheets::sheet_id(&body.url)?;
    let tabs = sheets::read_for_company(&state.client, &state.repos, &company, &id).await?;
    let source = Source {
        id: new_id(),
        sheet_id: id,
        website: website.into(),
        kind: body.kind,
        tab: body.tab,
        mapping: body.mapping,
        updated: now_iso(),
        ymyl: body.ymyl,
    };
    state
        .repos
        .add_content_source(&company, &source, &snapshot(&source, &tabs)?)?;
    Ok((StatusCode::CREATED, Json(Workbook { source, tabs })))
}
async fn cached(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Workbook>> {
    authorize(&state, &company, &ext, &headers, false)?;
    let (source, data) = state.repos.content_source(&company, &id)?;
    let tabs = serde_json::from_str(&data).map_err(|_| AppError::internal("Invalid snapshot"))?;
    Ok(Json(Workbook { source, tabs }))
}
async fn refresh(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<Json<Workbook>> {
    authorize(&state, &company, &ext, &headers, false)?;
    let (mut source, _) = state.repos.content_source(&company, &id)?;
    let tabs =
        sheets::read_for_company(&state.client, &state.repos, &company, &source.sheet_id).await?;
    let updated = now_iso();
    state
        .repos
        .refresh_content_source(&company, &source, &updated, &snapshot(&source, &tabs)?)?;
    source.updated = updated;
    Ok(Json(Workbook { source, tabs }))
}
async fn update_settings(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<PatchSettings>,
) -> ApiResult<Json<Source>> {
    authorize(&state, &company, &ext, &headers, true)?;
    Ok(Json(
        state
            .repos
            .update_content_source_ymyl(&company, &id, body.ymyl)?,
    ))
}
async fn remove(
    State(state): State<AppState>,
    Path((company, id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<StatusCode> {
    authorize(&state, &company, &ext, &headers, true)?;
    state.repos.remove_content_source(&company, &id)?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_or_ambiguous_headers_must_not_replace_a_good_snapshot() {
        let source = Source {
            id: "local".into(),
            website: "Example".into(),
            sheet_id: "example-sheet".into(),
            tab: "Pages".into(),
            kind: "page".into(),
            updated: now_iso(),
            ymyl: false,
            mapping: [("title".into(), "Name".into())].into(),
        };
        let mut tabs: Vec<Tab> = serde_json::from_str(
            r#"[{"name":"Pages","headers":["Name","ID"],"gid":"0","rows":[]}]"#,
        )
        .unwrap();
        assert!(snapshot(&source, &tabs).is_ok());
        tabs[0].headers.reverse();
        assert!(snapshot(&source, &tabs).is_ok());
        tabs[0].headers[0] = "Name".into();
        assert!(snapshot(&source, &tabs).is_err());
        tabs[0].headers.clear();
        assert!(snapshot(&source, &tabs).is_err());
    }
}
