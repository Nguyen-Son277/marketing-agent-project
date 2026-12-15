//! SSRF network boundary validation for outbound HTTP tools, WordPress sites, and browser workers.

use std::net::{IpAddr, Ipv4Addr};

use tokio::net::lookup_host;
use url::Url;

use ma_core::{AppError, AppErrorCode, AppResult};

/// Returns `true` if `ip` belongs to a loopback, RFC1918 private, link-local,
/// multicast, unspecified, or IPv4-mapped private IPv6 range.
pub fn is_private_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_private_v4(v4),
        IpAddr::V6(v6) => {
            if let Some(mapped) = v6.to_ipv4_mapped() {
                return is_private_v4(mapped);
            }
            v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (v6.segments()[0] & 0xfe00) == 0xfc00 // fc00::/7 ULA
                || (v6.segments()[0] & 0xffc0) == 0xfe80 // fe80::/10 link-local
        }
    }
}

fn is_private_v4(v4: Ipv4Addr) -> bool {
    let o = v4.octets();
    v4.is_loopback()
        || v4.is_private()
        || v4.is_link_local()
        || v4.is_unspecified()
        || v4.is_broadcast()
        || v4.is_multicast()
        || (o[0] == 100 && (o[1] & 0xc0) == 64) // 100.64.0.0/10 CGNAT
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        || (o[0] == 198 && (o[1] == 18 || o[1] == 19))
}

/// Validates that `raw_url` uses `http`/`https`, does not target `.local`/`.internal`/localhost,
/// and resolves via DNS strictly to public IP addresses.
pub async fn assert_public_url(raw_url: &str, require_https: bool) -> AppResult<Url> {
    let parsed = Url::parse(raw_url)
        .map_err(|e| AppError::validation(format!("Invalid URL '{raw_url}': {e}")))?;
    let scheme = parsed.scheme();
    if require_https {
        if scheme != "https" {
            return Err(AppError::forbidden("Only HTTPS URLs are permitted."));
        }
    } else if scheme != "http" && scheme != "https" {
        return Err(AppError::forbidden("Only HTTP/HTTPS URLs are permitted."));
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::validation("URL is missing a host."))?
        .to_ascii_lowercase();

    if host == "localhost"
        || host.ends_with(".localhost")
        || host.ends_with(".local")
        || host.ends_with(".internal")
        || host == "metadata.google.internal"
    {
        return Err(AppError::new(
            AppErrorCode::Forbidden,
            format!("Host '{host}' is blocked because it is in a private range."),
        )
        .with_key("errors.tool.hostBlocked")
        .with_param("host", host));
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(ip) {
            return Err(AppError::new(
                AppErrorCode::Forbidden,
                format!("Address '{host}' is blocked because it is in a private range."),
            )
            .with_key("errors.tool.hostBlocked")
            .with_param("host", host.clone()));
        }
        return Ok(parsed);
    }

    let port = parsed.port_or_known_default().unwrap_or(443);
    let addrs = lookup_host((host.as_str(), port))
        .await
        .map_err(|e| AppError::tool_error(format!("DNS lookup failed for '{host}': {e}")))?;
    for addr in addrs {
        if is_private_ip(addr.ip()) {
            return Err(AppError::new(
                AppErrorCode::Forbidden,
                format!("Host '{host}' resolved to private IP and is blocked."),
            )
            .with_key("errors.tool.hostBlocked")
            .with_param("host", host.clone()));
        }
    }
    Ok(parsed)
}

/// Validates a `browser-worker` endpoint origin against the configured `BROWSER_WORKER_ALLOWED_ORIGINS`.
pub fn assert_browser_worker_origin(endpoint: &str, allowed_origins: &[String]) -> AppResult<Url> {
    let parsed = Url::parse(endpoint)
        .map_err(|e| AppError::validation(format!("Invalid browser worker URL: {e}")))?;
    let origin = parsed.origin().ascii_serialization();
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    if parsed.scheme() != "https"
        && host != "127.0.0.1"
        && host != "localhost"
        && host != "::1"
        && host != "browser-worker"
    {
        return Err(AppError::forbidden(
            "Non-HTTPS browser worker endpoints are only allowed on loopback or browser-worker host.",
        ));
    }
    let normalized = origin.trim_end_matches('/');
    if !allowed_origins
        .iter()
        .any(|o| o.trim_end_matches('/').eq_ignore_ascii_case(normalized))
    {
        return Err(AppError::forbidden(format!(
            "Browser worker origin '{normalized}' is not in BROWSER_WORKER_ALLOWED_ORIGINS."
        )));
    }
    Ok(parsed)
}

#[cfg(test)]
mod tests {
    use std::net::Ipv6Addr;

    use super::*;

    #[test]
    fn private_ip_classifier_blocks_rfc1918_and_mapped_v6() {
        assert!(is_private_ip("127.0.0.1".parse().unwrap()));
        assert!(is_private_ip("10.0.0.5".parse().unwrap()));
        assert!(is_private_ip("192.168.1.1".parse().unwrap()));
        assert!(is_private_ip("169.254.169.254".parse().unwrap()));
        assert!(is_private_ip("::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap().into()));
        assert!(!is_private_ip("8.8.8.8".parse().unwrap()));
    }
}
