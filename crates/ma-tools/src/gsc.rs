//! Google Search Console (GSC) API client, dual authentication (Google OAuth 2.0 PKCE with
//! automatic refresh + Google Cloud Service Account RS256 JWT signing), two-period Search
//! Analytics synchronization, deterministic SEO content opportunity diagnostics, and built-in
//! agent tool handlers (`gsc_query`, `gsc_inspect_url`, `gsc_opportunities`).

use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::{STANDARD as B64_STANDARD, URL_SAFE_NO_PAD as B64_URL};
use base64::Engine as _;
use chrono::{Duration as ChronoDuration, NaiveDate, Utc};
use parking_lot::Mutex;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use ring::rand::SystemRandom;
use ring::signature::{RsaKeyPair, RSA_PKCS1_SHA256};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use ma_core::{slugify, truncate_str, AppError, AppResult};
use ma_db::repos::gsc::{GscPropertyRecord, SaveGscSnapshotInput};
use ma_db::Repos;

use crate::registry::ToolOutput;

const DEFAULT_GSC_API_BASE: &str = "https://searchconsole.googleapis.com";
const DEFAULT_GOOGLE_TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const GSC_SCOPE_READONLY: &str = "https://www.googleapis.com/auth/webmasters.readonly";

/// Configurable Google Search Console & OAuth token endpoints (overridable for offline tests).
#[derive(Debug, Clone)]
pub struct GscEndpoints {
    pub api_base: String,
    pub oauth_token_url: String,
}

impl GscEndpoints {
    /// Resolves endpoints from `GSC_API_BASE_URL` / `GSC_OAUTH_TOKEN_URL` or defaults to Google APIs.
    pub fn from_env() -> Self {
        let api_base = std::env::var("GSC_API_BASE_URL")
            .ok()
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_GSC_API_BASE.to_string());
        let oauth_token_url = std::env::var("GSC_OAUTH_TOKEN_URL")
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| DEFAULT_GOOGLE_TOKEN_URL.to_string());
        Self {
            api_base,
            oauth_token_url,
        }
    }
}

/// Summary of the current company's Google Search Console credential status.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscConnectionSummary {
    pub connected: bool,
    pub auth_mode: String,
    pub account_label: Option<String>,
    pub integration_id: Option<String>,
    pub status: Option<String>,
}

/// Validated Google Cloud Service Account JSON payload (only safe fields kept).
#[derive(Debug, Clone)]
pub struct ParsedServiceAccount {
    pub client_email: String,
    pub private_key: String,
    pub private_key_id: Option<String>,
    pub project_id: Option<String>,
}

/// A verified Search Console property returned by `GET /webmasters/v3/sites`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscDiscoveredSite {
    pub site_url: String,
    pub permission_level: String,
    pub host: Option<String>,
    pub already_added: bool,
}

/// Raw Search Analytics row from Google Search Console API.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscRawRow {
    pub keys: Vec<String>,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

/// Aggregate KPI metrics comparing current period vs equal-length previous period.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscMetricSummary {
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
    pub prev_clicks: f64,
    pub prev_impressions: f64,
    pub prev_ctr: f64,
    pub prev_position: f64,
    pub clicks_delta_pct: Option<f64>,
    pub impressions_delta_pct: Option<f64>,
    /// Percentage-point delta (e.g. `+1.2` means CTR rose by 1.2 percentage points).
    pub ctr_delta_pp: Option<f64>,
    /// Positive means rank improved (e.g., prev 8.0 -> current 5.5 gives `+2.5`).
    pub position_delta: Option<f64>,
}

/// Daily Search Analytics time-series point for trend charts.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscDailyPoint {
    pub date: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

/// Device breakdown row (`DESKTOP`, `MOBILE`, `TABLET`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscDeviceRow {
    pub device: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

/// Keyword (query) performance row with previous-period deltas and best ranking page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscQueryRow {
    pub query: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
    pub prev_clicks: f64,
    pub prev_impressions: f64,
    pub prev_position: Option<f64>,
    pub clicks_delta_pct: Option<f64>,
    pub position_delta: Option<f64>,
    pub top_page: Option<String>,
    pub page_count: usize,
}

/// Top keyword linked directly to a specific page (from `["query", "page"]` dimension).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscPageTopQuery {
    pub query: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
}

/// Page/post performance row enriched with top keywords and Content Plan tracking match.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscPageRow {
    pub page: String,
    pub path: String,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
    pub prev_clicks: f64,
    pub prev_impressions: f64,
    pub prev_position: Option<f64>,
    pub clicks_delta_pct: Option<f64>,
    pub position_delta: Option<f64>,
    pub top_queries: Vec<GscPageTopQuery>,
    pub in_content_plan: bool,
    pub content_plan_title: Option<String>,
    pub content_plan_status: Option<String>,
}

/// Deterministic actionable SEO opportunity derived from GSC two-period analytics.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscOpportunity {
    pub id: String,
    /// `striking_distance` | `low_ctr` | `content_decay` | `content_gap` | `cannibalization`
    pub kind: String,
    /// `high` | `medium` | `low`
    pub priority: String,
    /// `update_content` | `optimize_snippet` | `create_new_content` | `consolidate_pages`
    pub recommended_action: String,
    pub title: String,
    pub reason: String,
    pub query: Option<String>,
    pub page: Option<String>,
    pub competing_pages: Vec<String>,
    pub clicks: f64,
    pub impressions: f64,
    pub ctr: f64,
    pub position: f64,
    pub prev_clicks: Option<f64>,
    pub prev_position: Option<f64>,
    pub estimated_upside_clicks: f64,
}

/// Complete analytics snapshot payload persisted inside `gsc_snapshots.payload_json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscAnalyticsPayload {
    pub property_id: String,
    pub site_url: String,
    pub label: String,
    pub range_days: i64,
    pub start_date: String,
    pub end_date: String,
    pub prev_start_date: String,
    pub prev_end_date: String,
    pub synced_at: String,
    pub summary: GscMetricSummary,
    pub daily: Vec<GscDailyPoint>,
    pub devices: Vec<GscDeviceRow>,
    pub queries: Vec<GscQueryRow>,
    pub pages: Vec<GscPageRow>,
    pub opportunities: Vec<GscOpportunity>,
    pub opportunity_counts: BTreeMap<String, usize>,
}

/// Normalized result returned by the Google URL Inspection API.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscUrlInspectionResult {
    pub inspected_url: String,
    pub site_url: String,
    pub verdict: String,
    pub coverage_state: Option<String>,
    pub indexing_state: Option<String>,
    pub robots_txt_state: Option<String>,
    pub page_fetch_state: Option<String>,
    pub google_canonical: Option<String>,
    pub user_canonical: Option<String>,
    pub last_crawl_time: Option<String>,
    pub crawled_as: Option<String>,
    pub mobile_verdict: Option<String>,
    pub inspection_result_link: Option<String>,
}

/// Query parameters for ad-hoc Search Analytics queries (used by `gsc_query` agent & MCP tools).
#[derive(Debug, Clone)]
pub struct GscSearchQueryParams {
    pub site_url: String,
    pub start_date: String,
    pub end_date: String,
    pub dimensions: Vec<String>,
    pub row_limit: usize,
    pub url_filter: Option<String>,
    pub query_filter: Option<String>,
}

#[derive(Debug, Clone)]
struct CachedToken {
    access_token: String,
    expires_at: Instant,
}

static SA_TOKEN_CACHE: OnceLock<Mutex<HashMap<String, CachedToken>>> = OnceLock::new();

fn sa_token_cache() -> &'static Mutex<HashMap<String, CachedToken>> {
    SA_TOKEN_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/* ----------------------------------------------------------- Date & URL utils */

/// Computes equal-length current and previous date windows, excluding the most recent 3 incomplete GSC days.
pub fn compute_comparison_windows(
    today: NaiveDate,
    range_days: i64,
) -> (String, String, String, String) {
    let days = match range_days {
        7 => 7,
        90 => 90,
        _ => 28,
    };
    let end = today - ChronoDuration::days(3);
    let start = end - ChronoDuration::days(days - 1);
    let prev_end = start - ChronoDuration::days(1);
    let prev_start = prev_end - ChronoDuration::days(days - 1);
    (
        start.format("%Y-%m-%d").to_string(),
        end.format("%Y-%m-%d").to_string(),
        prev_start.format("%Y-%m-%d").to_string(),
        prev_end.format("%Y-%m-%d").to_string(),
    )
}

