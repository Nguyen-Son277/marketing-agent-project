//! OAuth 2.0 PKCE flows for Google, Meta, and LinkedIn integrations, resource discovery,
//! and integration default-resource selection endpoints.

use axum::extract::{Path, Query, State};
use axum::http::{Extensions, HeaderMap};
use axum::response::{IntoResponse, Redirect};
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use ma_core::{random_token, sha256_base64url, AppError};

use crate::http::{require_auth_user, require_manage, require_membership, ApiError, ApiResult};
use crate::state::AppState;

/// Registers OAuth app config, start/callback PKCE endpoints, and integration defaults/options routes.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route(
            "/api/companies/{company_id}/oauth/{provider}/app",
            get(get_oauth_app).patch(save_oauth_app),
        )
        .route("/oauth/{provider}/start", get(oauth_start))
        .route("/oauth/{provider}/callback", get(oauth_callback))
        .route(
            "/api/companies/{company_id}/integrations/{kind}/options",
            get(integration_options),
        )
        .route(
            "/api/companies/{company_id}/integrations/{integration_id}/defaults",
            patch(update_integration_defaults),
        )
        .route(
            "/api/companies/{company_id}/integrations/{integration_id}/reconnect",
            post(reconnect_integration),
        )
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SaveOAuthAppBody {
    client_id: String,
    client_secret: String,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OAuthStartQuery {
    company_id: Option<String>,
    kind: Option<String>,
    return_to: Option<String>,
}

#[derive(Deserialize)]
struct OAuthCallbackQuery {
    state: Option<String>,
    code: Option<String>,
    error: Option<String>,
}

fn validate_provider(provider: &str, headers: &HeaderMap) -> Result<&'static str, ApiError> {
    match provider {
        "google" => Ok("google"),
        "meta" => Ok("meta"),
        "linkedin" => Ok("linkedin"),
        _ => Err(ApiError::from_headers(
            AppError::validation("Unsupported OAuth provider. Use google, meta, or linkedin."),
            headers,
        )),
    }
}

fn callback_base(state: &AppState, headers: &HeaderMap) -> Result<String, ApiError> {
    let raw = state
        .config
        .oauth_callback_base_url
        .as_deref()
        .or(state.config.public_base_url.as_deref())
        .map(|s| s.trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::needs_configuration(
                    "PUBLIC_BASE_URL or OAUTH_CALLBACK_BASE_URL must be configured for OAuth.",
                ),
                headers,
            )
        })?;
    Ok(raw)
}

async fn get_oauth_app(
    State(state): State<AppState>,
    Path((company_id, provider)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let prov = validate_provider(&provider, &headers)?;
    let app = state
        .repos
        .oauth
        .find_app(&company_id, prov)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "provider": prov,
        "configured": app.is_some(),
        "name": app.and_then(|a| a.name),
    })))
}

async fn save_oauth_app(
    State(state): State<AppState>,
    Path((company_id, provider)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<SaveOAuthAppBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let prov = validate_provider(&provider, &headers)?;
    if body.client_id.trim().is_empty() || body.client_secret.trim().is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("clientId and clientSecret are required."),
            &headers,
        ));
    }
    state
        .repos
        .oauth
        .upsert_app(
            &company_id,
            prov,
            body.name.as_deref(),
            body.client_id.trim(),
            body.client_secret.trim(),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "oauth.app.upsert",
        Some(prov),
        None,
    );
    Ok(Json(json!({ "provider": prov, "configured": true })))
}

