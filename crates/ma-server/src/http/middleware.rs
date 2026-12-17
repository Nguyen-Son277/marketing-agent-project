//! Authentication cookies, global account-access middleware, anti-enumeration tenancy guards,
//! and Origin CSRF protection.

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::Response;
use chrono::{DateTime, Utc};

use ma_core::{resolve_locale, AppError, AppErrorCode, ServerConfig};
use ma_db::{PublicUser, Repos};

use crate::http::error::{masked_internal_error_response, ApiError, InternalErrorMarker};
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
pub fn build_session_cookie(token: &str, expires_at: &str, secure: bool) -> HeaderValue {
    let max_age = DateTime::parse_from_rfc3339(expires_at)
        .map(|dt| (dt.with_timezone(&Utc) - Utc::now()).num_seconds().max(60))
        .unwrap_or(14 * 86_400);
    let secure_attr = if secure { "; Secure" } else { "" };
    let val = format!(
        "{SESSION_COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure_attr}"
    );
    HeaderValue::from_str(&val).expect("valid Set-Cookie header")
}

/// Formats a `Set-Cookie` header value that immediately clears `ma_session`.
pub fn build_clear_session_cookie(secure: bool) -> HeaderValue {
    let secure_attr = if secure { "; Secure" } else { "" };
    let val = format!("{SESSION_COOKIE}=; HttpOnly; SameSite=Lax; Path=/; Max-Age=0{secure_attr}");
    HeaderValue::from_str(&val).expect("valid clear Set-Cookie header")
}

/// Extracts the caller's IP address for authentication rate limiting.
///
/// Forwarding headers (`CF-Connecting-IP`, `X-Real-IP`, `X-Forwarded-For`) are only
/// consulted when `trust_proxy_headers` is enabled AND the direct TCP peer is a
/// loopback or RFC1918/private address (such as Coolify's Traefik reverse proxy).
pub fn extract_client_ip(
    ext: &axum::http::Extensions,
    headers: &HeaderMap,
    trust_proxy_headers: bool,
) -> String {
    let peer_ip = ext
        .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
        .map(|info| info.0.ip().to_canonical());

    let peer_is_trusted_proxy =
        trust_proxy_headers && peer_ip.is_some_and(ma_llm::outbound::is_private_ip);

    if peer_is_trusted_proxy {
        if let Some(ip) = parse_single_ip_header(headers, "cf-connecting-ip") {
            return ip;
        }
        if let Some(ip) = parse_single_ip_header(headers, "x-real-ip") {
            return ip;
        }
        if let Some(raw_xff) = headers.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            let parsed_ips: Vec<std::net::IpAddr> = raw_xff
                .split(',')
                .filter_map(|part| part.trim().parse::<std::net::IpAddr>().ok())
                .map(|ip| ip.to_canonical())
                .collect();
            if let Some(public_ip) = parsed_ips
                .iter()
                .rev()
                .find(|ip| !ma_llm::outbound::is_private_ip(**ip))
            {
                return public_ip.to_string();
            }
            if let Some(last_ip) = parsed_ips.last() {
                return last_ip.to_string();
            }
        }
    }

    peer_ip.map(|ip| ip.to_string()).unwrap_or_default()
}