/// Extracts a normalized lowercase hostname (without leading `www.`) from a GSC property or URL.
pub fn extract_property_host(site_url: &str) -> Option<String> {
    let trimmed = site_url.trim();
    if let Some(domain) = trimmed.strip_prefix("sc-domain:") {
        let host = domain.trim().trim_end_matches('/').to_ascii_lowercase();
        if host.is_empty() {
            return None;
        }
        return Some(host.strip_prefix("www.").unwrap_or(&host).to_string());
    }
    let parsed = Url::parse(trimmed).ok()?;
    let host = parsed.host_str()?.to_ascii_lowercase();
    Some(host.strip_prefix("www.").unwrap_or(&host).to_string())
}

/// Normalizes a full URL into a lowercase canonical path (`/` for homepage, no trailing slash otherwise).
pub fn normalize_url_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let path_str = if let Ok(url) = Url::parse(trimmed) {
        url.path().to_string()
    } else if trimmed.starts_with('/') {
        trimmed.split(['?', '#']).next().unwrap_or("/").to_string()
    } else {
        format!("/{}", trimmed.split(['?', '#']).next().unwrap_or(""))
    };
    let lower = path_str.to_ascii_lowercase();
    let clean = lower.trim_end_matches('/');
    if clean.is_empty() {
        "/".to_string()
    } else {
        clean.to_string()
    }
}

fn is_homepage_or_shallow_archive(url_str: &str) -> bool {
    let path = normalize_url_path(url_str);
    if path == "/" {
        return true;
    }
    let segments: Vec<&str> = path.trim_start_matches('/').split('/').collect();
    if segments.len() == 1 {
        return matches!(
            segments[0],
            "blog"
                | "news"
                | "tin-tuc"
                | "bai-viet"
                | "articles"
                | "category"
                | "danh-muc"
                | "tag"
                | "tags"
                | "products"
                | "san-pham"
                | "shop"
        );
    }
    matches!(
        segments[0],
        "category" | "danh-muc" | "tag" | "tags" | "author" | "page"
    )
}

/* ----------------------------------------------------------- Service Account */

/// Parses and validates a Google Cloud Service Account JSON string.
///
/// Rejects malformed JSON or invalid PKCS#8 RSA private keys immediately before saving.
pub fn parse_service_account_json(raw_json: &str) -> AppResult<ParsedServiceAccount> {
    let val: Value = serde_json::from_str(raw_json.trim())
        .map_err(|_| AppError::validation("Service Account JSON is not valid JSON."))?;
    let obj = val
        .as_object()
        .ok_or_else(|| AppError::validation("Service Account JSON must be a JSON object."))?;
    if let Some(kind) = obj.get("type").and_then(Value::as_str) {
        if kind != "service_account" {
            return Err(AppError::validation(format!(
                "Expected Google JSON key with type='service_account', got '{kind}'."
            )));
        }
    }
    let client_email = obj
        .get("client_email")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| s.contains('@') && !s.is_empty())
        .ok_or_else(|| {
            AppError::validation("Service Account JSON is missing a valid 'client_email'.")
        })?
        .to_string();
    let private_key = obj
        .get("private_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Service Account JSON is missing 'private_key'."))?
        .to_string();

    // Validate PKCS#8 private key immediately so invalid keys never get stored.
    let _ = parse_pkcs8_rsa_key(&private_key)?;

    Ok(ParsedServiceAccount {
        client_email,
        private_key,
        private_key_id: obj
            .get("private_key_id")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
        project_id: obj
            .get("project_id")
            .and_then(Value::as_str)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty()),
    })
}

fn parse_pkcs8_rsa_key(pem: &str) -> AppResult<RsaKeyPair> {
    let normalized = pem.replace("\\n", "\n");
    let mut b64 = String::with_capacity(normalized.len());
    for line in normalized.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("-----") {
            continue;
        }
        b64.push_str(trimmed);
    }
    let der = B64_STANDARD.decode(b64.as_bytes()).map_err(|_| {
        AppError::validation("Service Account 'private_key' is not valid base64 PEM.")
    })?;
    RsaKeyPair::from_pkcs8(&der).map_err(|_| {
        AppError::validation("Service Account 'private_key' must be a valid PKCS#8 RSA key.")
    })
}

/// Signs a Google OAuth 2.0 JWT assertion (`RS256`) for `webmasters.readonly`.
pub fn sign_service_account_jwt(
    client_email: &str,
    private_key_pem: &str,
    private_key_id: Option<&str>,
    token_aud: &str,
    now_unix: i64,
) -> AppResult<String> {
    let key_pair = parse_pkcs8_rsa_key(private_key_pem)?;
    let header = match private_key_id {
        Some(kid) if !kid.is_empty() => json!({ "alg": "RS256", "typ": "JWT", "kid": kid }),
        _ => json!({ "alg": "RS256", "typ": "JWT" }),
    };
    let claims = json!({
        "iss": client_email,
        "scope": GSC_SCOPE_READONLY,
        "aud": token_aud,
        "iat": now_unix,
        "exp": now_unix + 3600,
    });
    let header_b64 = B64_URL.encode(
        serde_json::to_vec(&header)
            .map_err(|e| AppError::internal(format!("Failed encoding JWT header: {e}")))?,
    );
    let claims_b64 = B64_URL.encode(
        serde_json::to_vec(&claims)
            .map_err(|e| AppError::internal(format!("Failed encoding JWT claims: {e}")))?,
    );
    let signing_input = format!("{header_b64}.{claims_b64}");
    let rng = SystemRandom::new();
    let mut signature = vec![0u8; key_pair.public().modulus_len()];
    key_pair
        .sign(
            &RSA_PKCS1_SHA256,
            &rng,
            signing_input.as_bytes(),
            &mut signature,
        )
        .map_err(|_| AppError::internal("Failed signing Service Account JWT assertion."))?;
    let sig_b64 = B64_URL.encode(&signature);
    Ok(format!("{signing_input}.{sig_b64}"))
}

/* ---------------------------------------------------------- Connection info */

/// Summarizes the company's GSC credential without ever leaking secrets.
pub fn inspect_connection(repos: &Repos, company_id: &str) -> AppResult<GscConnectionSummary> {
    let Some(rec) = repos
        .accounting
        .find_integration_by_kind(company_id, "google-search-console")?
    else {
        return Ok(GscConnectionSummary {
            connected: false,
            auth_mode: "none".to_string(),
            account_label: None,
            integration_id: None,
            status: None,
        });
    };
    let cfg = repos
        .accounting
        .decrypt_integration_config(&rec)?
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let is_sa = cfg.get("authMode").and_then(Value::as_str) == Some("service_account")
        || cfg.contains_key("privateKey");
    let (connected, auth_mode, account_label) = if is_sa {
        let email = cfg
            .get("clientEmail")
            .and_then(Value::as_str)
            .map(str::to_string);
        let has_key = cfg
            .get("privateKey")
            .and_then(Value::as_str)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        (
            email.is_some() && has_key,
            "service_account".to_string(),
            email,
        )
    } else {
        let has_token = cfg
            .get("accessToken")
            .or_else(|| cfg.get("refreshToken"))
            .and_then(Value::as_str)
            .map(|s| !s.trim().is_empty())
            .unwrap_or(false);
        let label = cfg
            .get("accountEmail")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| Some(rec.name.clone()));
        (has_token, "oauth".to_string(), label)
    };
    Ok(GscConnectionSummary {
        connected,
        auth_mode,
        account_label,
        integration_id: Some(rec.id),
        status: Some(rec.status),
    })
}

/// Clears any in-memory cached Service Account token for `company_id`.
pub fn invalidate_token_cache(company_id: &str) {
    let prefix = format!("{company_id}:");
    sa_token_cache()
        .lock()
        .retain(|k, _| !k.starts_with(&prefix));
}

/* ----------------------------------------------------------- Token exchange */

async fn exchange_service_account_token(
    client: &Client,
    endpoints: &GscEndpoints,
    company_id: &str,
    client_email: &str,
    private_key: &str,
    private_key_id: Option<&str>,
) -> AppResult<String> {
    let cache_key = format!(
        "{company_id}:{client_email}:{}",
        private_key_id.unwrap_or("default")
    );
    if let Some(cached) = sa_token_cache().lock().get(&cache_key).cloned() {
        if cached.expires_at > Instant::now() + Duration::from_secs(60) {
            return Ok(cached.access_token);
        }
    }
    let now_unix = Utc::now().timestamp();
    let assertion = sign_service_account_jwt(
        client_email,
        private_key,
        private_key_id,
        &endpoints.oauth_token_url,
        now_unix,
    )?;
    let resp = client
        .post(&endpoints.oauth_token_url)
        .timeout(Duration::from_secs(20))
        .form(&[
            ("grant_type", "urn:ietf:params:oauth:grant-type:jwt-bearer"),
            ("assertion", assertion.as_str()),
        ])
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("Google OAuth token exchange failed: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body
            .get("error_description")
            .or_else(|| body.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("Google rejected the Service Account credentials.");
        return Err(AppError::unauthorized(format!("GSC auth failed: {msg}")));
    }
    let token = body
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::tool_error("Google OAuth response missing access_token."))?
        .to_string();
    let expires_in = body
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(3600)
        .clamp(120, 3600);
    sa_token_cache().lock().insert(
        cache_key,
        CachedToken {
            access_token: token.clone(),
            expires_at: Instant::now() + Duration::from_secs(expires_in),
        },
    );
    Ok(token)
}

