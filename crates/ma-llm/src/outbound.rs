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
    o[0]==0 || o[0]>=240 || v4.is_loopback()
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
/// and rejects private literal IPs unless explicitly permitted.
pub fn assert_url_syntax_safe(
    raw_url: &str,
    require_https: bool,
    origins: &[String],
) -> AppResult<Url> {
    let parsed = Url::parse(raw_url).map_err(|e| AppError::validation(e.to_string()))?;
    let scheme = parsed.scheme();
    if require_https {
        if scheme != "https" {
            return Err(AppError::forbidden("Only HTTPS URLs are permitted."));
        }
    } else if scheme != "http" && scheme != "https" {
        return Err(AppError::forbidden("Only HTTP/HTTPS URLs are permitted."));
    }

    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::forbidden("URL credentials forbidden."));
    }
    if allowed(&parsed, origins) {
        return Ok(parsed);
    }
    let host = parsed
        .host_str()
        .ok_or_else(|| AppError::validation("URL is missing a host."))?
        .trim_end_matches('.')
        .trim_matches(['[', ']'])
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

    Ok(parsed)
}
use reqwest::{
    dns::{Addrs, Name, Resolve, Resolving},
    Client,
};
use std::{net::SocketAddr, sync::Arc, time::Duration};
fn allowed(url: &Url, origins: &[String]) -> bool {
    origins.iter().filter_map(|o| Url::parse(o).ok()).any(|o| {
        o.path() == "/"
            && o.query().is_none()
            && o.fragment().is_none()
            && o.username().is_empty()
            && o.password().is_none()
            && o.origin() == url.origin()
    })
}
/// Resolve once and reject mixed DNS answers.
pub async fn resolve_public_addrs(host: &str, port: u16) -> AppResult<Vec<SocketAddr>> {
    let name = host.trim_end_matches('.').to_ascii_lowercase();
    if name == "localhost"
        || name.ends_with(".localhost")
        || name.ends_with(".internal")
        || name.ends_with(".local")
    {
        return Err(AppError::forbidden("Private hostname."));
    }
    let addrs: Vec<_> = lookup_host((host, port))
        .await
        .map_err(|_| AppError::tool_error("DNS lookup failed."))?
        .collect();
    if addrs.is_empty() || addrs.iter().any(|a| is_private_ip(a.ip())) {
        return Err(AppError::forbidden("No safe DNS answer."));
    }
    Ok(addrs)
}
/// Validate public HTTP destinations including DNS before dispatch.
pub async fn assert_public_url(raw: &str, require_https: bool) -> AppResult<Url> {
    let url = assert_url_syntax_safe(raw, require_https, &[])?;
    if let Some(host) = url.domain() {
        resolve_public_addrs(host, url.port_or_known_default().unwrap_or(443)).await?;
    }
    Ok(url)
}
struct SafeDnsResolver;
impl Resolve for SafeDnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let addresses = resolve_public_addrs(name.as_str(), 0)
                .await
                .map_err(|_| std::io::Error::from(std::io::ErrorKind::PermissionDenied))?;
            Ok(Box::new(addresses.into_iter()) as Addrs)
        })
    }
}
fn builder(timeout: Duration) -> reqwest::ClientBuilder {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(timeout)
}
/// Use only for allowlisted origins.
pub fn build_worker_http_client(timeout: Duration) -> AppResult<Client> {
    builder(timeout)
        .build()
        .map_err(|e| AppError::internal(e.to_string()))
}
/// Callers also validate literal IPs, which bypass reqwest DNS resolution.
pub fn build_public_http_client(timeout: Duration) -> AppResult<Client> {
    builder(timeout)
        .dns_resolver(Arc::new(SafeDnsResolver))
        .build()
        .map_err(|e| AppError::internal(e.to_string()))
}
/// Select the unrestricted resolver only for an exact administrator-approved origin.
#[derive(Clone)]
pub struct LlmClient {
    public: Client,
    private: Client,
    origins: Vec<String>,
}
impl LlmClient {
    pub(crate) fn for_url(&self, raw: &str) -> AppResult<&Client> {
        let url = assert_url_syntax_safe(raw, false, &self.origins)?;
        Ok(if allowed(&url, &self.origins) {
            &self.private
        } else {
            &self.public
        })
    }
}
/// Build isolated pools for public and explicitly private LLM endpoints.
pub fn build_llm_http_client(timeout: Duration, origins: &[String]) -> AppResult<LlmClient> {
    Ok(LlmClient {
        public: build_public_http_client(timeout)?,
        private: build_worker_http_client(timeout)?,
        origins: origins.to_vec(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn destination_policy() {
        for url in [
            "http://[::1]",
            "http://169.254.169.254",
            "https://example.local.",
            "file:///tmp",
            "http://localhost",
        ] {
            assert!(assert_url_syntax_safe(url, false, &[]).is_err());
        }
        assert!(SafeDnsResolver
            .resolve("localhost".parse().unwrap())
            .await
            .is_err());
        let client =
            build_llm_http_client(Duration::from_secs(1), &["http://127.0.0.1:11434".into()])
                .unwrap();
        assert!(client.for_url("http://127.0.0.1:11434/v1").is_ok());
        assert!(client.for_url("http://127.0.0.1:80").is_err());
        assert!(client.for_url("https://example.org").is_ok());
    }
}