fn parse_single_ip_header(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(name)?.to_str().ok()?.trim();
    raw.parse::<std::net::IpAddr>()
        .ok()
        .map(|ip| ip.to_canonical().to_string())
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
        if let Err(err) = assert_same_origin_for_config(req.headers(), &state.config) {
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
    assert_same_origin_with_options(headers, false, None)
}

/// Verifies the HTTP `Origin` header (when present) matches the request `Host` header,
/// additionally accepting normalized `X-Forwarded-Host` and `PUBLIC_BASE_URL` host
/// values when `config.trust_proxy_headers` is enabled.
pub fn assert_same_origin_for_config(
    headers: &HeaderMap,
    config: &ServerConfig,
) -> Result<(), ApiError> {
    assert_same_origin_with_options(
        headers,
        config.trust_proxy_headers,
        config.public_base_url.as_deref(),
    )
}

fn assert_same_origin_with_options(
    headers: &HeaderMap,
    trust_proxy_headers: bool,
    public_base_url: Option<&str>,
) -> Result<(), ApiError> {
    if let Some(value) = headers.get(header::ORIGIN) {
        if headers.get_all(header::ORIGIN).iter().count() != 1 {
            return Err(ApiError::from_headers(
                AppError::forbidden("Cross-origin requests are not permitted for this action."),
                headers,
            ));
        }
        let origin = value.to_str().map_err(|_| {
            ApiError::from_headers(AppError::forbidden("Invalid Origin header."), headers)
        })?;
        let parsed = url::Url::parse(origin).map_err(|_| {
            ApiError::from_headers(AppError::forbidden("Invalid Origin header."), headers)
        })?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(ApiError::from_headers(
                AppError::forbidden("Cross-origin requests are not permitted for this action."),
                headers,
            ));
        }
        let origin_host = normalize_url_authority(&parsed).ok_or_else(|| {
            ApiError::from_headers(AppError::forbidden("Invalid Origin header."), headers)
        })?;

        let mut allowed_hosts = Vec::new();
        if let Some(raw_host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) {
            if let Some(norm) = normalize_host_header(raw_host, Some(parsed.scheme())) {
                allowed_hosts.push(norm);
            }
        }
        if trust_proxy_headers {
            if let Some(raw_xfh) = headers
                .get("x-forwarded-host")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.split(',').next())
            {
                if let Some(norm) = normalize_host_header(raw_xfh, Some(parsed.scheme())) {
                    allowed_hosts.push(norm);
                }
            }
            if let Some(pub_url) = public_base_url.and_then(|u| url::Url::parse(u).ok()) {
                if let Some(norm) = normalize_url_authority(&pub_url) {
                    allowed_hosts.push(norm);
                }
            }
        }

        if allowed_hosts.is_empty() || !allowed_hosts.iter().any(|h| h == &origin_host) {
            return Err(ApiError::from_headers(
                AppError::forbidden("Cross-origin requests are not permitted for this action."),
                headers,
            ));
        }
    }
    Ok(())
}

fn normalize_url_authority(url: &url::Url) -> Option<String> {
    let host = url.host_str()?.trim().to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    match url.port() {
        Some(p) => Some(format!("{host}:{p}")),
        None => Some(host),
    }
}

fn normalize_host_header(raw: &str, scheme: Option<&str>) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    // Split host and optional port while preserving bracketed IPv6 literals such as `[::1]:443`.
    let (host_part, port_part) = if let Some(bracket_end) = trimmed.rfind(']') {
        let host = &trimmed[..=bracket_end];
        let rest = &trimmed[bracket_end + 1..];
        let port = rest.strip_prefix(':');
        (host, port)
    } else if trimmed.matches(':').count() == 1 {
        let (h, p) = trimmed.split_once(':')?;
        (h, Some(p))
    } else {
        (trimmed.as_str(), None)
    };
    if host_part.is_empty() {
        return None;
    }
    match (scheme, port_part) {
        (Some("https"), Some("443")) | (Some("http"), Some("80")) => Some(host_part.to_string()),
        (None, Some("443")) | (None, Some("80")) => Some(host_part.to_string()),
        (_, Some(p)) if !p.is_empty() => Some(format!("{host_part}:{p}")),
        _ => Some(host_part.to_string()),
    }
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

