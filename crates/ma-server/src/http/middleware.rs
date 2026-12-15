//! Authentication cookies, global account-access middleware, anti-enumeration tenancy guards,
//! and Origin CSRF protection.

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, Utc};

use ma_core::{resolve_locale, AppError, AppErrorCode};
use ma_db::{PublicUser, Repos};

use crate::http::error::ApiError;
use crate::state::AppState;

/// Session cookie name shared with `apps/web`.
pub const SESSION_COOKIE: &str = "ma_session";

/// Request extension holding the authenticated user for the current HTTP request.
#[derive(Debug, Clone)]
pub struct AuthUser(pub PublicUser);

/// Parses the `ma_session` cookie value from an HTTP `Cookie` header.
pub fn extract_session_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for pair in raw.split(';') {
        let mut parts = pair.trim().splitn(2, '=');
        let key = parts.next()?.trim();
        let val = parts.next()?.trim();
        if key == SESSION_COOKIE && !val.is_empty() {
            return Some(val.to_string());
        }
    }
    None
}

/// Formats a `Set-Cookie` header value for an authenticated `ma_session` token.
pub fn build_session_cookie(token: &str, expires_at: &str) -> HeaderValue {
    let max_age = DateTime::parse_from_rfc3339(expires_at)
        .map(|dt| (dt.with_timezone(&Utc) - Utc::now()).num_seconds().max(60))
        .unwrap_or(14 * 86_400);
    let secure = if std::env::var("NODE_ENV").ok().as_deref() == Some("production") {
        "; Secure"
    } else {
        ""
    };
    let val = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}"
    );
    HeaderValue::from_str(&val).expect("valid Set-Cookie header")
}

/// Formats a `Set-Cookie` header value that immediately clears `ma_session`.
pub fn build_clear_session_cookie() -> HeaderValue {
    let secure = if std::env::var("NODE_ENV").ok().as_deref() == Some("production") {
        "; Secure"
    } else {
        ""
    };
    let val = format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure}");
    HeaderValue::from_str(&val).expect("valid clear Set-Cookie header")
}

/// Global middleware resolving session cookies and enforcing account approval, password rotation,
/// and system-admin-only approval isolation.
pub async fn account_access_middleware(
    State(state): State<AppState>,
    mut req: Request,
    next: Next,
) -> Response {
    let path = req.uri().path().to_string();
    let method = req.method().clone();
    let locale = resolve_locale(
        req.headers()
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    );

    if path.starts_with("/api/")
        && !path.starts_with("/api/public/campaign-loop/unsubscribe/")
        && matches!(
            method,
            Method::POST | Method::PUT | Method::PATCH | Method::DELETE
        )
    {
        if let Err(err) = assert_same_origin(req.headers()) {
            return err.into_response_with_locale(locale);
        }
    }
    // Attach authenticated user whenever a valid `ma_session` cookie is present.
    let maybe_user = extract_session_token(req.headers())
        .and_then(|tok| state.repos.auth.resolve_session(&tok).ok().flatten());
    if let Some(ref user) = maybe_user {
        req.extensions_mut().insert(AuthUser(user.clone()));
    }

    // Bypass access-tier gating for non-API paths, health probes, auth bootstrap routes,
    // MCP OAuth callbacks, and public CampaignLoop unsubscribe links.
    if is_public_or_bypass_path(&method, &path) {
        return next.run(req).await;
    }

    let Some(user) = maybe_user else {
        return ApiError::with_locale(
            AppError::new(
                AppErrorCode::Unauthorized,
                "Your session has expired. Please sign in again.",
            )
            .with_key("errors.auth.sessionExpired"),
            locale,
        )
        .into_response_with_locale(locale);
    };

    // 1. Pending users cannot access any protected API endpoint.
    if user.approval_status != "approved" {
        return ApiError::with_locale(
            AppError::new(
                AppErrorCode::Forbidden,
                "Your account is awaiting admin approval.",
            )
            .with_key("errors.auth.accountPending"),
            locale,
        )
        .into_response_with_locale(locale);
    }

    // 2. Forced password rotation blocks everything except `/api/auth/change-password`.
    if user.must_change_password && path != "/api/auth/change-password" {
        return ApiError::with_locale(
            AppError::forbidden("You must change your password before continuing."),
            locale,
        )
        .into_response_with_locale(locale);
    }

    // 3. System admins are isolated strictly to `/api/admin/*`.
    if user.is_admin && !path.starts_with("/api/admin/") && path != "/api/admin" {
        return ApiError::with_locale(
            AppError::new(
                AppErrorCode::Forbidden,
                "Admin accounts can only use account approval features.",
            )
            .with_key("errors.auth.adminOnlyApproval"),
            locale,
        )
        .into_response_with_locale(locale);
    }

    next.run(req).await
}