async fn oauth_start(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Query(q): Query<OAuthStartQuery>,
) -> ApiResult<Redirect> {
    let user = require_auth_user(&ext, &headers)?;
    let company_id = q.company_id.filter(|s| !s.is_empty()).ok_or_else(|| {
        ApiError::from_headers(
            AppError::validation("Missing companyId query param."),
            &headers,
        )
    })?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let prov = validate_provider(&provider, &headers)?;

    let app = state
        .repos
        .oauth
        .find_app(&company_id, prov)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::needs_configuration(format!("OAuth app for '{prov}' is not configured.")),
                &headers,
            )
        })?;
    let base = callback_base(&state, &headers)?;
    let redirect_uri = format!("{base}/oauth/{prov}/callback");
    let raw_state = match (
        q.kind.as_deref().filter(|s| !s.is_empty()),
        q.return_to.as_deref().filter(|s| *s == "search-console"),
    ) {
        (Some(kind), Some(ret)) => format!(
            "{}.{}.{}",
            random_token(24),
            percent_encoding::utf8_percent_encode(kind, percent_encoding::NON_ALPHANUMERIC),
            ret
        ),
        (Some(kind), None) => format!(
            "{}.{}",
            random_token(24),
            percent_encoding::utf8_percent_encode(kind, percent_encoding::NON_ALPHANUMERIC)
        ),
        _ => random_token(24),
    };
    let verifier = random_token(32);
    let challenge = sha256_base64url(verifier.as_bytes());
    state
        .repos
        .oauth
        .create_state(
            &raw_state,
            &company_id,
            &user.id,
            prov,
            &redirect_uri,
            Some(&verifier),
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;

    let auth_base = match prov {
        "google" => "https://accounts.google.com/o/oauth2/v2/auth",
        "meta" => "https://www.facebook.com/v20.0/dialog/oauth",
        _ => "https://www.linkedin.com/oauth/v2/authorization",
    };
    let mut url = url::Url::parse(auth_base)
        .map_err(|e| ApiError::from_headers(AppError::internal(e.to_string()), &headers))?;
    {
        let mut qp = url.query_pairs_mut();
        qp.append_pair("client_id", &app.client_id);
        qp.append_pair("redirect_uri", &redirect_uri);
        qp.append_pair("response_type", "code");
        qp.append_pair("state", &raw_state);
        qp.append_pair("code_challenge", &challenge);
        qp.append_pair("code_challenge_method", "S256");
        match prov {
            "google" => {
                qp.append_pair(
                    "scope",
                    "openid email https://www.googleapis.com/auth/webmasters.readonly https://www.googleapis.com/auth/analytics.readonly https://www.googleapis.com/auth/spreadsheets https://www.googleapis.com/auth/adwords",
                );
                qp.append_pair("access_type", "offline");
                qp.append_pair("prompt", "consent");
            }
            "meta" => {
                qp.append_pair(
                    "scope",
                    "pages_show_list,pages_read_engagement,ads_read,instagram_basic",
                );
                qp.append_pair("auth_type", "rerequest");
            }
            _ => {
                qp.append_pair("scope", "openid profile email w_member_social");
            }
        }
    }
    Ok(Redirect::temporary(url.as_str()))
}

async fn oauth_callback(
    State(state): State<AppState>,
    Path(provider): Path<String>,
    headers: HeaderMap,
    Query(q): Query<OAuthCallbackQuery>,
) -> ApiResult<Redirect> {
    let prov = validate_provider(&provider, &headers)?;
    let raw_state = q.state.filter(|s| !s.is_empty()).ok_or_else(|| {
        ApiError::from_headers(
            AppError::validation("OAuth callback missing state."),
            &headers,
        )
    })?;
    let consumed = state
        .repos
        .oauth
        .consume_state(&raw_state)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::unauthorized("OAuth state is invalid or expired."),
                &headers,
            )
        })?;
    if consumed.provider != prov {
        return Err(ApiError::from_headers(
            AppError::unauthorized("OAuth state provider mismatch."),
            &headers,
        ));
    }

    let base = callback_base(&state, &headers).unwrap_or_default();
    let Some(code) = q.code.filter(|s| !s.is_empty()) else {
        let err = q.error.unwrap_or_else(|| "missing_code".to_string());
        let err = percent_encoding::utf8_percent_encode(&err, percent_encoding::NON_ALPHANUMERIC);
        return Ok(Redirect::temporary(&format!(
            "{base}/#/cai-dat?oauth={prov}&status=error&error={err}"
        )));
    };

    let Some(app) = state
        .repos
        .oauth
        .find_app(&consumed.company_id, prov)
        .map_err(|e| ApiError::from_headers(e, &headers))?
    else {
        return Ok(Redirect::temporary(&format!(
            "{base}/#/cai-dat?oauth={prov}&status=error&error=missing_app"
        )));
    };

    let token_url = match prov {
        "google" => "https://oauth2.googleapis.com/token",
        "meta" => "https://graph.facebook.com/v20.0/oauth/access_token",
        _ => "https://www.linkedin.com/oauth/v2/accessToken",
    };
    let params = [
        ("code", code.as_str()),
        ("client_id", app.client_id.as_str()),
        ("client_secret", app.client_secret.as_str()),
        ("redirect_uri", consumed.redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        (
            "code_verifier",
            consumed.code_verifier.as_deref().unwrap_or(""),
        ),
    ];
    let resp = state.client.post(token_url).form(&params).send().await;
    let Ok(resp) = resp else {
        return Ok(Redirect::temporary(&format!(
            "{base}/#/cai-dat?oauth={prov}&status=error&error=token_exchange_failed"
        )));
    };
    let ok = resp.status().is_success();
    let tokens: Value = resp.json().await.unwrap_or(Value::Null);
    let Some(access_token) = tokens.get("access_token").and_then(Value::as_str) else {
        return Ok(Redirect::temporary(&format!(
            "{base}/#/cai-dat?oauth={prov}&status=error&error=denied"
        )));
    };
    if !ok {
        return Ok(Redirect::temporary(&format!(
            "{base}/#/cai-dat?oauth={prov}&status=error&error=denied"
        )));
    }

    let state_parts: Vec<&str> = raw_state.split('.').collect();
    let state_kind = state_parts.get(1).copied();
    let return_to = state_parts.get(2).copied();
    let kind = if prov == "google" {
        match state_kind {
            Some("google-search-console") => "google-search-console",
            Some("google-sheets") => "google-sheets",
            Some("google-ads") => "google-ads",
            _ => "google-analytics",
        }
    } else {
        prov
    };

    let existing = state
        .repos
        .accounting
        .find_integration_by_kind(&consumed.company_id, kind)
        .ok()
        .flatten();
    let mut cfg = existing
        .as_ref()
        .and_then(|e| {
            state
                .repos
                .accounting
                .decrypt_integration_config(e)
                .ok()
                .flatten()
        })
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    cfg.insert("authMode".into(), json!("oauth"));
    cfg.insert("clientId".into(), json!(app.client_id));
    cfg.insert("clientSecret".into(), json!(app.client_secret));
    cfg.insert("accessToken".into(), json!(access_token));
    if let Some(rt) = tokens.get("refresh_token").and_then(Value::as_str) {
        cfg.insert("refreshToken".into(), json!(rt));
    }
    let name = existing
        .map(|e| e.name)
        .unwrap_or_else(|| format!("{prov} ({kind})"));
    let saved_int = state.repos.accounting.upsert_integration(
        &consumed.company_id,
        kind,
        &name,
        &Value::Object(cfg),
        "connected",
    );
    if kind == "google-search-console" {
        if let Ok(rec) = saved_int {
            let endpoints = ma_tools::gsc::GscEndpoints::from_env();
            if let Ok(sites) = ma_tools::gsc::discover_sites(
                &state.client,
                &state.repos,
                &consumed.company_id,
                &endpoints,
            )
            .await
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
        }
    }
    let _ = state.repos.accounting.write_audit(
        Some(&consumed.company_id),
        Some(&consumed.user_id),
        "oauth.connected",
        Some(&format!("{prov}:{kind}")),
        None,
    );
    if return_to == Some("search-console") {
        return Ok(Redirect::temporary(&format!(
            "{base}/#/search-console?oauth=connected"
        )));
    }
    Ok(Redirect::temporary(&format!(
        "{base}/#/cai-dat?tab=integrations&oauth={prov}&status=connected&kind={kind}"
    )))
}