/// Add baseline response headers, preserving stricter per-download policies,
/// and sanitize `500 InternalError` payloads when running in production mode.
pub async fn security_headers_middleware(
    State(state): State<AppState>,
    req: Request,
    next: Next,
) -> Response {
    let mut response = next.run(req).await;
    if state.config.is_production && response.status() == StatusCode::INTERNAL_SERVER_ERROR {
        if let Some(marker) = response.extensions().get::<InternalErrorMarker>().copied() {
            response = masked_internal_error_response(marker.0);
        }
    }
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
    let is_sse = headers
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.to_ascii_lowercase().starts_with("text/event-stream"));
    if is_sse {
        headers.insert(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache, no-transform"),
        );
        headers.insert(
            header::HeaderName::from_static("x-accel-buffering"),
            HeaderValue::from_static("no"),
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

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use axum::extract::ConnectInfo;
    use axum::http::{header, Extensions, HeaderMap, HeaderValue};

    use super::*;

    fn ext_with_ip(ip: [u8; 4]) -> Extensions {
        let mut ext = Extensions::new();
        ext.insert(ConnectInfo(SocketAddr::new(
            IpAddr::V4(Ipv4Addr::from(ip)),
            44321,
        )));
        ext
    }

    #[test]
    fn extract_client_ip_only_trusts_proxy_headers_from_private_peer_when_enabled() {
        let private_peer = ext_with_ip([172, 18, 0, 2]);
        let public_peer = ext_with_ip([198, 51, 100, 10]);

        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("1.2.3.4, 203.0.113.55, 10.0.0.5"),
        );

        // Disabled -> ignores forwarding headers even from private peer.
        assert_eq!(
            extract_client_ip(&private_peer, &headers, false),
            "172.18.0.2"
        );
        // Enabled + private peer -> selects rightmost non-private IP to defeat client spoofing.
        assert_eq!(
            extract_client_ip(&private_peer, &headers, true),
            "203.0.113.55"
        );
        // Enabled + public peer -> refuses to trust client-supplied forwarding headers.
        assert_eq!(
            extract_client_ip(&public_peer, &headers, true),
            "198.51.100.10"
        );

        // Cloudflare header takes priority when present from a trusted proxy peer.
        headers.insert(
            "cf-connecting-ip",
            HeaderValue::from_static("198.51.100.99"),
        );
        assert_eq!(
            extract_client_ip(&private_peer, &headers, true),
            "198.51.100.99"
        );
    }

    #[test]
    fn same_origin_normalizes_case_default_ports_and_forwarded_host() {
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://app.example.com"),
        );
        headers.insert(
            header::HOST,
            HeaderValue::from_static("APP.EXAMPLE.COM:443"),
        );
        assert!(assert_same_origin(&headers).is_ok());

        // Internal proxy Host + X-Forwarded-Host: rejected unless proxy headers trusted.
        let mut proxied = HeaderMap::new();
        proxied.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://app.example.com"),
        );
        proxied.insert(
            header::HOST,
            HeaderValue::from_static("marketing-agent:3000"),
        );
        proxied.insert(
            "x-forwarded-host",
            HeaderValue::from_static("app.example.com:443"),
        );
        assert!(assert_same_origin_with_options(&proxied, false, None).is_err());
        assert!(assert_same_origin_with_options(&proxied, true, None).is_ok());

        // Cross-origin attacker is always rejected even behind trusted proxy.
        let mut evil = proxied.clone();
        evil.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example.com"),
        );
        assert!(
            assert_same_origin_with_options(&evil, true, Some("https://app.example.com")).is_err()
        );
    }

    #[test]
    fn session_cookie_respects_explicit_secure_flag() {
        let dev_cookie = build_session_cookie("tok", "2099-01-01T00:00:00Z", false);
        assert!(!dev_cookie.to_str().unwrap().contains("; Secure"));

        let prod_cookie = build_session_cookie("tok", "2099-01-01T00:00:00Z", true);
        assert!(prod_cookie.to_str().unwrap().contains("; Secure"));

        let clear_prod = build_clear_session_cookie(true);
        assert!(clear_prod.to_str().unwrap().contains("; Secure"));
    }
}