fn is_public_or_bypass_path(method: &Method, path: &str) -> bool {
    if path.starts_with("/oauth/") {
        return path.ends_with("/callback");
    }
    if !path.starts_with("/api/") {
        return true;
    }
    if matches!(
        path,
        "/api/system/status"
            | "/api/auth/register"
            | "/api/auth/login"
            | "/api/auth/logout"
            | "/api/auth/me"
    ) {
        return true;
    }
    if path.starts_with("/api/public/campaign-loop/unsubscribe/")
        && (*method == Method::GET || *method == Method::POST)
    {
        return true;
    }
    if *method == Method::GET
        && path.starts_with("/api/companies/")
        && path.contains("/mcp-servers/")
        && path.ends_with("/oauth/callback")
    {
        return true;
    }
    false
}

/// Extracts the authenticated [`PublicUser`] from request headers/extensions or returns `401`.
pub fn require_auth_user(
    extensions: &axum::http::Extensions,
    headers: &HeaderMap,
) -> Result<PublicUser, ApiError> {
    let locale = resolve_locale(
        headers
            .get(header::ACCEPT_LANGUAGE)
            .and_then(|v| v.to_str().ok()),
    );
    extensions
        .get::<AuthUser>()
        .map(|a| a.0.clone())
        .ok_or_else(|| {
            ApiError::with_locale(
                AppError::new(
                    AppErrorCode::Unauthorized,
                    "Your session has expired. Please sign in again.",
                )
                .with_key("errors.auth.sessionExpired"),
                locale,
            )
        })
}

/// Requires an approved system administrator account or returns `403`.
pub fn require_system_admin(
    extensions: &axum::http::Extensions,
    headers: &HeaderMap,
) -> Result<PublicUser, ApiError> {
    let user = require_auth_user(extensions, headers)?;
    if !user.is_admin || user.approval_status != "approved" {
        return Err(ApiError::from_headers(
            AppError::forbidden("System administrator access is required."),
            headers,
        ));
    }
    Ok(user)
}

/// Verifies `user` belongs to `company_id` (or manages it via an agency) and returns their role.
///
/// Missing companies and unauthorized callers both receive `404 not_found` to prevent
/// company ID enumeration.
pub fn require_membership(
    repos: &Repos,
    company_id: &str,
    user: &PublicUser,
    headers: &HeaderMap,
) -> Result<String, ApiError> {
    if let Some(m) = repos
        .auth
        .membership(company_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, headers))?
    {
        return Ok(m.role);
    }
    if let Some(agency_role) = repos
        .campaign
        .agency_role_for_company(company_id, &user.id)
        .map_err(|e| ApiError::from_headers(e, headers))?
    {
        let mapped = match agency_role.as_str() {
            "owner" | "admin" => "admin",
            "operator" => "member",
            _ => "viewer",
        };
        return Ok(mapped.to_string());
    }
    Err(ApiError::from_headers(
        AppError::not_found("Company not found."),
        headers,
    ))
}

/// Ensures `role` has company management privileges (`owner` or `admin`).
pub fn require_manage(role: &str, headers: &HeaderMap) -> Result<(), ApiError> {
    if matches!(role, "owner" | "admin") {
        Ok(())
    } else {
        Err(ApiError::from_headers(
            AppError::new(
                AppErrorCode::Forbidden,
                "Your role is not allowed to perform this action.",
            )
            .with_key("errors.access.roleRequired"),
            headers,
        ))
    }
}