async fn refresh_oauth_token(
    client: &Client,
    endpoints: &GscEndpoints,
    client_id: &str,
    client_secret: &str,
    refresh_token: &str,
) -> AppResult<String> {
    let resp = client
        .post(&endpoints.oauth_token_url)
        .timeout(Duration::from_secs(20))
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("refresh_token", refresh_token),
            ("grant_type", "refresh_token"),
        ])
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("Google OAuth refresh failed: {e}")))?;
    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = body
            .get("error_description")
            .or_else(|| body.get("error"))
            .and_then(Value::as_str)
            .unwrap_or("Refresh token expired or revoked. Please reconnect Google Search Console.");
        return Err(AppError::unauthorized(format!(
            "GSC OAuth refresh failed: {msg}"
        )));
    }
    body.get("access_token")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::tool_error("Google OAuth refresh response missing access_token."))
}

enum GscAuthContext {
    ServiceAccount {
        client_email: String,
        private_key: String,
        private_key_id: Option<String>,
    },
    OAuth {
        integration_kind: String,
        integration_name: String,
        cfg: serde_json::Map<String, Value>,
        access_token: String,
    },
}

fn load_gsc_auth_context(repos: &Repos, company_id: &str) -> AppResult<GscAuthContext> {
    let rec = repos
        .accounting
        .find_integration_by_kind(company_id, "google-search-console")?
        .ok_or_else(|| {
            AppError::needs_configuration(
                "Google Search Console is not connected for this company.",
            )
            .with_key("errors.tool.notConfigured")
            .with_param("tool", "google-search-console")
        })?;
    let cfg = repos
        .accounting
        .decrypt_integration_config(&rec)?
        .and_then(|v| v.as_object().cloned())
        .ok_or_else(|| {
            AppError::needs_configuration("Google Search Console configuration is missing.")
        })?;
    let is_sa = cfg.get("authMode").and_then(Value::as_str) == Some("service_account")
        || cfg.contains_key("privateKey");
    if is_sa {
        let client_email = cfg
            .get("clientEmail")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::needs_configuration("Missing GSC service account email."))?
            .to_string();
        let private_key = cfg
            .get("privateKey")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| AppError::needs_configuration("Missing GSC service account key."))?
            .to_string();
        let private_key_id = cfg
            .get("privateKeyId")
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok(GscAuthContext::ServiceAccount {
            client_email,
            private_key,
            private_key_id,
        })
    } else {
        let access_token = cfg
            .get("accessToken")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(GscAuthContext::OAuth {
            integration_kind: rec.kind,
            integration_name: rec.name,
            cfg,
            access_token,
        })
    }
}

async fn resolve_bearer_token(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    endpoints: &GscEndpoints,
    force_refresh: bool,
) -> AppResult<String> {
    match load_gsc_auth_context(repos, company_id)? {
        GscAuthContext::ServiceAccount {
            client_email,
            private_key,
            private_key_id,
        } => {
            if force_refresh {
                invalidate_token_cache(company_id);
            }
            exchange_service_account_token(
                client,
                endpoints,
                company_id,
                &client_email,
                &private_key,
                private_key_id.as_deref(),
            )
            .await
        }
        GscAuthContext::OAuth {
            integration_kind,
            integration_name,
            mut cfg,
            access_token,
        } => {
            if !force_refresh && !access_token.is_empty() {
                return Ok(access_token);
            }
            let cid = cfg
                .get("clientId")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::unauthorized("Missing OAuth clientId for token refresh."))?
                .to_string();
            let csec = cfg
                .get("clientSecret")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::unauthorized("Missing OAuth clientSecret for token refresh.")
                })?
                .to_string();
            let rt = cfg
                .get("refreshToken")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AppError::unauthorized(
                        "Google OAuth access token expired and no refresh token is available. Please reconnect.",
                    )
                })?
                .to_string();
            let new_token = refresh_oauth_token(client, endpoints, &cid, &csec, &rt).await?;
            cfg.insert("accessToken".into(), json!(new_token));
            let _ = repos.accounting.upsert_integration(
                company_id,
                &integration_kind,
                &integration_name,
                &Value::Object(cfg),
                "connected",
            );
            Ok(new_token)
        }
    }
}

/// Validates a Service Account credential live against Google OAuth + `webmasters/v3/sites`.
pub async fn verify_service_account_and_list_sites(
    client: &Client,
    endpoints: &GscEndpoints,
    company_id: &str,
    sa: &ParsedServiceAccount,
) -> AppResult<Vec<GscDiscoveredSite>> {
    invalidate_token_cache(company_id);
    let token = exchange_service_account_token(
        client,
        endpoints,
        company_id,
        &sa.client_email,
        &sa.private_key,
        sa.private_key_id.as_deref(),
    )
    .await?;
    list_sites_with_token(client, endpoints, &token).await
}

async fn gsc_request_json(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    endpoints: &GscEndpoints,
    method: reqwest::Method,
    url: &str,
    body: Option<&Value>,
) -> AppResult<Value> {
    let mut token = resolve_bearer_token(client, repos, company_id, endpoints, false).await?;
    for attempt in 0..2 {
        let mut req = client
            .request(method.clone(), url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(28));
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let resp = req.send().await.map_err(|e| {
            AppError::tool_error(format!("Google Search Console request failed: {e}"))
        })?;
        let status = resp.status();
        if status.as_u16() == 401 && attempt == 0 {
            token = resolve_bearer_token(client, repos, company_id, endpoints, true).await?;
            continue;
        }
        let val: Value = resp.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            let msg = val
                .pointer("/error/message")
                .and_then(Value::as_str)
                .unwrap_or("Google Search Console API returned an error.");
            return Err(AppError::tool_error(format!(
                "GSC API HTTP {}: {}",
                status.as_u16(),
                msg
            )));
        }
        return Ok(val);
    }
    Err(AppError::unauthorized(
        "Google Search Console authentication failed.",
    ))
}

async fn list_sites_with_token(
    client: &Client,
    endpoints: &GscEndpoints,
    access_token: &str,
) -> AppResult<Vec<GscDiscoveredSite>> {
    let url = format!("{}/webmasters/v3/sites", endpoints.api_base);
    let resp = client
        .get(&url)
        .bearer_auth(access_token)
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("Failed listing GSC sites: {e}")))?;
    let status = resp.status();
    let val: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let msg = val
            .pointer("/error/message")
            .and_then(Value::as_str)
            .unwrap_or("Failed listing Google Search Console properties.");
        return Err(AppError::tool_error(format!(
            "GSC sites HTTP {}: {}",
            status.as_u16(),
            msg
        )));
    }
    Ok(parse_site_entries(&val))
}

fn parse_site_entries(val: &Value) -> Vec<GscDiscoveredSite> {
    let mut out = Vec::new();
    if let Some(entries) = val.get("siteEntry").and_then(Value::as_array) {
        for item in entries {
            let Some(site_url) = item.get("siteUrl").and_then(Value::as_str) else {
                continue;
            };
            let perm = item
                .get("permissionLevel")
                .and_then(Value::as_str)
                .unwrap_or("siteRestrictedUser");
            if perm == "siteUnverifiedUser" {
                continue;
            }
            out.push(GscDiscoveredSite {
                site_url: site_url.to_string(),
                permission_level: perm.to_string(),
                host: extract_property_host(site_url),
                already_added: false,
            });
        }
    }
    out.sort_by(|a, b| a.site_url.cmp(&b.site_url));
    out
}

/* ----------------------------------------------------------- GSC API Calls */

/// Lists all verified Google Search Console properties accessible to `company_id`'s credential.
pub async fn discover_sites(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    endpoints: &GscEndpoints,
) -> AppResult<Vec<GscDiscoveredSite>> {
    let url = format!("{}/webmasters/v3/sites", endpoints.api_base);
    let val = gsc_request_json(
        client,
        repos,
        company_id,
        endpoints,
        reqwest::Method::GET,
        &url,
        None,
    )
    .await?;
    let existing = repos.gsc.list_properties(company_id).unwrap_or_default();
    let mut sites = parse_site_entries(&val);
    for site in &mut sites {
        site.already_added = existing.iter().any(|p| p.site_url == site.site_url);
    }
    Ok(sites)
}

