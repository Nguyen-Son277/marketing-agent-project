//! Authentication (`/api/auth/*`) and company directory (`/api/companies/*`) endpoints.

use axum::extract::{Path, State};
use axum::http::{header, Extensions, HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, patch, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::json;

use ma_core::AppError;
use ma_db::repos::auth::CreateUserInput;
use ma_db::PublicUser;

use crate::http::{
    assert_same_origin_for_config, build_clear_session_cookie, build_session_cookie,
    extract_client_ip, extract_session_token, require_auth_user, require_manage,
    require_membership, ApiError, ApiResult,
};
use crate::state::AppState;

/// Registers authentication and company CRUD endpoints.
pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/auth/register", post(register))
        .route("/api/auth/login", post(login))
        .route("/api/auth/change-password", post(change_password))
        .route("/api/auth/logout", post(logout))
        .route("/api/auth/me", get(me))
        .route("/api/companies", get(list_companies).post(create_company))
        .route(
            "/api/companies/{company_id}",
            patch(rename_company).delete(delete_company),
        )
        .route(
            "/api/companies/{company_id}/members",
            get(list_members).post(add_member),
        )
        .route(
            "/api/companies/{company_id}/members/{member_user_id}",
            patch(update_member_role).delete(remove_member),
        )
}

#[derive(Deserialize)]
struct RegisterBody {
    email: String,
    password: String,
    name: String,
}

#[derive(Deserialize)]
struct LoginBody {
    email: String,
    password: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangePasswordBody {
    current_password: String,
    new_password: String,
}

#[derive(Deserialize)]
struct CompanyNameBody {
    name: String,
}

#[derive(Deserialize)]
struct AddMemberBody {
    email: String,
    role: String,
}

#[derive(Deserialize)]
struct UpdateMemberRoleBody {
    role: String,
}

fn can_view_companies(user: &PublicUser) -> bool {
    user.approval_status == "approved"
        && !user.is_admin
        && user.account_type == "user"
        && !user.must_change_password
}

fn check_auth_limit(
    state: &AppState,
    ext: &Extensions,
    headers: &HeaderMap,
    email: Option<&str>,
) -> ApiResult<()> {
    let ip = extract_client_ip(ext, headers, state.config.trust_proxy_headers);
    let limiter = &state.auth_rate_limiter;
    let allowed = match email {
        Some(email) => {
            limiter.allow(format!("login:{ip}"), 20)
                && limiter.allow(
                    format!("email:{}", ma_core::sha256_hex(email.trim().to_lowercase())),
                    20,
                )
        }
        None => limiter.allow(format!("register:{ip}"), 10),
    };
    if !allowed {
        return Err(ApiError::from_headers(
            AppError::new(
                ma_core::AppErrorCode::RateLimited,
                "Too many requests. Try again later.",
            ),
            headers,
        ));
    }
    Ok(())
}

async fn register(
    State(state): State<AppState>,
    headers: HeaderMap,
    ext: Extensions,
    Json(body): Json<RegisterBody>,
) -> ApiResult<impl IntoResponse> {
    check_auth_limit(&state, &ext, &headers, None)?;
    let user = state
        .repos
        .auth
        .create_user(CreateUserInput {
            email: body.email,
            password: body.password,
            name: body.name,
            is_admin: false,
            approval_status: "pending".to_string(),
            account_type: "user".to_string(),
            must_change_password: false,
        })
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let session = state
        .repos
        .auth
        .create_session(&user.id, state.config.session_ttl_days)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        None,
        Some(&user.id),
        "auth.register",
        Some(&user.email),
        None,
    );
    let cookie = build_session_cookie(
        &session.token,
        &session.expires_at,
        state.config.is_production,
    );
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(header::SET_COOKIE, cookie);
    Ok((
        StatusCode::CREATED,
        resp_headers,
        Json(json!({
            "user": PublicUser::from(&user),
            "companies": [],
        })),
    ))
}

