//! Google Search Console (GSC) multi-project connection, property management,
//! two-period analytics sync, deterministic SEO opportunity diagnostics, URL inspection,
//! and Knowledge Base report export endpoints.

use std::collections::BTreeSet;

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{delete, get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{slugify, AppError};
use ma_db::repos::gsc::{UpdateGscPropertyPatch, UpsertGscPropertyInput};
use ma_db::repos::knowledge::UpsertDocumentInput;
use ma_kb::{chunk_markdown, embed_chunks};
use ma_tools::gsc::{
    discover_sites, extract_property_host, inspect_connection, inspect_url, invalidate_token_cache,
    parse_service_account_json, render_kb_report_markdown, sync_property_analytics,
    verify_service_account_and_list_sites, GscAnalyticsPayload, GscEndpoints,
};

use crate::http::{
    require_auth_user, require_manage, require_member, require_membership, ApiError, ApiResult,
};
use crate::state::AppState;

/// Registers `/api/companies/{company_id}/gsc/*` routes.
pub fn routes() -> Router<AppState> {
    let base = "/api/companies/{company_id}/gsc";
    Router::new()
        .route(&format!("{base}/status"), get(gsc_status))
        .route(
            &format!("{base}/service-account"),
            post(save_service_account),
        )
        .route(&format!("{base}/connection"), delete(disconnect_gsc))
        .route(
            &format!("{base}/properties/discover"),
            post(discover_properties),
        )
        .route(&format!("{base}/properties"), post(create_property))
        .route(
            &format!("{base}/properties/{{property_id}}"),
            patch(update_property).delete(delete_property),
        )
        .route(
            &format!("{base}/properties/{{property_id}}/sync"),
            post(sync_property),
        )
        .route(
            &format!("{base}/properties/{{property_id}}/analytics"),
            get(get_property_analytics),
        )
        .route(
            &format!("{base}/properties/{{property_id}}/inspect-url"),
            post(inspect_property_url),
        )
        .route(
            &format!("{base}/properties/{{property_id}}/export-kb"),
            post(export_property_to_kb),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveServiceAccountBody {
    service_account_json: String,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreatePropertyBody {
    site_url: String,
    label: Option<String>,
    permission_level: Option<String>,
    wordpress_site_id: Option<String>,
    content_website: Option<String>,
    #[serde(default)]
    is_default: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatePropertyBody {
    label: Option<String>,
    permission_level: Option<String>,
    wordpress_site_id: Option<Option<String>>,
    content_website: Option<Option<String>>,
    is_default: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SyncBody {
    range_days: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct AnalyticsQuery {
    range_days: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct InspectUrlBody {
    url: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportKbBody {
    range_days: Option<i64>,
}

fn normalize_range_days(raw: Option<i64>) -> i64 {
    match raw.unwrap_or(28) {
        7 => 7,
        90 => 90,
        _ => 28,
    }
}

async fn gsc_status(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let connection = inspect_connection(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let oauth_configured = state
        .repos
        .oauth
        .find_app(&company_id, "google")
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .is_some();
    let properties = state
        .repos
        .gsc
        .list_properties(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let wp_sites: Vec<Value> = state
        .repos
        .wordpress
        .list_sites(&company_id)
        .unwrap_or_default()
        .into_iter()
        .map(|s| {
            json!({
                "id": s.id,
                "name": s.name,
                "url": s.url,
                "environment": s.environment,
                "host": extract_property_host(&s.url),
            })
        })
        .collect();
    let content_websites: Vec<String> = state
        .repos
        .content_sources(&company_id)
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.website)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    Ok(Json(json!({
        "connection": connection,
        "oauthConfigured": oauth_configured,
        "properties": properties,
        "wordpressSites": wp_sites,
        "contentWebsites": content_websites,
    })))
}

async fn save_service_account(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SaveServiceAccountBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    let parsed = parse_service_account_json(&body.service_account_json)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let endpoints = GscEndpoints::from_env();
    let discovered =
        verify_service_account_and_list_sites(&state.client, &endpoints, &company_id, &parsed)
            .await
            .map_err(|e| ApiError::from_headers(e, &headers))?;

    let display_name = body
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Google Search Console (Service Account)");
    let cfg = json!({
        "authMode": "service_account",
        "clientEmail": parsed.client_email,
        "privateKey": parsed.private_key,
        "privateKeyId": parsed.private_key_id,
        "projectId": parsed.project_id,
    });
    let rec = state
        .repos
        .accounting
        .upsert_integration(
            &company_id,
            "google-search-console",
            display_name,
            &cfg,
            "connected",
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let resource_rows: Vec<(String, String, String, Option<Value>, bool)> = discovered
        .iter()
        .map(|s| {
            (
                "gsc-site".to_string(),
                s.site_url.clone(),
                s.site_url.clone(),
                Some(json!({ "permissionLevel": s.permission_level })),
                false,
            )
        })
        .collect();
    let _ = state.repos.oauth.replace_resources(&rec.id, &resource_rows);
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.service_account.connect",
        Some(&parsed.client_email),
        Some(json!({ "discoveredSites": discovered.len() })),
    );

    let existing = state
        .repos
        .gsc
        .list_properties(&company_id)
        .unwrap_or_default();
    let mut sites = discovered;
    for s in &mut sites {
        s.already_added = existing.iter().any(|p| p.site_url == s.site_url);
    }
    let connection = inspect_connection(&state.repos, &company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    Ok((
        StatusCode::OK,
        Json(json!({
            "connection": connection,
            "discoveredSites": sites,
        })),
    ))
}

async fn disconnect_gsc(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    if let Some(rec) = state
        .repos
        .accounting
        .find_integration_by_kind(&company_id, "google-search-console")
        .map_err(|e| ApiError::from_headers(e, &headers))?
    {
        state
            .repos
            .accounting
            .delete_integration(&company_id, &rec.id)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    invalidate_token_cache(&company_id);
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.disconnect",
        None,
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn discover_properties(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    let endpoints = GscEndpoints::from_env();
    let sites = discover_sites(&state.client, &state.repos, &company_id, &endpoints)
        .await
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    if let Ok(Some(rec)) = state
        .repos
        .accounting
        .find_integration_by_kind(&company_id, "google-search-console")
    {
        let rows: Vec<(String, String, String, Option<Value>, bool)> = sites
            .iter()
            .map(|s| {
                (
                    "gsc-site".to_string(),
                    s.site_url.clone(),
                    s.site_url.clone(),
                    Some(json!({ "permissionLevel": s.permission_level })),
                    s.already_added,
                )
            })
            .collect();
        let _ = state.repos.oauth.replace_resources(&rec.id, &rows);
    }

    Ok(Json(json!({ "sites": sites })))
}

async fn create_property(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreatePropertyBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    let site_url = body.site_url.trim();
    if !site_url.starts_with("sc-domain:")
        && !site_url.starts_with("https://")
        && !site_url.starts_with("http://")
    {
        return Err(ApiError::from_headers(
            AppError::validation(
                "GSC property siteUrl must start with 'sc-domain:', 'https://', or 'http://'.",
            ),
            &headers,
        ));
    }

    let prop_host = extract_property_host(site_url);
    let wordpress_site_id = match body
        .wordpress_site_id
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(wp_id) => {
            // Verify tenant ownership before linking.
            let found = state
                .repos
                .wordpress
                .find_site(&company_id, wp_id)
                .map_err(|e| ApiError::from_headers(e, &headers))?;
            if found.is_none() {
                return Err(ApiError::from_headers(
                    AppError::not_found("WordPress site not found in this company."),
                    &headers,
                ));
            }
            Some(wp_id.to_string())
        }
        None => prop_host.as_deref().and_then(|host| {
            state
                .repos
                .wordpress
                .list_sites(&company_id)
                .ok()?
                .into_iter()
                .find(|s| extract_property_host(&s.url).as_deref() == Some(host))
                .map(|s| s.id)
        }),
    };

    let content_website = match body
        .content_website
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        Some(cw) => Some(cw.trim().to_string()),
        None => prop_host.as_deref().and_then(|host| {
            state
                .repos
                .content_sources(&company_id)
                .ok()?
                .into_iter()
                .find(|s| s.website.to_ascii_lowercase().contains(host))
                .map(|s| s.website)
        }),
    };

    let label = body
        .label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| prop_host.clone())
        .unwrap_or_else(|| site_url.to_string());

    let property = state
        .repos
        .gsc
        .upsert_property(UpsertGscPropertyInput {
            company_id: company_id.clone(),
            site_url: site_url.to_string(),
            label,
            permission_level: body
                .permission_level
                .unwrap_or_else(|| "siteRestrictedUser".to_string()),
            wordpress_site_id,
            content_website,
            is_default: body.is_default,
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.property.upsert",
        Some(&property.site_url),
        None,
    );

    Ok((StatusCode::CREATED, Json(json!({ "property": property }))))
}

async fn update_property(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdatePropertyBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    if let Some(Some(ref wp_id)) = body.wordpress_site_id {
        if !wp_id.trim().is_empty()
            && state
                .repos
                .wordpress
                .find_site(&company_id, wp_id)
                .map_err(|e| ApiError::from_headers(e, &headers))?
                .is_none()
        {
            return Err(ApiError::from_headers(
                AppError::not_found("WordPress site not found in this company."),
                &headers,
            ));
        }
    }

    let cleaned_wp = body
        .wordpress_site_id
        .map(|opt| opt.filter(|s| !s.trim().is_empty()));
    let cleaned_cw = body
        .content_website
        .map(|opt| opt.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));

    let updated = state
        .repos
        .gsc
        .update_property(
            &company_id,
            &property_id,
            UpdateGscPropertyPatch {
                label: body.label,
                permission_level: body.permission_level,
                wordpress_site_id: cleaned_wp,
                content_website: cleaned_cw,
                is_default: body.is_default,
            },
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    Ok(Json(json!({ "property": updated })))
}

async fn delete_property(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;

    state
        .repos
        .gsc
        .delete_property(&company_id, &property_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.property.delete",
        Some(&property_id),
        None,
    );
    Ok(StatusCode::NO_CONTENT)
}

async fn sync_property(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<SyncBody>>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let property = state
        .repos
        .gsc
        .find_property(&company_id, &property_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("GSC property not found."), &headers)
        })?;
    let days = normalize_range_days(body.and_then(|b| b.0.range_days));
    let endpoints = GscEndpoints::from_env();
    let snapshot = sync_property_analytics(
        &state.client,
        &state.repos,
        &company_id,
        &property,
        days,
        &endpoints,
    )
    .await
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    let refreshed_prop = state
        .repos
        .gsc
        .find_property(&company_id, &property_id)
        .ok()
        .flatten()
        .unwrap_or(property);

    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.sync",
        Some(&refreshed_prop.site_url),
        Some(json!({ "rangeDays": days, "opportunities": snapshot.opportunities.len() })),
    );

    Ok(Json(json!({
        "property": refreshed_prop,
        "snapshot": snapshot,
    })))
}

async fn get_property_analytics(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<AnalyticsQuery>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;

    let property = state
        .repos
        .gsc
        .find_property(&company_id, &property_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("GSC property not found."), &headers)
        })?;
    let days = normalize_range_days(q.range_days);
    let snapshot = state
        .repos
        .gsc
        .find_snapshot(&company_id, &property.id, days)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .map(|s| s.payload);

    Ok(Json(json!({
        "property": property,
        "rangeDays": days,
        "snapshot": snapshot,
    })))
}

async fn inspect_property_url(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<InspectUrlBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let property = state
        .repos
        .gsc
        .find_property(&company_id, &property_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("GSC property not found."), &headers)
        })?;
    let endpoints = GscEndpoints::from_env();
    let inspection = inspect_url(
        &state.client,
        &state.repos,
        &company_id,
        &endpoints,
        &property.site_url,
        &body.url,
    )
    .await
    .map_err(|e| ApiError::from_headers(e, &headers))?;

    Ok(Json(json!({ "inspection": inspection })))
}

async fn export_property_to_kb(
    State(state): State<AppState>,
    Path((company_id, property_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    body: Option<Json<ExportKbBody>>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;

    let property = state
        .repos
        .gsc
        .find_property(&company_id, &property_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("GSC property not found."), &headers)
        })?;
    let days = normalize_range_days(body.and_then(|b| b.0.range_days));

    let snap_record = state
        .repos
        .gsc
        .find_snapshot(&company_id, &property.id, days)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let snap: GscAnalyticsPayload = match snap_record {
        Some(rec) => serde_json::from_value(rec.payload).map_err(|e| {
            ApiError::from_headers(
                AppError::internal(format!("Corrupt GSC snapshot: {e}")),
                &headers,
            )
        })?,
        None => {
            let endpoints = GscEndpoints::from_env();
            sync_property_analytics(
                &state.client,
                &state.repos,
                &company_id,
                &property,
                days,
                &endpoints,
            )
            .await
            .map_err(|e| ApiError::from_headers(e, &headers))?
        }
    };

    let markdown = render_kb_report_markdown(&snap);
    let slug = slugify(&property.label);
    let path = format!("40-du-lieu/gsc-{}-{}.md", slug, snap.end_date);
    let title = format!(
        "GSC Report — {} ({}d, {})",
        property.label, snap.range_days, snap.end_date
    );
    let chunks = chunk_markdown(&markdown, None, Some("40-du-lieu"));
    let (doc, stored) = state
        .repos
        .knowledge
        .upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.clone(),
                path: path.clone(),
                title: title.clone(),
                category: "40-du-lieu".to_string(),
                tags: vec![
                    "gsc".to_string(),
                    "seo".to_string(),
                    "performance".to_string(),
                    slug,
                ],
                content: markdown,
                source: "gsc-sync".to_string(),
                created_by: Some(user.id.clone()),
                original_name: None,
                mime_type: Some("text/markdown".to_string()),
                size_bytes: None,
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: None,
            },
            &chunks,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let embedded = embed_chunks(&state.repos, &state.embeddings, &company_id, &stored)
        .await
        .unwrap_or(0);
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "gsc.export_kb",
        Some(&doc.path),
        Some(json!({ "documentId": doc.id, "chunks": stored.len() })),
    );

    Ok((
        StatusCode::CREATED,
        Json(json!({
            "document": {
                "id": doc.id,
                "path": doc.path,
                "title": doc.title,
                "category": doc.category,
                "chunks": stored.len(),
                "embedded": embedded,
            }
        })),
    ))
}