async fn integration_options(
    State(state): State<AppState>,
    Path((company_id, kind)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let rec = state
        .repos
        .accounting
        .find_integration_by_kind(&company_id, &kind)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Integration not found."), &headers)
        })?;
    if kind == "google-search-console" {
        let endpoints = ma_tools::gsc::GscEndpoints::from_env();
        if let Ok(sites) =
            ma_tools::gsc::discover_sites(&state.client, &state.repos, &company_id, &endpoints)
                .await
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
    }
    let saved = state
        .repos
        .oauth
        .list_resources(&rec.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let options: Vec<Value> = saved
        .into_iter()
        .map(|r| json!({ "id": r.resource_id, "name": r.label, "type": r.resource_type }))
        .collect();
    Ok(Json(json!({ "options": options })))
}

async fn update_integration_defaults(
    State(state): State<AppState>,
    Path((company_id, integration_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(raw_body): Json<Value>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let rec = state
        .repos
        .accounting
        .find_integration(&company_id, &integration_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Integration not found."), &headers)
        })?;
    let mut cfg = state
        .repos
        .accounting
        .decrypt_integration_config(&rec)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();

    let source = raw_body
        .get("defaults")
        .and_then(Value::as_object)
        .or_else(|| raw_body.as_object())
        .cloned()
        .unwrap_or_default();
    const ALLOWED: &[&str] = &[
        "siteUrl",
        "propertyId",
        "customerId",
        "pageId",
        "instagramAccountId",
        "adAccountId",
        "organizationUrn",
        "developerToken",
    ];
    for key in ALLOWED {
        if let Some(val) = source.get(*key).and_then(Value::as_str) {
            cfg.insert((*key).to_string(), json!(val));
        }
    }
    let updated = state
        .repos
        .accounting
        .upsert_integration(
            &company_id,
            &rec.kind,
            &rec.name,
            &Value::Object(cfg),
            &rec.status,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "integration": {
            "id": updated.id,
            "kind": updated.kind,
            "name": updated.name,
            "status": updated.status,
            "configured": updated.config_enc.is_some(),
            "lastCheckAt": updated.last_check_at,
        }
    })))
}

async fn reconnect_integration(
    State(state): State<AppState>,
    Path((company_id, integration_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let rec = state
        .repos
        .accounting
        .find_integration(&company_id, &integration_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Integration not found."), &headers)
        })?;
    let prov = if rec.kind.starts_with("google-") {
        "google"
    } else if rec.kind == "meta" {
        "meta"
    } else if rec.kind == "linkedin" {
        "linkedin"
    } else {
        return Err(ApiError::from_headers(
            AppError::validation("This integration does not use OAuth."),
            &headers,
        ));
    };
    let base = callback_base(&state, &headers)?;
    let url = format!(
        "{base}/oauth/{prov}/start?kind={}&companyId={}",
        percent_encoding::utf8_percent_encode(&rec.kind, percent_encoding::NON_ALPHANUMERIC),
        percent_encoding::utf8_percent_encode(&company_id, percent_encoding::NON_ALPHANUMERIC),
    );
    Ok(Json(json!({ "url": url })))
}