/// Ensures `role` has write-member privileges (`owner`, `admin`, or `member`).
pub fn require_member(role: &str, headers: &HeaderMap) -> Result<(), ApiError> {
    if matches!(role, "owner" | "admin" | "member") {
        Ok(())
    } else {
        Err(ApiError::from_headers(
            AppError::new(
                AppErrorCode::Forbidden,
                "Your role is not allowed to perform this action.",
            )
            .with_key("errors.access.roleRequired"),
            headers,
        ))
    }
}

/// Verifies the HTTP `Origin` header (when present) matches the request `Host` header.
pub fn assert_same_origin(headers: &HeaderMap) -> Result<(), ApiError> {
    if let Some(value) = headers.get(header::ORIGIN) {
        let origin = value.to_str().map_err(|_| {
            ApiError::from_headers(AppError::forbidden("Invalid Origin header."), headers)
        })?;
        let host = headers
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let parsed = url::Url::parse(origin)
            .map_err(|_| ApiError::from_headers(AppError::forbidden("Invalid Origin header."), headers))?;
        let origin_host = match parsed.port() {
            Some(p) => format!("{}:{p}", parsed.host_str().unwrap_or("")),
            None => parsed.host_str().unwrap_or("").to_string(),
        };
        if host.is_empty()
            || !matches!(parsed.scheme(), "http" | "https")
            || origin_host != host
            || headers.get_all(header::ORIGIN).iter().count() != 1
        {
            return Err(ApiError::from_headers(
                AppError::forbidden("Cross-origin requests are not permitted for this action."),
                headers,
            ));
        }
    }
    Ok(())
}

/// Resolves a conversation's owning `company_id` and enforces membership (`404` on mismatch).
pub fn require_conversation_access(
    repos: &Repos,
    conversation_id: &str,
    user: &PublicUser,
    headers: &HeaderMap,
) -> Result<(String, String), ApiError> {
    let company_id = repos
        .work
        .conversation_company_id(conversation_id)
        .map_err(|e| ApiError::from_headers(e, headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Conversation not found."), headers)
        })?;
    let role = require_membership(repos, &company_id, user, headers)?;
    Ok((company_id, role))
}

/// Resolves a task's owning `company_id` and enforces membership (`404` on mismatch).
pub fn require_task_access(
    repos: &Repos,
    task_id: &str,
    user: &PublicUser,
    headers: &HeaderMap,
) -> Result<(String, String), ApiError> {
    let company_id = repos
        .work
        .task_company_id(task_id)
        .map_err(|e| ApiError::from_headers(e, headers))?
        .ok_or_else(|| ApiError::from_headers(AppError::not_found("Task not found."), headers))?;
    let role = require_membership(repos, &company_id, user, headers)?;
    Ok((company_id, role))
}

/// Resolves an artifact's owning `company_id` and enforces membership (`404` on mismatch).
pub fn require_artifact_access(
    repos: &Repos,
    artifact_id: &str,
    user: &PublicUser,
    headers: &HeaderMap,
) -> Result<(String, String), ApiError> {
    let company_id = repos
        .work
        .artifact_company_id(artifact_id)
        .map_err(|e| ApiError::from_headers(e, headers))?
        .ok_or_else(|| {
            ApiError::from_headers(AppError::not_found("Artifact not found."), headers)
        })?;
    let role = require_membership(repos, &company_id, user, headers)?;
    Ok((company_id, role))
}

/// Add baseline response headers, preserving stricter per-download policies.
pub async fn security_headers_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let mut response = next.run(req).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("strict-origin-when-cross-origin"),
    );
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static("default-src 'self'; base-uri 'self'; object-src 'none'; frame-ancestors 'none'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; worker-src 'self' blob:; font-src 'self' data:"));
    if state.config.is_production {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    response
}

pub(crate) fn is_safe_inline_image_mime(mime: &str) -> bool {
    matches!(
        mime,
        "image/png" | "image/jpeg" | "image/webp" | "image/gif"
    )
}
