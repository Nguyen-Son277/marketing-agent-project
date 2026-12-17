//! SSRF network boundary validation for outbound HTTP tools, WordPress sites, and browser workers.

use ma_core::{AppError, AppResult};
pub use ma_llm::outbound::*;
use url::Url;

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
        assert!(is_private_ip(
            "::ffff:127.0.0.1".parse::<Ipv6Addr>().unwrap().into()
        ));
        assert!(!is_private_ip("8.8.8.8".parse().unwrap()));
    }
}
