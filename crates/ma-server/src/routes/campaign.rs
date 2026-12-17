//! CampaignLoop & Agency multi-client campaign automation endpoints plus public unsubscribe handler.

use axum::extract::{Path, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use ma_core::AppError;
use ma_db::repos::campaign::{ContactImportInput, CreateCampaignItemInput};
use ma_tools::{decode_unsubscribe_token, parse_contacts_csv};

use crate::http::{
    require_auth_user, require_manage, require_member, require_membership, ApiError, ApiResult,
};
use crate::state::AppState;

/// Registers Agency, CampaignLoop, Audience, Execution Job, Metric, and public unsubscribe routes.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/agencies", get(list_agencies).post(create_agency))
        .route("/api/agencies/{agency_id}", get(get_agency))
        .route(
            "/api/agencies/{agency_id}/clients",
            post(link_agency_client),
        )
        .route(
            "/api/companies/{company_id}/campaign-loop",
            get(campaign_loop_overview),
        )
        .route(
            "/api/companies/{company_id}/automation-policy",
            get(get_policy).patch(update_policy),
        )
        .route(
            "/api/companies/{company_id}/campaigns",
            get(list_campaigns).post(create_campaign),
        )
        .route(
            "/api/companies/{company_id}/campaigns/{campaign_id}/{action}",
            post(campaign_action),
        )
        .route(
            "/api/companies/{company_id}/audiences",
            get(list_audiences).post(create_audience),
        )
        .route(
            "/api/companies/{company_id}/audiences/{audience_id}/contacts",
            get(list_audience_contacts),
        )
        .route(
            "/api/companies/{company_id}/audiences/{audience_id}/import",
            post(import_audience_csv),
        )
        .route(
            "/api/companies/{company_id}/execution-jobs",
            get(list_execution_jobs),
        )
        .route(
            "/api/companies/{company_id}/execution-jobs/{job_id}/attempts",
            get(list_job_attempts),
        )
        .route(
            "/api/companies/{company_id}/campaign-metrics",
            get(list_campaign_metrics),
        )
        .route(
            "/api/public/campaign-loop/unsubscribe/{token}",
            get(public_unsubscribe).post(public_unsubscribe),
        )
}

#[derive(Deserialize)]
struct NameBody {
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LinkClientBody {
    company_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct UpdatePolicyBody {
    enabled: Option<bool>,
    timezone: Option<String>,
    channels: Option<Vec<String>>,
    max_posts_per_day: Option<i64>,
    max_emails_per_day: Option<i64>,
    allowed_hosts: Option<Vec<String>>,
    quiet_start: Option<Option<String>>,
    quiet_end: Option<Option<String>>,
    kill_switch: Option<bool>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CreateCampaignBody {
    name: String,
    #[serde(default = "default_tz")]
    timezone: String,
    objective: Option<String>,
    #[serde(default)]
    items: Vec<CreateCampaignItemInput>,
}

fn default_tz() -> String {
    "Asia/Ho_Chi_Minh".to_string()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImportCsvBody {
    csv: String,
    source: String,
    consent_version: String,
    consent_at: String,
}

async fn list_agencies(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let agencies = state
        .repos
        .campaign
        .list_agencies_for_user(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "agencies": agencies })))
}

async fn create_agency(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<NameBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let agency = state
        .repos
        .campaign
        .create_agency(&user.id, &body.name)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "agency": agency, "clients": [] })),
    ))
}

async fn get_agency(
    State(state): State<AppState>,
    Path(agency_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let agencies = state
        .repos
        .campaign
        .list_agencies_for_user(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let agency = agencies
        .into_iter()
        .find(|a| a.id == agency_id)
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Agency not found."), &headers)
        })?;
    let clients = state
        .repos
        .campaign
        .list_agency_clients(&agency.id, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "agency": agency, "clients": clients })))
}

async fn link_agency_client(
    State(state): State<AppState>,
    Path(agency_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<LinkClientBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let agency_role = state
        .repos
        .campaign
        .agency_role(&agency_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Agency not found."), &headers)
        })?;
    require_manage(&agency_role, &headers)?;
    let company_role = require_membership(&state.repos, &body.company_id, &user, &headers)?;
    require_manage(&company_role, &headers)?;
    state
        .repos
        .campaign
        .link_agency_client(&agency_id, &body.company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let clients = state
        .repos
        .campaign
        .list_agency_clients(&agency_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "clients": clients })))
}

async fn campaign_loop_overview(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let campaigns = state
        .repos
        .campaign
        .list_campaigns(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let policy = state
        .repos
        .campaign
        .get_policy(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let audiences = state
        .repos
        .campaign
        .list_audiences(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let jobs = state
        .repos
        .campaign
        .list_execution_jobs(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let metrics = state
        .repos
        .campaign
        .list_metrics(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "campaigns": campaigns,
        "policy": policy,
        "audiences": audiences,
        "jobs": jobs,
        "metrics": metrics,
    })))
}

async fn get_policy(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let policy = state
        .repos
        .campaign
        .get_policy(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "policy": policy })))
}