/// Runs a live Search Analytics query against Google Search Console API.
pub async fn query_search_analytics(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    endpoints: &GscEndpoints,
    params: &GscSearchQueryParams,
) -> AppResult<Vec<GscRawRow>> {
    let encoded_site = utf8_percent_encode(params.site_url.trim(), NON_ALPHANUMERIC).to_string();
    let url = format!(
        "{}/webmasters/v3/sites/{}/searchAnalytics/query",
        endpoints.api_base, encoded_site
    );
    let mut filters = Vec::new();
    if let Some(ref pf) = params.url_filter {
        let trimmed = pf.trim();
        if !trimmed.is_empty() {
            filters.push(json!({
                "dimension": "page",
                "operator": "contains",
                "expression": trimmed,
            }));
        }
    }
    if let Some(ref qf) = params.query_filter {
        let trimmed = qf.trim();
        if !trimmed.is_empty() {
            filters.push(json!({
                "dimension": "query",
                "operator": "contains",
                "expression": trimmed,
            }));
        }
    }
    let mut body = json!({
        "startDate": params.start_date,
        "endDate": params.end_date,
        "dimensions": params.dimensions,
        "rowLimit": params.row_limit.clamp(1, 1000),
    });
    if !filters.is_empty() {
        body["dimensionFilterGroups"] = json!([{
            "groupType": "and",
            "filters": filters,
        }]);
    }
    let val = gsc_request_json(
        client,
        repos,
        company_id,
        endpoints,
        reqwest::Method::POST,
        &url,
        Some(&body),
    )
    .await?;
    let mut rows = Vec::new();
    if let Some(arr) = val.get("rows").and_then(Value::as_array) {
        for r in arr {
            let keys: Vec<String> = r
                .get("keys")
                .and_then(Value::as_array)
                .map(|ks| {
                    ks.iter()
                        .filter_map(|k| k.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            rows.push(GscRawRow {
                keys,
                clicks: r.get("clicks").and_then(Value::as_f64).unwrap_or(0.0),
                impressions: r.get("impressions").and_then(Value::as_f64).unwrap_or(0.0),
                ctr: r.get("ctr").and_then(Value::as_f64).unwrap_or(0.0),
                position: r.get("position").and_then(Value::as_f64).unwrap_or(0.0),
            });
        }
    }
    Ok(rows)
}

/// Calls Google Search Console URL Inspection API (`v1/urlInspection/index:inspect`).
pub async fn inspect_url(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    endpoints: &GscEndpoints,
    site_url: &str,
    inspection_url: &str,
) -> AppResult<GscUrlInspectionResult> {
    let target = inspection_url.trim();
    if !target.starts_with("http://") && !target.starts_with("https://") {
        return Err(AppError::validation(
            "Inspection URL must start with https:// or http://.",
        ));
    }
    let url = format!("{}/v1/urlInspection/index:inspect", endpoints.api_base);
    let body = json!({
        "inspectionUrl": target,
        "siteUrl": site_url.trim(),
    });
    let val = gsc_request_json(
        client,
        repos,
        company_id,
        endpoints,
        reqwest::Method::POST,
        &url,
        Some(&body),
    )
    .await?;
    let res = val.get("inspectionResult").unwrap_or(&val);
    let idx = res.get("indexStatusResult").unwrap_or(&Value::Null);
    let mobile = res.get("mobileUsabilityResult").unwrap_or(&Value::Null);

    Ok(GscUrlInspectionResult {
        inspected_url: target.to_string(),
        site_url: site_url.trim().to_string(),
        verdict: idx
            .get("verdict")
            .and_then(Value::as_str)
            .unwrap_or("VERDICT_UNSPECIFIED")
            .to_string(),
        coverage_state: idx
            .get("coverageState")
            .and_then(Value::as_str)
            .map(str::to_string),
        indexing_state: idx
            .get("indexingState")
            .and_then(Value::as_str)
            .map(str::to_string),
        robots_txt_state: idx
            .get("robotsTxtState")
            .and_then(Value::as_str)
            .map(str::to_string),
        page_fetch_state: idx
            .get("pageFetchState")
            .and_then(Value::as_str)
            .map(str::to_string),
        google_canonical: idx
            .get("googleCanonical")
            .and_then(Value::as_str)
            .map(str::to_string),
        user_canonical: idx
            .get("userCanonical")
            .and_then(Value::as_str)
            .map(str::to_string),
        last_crawl_time: idx
            .get("lastCrawlTime")
            .and_then(Value::as_str)
            .map(str::to_string),
        crawled_as: idx
            .get("crawledAs")
            .and_then(Value::as_str)
            .map(str::to_string),
        mobile_verdict: mobile
            .get("verdict")
            .and_then(Value::as_str)
            .map(str::to_string),
        inspection_result_link: res
            .get("inspectionResultLink")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

/* ------------------------------------------- Sync, Matching & Opportunities */

#[derive(Debug, Clone)]
struct ContentPlanEntryMeta {
    title: String,
    status: Option<String>,
}

fn load_content_plan_url_map(
    repos: &Repos,
    company_id: &str,
    content_website: Option<&str>,
    property_host: Option<&str>,
) -> HashMap<String, ContentPlanEntryMeta> {
    let mut map = HashMap::new();
    let Ok(sources) = repos.content_sources(company_id) else {
        return map;
    };
    for src in sources {
        let matches_site = if let Some(cw) = content_website.filter(|s| !s.trim().is_empty()) {
            src.website.eq_ignore_ascii_case(cw.trim())
        } else if let Some(host) = property_host {
            src.website.to_ascii_lowercase().contains(host)
        } else {
            true
        };
        if !matches_site {
            continue;
        }
        let Ok((_, raw_snap)) = repos.content_source(company_id, &src.id) else {
            continue;
        };
        let Ok(tabs) = serde_json::from_str::<Vec<Value>>(&raw_snap) else {
            continue;
        };
        let Some(main_tab) = tabs
            .iter()
            .find(|t| t.get("name").and_then(Value::as_str) == Some(src.tab.as_str()))
        else {
            continue;
        };
        let headers: Vec<String> = main_tab
            .get("headers")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .map(|v| v.as_str().unwrap_or("").to_string())
                    .collect()
            })
            .unwrap_or_default();
        let col_idx = |field: &str| -> Option<usize> {
            let mapped = src.mapping.get(field)?;
            headers.iter().position(|h| h == mapped)
        };
        let url_col = col_idx("url");
        let title_col = col_idx("title");
        let status_col = col_idx("status");
        let Some(url_col) = url_col else {
            continue;
        };
        if let Some(rows) = main_tab.get("rows").and_then(Value::as_array) {
            for r in rows {
                let Some(cells) = r.get("cells").and_then(Value::as_array) else {
                    continue;
                };
                let url_val = cells
                    .get(url_col)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .unwrap_or("");
                if url_val.is_empty() {
                    continue;
                }
                let norm_path = normalize_url_path(url_val);
                let title = title_col
                    .and_then(|idx| cells.get(idx))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or(url_val)
                    .to_string();
                let status = status_col
                    .and_then(|idx| cells.get(idx))
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(str::to_string);
                map.entry(norm_path)
                    .or_insert(ContentPlanEntryMeta { title, status });
            }
        }
    }
    map
}

fn aggregate_totals(rows: &[GscRawRow]) -> (f64, f64, f64, f64) {
    let mut clicks = 0.0;
    let mut impressions = 0.0;
    let mut weighted_pos = 0.0;
    for r in rows {
        clicks += r.clicks;
        impressions += r.impressions;
        weighted_pos += r.position * r.impressions;
    }
    let ctr = if impressions > 0.0 {
        clicks / impressions
    } else {
        0.0
    };
    let position = if impressions > 0.0 {
        weighted_pos / impressions
    } else {
        0.0
    };
    (clicks, impressions, ctr, position)
}

fn pct_delta(current: f64, prev: f64) -> Option<f64> {
    if prev <= 0.0 {
        return None;
    }
    Some(((current - prev) / prev) * 100.0)
}

fn expected_ctr_benchmark(position: f64) -> f64 {
    if position <= 3.0 {
        0.08
    } else if position <= 6.0 {
        0.035
    } else {
        0.018
    }
}

/// Deterministic SEO opportunity analyzer operating purely on two-period GSC datasets.
pub fn analyze_opportunities(
    queries: &[GscQueryRow],
    pages: &[GscPageRow],
    query_page_rows: &[GscRawRow],
    total_impressions: f64,
) -> Vec<GscOpportunity> {
    let min_imp = if total_impressions < 500.0 {
        10.0
    } else {
        50.0
    };
    let mut opps: Vec<GscOpportunity> = Vec::new();

    struct QueryPageStat<'a> {
        page: &'a str,
        clicks: f64,
        impressions: f64,
        position: f64,
    }
    let mut pages_by_query: HashMap<&str, Vec<QueryPageStat<'_>>> = HashMap::new();
    for r in query_page_rows {
        if r.keys.len() >= 2 {
            pages_by_query
                .entry(r.keys[0].as_str())
                .or_default()
                .push(QueryPageStat {
                    page: r.keys[1].as_str(),
                    clicks: r.clicks,
                    impressions: r.impressions,
                    position: r.position,
                });
        }
    }

    // 1. Striking Distance (Position 4..=15 with meaningful impressions -> update content to break Top 3).
    for q in queries {
        if q.position >= 4.0 && q.position <= 15.0 && q.impressions >= min_imp {
            let upside = (q.impressions * 0.12 - q.clicks).max(1.0);
            let priority = if q.impressions >= min_imp * 4.0 && q.position <= 10.0 {
                "high"
            } else if q.impressions >= min_imp * 2.0 {
                "medium"
            } else {
                "low"
            };
            opps.push(GscOpportunity {
                id: format!("sd:{}", slugify(&q.query)),
                kind: "striking_distance".to_string(),
                priority: priority.to_string(),
                recommended_action: "update_content".to_string(),
                title: q.query.clone(),
                reason: format!(
                    "Keyword '{}' ranks at #{:.1} with {:.0} impressions (CTR {:.1}%). Refreshing depth, headings, and internal links can push it into Top 3.",
                    q.query,
                    q.position,
                    q.impressions,
                    q.ctr * 100.0
                ),
                query: Some(q.query.clone()),
                page: q.top_page.clone(),
                competing_pages: Vec::new(),
                clicks: q.clicks,
                impressions: q.impressions,
                ctr: q.ctr,
                position: q.position,
                prev_clicks: Some(q.prev_clicks),
                prev_position: q.prev_position,
                estimated_upside_clicks: upside,
            });
        }
    }

    // 2. Low CTR vs Rank (Position <= 10 with below-benchmark CTR -> optimize title/meta/snippet).
    for p in pages {
        let bench = expected_ctr_benchmark(p.position);
        if p.position > 0.0 && p.position <= 10.0 && p.impressions >= min_imp * 1.5 && p.ctr < bench
        {
            let upside = (p.impressions * bench - p.clicks).max(1.0);
            let priority = if p.impressions >= min_imp * 5.0 && p.position <= 5.0 {
                "high"
            } else if p.impressions >= min_imp * 2.5 {
                "medium"
            } else {
                "low"
            };
            let top_q = p.top_queries.first().map(|q| q.query.clone());
            opps.push(GscOpportunity {
                id: format!("ctr:{}", slugify(&p.path)),
                kind: "low_ctr".to_string(),
                priority: priority.to_string(),
                recommended_action: "optimize_snippet".to_string(),
                title: p.path.clone(),
                reason: format!(
                    "Page {} averages position #{:.1} ({:.0} impressions) but CTR is only {:.1}% vs expected {:.1}%. Improve title tag, meta description, and search-intent match.",
                    p.path,
                    p.position,
                    p.impressions,
                    p.ctr * 100.0,
                    bench * 100.0
                ),
                query: top_q,
                page: Some(p.page.clone()),
                competing_pages: Vec::new(),
                clicks: p.clicks,
                impressions: p.impressions,
                ctr: p.ctr,
                position: p.position,
                prev_clicks: Some(p.prev_clicks),
                prev_position: p.prev_position,
                estimated_upside_clicks: upside,
            });
        }
    }

    // 3. Content Decay (Clicks dropped >= 20% OR Position worsened by >= 2.0 -> refresh outdated page).
    for p in pages {
        let click_drop = p
            .clicks_delta_pct
            .map(|d| d <= -20.0 && p.prev_clicks >= 5.0)
            .unwrap_or(false);
        let rank_drop = p
            .position_delta
            .map(|d| d <= -2.0 && p.prev_impressions >= min_imp)
            .unwrap_or(false);
        if click_drop || rank_drop {
            let lost = (p.prev_clicks - p.clicks).max(1.0);
            let priority = if lost >= 20.0 || p.clicks_delta_pct.unwrap_or(0.0) <= -40.0 {
                "high"
            } else {
                "medium"
            };
            let top_q = p.top_queries.first().map(|q| q.query.clone());
            opps.push(GscOpportunity {
                id: format!("decay:{}", slugify(&p.path)),
                kind: "content_decay".to_string(),
                priority: priority.to_string(),
                recommended_action: "update_content".to_string(),
                title: p.path.clone(),
                reason: format!(
                    "Page {} declined from {:.0} to {:.0} clicks (pos {:.1} -> {:.1}). Audit freshness, outdated facts, SERP intent shift, and internal links.",
                    p.path,
                    p.prev_clicks,
                    p.clicks,
                    p.prev_position.unwrap_or(p.position),
                    p.position
                ),
                query: top_q,
                page: Some(p.page.clone()),
                competing_pages: Vec::new(),
                clicks: p.clicks,
                impressions: p.impressions,
                ctr: p.ctr,
                position: p.position,
                prev_clicks: Some(p.prev_clicks),
                prev_position: p.prev_position,
                estimated_upside_clicks: lost,
            });
        }
    }

    // 4. Content Gaps (High impressions, deep rank > 12 OR landing on homepage/category -> write dedicated new article).
    for q in queries {
        let weak_landing = q
            .top_page
            .as_deref()
            .map(is_homepage_or_shallow_archive)
            .unwrap_or(true);
        let is_gap =
            q.impressions >= min_imp && (q.position > 12.0 || (weak_landing && q.position > 5.0));
        if is_gap {
            let upside = (q.impressions * 0.08 - q.clicks).max(1.0);
            let priority = if q.impressions >= min_imp * 4.0 {
                "high"
            } else if q.impressions >= min_imp * 2.0 {
                "medium"
            } else {
                "low"
            };
            let landing_note = q
                .top_page
                .as_deref()
                .map(|u| format!("currently landing on {}", normalize_url_path(u)))
                .unwrap_or_else(|| "with no dedicated URL".to_string());
            opps.push(GscOpportunity {
                id: format!("gap:{}", slugify(&q.query)),
                kind: "content_gap".to_string(),
                priority: priority.to_string(),
                recommended_action: "create_new_content".to_string(),
                title: q.query.clone(),
                reason: format!(
                    "Query '{}' gets {:.0} impressions at rank #{:.1} ({landing_note}). Create a dedicated, search-intent-matched article or landing page.",
                    q.query, q.impressions, q.position
                ),
                query: Some(q.query.clone()),
                page: q.top_page.clone(),
                competing_pages: Vec::new(),
                clicks: q.clicks,
                impressions: q.impressions,
                ctr: q.ctr,
                position: q.position,
                prev_clicks: Some(q.prev_clicks),
                prev_position: q.prev_position,
                estimated_upside_clicks: upside,
            });
        }
    }

    // 5. Keyword Cannibalization (Single query split across >= 2 URLs, 2nd URL >= 15% impressions).
    for (query, mut urls) in pages_by_query {
        if urls.len() < 2 {
            continue;
        }
        urls.sort_by(|a, b| b.impressions.total_cmp(&a.impressions));
        let total_q_imp: f64 = urls.iter().map(|u| u.impressions).sum();
        if total_q_imp < min_imp {
            continue;
        }
        if urls[1].impressions / total_q_imp < 0.15 {
            continue;
        }
        let total_q_clicks: f64 = urls.iter().map(|u| u.clicks).sum();
        let avg_pos =
            urls.iter().map(|u| u.position * u.impressions).sum::<f64>() / total_q_imp.max(1.0);
        let competing: Vec<String> = urls.iter().take(4).map(|u| u.page.to_string()).collect();
        let upside = (total_q_imp * 0.06).max(1.0);
        let priority = if total_q_imp >= min_imp * 3.0 {
            "high"
        } else {
            "medium"
        };
        opps.push(GscOpportunity {
            id: format!("cannib:{}", slugify(query)),
            kind: "cannibalization".to_string(),
            priority: priority.to_string(),
            recommended_action: "consolidate_pages".to_string(),
            title: query.to_string(),
            reason: format!(
                "Keyword '{}' splits {:.0} impressions across {} competing URLs (top 2: {} and {}). Consolidate content, canonicalize, or differentiate target intents.",
                query,
                total_q_imp,
                urls.len(),
                normalize_url_path(urls[0].page),
                normalize_url_path(urls[1].page)
            ),
            query: Some(query.to_string()),
            page: Some(urls[0].page.to_string()),
            competing_pages: competing,
            clicks: total_q_clicks,
            impressions: total_q_imp,
            ctr: if total_q_imp > 0.0 {
                total_q_clicks / total_q_imp
            } else {
                0.0
            },
            position: avg_pos,
            prev_clicks: None,
            prev_position: None,
            estimated_upside_clicks: upside,
        });
    }

    opps.sort_by(|a, b| {
        let rank = |p: &str| match p {
            "high" => 0,
            "medium" => 1,
            _ => 2,
        };
        rank(&a.priority).cmp(&rank(&b.priority)).then_with(|| {
            b.estimated_upside_clicks
                .total_cmp(&a.estimated_upside_clicks)
        })
    });
    opps.truncate(60);
    opps
}

/// Synchronizes a bound GSC property for `range_days` (`7`, `28`, or `90`), computes two-period
/// comparisons and SEO opportunities, persists the snapshot, and returns the structured payload.
pub async fn sync_property_analytics(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    property: &GscPropertyRecord,
    range_days: i64,
    endpoints: &GscEndpoints,
) -> AppResult<GscAnalyticsPayload> {
    let days = match range_days {
        7 => 7,
        90 => 90,
        _ => 28,
    };
    let today = Utc::now().date_naive();
    let (start_date, end_date, prev_start_date, prev_end_date) =
        compute_comparison_windows(today, days);

    let site_url = property.site_url.clone();
    let run_q = |sd: String, ed: String, dims: Vec<String>, limit: usize| {
        let p = GscSearchQueryParams {
            site_url: site_url.clone(),
            start_date: sd,
            end_date: ed,
            dimensions: dims,
            row_limit: limit,
            url_filter: None,
            query_filter: None,
        };
        async move { query_search_analytics(client, repos, company_id, endpoints, &p).await }
    };

    let (
        daily_res,
        prev_daily_res,
        queries_res,
        prev_queries_res,
        pages_res,
        prev_pages_res,
        qp_res,
        devices_res,
    ) = tokio::join!(
        run_q(
            start_date.clone(),
            end_date.clone(),
            vec!["date".into()],
            100
        ),
        run_q(
            prev_start_date.clone(),
            prev_end_date.clone(),
            vec!["date".into()],
            100
        ),
        run_q(
            start_date.clone(),
            end_date.clone(),
            vec!["query".into()],
            250
        ),
        run_q(
            prev_start_date.clone(),
            prev_end_date.clone(),
            vec!["query".into()],
            250
        ),
        run_q(
            start_date.clone(),
            end_date.clone(),
            vec!["page".into()],
            250
        ),
        run_q(
            prev_start_date.clone(),
            prev_end_date.clone(),
            vec!["page".into()],
            250
        ),
        run_q(
            start_date.clone(),
            end_date.clone(),
            vec!["query".into(), "page".into()],
            500
        ),
        run_q(
            start_date.clone(),
            end_date.clone(),
            vec!["device".into()],
            10
        ),
    );

    let daily_rows = match daily_res {
        Ok(v) => v,
        Err(e) => {
            let _ = repos
                .gsc
                .record_sync_result(company_id, &property.id, Some(&e.to_string()));
            return Err(e);
        }
    };
    let prev_daily_rows = prev_daily_res.unwrap_or_default();
    let cur_query_rows = queries_res.unwrap_or_default();
    let prev_query_rows = prev_queries_res.unwrap_or_default();
    let cur_page_rows = pages_res.unwrap_or_default();
    let prev_page_rows = prev_pages_res.unwrap_or_default();
    let qp_rows = qp_res.unwrap_or_default();
    let device_rows = devices_res.unwrap_or_default();

    let (clicks, impressions, ctr, position) = aggregate_totals(&daily_rows);
    let (prev_clicks, prev_impressions, prev_ctr, prev_position) =
        aggregate_totals(&prev_daily_rows);
    let summary = GscMetricSummary {
        clicks,
        impressions,
        ctr,
        position,
        prev_clicks,
        prev_impressions,
        prev_ctr,
        prev_position,
        clicks_delta_pct: pct_delta(clicks, prev_clicks),
        impressions_delta_pct: pct_delta(impressions, prev_impressions),
        ctr_delta_pp: if prev_impressions > 0.0 && impressions > 0.0 {
            Some((ctr - prev_ctr) * 100.0)
        } else {
            None
        },
        position_delta: if prev_position > 0.0 && position > 0.0 {
            Some(prev_position - position)
        } else {
            None
        },
    };

    let mut daily: Vec<GscDailyPoint> = daily_rows
        .iter()
        .filter_map(|r| {
            let d = r.keys.first()?.clone();
            Some(GscDailyPoint {
                date: d,
                clicks: r.clicks,
                impressions: r.impressions,
                ctr: r.ctr,
                position: r.position,
            })
        })
        .collect();
    daily.sort_by(|a, b| a.date.cmp(&b.date));

    let devices: Vec<GscDeviceRow> = device_rows
        .iter()
        .filter_map(|r| {
            let dev = r.keys.first()?.clone();
            Some(GscDeviceRow {
                device: dev,
                clicks: r.clicks,
                impressions: r.impressions,
                ctr: r.ctr,
                position: r.position,
            })
        })
        .collect();

    // Index `["query", "page"]` pairs in both directions so page<->query linkage is always grounded.
    let mut top_page_for_query: HashMap<&str, (&str, f64, usize)> = HashMap::new();
    let mut queries_for_page: HashMap<&str, Vec<GscPageTopQuery>> = HashMap::new();
    for r in &qp_rows {
        if r.keys.len() < 2 {
            continue;
        }
        let q = r.keys[0].as_str();
        let p = r.keys[1].as_str();
        let entry = top_page_for_query.entry(q).or_insert((p, r.impressions, 0));
        entry.2 += 1;
        if r.impressions > entry.1 {
            entry.0 = p;
            entry.1 = r.impressions;
        }
        queries_for_page
            .entry(p)
            .or_default()
            .push(GscPageTopQuery {
                query: q.to_string(),
                clicks: r.clicks,
                impressions: r.impressions,
                ctr: r.ctr,
                position: r.position,
            });
    }
    for list in queries_for_page.values_mut() {
        list.sort_by(|a, b| {
            b.clicks
                .total_cmp(&a.clicks)
                .then_with(|| b.impressions.total_cmp(&a.impressions))
        });
        list.truncate(5);
    }

    let prev_q_map: HashMap<&str, &GscRawRow> = prev_query_rows
        .iter()
        .filter_map(|r| Some((r.keys.first()?.as_str(), r)))
        .collect();
    let mut queries: Vec<GscQueryRow> = cur_query_rows
        .iter()
        .filter_map(|r| {
            let q = r.keys.first()?;
            let prev = prev_q_map.get(q.as_str()).copied();
            let prev_c = prev.map(|p| p.clicks).unwrap_or(0.0);
            let prev_i = prev.map(|p| p.impressions).unwrap_or(0.0);
            let prev_pos = prev.map(|p| p.position).filter(|p| *p > 0.0);
            let (top_page, page_count) = top_page_for_query
                .get(q.as_str())
                .map(|(p, _, cnt)| (Some((*p).to_string()), *cnt))
                .unwrap_or((None, 0));
            Some(GscQueryRow {
                query: q.clone(),
                clicks: r.clicks,
                impressions: r.impressions,
                ctr: r.ctr,
                position: r.position,
                prev_clicks: prev_c,
                prev_impressions: prev_i,
                prev_position: prev_pos,
                clicks_delta_pct: pct_delta(r.clicks, prev_c),
                position_delta: prev_pos.map(|pp| pp - r.position),
                top_page,
                page_count,
            })
        })
        .collect();
    queries.sort_by(|a, b| {
        b.clicks
            .total_cmp(&a.clicks)
            .then_with(|| b.impressions.total_cmp(&a.impressions))
    });

    let prop_host = extract_property_host(&property.site_url);
    let plan_map = load_content_plan_url_map(
        repos,
        company_id,
        property.content_website.as_deref(),
        prop_host.as_deref(),
    );
    let prev_p_map: HashMap<&str, &GscRawRow> = prev_page_rows
        .iter()
        .filter_map(|r| Some((r.keys.first()?.as_str(), r)))
        .collect();
    let mut pages: Vec<GscPageRow> = cur_page_rows
        .iter()
        .filter_map(|r| {
            let page_url = r.keys.first()?;
            let path = normalize_url_path(page_url);
            let prev = prev_p_map.get(page_url.as_str()).copied();
            let prev_c = prev.map(|p| p.clicks).unwrap_or(0.0);
            let prev_i = prev.map(|p| p.impressions).unwrap_or(0.0);
            let prev_pos = prev.map(|p| p.position).filter(|p| *p > 0.0);
            let plan_match = plan_map.get(&path);
            Some(GscPageRow {
                page: page_url.clone(),
                path,
                clicks: r.clicks,
                impressions: r.impressions,
                ctr: r.ctr,
                position: r.position,
                prev_clicks: prev_c,
                prev_impressions: prev_i,
                prev_position: prev_pos,
                clicks_delta_pct: pct_delta(r.clicks, prev_c),
                position_delta: prev_pos.map(|pp| pp - r.position),
                top_queries: queries_for_page
                    .get(page_url.as_str())
                    .cloned()
                    .unwrap_or_default(),
                in_content_plan: plan_match.is_some(),
                content_plan_title: plan_match.map(|m| m.title.clone()),
                content_plan_status: plan_match.and_then(|m| m.status.clone()),
            })
        })
        .collect();
    pages.sort_by(|a, b| {
        b.clicks
            .total_cmp(&a.clicks)
            .then_with(|| b.impressions.total_cmp(&a.impressions))
    });

    let opportunities = analyze_opportunities(&queries, &pages, &qp_rows, impressions);
    let mut opportunity_counts = BTreeMap::new();
    for kind in [
        "striking_distance",
        "low_ctr",
        "content_decay",
        "content_gap",
        "cannibalization",
    ] {
        opportunity_counts.insert(kind.to_string(), 0usize);
    }
    for o in &opportunities {
        *opportunity_counts.entry(o.kind.clone()).or_insert(0) += 1;
    }

    let synced_at = ma_core::now_iso();
    let payload = GscAnalyticsPayload {
        property_id: property.id.clone(),
        site_url: property.site_url.clone(),
        label: property.label.clone(),
        range_days: days,
        start_date: start_date.clone(),
        end_date: end_date.clone(),
        prev_start_date: prev_start_date.clone(),
        prev_end_date: prev_end_date.clone(),
        synced_at,
        summary,
        daily,
        devices,
        queries,
        pages,
        opportunities,
        opportunity_counts,
    };

    let payload_val = serde_json::to_value(&payload)
        .map_err(|e| AppError::internal(format!("Failed encoding GSC snapshot: {e}")))?;
    repos.gsc.save_snapshot(SaveGscSnapshotInput {
        company_id: company_id.to_string(),
        property_id: property.id.clone(),
        range_days: days,
        start_date,
        end_date,
        prev_start_date,
        prev_end_date,
        payload: payload_val,
    })?;
    let _ = repos.gsc.record_sync_result(company_id, &property.id, None);
    Ok(payload)
}

/// Renders a GSC analytics snapshot into a structured Markdown report suitable for `40-du-lieu`.
pub fn render_kb_report_markdown(snap: &GscAnalyticsPayload) -> String {
    let mut md = String::new();
    md.push_str(&format!(
        "# Google Search Console Performance — {}\n\n",
        snap.label
    ));
    md.push_str(&format!("- **Property:** `{}`\n", snap.site_url));
    md.push_str(&format!(
        "- **Current period ({} days):** `{}` → `{}`\n",
        snap.range_days, snap.start_date, snap.end_date
    ));
    md.push_str(&format!(
        "- **Previous period:** `{}` → `{}`\n",
        snap.prev_start_date, snap.prev_end_date
    ));
    md.push_str(&format!("- **Synced at:** `{}`\n\n", snap.synced_at));

    md.push_str("## 1. Website KPI Summary\n\n");
    md.push_str("| Metric | Current | Previous | Delta |\n|---|---:|---:|---:|\n");
    md.push_str(&format!(
        "| Clicks | {:.0} | {:.0} | {} |\n",
        snap.summary.clicks,
        snap.summary.prev_clicks,
        snap.summary
            .clicks_delta_pct
            .map(|d| format!("{d:+.1}%"))
            .unwrap_or_else(|| "—".to_string())
    ));
    md.push_str(&format!(
        "| Impressions | {:.0} | {:.0} | {} |\n",
        snap.summary.impressions,
        snap.summary.prev_impressions,
        snap.summary
            .impressions_delta_pct
            .map(|d| format!("{d:+.1}%"))
            .unwrap_or_else(|| "—".to_string())
    ));
    md.push_str(&format!(
        "| Average CTR | {:.2}% | {:.2}% | {} |\n",
        snap.summary.ctr * 100.0,
        snap.summary.prev_ctr * 100.0,
        snap.summary
            .ctr_delta_pp
            .map(|d| format!("{d:+.2} pp"))
            .unwrap_or_else(|| "—".to_string())
    ));
    md.push_str(&format!(
        "| Average Position | {:.1} | {:.1} | {} |\n\n",
        snap.summary.position,
        snap.summary.prev_position,
        snap.summary
            .position_delta
            .map(|d| format!("{d:+.1}"))
            .unwrap_or_else(|| "—".to_string())
    ));

    md.push_str("## 2. Prioritized Content Update & New Content Opportunities\n\n");
    if snap.opportunities.is_empty() {
        md.push_str("_No prioritized opportunities detected in this window._\n\n");
    } else {
        for (i, opp) in snap.opportunities.iter().take(20).enumerate() {
            md.push_str(&format!(
                "{}. **[{} / {} — {}]** `{}`: {}\n",
                i + 1,
                opp.priority.to_uppercase(),
                opp.kind,
                opp.recommended_action,
                opp.title,
                opp.reason
            ));
        }
        md.push('\n');
    }

    md.push_str("## 3. Top Keywords\n\n");
    md.push_str("| Query | Clicks | Impressions | CTR | Position | Top Page |\n|---|---:|---:|---:|---:|---|\n");
    for q in snap.queries.iter().take(20) {
        md.push_str(&format!(
            "| {} | {:.0} | {:.0} | {:.1}% | {:.1} | {} |\n",
            q.query.replace('|', " "),
            q.clicks,
            q.impressions,
            q.ctr * 100.0,
            q.position,
            q.top_page.as_deref().unwrap_or("—")
        ));
    }

    md.push_str("\n## 4. Top Pages / Posts\n\n");
    md.push_str("| Path | Clicks | Impressions | CTR | Position | Content Plan |\n|---|---:|---:|---:|---:|---|\n");
    for p in snap.pages.iter().take(20) {
        md.push_str(&format!(
            "| {} | {:.0} | {:.0} | {:.1}% | {:.1} | {} |\n",
            p.path.replace('|', " "),
            p.clicks,
            p.impressions,
            p.ctr * 100.0,
            p.position,
            if p.in_content_plan {
                "Tracked"
            } else {
                "Untracked"
            }
        ));
    }
    md
}

/* ----------------------------------------------------- Agent Tool Handlers */

fn resolve_target_site_url(
    repos: &Repos,
    company_id: &str,
    requested_site_url: Option<&str>,
) -> AppResult<String> {
    if let Some(raw) = requested_site_url.map(str::trim).filter(|s| !s.is_empty()) {
        // Allow matching by property id, label, or exact site_url.
        if let Some(p) = repos.gsc.find_property(company_id, raw)? {
            return Ok(p.site_url);
        }
        if let Some(p) = repos.gsc.find_property_by_site_url(company_id, raw)? {
            return Ok(p.site_url);
        }
        return Ok(raw.to_string());
    }
    if let Some(def) = repos.gsc.find_default_property(company_id)? {
        return Ok(def.site_url);
    }
    // Fallback to legacy `integrations.defaults.siteUrl`.
    if let Some(rec) = repos
        .accounting
        .find_integration_by_kind(company_id, "google-search-console")?
    {
        if let Some(site_url) = repos
            .accounting
            .decrypt_integration_config(&rec)?
            .and_then(|v| v.get("siteUrl").and_then(Value::as_str).map(str::to_string))
            .filter(|s| !s.trim().is_empty())
        {
            return Ok(site_url);
        }
    }
    Err(AppError::needs_configuration(
        "No Google Search Console property is bound for this company. Connect and select a property in Search Console.",
    ))
}

/// Executes the built-in `gsc_query` agent tool.
pub async fn execute_gsc_query(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    args: &Value,
) -> AppResult<ToolOutput> {
    let endpoints = GscEndpoints::from_env();
    let site_url = resolve_target_site_url(
        repos,
        company_id,
        args.get("siteUrl")
            .or_else(|| args.get("propertyId"))
            .and_then(Value::as_str),
    )?;
    let (default_start, default_end, _, _) =
        compute_comparison_windows(Utc::now().date_naive(), 28);
    let start_date = args
        .get("startDate")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&default_start)
        .to_string();
    let end_date = args
        .get("endDate")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(&default_end)
        .to_string();
    let dimensions: Vec<String> = args
        .get("dimensions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        })
        .filter(|v: &Vec<String>| !v.is_empty())
        .unwrap_or_else(|| vec!["query".to_string()]);
    let row_limit = args
        .get("rowLimit")
        .and_then(Value::as_u64)
        .unwrap_or(50)
        .clamp(1, 500) as usize;
    let url_filter = args
        .get("urlFilter")
        .and_then(Value::as_str)
        .map(str::to_string);
    let query_filter = args
        .get("queryFilter")
        .and_then(Value::as_str)
        .map(str::to_string);

    let rows = query_search_analytics(
        client,
        repos,
        company_id,
        &endpoints,
        &GscSearchQueryParams {
            site_url: site_url.clone(),
            start_date: start_date.clone(),
            end_date: end_date.clone(),
            dimensions: dimensions.clone(),
            row_limit,
            url_filter,
            query_filter,
        },
    )
    .await?;

    let (clicks, impressions, ctr, pos) = aggregate_totals(&rows);
    let data = json!({
        "siteUrl": site_url,
        "startDate": start_date,
        "endDate": end_date,
        "dimensions": dimensions,
        "rowCount": rows.len(),
        "totals": {
            "clicks": clicks,
            "impressions": impressions,
            "ctr": ctr,
            "position": pos,
        },
        "rows": rows,
    });
    let pretty = serde_json::to_string_pretty(&data).unwrap_or_default();
    Ok(ToolOutput {
        content: truncate_str(&pretty, 14_000),
        is_error: false,
        data: Some(data),
    })
}

/// Executes the built-in `gsc_inspect_url` agent tool.
pub async fn execute_gsc_inspect_url(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    args: &Value,
) -> AppResult<ToolOutput> {
    let endpoints = GscEndpoints::from_env();
    let target_url = args
        .get("url")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("Missing required parameter 'url'."))?;
    let site_url = resolve_target_site_url(
        repos,
        company_id,
        args.get("siteUrl")
            .or_else(|| args.get("propertyId"))
            .and_then(Value::as_str),
    )?;
    let result = inspect_url(client, repos, company_id, &endpoints, &site_url, target_url).await?;
    let data = serde_json::to_value(&result).unwrap_or(Value::Null);
    Ok(ToolOutput {
        content: serde_json::to_string_pretty(&data).unwrap_or_default(),
        is_error: false,
        data: Some(data),
    })
}

/// Executes the built-in `gsc_opportunities` agent tool (reads latest cached snapshot or triggers live sync).
pub async fn execute_gsc_opportunities(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    args: &Value,
) -> AppResult<ToolOutput> {
    let endpoints = GscEndpoints::from_env();
    let range_days = args.get("rangeDays").and_then(Value::as_i64).unwrap_or(28);
    let days = match range_days {
        7 => 7,
        90 => 90,
        _ => 28,
    };
    let force_sync = args
        .get("forceSync")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let kind_filter = args
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    let property = if let Some(req) = args
        .get("propertyId")
        .or_else(|| args.get("siteUrl"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        repos
            .gsc
            .find_property(company_id, req)?
            .or(repos.gsc.find_property_by_site_url(company_id, req)?)
            .ok_or_else(|| AppError::not_found(format!("GSC property '{req}' not found.")))?
    } else {
        repos
            .gsc
            .find_default_property(company_id)?
            .ok_or_else(|| {
                AppError::needs_configuration(
                    "No Google Search Console property is bound for this company.",
                )
            })?
    };

    let snap_payload: GscAnalyticsPayload = if !force_sync {
        if let Some(cached) = repos.gsc.find_snapshot(company_id, &property.id, days)? {
            serde_json::from_value(cached.payload)
                .map_err(|e| AppError::internal(format!("Corrupt cached GSC snapshot: {e}")))?
        } else {
            sync_property_analytics(client, repos, company_id, &property, days, &endpoints).await?
        }
    } else {
        sync_property_analytics(client, repos, company_id, &property, days, &endpoints).await?
    };

    let filtered: Vec<&GscOpportunity> = snap_payload
        .opportunities
        .iter()
        .filter(|o| kind_filter.map(|k| o.kind == k).unwrap_or(true))
        .take(30)
        .collect();

    let data = json!({
        "propertyId": snap_payload.property_id,
        "siteUrl": snap_payload.site_url,
        "label": snap_payload.label,
        "rangeDays": snap_payload.range_days,
        "startDate": snap_payload.start_date,
        "endDate": snap_payload.end_date,
        "syncedAt": snap_payload.synced_at,
        "summary": snap_payload.summary,
        "opportunityCounts": snap_payload.opportunity_counts,
        "opportunities": filtered,
    });
    let pretty = serde_json::to_string_pretty(&data).unwrap_or_default();
    Ok(ToolOutput {
        content: truncate_str(&pretty, 14_000),
        is_error: false,
        data: Some(data),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_equal_length_windows_excluding_incomplete_days() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 16).unwrap();
        let (s, e, ps, pe) = compute_comparison_windows(today, 28);
        assert_eq!(e, "2026-12-13");
        assert_eq!(s, "2026-11-16");
        assert_eq!(pe, "2026-11-15");
        assert_eq!(ps, "2026-10-19");
    }

    #[test]
    fn normalizes_urls_and_extracts_hosts() {
        assert_eq!(
            extract_property_host("sc-domain:www.Example.COM"),
            Some("example.com".to_string())
        );
        assert_eq!(
            extract_property_host("https://www.example.com/blog/"),
            Some("example.com".to_string())
        );
        assert_eq!(normalize_url_path("https://example.com/"), "/");
        assert_eq!(
            normalize_url_path("https://example.com/Blog/SEO-Guide/?ref=1#top"),
            "/blog/seo-guide"
        );
        assert!(is_homepage_or_shallow_archive("https://example.com/"));
        assert!(is_homepage_or_shallow_archive("https://example.com/blog/"));
        assert!(!is_homepage_or_shallow_archive(
            "https://example.com/blog/seo-guide"
        ));
    }

    #[test]
    fn detects_all_five_seo_opportunity_categories() {
        let queries = vec![
            // Striking distance (pos 7.2, 400 imp)
            GscQueryRow {
                query: "crm cho spa".into(),
                clicks: 12.0,
                impressions: 400.0,
                ctr: 0.03,
                position: 7.2,
                prev_clicks: 10.0,
                prev_impressions: 350.0,
                prev_position: Some(8.0),
                clicks_delta_pct: Some(20.0),
                position_delta: Some(0.8),
                top_page: Some("https://example.com/crm-spa".into()),
                page_count: 1,
            },
            // Content gap (pos 18.5, 300 imp, landing on homepage)
            GscQueryRow {
                query: "bang gia phan mem spa".into(),
                clicks: 2.0,
                impressions: 300.0,
                ctr: 0.0067,
                position: 18.5,
                prev_clicks: 1.0,
                prev_impressions: 200.0,
                prev_position: Some(20.0),
                clicks_delta_pct: Some(100.0),
                position_delta: Some(1.5),
                top_page: Some("https://example.com/".into()),
                page_count: 1,
            },
        ];
        let pages = vec![
            // Low CTR at pos 2.5 (CTR 2% < 8% benchmark) AND content decay (-50% clicks)
            GscPageRow {
                page: "https://example.com/crm-spa".into(),
                path: "/crm-spa".into(),
                clicks: 20.0,
                impressions: 1000.0,
                ctr: 0.02,
                position: 2.5,
                prev_clicks: 40.0,
                prev_impressions: 1100.0,
                prev_position: Some(2.1),
                clicks_delta_pct: Some(-50.0),
                position_delta: Some(-0.4),
                top_queries: vec![GscPageTopQuery {
                    query: "crm cho spa".into(),
                    clicks: 12.0,
                    impressions: 400.0,
                    ctr: 0.03,
                    position: 7.2,
                }],
                in_content_plan: true,
                content_plan_title: Some("CRM cho Spa".into()),
                content_plan_status: Some("Published".into()),
            },
        ];
        let qp_rows = vec![
            GscRawRow {
                keys: vec![
                    "phan mem quan ly spa".into(),
                    "https://example.com/crm-spa".into(),
                ],
                clicks: 15.0,
                impressions: 300.0,
                ctr: 0.05,
                position: 6.0,
            },
            GscRawRow {
                keys: vec![
                    "phan mem quan ly spa".into(),
                    "https://example.com/blog/spa-app".into(),
                ],
                clicks: 8.0,
                impressions: 200.0,
                ctr: 0.04,
                position: 8.5,
            },
        ];

        let opps = analyze_opportunities(&queries, &pages, &qp_rows, 2000.0);
        let kinds: Vec<&str> = opps.iter().map(|o| o.kind.as_str()).collect();
        assert!(kinds.contains(&"striking_distance"));
        assert!(kinds.contains(&"low_ctr"));
        assert!(kinds.contains(&"content_decay"));
        assert!(kinds.contains(&"content_gap"));
        assert!(kinds.contains(&"cannibalization"));
    }

    #[test]
    fn rejects_invalid_service_account_json() {
        assert!(parse_service_account_json("not json").is_err());
        assert!(parse_service_account_json(r#"{"type":"authorized_user"}"#).is_err());
        assert!(parse_service_account_json(
            r#"{"type":"service_account","client_email":"bot@p.iam.gserviceaccount.com","private_key":"invalid"}"#
        )
        .is_err());
    }
}