async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    ext: Extensions,
    Json(body): Json<LoginBody>,
) -> ApiResult<impl IntoResponse> {
    check_auth_limit(&state, &ext, &headers, Some(&body.email))?;
    let user = match state.repos.auth.authenticate(
        &body.email,
        &body.password,
        state.config.admin_email.as_deref(),
    ) {
        Ok(u) => u,
        Err(err) => {
            let _ = state.repos.accounting.write_audit(
                None,
                None,
                "auth.login_failed",
                Some(&body.email),
                None,
            );
            return Err(ApiError::from_headers(err, &headers));
        }
    };

    let session = state
        .repos
        .auth
        .create_session(&user.id, state.config.session_ttl_days)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state
        .repos
        .accounting
        .write_audit(None, Some(&user.id), "auth.login", None, None);

    let public_user = PublicUser::from(&user);
    let companies = if can_view_companies(&public_user) {
        state
            .repos
            .auth
            .list_companies_for_user(&user.id)
            .map_err(|e| ApiError::from_headers(e, &headers))?
    } else {
        Vec::new()
    };

    let cookie = build_session_cookie(
        &session.token,
        &session.expires_at,
        state.config.is_production,
    );
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(header::SET_COOKIE, cookie);
    Ok((
        StatusCode::OK,
        resp_headers,
        Json(json!({
            "user": public_user,
            "companies": companies,
        })),
    ))
}

async fn change_password(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<ChangePasswordBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    if user.approval_status != "approved" {
        return Err(ApiError::from_headers(
            AppError::forbidden("Account is awaiting approval."),
            &headers,
        ));
    }
    assert_same_origin_for_config(&headers, &state.config)?;
    state
        .repos
        .auth
        .change_password(&user.id, &body.current_password, &body.new_password)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let session = state
        .repos
        .auth
        .create_session(&user.id, state.config.session_ttl_days)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        None,
        Some(&user.id),
        "auth.password_changed",
        None,
        None,
    );
    let refreshed = state
        .repos
        .auth
        .find_user_by_id(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("User not found."), &headers))?;

    let public_user = PublicUser::from(&refreshed);
    let companies = if can_view_companies(&public_user) {
        state
            .repos
            .auth
            .list_companies_for_user(&user.id)
            .map_err(|e| ApiError::from_headers(e, &headers))?
    } else {
        Vec::new()
    };

    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::SET_COOKIE,
        build_session_cookie(
            &session.token,
            &session.expires_at,
            state.config.is_production,
        ),
    );
    Ok((
        StatusCode::OK,
        resp_headers,
        Json(json!({
            "user": public_user,
            "companies": companies,
        })),
    ))
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(tok) = extract_session_token(&headers) {
        if let Ok(Some(user)) = state.repos.auth.resolve_session(&tok) {
            let _ = state.repos.accounting.write_audit(
                None,
                Some(&user.id),
                "auth.logout",
                None,
                None,
            );
        }
        let _ = state.repos.auth.delete_session_by_token(&tok);
    }
    let mut resp_headers = HeaderMap::new();
    resp_headers.insert(
        header::SET_COOKIE,
        build_clear_session_cookie(state.config.is_production),
    );
    (StatusCode::OK, resp_headers, Json(json!({ "ok": true })))
}

async fn me(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let companies = if can_view_companies(&user) {
        state
            .repos
            .auth
            .list_companies_for_user(&user.id)
            .map_err(|e| ApiError::from_headers(e, &headers))?
    } else {
        Vec::new()
    };
    Ok(Json(json!({
        "user": user,
        "companies": companies,
    })))
}

async fn list_companies(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let companies = state
        .repos
        .auth
        .list_companies_for_user(&user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "companies": companies })))
}

async fn create_company(
    State(state): State<AppState>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CompanyNameBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let name = body.name.trim();
    if name.is_empty() || name.chars().count() > 120 {
        return Err(ApiError::from_headers(
            AppError::validation("Company name must be between 1 and 120 characters."),
            &headers,
        ));
    }
    let company = state
        .repos
        .auth
        .create_company(name, &user.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let presets = state
        .repos
        .team
        .ensure_presets_for_company(&company.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company.id),
        Some(&user.id),
        "company.create",
        Some(name),
        None,
    );
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "company": {
                "id": company.id,
                "name": company.name,
                "slug": company.slug,
                "role": "owner",
            },
            "role": "owner",
            "presets": presets.len(),
        })),
    ))
}

async fn rename_company(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<CompanyNameBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    let updated = state
        .repos
        .auth
        .rename_company(&company_id, &body.name)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "company.rename",
        Some(&updated.name),
        None,
    );
    Ok(Json(json!({
        "company": {
            "id": updated.id,
            "name": updated.name,
            "slug": updated.slug,
            "role": role,
        },
        "role": role,
    })))
}

async fn delete_company(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&role, &headers)?;
    state
        .repos
        .auth
        .delete_company(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        None,
        Some(&user.id),
        "company.delete",
        Some(&company_id),
        None,
    );
    Ok(Json(json!({ "deleted": true })))
}