async fn update_policy(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdatePolicyBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let qs = body.quiet_start.as_ref().map(|o| o.as_deref());
    let qe = body.quiet_end.as_ref().map(|o| o.as_deref());
    let policy = state
        .repos
        .campaign
        .update_policy(
            &company_id,
            &user.id,
            body.enabled,
            body.timezone.as_deref(),
            body.channels.as_deref(),
            body.max_posts_per_day,
            body.max_emails_per_day,
            body.allowed_hosts.as_deref(),
            qs,
            qe,
            body.kill_switch,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "campaign.policy.update",
        None,
        None,
    );
    Ok(Json(json!({ "policy": policy })))
}

async fn list_campaigns(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let campaigns = state
        .repos
        .campaign
        .list_campaigns(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "campaigns": campaigns })))
}

async fn create_campaign(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CreateCampaignBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    if body.name.trim().is_empty() {
        return Err(ApiError::from_headers(
            AppError::validation("Campaign name is required."),
            &headers,
        ));
    }
    let campaign = state
        .repos
        .campaign
        .create_campaign(
            &company_id,
            &user.id,
            body.name.trim(),
            &body.timezone,
            body.objective.as_deref(),
            &body.items,
        )
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "campaign": campaign }))))
}

async fn campaign_action(
    State(state): State<AppState>,
    Path((company_id, campaign_id, action)): Path<(String, String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let campaign = match action.as_str() {
        "activate" => state
            .repos
            .campaign
            .activate_campaign(&company_id, &campaign_id),
        "pause" => state
            .repos
            .campaign
            .set_campaign_status(&company_id, &campaign_id, "paused"),
        "resume" => state
            .repos
            .campaign
            .set_campaign_status(&company_id, &campaign_id, "running"),
        _ => {
            return Err(ApiError::from_headers(
                AppError::validation("Campaign action must be 'activate', 'pause', or 'resume'."),
                &headers,
            ))
        }
    }
    .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "campaign": campaign })))
}

async fn list_audiences(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let audiences = state
        .repos
        .campaign
        .list_audiences(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "audiences": audiences })))
}

async fn create_audience(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<NameBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let audience = state
        .repos
        .campaign
        .create_audience(&company_id, &body.name)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "audience": audience }))))
}

async fn list_audience_contacts(
    State(state): State<AppState>,
    Path((company_id, audience_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let contacts = state
        .repos
        .campaign
        .list_audience_contacts(&company_id, &audience_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "contacts": contacts })))
}

async fn import_audience_csv(
    State(state): State<AppState>,
    Path((company_id, audience_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ImportCsvBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_member(&role, &headers)?;
    let parsed = parse_contacts_csv(&body.csv);
    let rows: Vec<ContactImportInput> = parsed
        .into_iter()
        .map(|r| ContactImportInput {
            email: r.email,
            name: r.name,
            consent_status: r.consent_status,
            source: Some(body.source.clone()),
            consent_at: Some(body.consent_at.clone()),
            consent_version: Some(body.consent_version.clone()),
        })
        .collect();
    let (inserted, skipped_unsubscribed) = state
        .repos
        .campaign
        .import_contacts(&company_id, &audience_id, &rows)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({
        "result": {
            "inserted": inserted,
            "updated": 0,
            "skippedUnsubscribed": skipped_unsubscribed,
        }
    })))
}

async fn list_execution_jobs(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let jobs = state
        .repos
        .campaign
        .list_execution_jobs(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "jobs": jobs })))
}

async fn list_job_attempts(
    State(state): State<AppState>,
    Path((company_id, job_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let attempts = state
        .repos
        .campaign
        .list_execution_attempts(&company_id, &job_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "attempts": attempts })))
}

async fn list_campaign_metrics(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let metrics = state
        .repos
        .campaign
        .list_metrics(&company_id, 100)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "metrics": metrics })))
}

async fn public_unsubscribe(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    match decode_unsubscribe_token(&state.repos.secrets, &token) {
        Ok((company_id, contact_id)) => {
            let _ = state
                .repos
                .campaign
                .unsubscribe_contact(&company_id, &contact_id);
            (
                StatusCode::OK,
                Html("<!doctype html><html><body><h2>You have been unsubscribed.</h2><p>You will no longer receive campaign emails from this list.</p></body></html>"),
            )
        }
        Err(_) => (
            StatusCode::BAD_REQUEST,
            Html("<!doctype html><html><body><h2>Invalid unsubscribe link.</h2></body></html>"),
        ),
    }
}