async fn list_members(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let _role = require_membership(&state.repos, &company_id, &user, &headers)?;
    let members = state
        .repos
        .auth
        .list_company_members(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "members": members })))
}

async fn add_member(
    State(state): State<AppState>,
    Path(company_id): Path<String>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<AddMemberBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let caller_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&caller_role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;

    let role = body.role.trim();
    if !matches!(role, "owner" | "admin" | "member" | "viewer") {
        return Err(ApiError::from_headers(
            AppError::validation("Role must be one of: owner, admin, member, viewer."),
            &headers,
        ));
    }
    if role == "owner" && caller_role != "owner" {
        return Err(ApiError::from_headers(
            AppError::forbidden("Only a company owner can grant the owner role."),
            &headers,
        ));
    }
    let email = body.email.trim().to_lowercase();
    if email.is_empty() || !email.contains('@') {
        return Err(ApiError::from_headers(
            AppError::validation("Enter a valid member email address."),
            &headers,
        ));
    }
    let target = state
        .repos
        .auth
        .find_user_by_email(&email)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(
                AppError::not_found("No account exists for that email address."),
                &headers,
            )
        })?;
    if target.approval_status != "approved" || target.is_admin || target.account_type != "user" {
        return Err(ApiError::from_headers(
            AppError::validation(
                "That account is not an approved workspace user and cannot be added.",
            ),
            &headers,
        ));
    }
    if let Some(existing) = state
        .repos
        .auth
        .membership(&company_id, &target.id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
    {
        if existing.role == "owner" && caller_role != "owner" {
            return Err(ApiError::from_headers(
                AppError::forbidden("Only a company owner can change an owner's role."),
                &headers,
            ));
        }
        state
            .repos
            .auth
            .update_membership_role(&company_id, &target.id, role)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    } else {
        state
            .repos
            .auth
            .add_membership(&company_id, &target.id, role)
            .map_err(|e| ApiError::from_headers(e, &headers))?;
    }
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "company.member.add",
        Some(&target.email),
        Some(json!({ "role": role })),
    );
    let members = state
        .repos
        .auth
        .list_company_members(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok((StatusCode::CREATED, Json(json!({ "members": members }))))
}

async fn update_member_role(
    State(state): State<AppState>,
    Path((company_id, member_user_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
    Json(body): Json<UpdateMemberRoleBody>,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let caller_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&caller_role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;

    let role = body.role.trim();
    if !matches!(role, "owner" | "admin" | "member" | "viewer") {
        return Err(ApiError::from_headers(
            AppError::validation("Role must be one of: owner, admin, member, viewer."),
            &headers,
        ));
    }
    let existing = state
        .repos
        .auth
        .membership(&company_id, &member_user_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company member not found."), &headers)
        })?;
    if (existing.role == "owner" || role == "owner") && caller_role != "owner" {
        return Err(ApiError::from_headers(
            AppError::forbidden("Only a company owner can grant or revoke the owner role."),
            &headers,
        ));
    }
    state
        .repos
        .auth
        .update_membership_role(&company_id, &member_user_id, role)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "company.member.role",
        Some(&member_user_id),
        Some(json!({ "role": role })),
    );
    let members = state
        .repos
        .auth
        .list_company_members(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "members": members })))
}

async fn remove_member(
    State(state): State<AppState>,
    Path((company_id, member_user_id)): Path<(String, String)>,
    ext: Extensions,
    headers: HeaderMap,
) -> ApiResult<impl IntoResponse> {
    let user = require_auth_user(&ext, &headers)?;
    let caller_role = require_membership(&state.repos, &company_id, &user, &headers)?;
    require_manage(&caller_role, &headers)?;
    assert_same_origin_for_config(&headers, &state.config)?;

    let existing = state
        .repos
        .auth
        .membership(&company_id, &member_user_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Company member not found."), &headers)
        })?;
    if existing.role == "owner" && caller_role != "owner" {
        return Err(ApiError::from_headers(
            AppError::forbidden("Only a company owner can remove an owner."),
            &headers,
        ));
    }
    state
        .repos
        .auth
        .remove_membership(&company_id, &member_user_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    let _ = state.repos.accounting.write_audit(
        Some(&company_id),
        Some(&user.id),
        "company.member.remove",
        Some(&member_user_id),
        None,
    );
    let members = state
        .repos
        .auth
        .list_company_members(&company_id)
        .map_err(|e| ApiError::from_headers(e, &headers))?;
    Ok(Json(json!({ "members": members })))
}
