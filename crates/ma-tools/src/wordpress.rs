//! WordPress REST API + bridge plugin client, server-side SEO/Lighthouse auditor,
//! and single-writer background job worker.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use regex::Regex;
use reqwest::Client;
use serde_json::{json, Map, Value};
use tokio::sync::watch;
use tracing::{info, warn};
use url::Url;

use ma_core::{now_iso, sha256_hex, truncate_str, AppError, AppResult};
use ma_db::repos::wordpress::WordpressSiteView;
use ma_db::Repos;

use crate::ssrf::assert_public_url;

const MAX_AUDIT_URLS: usize = 5;
const MAX_AUDIT_HTML_BYTES: usize = 2 * 1024 * 1024;
const AUDIT_USER_AGENT: &str = "MarketingAgent-SEO-Audit/1.0 (+https://marketing.nguyenminhson.me)";
const DEFAULT_PAGESPEED_BASE_URL: &str = "https://www.googleapis.com";

/// Redacts occurrences of `secret` from `text` without corrupting output when `secret` is empty.
pub fn redact_secret(text: &str, secret: &str) -> String {
    if secret.is_empty() {
        return text.to_string();
    }
    text.replace(secret, "[REDACTED]")
}

/// Redacts both raw `password` and `base64("{username}:{password}")` Basic Auth credentials.
pub(crate) fn redact_wp_credentials(text: &str, username: &str, password: &str) -> String {
    let mut out = redact_secret(text, password);
    if !password.is_empty() {
        use base64::engine::general_purpose::STANDARD;
        use base64::Engine as _;
        let basic_token = STANDARD.encode(format!("{username}:{password}"));
        out = redact_secret(&out, &basic_token);
    }
    out
}

pub(crate) fn is_restorable_wp_action(action: &str) -> bool {
    matches!(action, "create" | "update" | "trash" | "seo" | "optimize")
}

pub(crate) fn is_restorable_wp_resource(resource: &str) -> bool {
    matches!(
        resource,
        "posts"
            | "pages"
            | "media"
            | "categories"
            | "tags"
            | "templates"
            | "template-parts"
            | "global-styles"
    )
}

/// Validates a WordPress site or audit target URL against SSRF rules and optional test origins.
///
/// Rejects embedded URL credentials (`userinfo`), permits exact `http`/`https` origin matches
/// present in `allowed_origins` (for offline local test servers), and otherwise enforces
/// [`assert_public_url`] with HTTPS required.
pub(crate) async fn assert_wordpress_url(
    raw_url: &str,
    allowed_origins: &[String],
) -> AppResult<Url> {
    let parsed =
        Url::parse(raw_url).map_err(|e| AppError::validation(format!("Invalid URL: {e}")))?;
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(AppError::forbidden("URL credentials forbidden."));
    }
    if matches!(parsed.scheme(), "http" | "https") && !allowed_origins.is_empty() {
        let is_allowlisted = allowed_origins
            .iter()
            .filter_map(|o| Url::parse(o).ok())
            .any(|o| {
                matches!(o.scheme(), "http" | "https")
                    && o.path() == "/"
                    && o.query().is_none()
                    && o.fragment().is_none()
                    && o.username().is_empty()
                    && o.password().is_none()
                    && o.origin() == parsed.origin()
            });
        if is_allowlisted {
            return Ok(parsed);
        }
    }
    assert_public_url(raw_url, true).await
}

/// Probes a WordPress site's REST API and `marketing-agent/v1/capabilities` bridge endpoint.
pub async fn probe_wordpress_site(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site_id: &str,
) -> AppResult<Value> {
    probe_wordpress_site_with_origins(client, repos, company_id, site_id, &[]).await
}

async fn probe_wordpress_site_with_origins(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site_id: &str,
    allowed_origins: &[String],
) -> AppResult<Value> {
    let site = repos
        .wordpress
        .find_site(company_id, site_id)?
        .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
    let _ = assert_wordpress_url(&site.url, allowed_origins).await?;
    let password = repos.wordpress.decrypt_password(company_id, site_id)?;
    probe_site_capabilities_inner(client, repos, company_id, &site, &password, false).await
}

async fn probe_site_capabilities_inner(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site: &WordpressSiteView,
    password: &str,
    strict_rest_status: bool,
) -> AppResult<Value> {
    let base = site.url.trim_end_matches('/');
    let rest_resp = client
        .get(format!("{base}/wp-json/wp/v2/users/me"))
        .basic_auth(&site.username, Some(password))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| {
            AppError::tool_error(redact_wp_credentials(
                &format!("WordPress REST probe failed: {e}"),
                &site.username,
                password,
            ))
        })?;

    let status = rest_resp.status().as_u16();
    let rest_ok = (200..300).contains(&status);
    let rest_body = redact_wp_credentials(
        &rest_resp.text().await.unwrap_or_default(),
        &site.username,
        password,
    );
    if strict_rest_status && !rest_ok {
        return Err(AppError::tool_error(redact_wp_credentials(
            &format!(
                "WordPress returned HTTP {status} reading users/me: {}",
                truncate_str(&rest_body, 400)
            ),
            &site.username,
            password,
        )));
    }
    let user_info: Value = serde_json::from_str(&rest_body).unwrap_or(Value::Null);

    let bridge_resp = client
        .get(format!("{base}/wp-json/marketing-agent/v1/capabilities"))
        .basic_auth(&site.username, Some(password))
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .ok();

    let bridge_caps: Value = match bridge_resp {
        Some(r) if r.status().is_success() => r.json().await.unwrap_or(Value::Null),
        _ => Value::Null,
    };

    let capabilities = json!({
        "restOk": rest_ok,
        "bridgeInstalled": !bridge_caps.is_null(),
        "user": user_info.get("name").cloned().unwrap_or(Value::Null),
        "bridge": bridge_caps,
        "browser": {
            "configured": site.browser_channel_id.is_some(),
        },
    });
    repos
        .wordpress
        .update_site_capabilities(company_id, &site.id, &capabilities)?;
    Ok(capabilities)
}

/// Lists existing WordPress REST resources (`posts`, `pages`, `media`, `categories`, `tags`)
/// so the operator UI can pick a target item by title instead of typing raw numeric IDs.
pub async fn list_wordpress_resources(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site_id: &str,
    resource: &str,
    search: Option<&str>,
) -> AppResult<Vec<Value>> {
    if !matches!(
        resource,
        "posts" | "pages" | "media" | "categories" | "tags"
    ) {
        return Err(AppError::validation(
            "Unsupported WordPress resource. Use posts, pages, media, categories, or tags.",
        ));
    }
    list_wordpress_resources_with_origins(
        client,
        repos,
        company_id,
        site_id,
        resource,
        search,
        25,
        &[],
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn list_wordpress_resources_with_origins(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site_id: &str,
    resource: &str,
    search: Option<&str>,
    limit: usize,
    allowed_origins: &[String],
) -> AppResult<Vec<Value>> {
    let site = repos
        .wordpress
        .find_site(company_id, site_id)?
        .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
    let _ = assert_wordpress_url(&site.url, allowed_origins).await?;
    let password = repos.wordpress.decrypt_password(company_id, site_id)?;
    fetch_wp_rest_list(
        client,
        site.url.trim_end_matches('/'),
        &site.username,
        &password,
        resource,
        search,
        limit,
    )
    .await
}

async fn fetch_wp_rest_list(
    client: &Client,
    base: &str,
    username: &str,
    password: &str,
    resource: &str,
    search: Option<&str>,
    limit: usize,
) -> AppResult<Vec<Value>> {
    let per_page = limit.clamp(1, 100);
    let mut url = format!("{base}/wp-json/wp/v2/{resource}?per_page={per_page}");
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str("&search=");
        url.push_str(
            &percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    let resp = client
        .get(&url)
        .basic_auth(username, Some(password))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| {
            AppError::tool_error(redact_wp_credentials(
                &format!("WordPress resource list failed: {e}"),
                username,
                password,
            ))
        })?;
    let status = resp.status().as_u16();
    let body_text =
        redact_wp_credentials(&resp.text().await.unwrap_or_default(), username, password);
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(redact_wp_credentials(
            &format!(
                "WordPress returned HTTP {status} listing {resource}: {}",
                truncate_str(&body_text, 400)
            ),
            username,
            password,
        )));
    }
    let raw: Value = serde_json::from_str(&body_text).unwrap_or(Value::Array(Vec::new()));
    let arr = raw.as_array().cloned().unwrap_or_default();
    if matches!(resource, "templates" | "template-parts" | "global-styles") {
        return Ok(arr);
    }
    let items = arr
        .into_iter()
        .filter_map(|entry| {
            let id = entry.get("id").and_then(Value::as_i64)?;
            let title = entry
                .get("title")
                .and_then(|t| {
                    t.get("rendered")
                        .and_then(Value::as_str)
                        .or_else(|| t.as_str())
                })
                .or_else(|| entry.get("name").and_then(Value::as_str))
                .unwrap_or("")
                .to_string();
            let slug = entry
                .get("slug")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let st = entry
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("publish")
                .to_string();
            let link = entry
                .get("link")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            Some(json!({
                "id": id,
                "title": title,
                "slug": slug,
                "status": st,
                "link": link,
            }))
        })
        .collect();
    Ok(items)
}

/// Reads a WordPress resource (local DB jobs/events, WP REST v2, or Marketing Agent bridge)
/// for `wordpress_read`, enforcing SSRF checks and secret redaction.
pub async fn read_wordpress_resource_with_origins(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site: &WordpressSiteView,
    args: &Value,
    allowed_origins: &[String],
) -> AppResult<Value> {
    let resource = args
        .get("resource")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("posts");
    let limit = args
        .get("limit")
        .and_then(Value::as_u64)
        .unwrap_or(25)
        .clamp(1, 100) as usize;
    let resource_id = extract_optional_resource_id(args)?;

    // Local DB resources require no HTTP call and no password decryption.
    match resource {
        "jobs" => {
            if let Some(id_val) = resource_id {
                let job_id = value_to_id_string(&id_val)?;
                let job = repos
                    .wordpress
                    .find_job(company_id, &job_id)?
                    .filter(|j| j.site_id == site.id)
                    .ok_or_else(|| AppError::not_found("WordPress job not found."))?;
                return Ok(json!({ "job": job }));
            }
            let jobs: Vec<_> = repos
                .wordpress
                .list_jobs(company_id, limit)?
                .into_iter()
                .filter(|j| j.site_id == site.id)
                .collect();
            return Ok(json!({ "siteId": site.id, "jobs": jobs }));
        }
        "events" => {
            let events = repos.wordpress.list_events(company_id, &site.id, limit)?;
            return Ok(json!({ "siteId": site.id, "events": events }));
        }
        _ => {}
    }

    // Validate resource and required parameters before decrypting credentials.
    let is_wp_rest = matches!(
        resource,
        "posts"
            | "pages"
            | "media"
            | "categories"
            | "tags"
            | "templates"
            | "template-parts"
            | "global-styles"
    );
    let is_bridge = matches!(
        resource,
        "capabilities"
            | "backup_status"
            | "backup-status"
            | "seo"
            | "settings"
            | "menu"
            | "menus"
            | "plugins"
            | "themes"
            | "widget"
            | "widgets"
    );
    if !is_wp_rest && !is_bridge {
        return Err(AppError::validation(format!(
            "Unsupported WordPress resource '{resource}'."
        )));
    }
    if resource == "seo" && resource_id.is_none() {
        return Err(AppError::validation(
            "WordPress 'seo' read requires 'resourceId'.",
        ));
    }

    let _ = assert_wordpress_url(&site.url, allowed_origins).await?;
    let password = repos.wordpress.decrypt_password(company_id, &site.id)?;
    let base = site.url.trim_end_matches('/');

    if is_wp_rest {
        if let Some(ref id_val) = resource_id {
            return fetch_wp_rest_resource(
                client,
                base,
                &site.username,
                &password,
                resource,
                id_val,
            )
            .await;
        }
        let search = args.get("search").and_then(Value::as_str);
        let items = fetch_wp_rest_list(
            client,
            base,
            &site.username,
            &password,
            resource,
            search,
            limit,
        )
        .await?;
        return Ok(json!({
            "siteId": site.id,
            "resource": resource,
            "items": items,
        }));
    }

    match resource {
        "capabilities" => {
            probe_site_capabilities_inner(client, repos, company_id, site, &password, true).await
        }
        "backup_status" | "backup-status" => {
            get_bridge_json(client, base, &site.username, &password, "backup-status").await
        }
        "seo" => {
            let id_val = resource_id.expect("checked above");
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "seo-state",
                &json!({
                    "id": id_val,
                    "seoPlugin": site.seo_plugin,
                }),
            )
            .await
        }
        "settings" => {
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "admin-state",
                &json!({ "operation": "settings", "values": {} }),
            )
            .await
        }
        "menu" | "menus" => {
            let menu_id = extract_optional_value_id(args, "menuId")?.or(resource_id);
            let values = match menu_id {
                Some(mid) => json!({ "menuId": mid }),
                None => json!({}),
            };
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "admin-state",
                &json!({ "operation": "menu", "values": values }),
            )
            .await
        }
        "plugins" => {
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "admin-state",
                &json!({ "operation": "plugin_list", "values": {} }),
            )
            .await
        }
        "themes" => {
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "admin-state",
                &json!({ "operation": "theme_list", "values": {} }),
            )
            .await
        }
        "widget" | "widgets" => {
            post_bridge_json(
                client,
                base,
                &site.username,
                &password,
                "admin-state",
                &json!({ "operation": "widget", "values": {} }),
            )
            .await
        }
        _ => unreachable!(),
    }
}

fn extract_optional_resource_id(args: &Value) -> AppResult<Option<Value>> {
    extract_optional_value_id(args, "resourceId")
}

fn extract_optional_value_id(args: &Value, key: &str) -> AppResult<Option<Value>> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(n)) => {
            if n.as_u64().is_some_and(|v| v > 0) {
                Ok(Some(Value::Number(n.clone())))
            } else {
                Err(AppError::validation(format!(
                    "WordPress '{key}' must be a positive integer or non-empty string."
                )))
            }
        }
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(AppError::validation(format!(
                    "WordPress '{key}' cannot be empty."
                )));
            }
            Ok(Some(Value::String(trimmed.to_string())))
        }
        Some(_) => Err(AppError::validation(format!(
            "WordPress '{key}' must be a positive integer or string."
        ))),
    }
}

fn value_to_id_string(val: &Value) -> AppResult<String> {
    match val {
        Value::Number(n) if n.as_u64().is_some_and(|v| v > 0) => Ok(n.to_string()),
        Value::Number(_) => Err(AppError::validation(
            "WordPress resourceId must be a positive integer or non-empty string.",
        )),
        Value::String(s) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                return Err(AppError::validation(
                    "WordPress resourceId cannot be empty.",
                ));
            }
            Ok(trimmed.to_string())
        }
        _ => Err(AppError::validation(
            "WordPress resourceId must be a positive integer or string.",
        )),
    }
}

/// Spawns the WordPress single-writer job worker polling every 1 second until `shutdown` fires.
pub fn spawn_wordpress_worker(
    repos: Repos,
    client: Client,
    mut shutdown: watch::Receiver<bool>,
) -> tokio::task::JoinHandle<()> {
    let _ = repos.wordpress.recover_on_boot();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(1));
        loop {
            tokio::select! {
                _ = shutdown.changed() => {
                    if *shutdown.borrow() {
                        break;
                    }
                }
                _ = interval.tick() => {
                    match repos.wordpress.claim_next_job() {
                        Ok(Some(job)) => {
                            if let Err(err) = execute_wordpress_job(&repos, &client, &job).await {
                                warn!("[wp-worker] job {} failed: {}", job.id, err);
                                let _ = repos.wordpress.finish_job(
                                    &job.id,
                                    "failed",
                                    None,
                                    None,
                                    Some(&err.to_string()),
                                    None,
                                );
                            }
                        }
                        Ok(None) => {}
                        Err(err) => warn!("[wp-worker] poll error: {}", err),
                    }
                }
            }
        }
        info!("[wp-worker] stopped");
    })
}

async fn execute_wordpress_job(
    repos: &Repos,
    client: &Client,
    job: &ma_db::repos::wordpress::WordpressJobView,
) -> AppResult<()> {
    let site = repos
        .wordpress
        .find_site(&job.company_id, &job.site_id)?
        .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
    let _ = assert_public_url(&site.url, true).await?;

    // `audit` runs directly from the server (HTTP on-page SEO + PageSpeed Insights Lighthouse)
    // and does not require the WordPress Bridge plugin.
    if job.action == "audit" {
        let result = run_wordpress_audit(client, &site.url, &job.input).await?;
        repos
            .wordpress
            .finish_job(&job.id, "succeeded", None, Some(&result), None, None)?;
        let _ = repos.wordpress.add_event(
            &job.company_id,
            &job.site_id,
            Some(&job.id),
            &job.action,
            &result,
        );
        return Ok(());
    }

    let password = repos
        .wordpress
        .decrypt_password(&job.company_id, &job.site_id)?;
    let base = site.url.trim_end_matches('/');

    match job.action.as_str() {
        "create" | "update" | "trash" | "seo" | "optimize" => {
            execute_content_bridge_job(repos, client, &site, &password, base, job).await
        }
        "restore" => execute_restore_bridge_job(repos, client, &site, &password, base, job).await,
        "admin" => execute_admin_bridge_job(repos, client, &site, &password, base, job).await,
        other => Err(AppError::validation(format!(
            "Unsupported WordPress job action '{other}'."
        ))),
    }
}

async fn execute_content_bridge_job(
    repos: &Repos,
    client: &Client,
    site: &ma_db::repos::wordpress::WordpressSiteView,
    password: &str,
    base: &str,
    job: &ma_db::repos::wordpress::WordpressJobView,
) -> AppResult<()> {
    let resource = job
        .input
        .get("resource")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("posts");
    let data = job
        .input
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    let resource_id = job.input.get("resourceId").filter(|v| !v.is_null());

    if job.action != "create" && resource_id.is_none() {
        return Err(AppError::validation(format!(
            "WordPress action '{}' requires a target resourceId.",
            job.action
        )));
    }

    let before_resource = if let Some(id_val) = resource_id {
        Some(
            fetch_wp_rest_resource(client, base, &site.username, password, resource, id_val)
                .await?,
        )
    } else {
        None
    };

    let before_seo = if job.action == "seo" {
        let id_val = resource_id.expect("checked above");
        Some(
            post_bridge_json(
                client,
                base,
                &site.username,
                password,
                "seo-state",
                &json!({
                    "id": id_val,
                    "seoPlugin": site.seo_plugin,
                }),
            )
            .await?,
        )
    } else {
        None
    };

    let snapshot = match (&before_resource, &before_seo) {
        (Some(res), Some(seo)) => Some(json!({ "resource": res, "seo": seo })),
        (Some(res), None) => Some(res.clone()),
        _ => None,
    };

    // Production destructive mutations require owner/admin approval hash before executing.
    let is_destructive = job.action == "trash" || job.action.contains("delete");
    if site.environment == "production" && is_destructive && job.approved_by.is_none() {
        let approval_payload = json!({
            "siteUrl": site.url,
            "action": job.action,
            "resource": resource,
            "resourceId": resource_id,
            "snapshot": snapshot,
        });
        let approval_hash = sha256_hex(approval_payload.to_string());
        repos.wordpress.finish_job(
            &job.id,
            "awaiting_approval",
            snapshot.as_ref().or(Some(&approval_payload)),
            None,
            None,
            Some(&approval_hash),
        )?;
        let _ = repos.notifications.observe_wordpress_attention(
            &job.company_id,
            &job.site_id,
            &job.id,
            &job.action,
            "awaiting_approval",
        );
        return Ok(());
    }

    let mut payload = Map::new();
    payload.insert("action".to_string(), json!(job.action));
    payload.insert("resource".to_string(), json!(resource));
    payload.insert("data".to_string(), data);
    if let Some(id_val) = resource_id {
        payload.insert("id".to_string(), id_val.clone());
    }
    if let Some(ref expected) = before_resource {
        payload.insert("expected".to_string(), expected.clone());
    }
    if job.action == "seo" {
        payload.insert("seoPlugin".to_string(), json!(site.seo_plugin));
        if let Some(ref expected_seo) = before_seo {
            payload.insert("expectedSeo".to_string(), expected_seo.clone());
        }
    }

    let result = post_bridge_json(
        client,
        base,
        &site.username,
        password,
        "content",
        &Value::Object(payload),
    )
    .await?;

    repos.wordpress.finish_job(
        &job.id,
        "succeeded",
        snapshot.as_ref(),
        Some(&result),
        None,
        None,
    )?;
    let _ = repos.wordpress.add_event(
        &job.company_id,
        &job.site_id,
        Some(&job.id),
        &job.action,
        &result,
    );
    Ok(())
}

async fn execute_restore_bridge_job(
    repos: &Repos,
    client: &Client,
    site: &ma_db::repos::wordpress::WordpressSiteView,
    password: &str,
    base: &str,
    job: &ma_db::repos::wordpress::WordpressJobView,
) -> AppResult<()> {
    let source_job_id = job
        .input
        .get("sourceJobId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| {
            AppError::validation("WordPress restore action requires 'sourceJobId' in job input.")
        })?;
    let source_job = repos
        .wordpress
        .find_job(&job.company_id, source_job_id)?
        .ok_or_else(|| AppError::not_found("Source WordPress job not found."))?;
    if source_job.site_id != job.site_id {
        return Err(AppError::validation(
            "Source job belongs to a different WordPress site.",
        ));
    }
    if !is_restorable_wp_action(&source_job.action) {
        return Err(AppError::validation(format!(
            "Source WordPress job action '{}' cannot be restored.",
            source_job.action
        )));
    }

    let resource = source_job
        .input
        .get("resource")
        .or_else(|| job.input.get("resource"))
        .and_then(Value::as_str)
        .unwrap_or("posts");
    if !is_restorable_wp_resource(resource) {
        return Err(AppError::validation(format!(
            "WordPress resource '{resource}' cannot be restored via snapshot restore."
        )));
    }
    let resource_id = source_job
        .input
        .get("resourceId")
        .or_else(|| job.input.get("resourceId"))
        .filter(|v| !v.is_null())
        .ok_or_else(|| {
            AppError::validation("Source WordPress job has no resourceId to restore.")
        })?;

    let raw_snapshot = source_job.snapshot.clone().ok_or_else(|| {
        AppError::validation("Source WordPress job does not contain a before-change snapshot.")
    })?;
    let before = normalize_restore_before(raw_snapshot);
    let expected = source_job.result.clone().ok_or_else(|| {
        AppError::validation("Source WordPress job does not contain a post-change result.")
    })?;

    let result = post_bridge_json(
        client,
        base,
        &site.username,
        password,
        "restore",
        &json!({
            "resource": resource,
            "id": resource_id,
            "before": before,
            "expected": expected,
            "seoPlugin": site.seo_plugin,
        }),
    )
    .await?;

    repos
        .wordpress
        .finish_job(&job.id, "succeeded", None, Some(&result), None, None)?;
    let _ = repos.wordpress.add_event(
        &job.company_id,
        &job.site_id,
        Some(&job.id),
        &job.action,
        &result,
    );
    Ok(())
}

async fn execute_admin_bridge_job(
    repos: &Repos,
    client: &Client,
    site: &ma_db::repos::wordpress::WordpressSiteView,
    password: &str,
    base: &str,
    job: &ma_db::repos::wordpress::WordpressJobView,
) -> AppResult<()> {
    let data = job
        .input
        .get("data")
        .and_then(Value::as_object)
        .ok_or_else(|| AppError::validation("WordPress admin action requires 'data.operation'."))?;
    let operation = data
        .get("operation")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::validation("WordPress admin action requires 'data.operation'."))?;

    if matches!(operation, "backup" | "restore_backup" | "elementor") {
        let details = json!({
            "operation": operation,
            "reason": "This operation requires an authenticated browser-worker session or manual operator action in WordPress admin.",
        });
        repos.wordpress.finish_job(
            &job.id,
            "waiting_human",
            None,
            Some(&details),
            Some("Browser-assisted operation requires human browser session or manual execution."),
            None,
        )?;
        let _ = repos.notifications.observe_wordpress_attention(
            &job.company_id,
            &job.site_id,
            &job.id,
            &job.action,
            "waiting_human",
        );
        return Ok(());
    }

    let target = data.get("target").cloned().unwrap_or(Value::Null);
    let values = data
        .get("values")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));

    let state_payload = json!({
        "operation": operation,
        "target": target,
        "values": values,
    });
    let expected = post_bridge_json(
        client,
        base,
        &site.username,
        password,
        "admin-state",
        &state_payload,
    )
    .await?;

    let is_destructive = matches!(
        operation,
        "plugin_delete" | "theme_delete" | "plugin_deactivate"
    );
    if site.environment == "production" && is_destructive && job.approved_by.is_none() {
        let approval_payload = json!({
            "siteUrl": site.url,
            "action": "admin",
            "operation": operation,
            "target": target,
            "expected": expected,
        });
        let approval_hash = sha256_hex(approval_payload.to_string());
        repos.wordpress.finish_job(
            &job.id,
            "awaiting_approval",
            Some(&expected),
            None,
            None,
            Some(&approval_hash),
        )?;
        let _ = repos.notifications.observe_wordpress_attention(
            &job.company_id,
            &job.site_id,
            &job.id,
            &job.action,
            "awaiting_approval",
        );
        return Ok(());
    }

    let result = post_bridge_json(
        client,
        base,
        &site.username,
        password,
        "admin",
        &json!({
            "operation": operation,
            "target": target,
            "values": values,
            "expected": expected,
        }),
    )
    .await?;

    repos.wordpress.finish_job(
        &job.id,
        "succeeded",
        Some(&expected),
        Some(&result),
        None,
        None,
    )?;
    let _ = repos.wordpress.add_event(
        &job.company_id,
        &job.site_id,
        Some(&job.id),
        &job.action,
        &result,
    );
    Ok(())
}

fn validate_wp_resource_id_path(resource: &str, id_str: &str) -> AppResult<String> {
    if id_str.contains('\\') || id_str.contains('\0') {
        return Err(AppError::validation(
            "WordPress resourceId contains invalid path characters.",
        ));
    }
    if matches!(resource, "templates" | "template-parts") {
        if id_str.starts_with('/') || id_str.ends_with('/') {
            return Err(AppError::validation(
                "WordPress template resourceId cannot start or end with '/'.",
            ));
        }
        let mut encoded_segments = Vec::new();
        for seg in id_str.split('/') {
            let decoded = percent_encoding::percent_decode_str(seg).decode_utf8_lossy();
            if seg == "."
                || seg == ".."
                || decoded == "."
                || decoded == ".."
                || decoded.contains('/')
                || decoded.contains('\\')
                || decoded.contains('\0')
            {
                return Err(AppError::validation(
                    "WordPress resourceId cannot contain path traversal segments.",
                ));
            }
            encoded_segments.push(
                percent_encoding::utf8_percent_encode(seg, percent_encoding::NON_ALPHANUMERIC)
                    .to_string(),
            );
        }
        Ok(encoded_segments.join("/"))
    } else {
        let decoded = percent_encoding::percent_decode_str(id_str).decode_utf8_lossy();
        if id_str == "."
            || id_str == ".."
            || decoded == "."
            || decoded == ".."
            || id_str.contains('/')
            || decoded.contains('/')
            || decoded.contains('\\')
            || decoded.contains('\0')
        {
            return Err(AppError::validation(
                "WordPress resourceId cannot contain path traversal segments.",
            ));
        }
        Ok(
            percent_encoding::utf8_percent_encode(id_str, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        )
    }
}

async fn fetch_wp_rest_resource(
    client: &Client,
    base: &str,
    username: &str,
    password: &str,
    resource: &str,
    resource_id: &Value,
) -> AppResult<Value> {
    let id_str = value_to_id_string(resource_id)?;
    let encoded_id = validate_wp_resource_id_path(resource, &id_str)?;
    let url = format!("{base}/wp-json/wp/v2/{resource}/{encoded_id}?context=edit");
    let resp = client
        .get(&url)
        .basic_auth(username, Some(password))
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| {
            AppError::tool_error(redact_wp_credentials(
                &format!("WordPress snapshot fetch failed: {e}"),
                username,
                password,
            ))
        })?;
    let status = resp.status().as_u16();
    let body_text =
        redact_wp_credentials(&resp.text().await.unwrap_or_default(), username, password);
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(redact_wp_credentials(
            &format!(
                "WordPress returned HTTP {status} reading {resource}/{id_str}: {}",
                truncate_str(&body_text, 400)
            ),
            username,
            password,
        )));
    }
    serde_json::from_str(&body_text).map_err(|e| {
        AppError::tool_error(redact_wp_credentials(
            &format!("WordPress returned non-JSON snapshot for {resource}/{id_str}: {e}"),
            username,
            password,
        ))
    })
}

async fn get_bridge_json(
    client: &Client,
    base: &str,
    username: &str,
    password: &str,
    route: &str,
) -> AppResult<Value> {
    let endpoint = format!("{base}/wp-json/marketing-agent/v1/{route}");
    let resp = client
        .get(&endpoint)
        .basic_auth(username, Some(password))
        .timeout(Duration::from_secs(30))
        .send()
        .await
        .map_err(|e| {
            AppError::tool_error(redact_wp_credentials(
                &format!("WordPress execution failed: {e}"),
                username,
                password,
            ))
        })?;
    let status = resp.status().as_u16();
    let body_text =
        redact_wp_credentials(&resp.text().await.unwrap_or_default(), username, password);
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(redact_wp_credentials(
            &format_bridge_http_error(base, &endpoint, status, &body_text),
            username,
            password,
        )));
    }
    Ok(serde_json::from_str(&body_text).unwrap_or_else(|_| json!({ "raw": body_text })))
}

async fn post_bridge_json(
    client: &Client,
    base: &str,
    username: &str,
    password: &str,
    route: &str,
    payload: &Value,
) -> AppResult<Value> {
    let endpoint = format!("{base}/wp-json/marketing-agent/v1/{route}");
    let resp = client
        .post(&endpoint)
        .basic_auth(username, Some(password))
        .timeout(Duration::from_secs(45))
        .json(payload)
        .send()
        .await
        .map_err(|e| {
            AppError::tool_error(redact_wp_credentials(
                &format!("WordPress execution failed: {e}"),
                username,
                password,
            ))
        })?;
    let status = resp.status().as_u16();
    let body_text =
        redact_wp_credentials(&resp.text().await.unwrap_or_default(), username, password);
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(redact_wp_credentials(
            &format_bridge_http_error(base, &endpoint, status, &body_text),
            username,
            password,
        )));
    }
    Ok(serde_json::from_str(&body_text).unwrap_or_else(|_| json!({ "raw": body_text })))
}

fn format_bridge_http_error(base: &str, endpoint: &str, status: u16, body_text: &str) -> String {
    if status == 404 && body_text.contains("rest_no_route") {
        return format!(
            "WordPress Bridge plugin is not installed or active at {base} (HTTP 404 rest_no_route on {endpoint}). \
             Install and activate plugins/marketing-agent-wordpress, ensure Permalinks are not set to Plain, then click Test Connection."
        );
    }
    format!(
        "WordPress returned HTTP {status}: {}",
        truncate_str(body_text, 500)
    )
}

fn normalize_restore_before(snapshot: Value) -> Value {
    if let Value::Object(mut obj) = snapshot {
        if let Some(Value::Object(mut res)) = obj.remove("resource") {
            if let Some(seo) = obj.remove("seo") {
                res.insert("_ma_seo".to_string(), seo);
            }
            return Value::Object(res);
        }
        return Value::Object(obj);
    }
    snapshot
}

/// Resolves and validates up to 5 same-origin URLs for a WordPress SEO/Lighthouse audit.
pub fn resolve_audit_urls(site_url: &str, input: &Value) -> AppResult<Vec<String>> {
    let base = Url::parse(site_url)
        .map_err(|e| AppError::validation(format!("Invalid WordPress site URL: {e}")))?;
    let base_origin = base.origin();

    let requested: Vec<String> = input
        .get("urls")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect()
        })
        .unwrap_or_default();

    let raw_urls = if requested.is_empty() {
        vec![site_url.trim().to_string()]
    } else {
        requested
    };

    if raw_urls.len() > MAX_AUDIT_URLS {
        return Err(AppError::validation(format!(
            "Audit supports at most {MAX_AUDIT_URLS} URLs per job (got {}).",
            raw_urls.len()
        )));
    }

    let mut validated = Vec::with_capacity(raw_urls.len());
    for raw in raw_urls {
        let parsed = Url::parse(&raw)
            .map_err(|e| AppError::validation(format!("Invalid audit URL '{raw}': {e}")))?;
        if parsed.origin() != base_origin {
            return Err(AppError::validation(format!(
                "Audit URL '{raw}' must share the same origin as WordPress site '{}'.",
                site_url
            )));
        }
        validated.push(parsed.to_string());
    }
    Ok(validated)
}

/// Runs a server-side HTTP on-page SEO audit + `robots.txt` check + best-effort
/// Google PageSpeed Insights (Lighthouse mobile & desktop) audit for up to 5 same-origin URLs.
async fn run_wordpress_audit(client: &Client, site_url: &str, input: &Value) -> AppResult<Value> {
    run_wordpress_audit_with_options(client, site_url, input, &[], None).await
}

/// Runs a server-side HTTP on-page SEO audit + `robots.txt` check + optional Lighthouse PSI audit
/// with explicit SSRF origin allowlisting and PageSpeed API base URL overrides.
pub async fn run_wordpress_audit_with_options(
    client: &Client,
    site_url: &str,
    input: &Value,
    allowed_origins: &[String],
    pagespeed_base_url: Option<&str>,
) -> AppResult<Value> {
    let _ = assert_wordpress_url(site_url, allowed_origins).await?;
    let urls = resolve_audit_urls(site_url, input)?;
    for target in &urls {
        let _ = assert_wordpress_url(target, allowed_origins).await?;
    }

    let robots_txt = fetch_robots_txt(client, site_url).await;
    let include_lighthouse = input
        .get("includeLighthouse")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let resolved_psi_base = pagespeed_base_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .or_else(|| {
            std::env::var("PAGESPEED_API_BASE_URL")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| DEFAULT_PAGESPEED_BASE_URL.to_string());
    let psi_disabled = resolved_psi_base.eq_ignore_ascii_case("disabled");
    let psi_api_key = std::env::var("GOOGLE_PAGESPEED_API_KEY")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());

    let mut pages = Vec::with_capacity(urls.len());
    let mut seo_score_sum = 0u64;
    let mut seo_score_count = 0u64;
    let mut total_errors = 0usize;
    let mut total_warnings = 0usize;
    let mut mobile_perf_sum = 0u64;
    let mut mobile_perf_count = 0u64;
    let mut desktop_perf_sum = 0u64;
    let mut desktop_perf_count = 0u64;

    for target in &urls {
        let http_audit = audit_single_url_http(client, target).await;
        let (lh_mobile, lh_desktop) = if !include_lighthouse {
            (
                json!({
                    "status": "skipped",
                    "strategy": "mobile",
                    "reason": "includeLighthouse=false",
                }),
                json!({
                    "status": "skipped",
                    "strategy": "desktop",
                    "reason": "includeLighthouse=false",
                }),
            )
        } else if psi_disabled {
            (
                json!({
                    "status": "skipped",
                    "strategy": "mobile",
                    "reason": "PageSpeed Insights is disabled",
                }),
                json!({
                    "status": "skipped",
                    "strategy": "desktop",
                    "reason": "PageSpeed Insights is disabled",
                }),
            )
        } else {
            tokio::join!(
                fetch_pagespeed_lighthouse(
                    client,
                    &resolved_psi_base,
                    target,
                    "mobile",
                    psi_api_key.as_deref()
                ),
                fetch_pagespeed_lighthouse(
                    client,
                    &resolved_psi_base,
                    target,
                    "desktop",
                    psi_api_key.as_deref()
                ),
            )
        };

        if let Some(score) = http_audit
            .get("onPageSeo")
            .and_then(|s| s.get("score"))
            .and_then(Value::as_u64)
        {
            seo_score_sum += score;
            seo_score_count += 1;
        }
        if let Some(issues) = http_audit
            .get("onPageSeo")
            .and_then(|s| s.get("issues"))
            .and_then(Value::as_array)
        {
            for issue in issues {
                match issue.get("severity").and_then(Value::as_str) {
                    Some("error") => total_errors += 1,
                    Some("warning") => total_warnings += 1,
                    _ => {}
                }
            }
        }
        if let Some(perf) = lh_mobile
            .get("scores")
            .and_then(|s| s.get("performance"))
            .and_then(Value::as_u64)
        {
            mobile_perf_sum += perf;
            mobile_perf_count += 1;
        }
        if let Some(perf) = lh_desktop
            .get("scores")
            .and_then(|s| s.get("performance"))
            .and_then(Value::as_u64)
        {
            desktop_perf_sum += perf;
            desktop_perf_count += 1;
        }

        pages.push(json!({
            "url": target,
            "http": http_audit.get("http").cloned().unwrap_or(Value::Null),
            "onPageSeo": http_audit.get("onPageSeo").cloned().unwrap_or(Value::Null),
            "lighthouse": {
                "source": "google-pagespeed-insights",
                "mobile": lh_mobile,
                "desktop": lh_desktop,
            },
        }));
    }

    Ok(json!({
        "auditedAt": now_iso(),
        "siteUrl": site_url,
        "engine": "http-onpage-seo + google-pagespeed-insights",
        "summary": {
            "urlsAudited": pages.len(),
            "avgOnPageSeoScore": (seo_score_count > 0).then(|| seo_score_sum / seo_score_count),
            "avgLighthouseMobilePerformance": (mobile_perf_count > 0).then(|| mobile_perf_sum / mobile_perf_count),
            "avgLighthouseDesktopPerformance": (desktop_perf_count > 0).then(|| desktop_perf_sum / desktop_perf_count),
            "errors": total_errors,
            "warnings": total_warnings,
        },
        "robotsTxt": robots_txt,
        "pages": pages,
    }))
}

async fn fetch_robots_txt(client: &Client, site_url: &str) -> Value {
    let Ok(parsed) = Url::parse(site_url) else {
        return json!({ "status": null, "error": "Invalid site URL" });
    };
    let origin = parsed.origin().ascii_serialization();
    let robots_url = format!("{origin}/robots.txt");
    match client
        .get(&robots_url)
        .header(reqwest::header::USER_AGENT, AUDIT_USER_AGENT)
        .timeout(Duration::from_secs(12))
        .send()
        .await
    {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let text = resp.text().await.unwrap_or_default();
            let sitemaps: Vec<String> = text
                .lines()
                .filter_map(|line| {
                    let trimmed = line.trim();
                    let lower = trimmed.to_ascii_lowercase();
                    lower
                        .strip_prefix("sitemap:")
                        .map(|_| trimmed[8..].trim().to_string())
                })
                .filter(|s| !s.is_empty())
                .take(10)
                .collect();
            let blocks_all = text.lines().any(|line| {
                let lower = line.trim().to_ascii_lowercase();
                lower == "disallow: /"
            });
            json!({
                "url": robots_url,
                "status": status,
                "found": (200..300).contains(&status),
                "blocksRoot": blocks_all,
                "sitemaps": sitemaps,
            })
        }
        Err(err) => json!({
            "url": robots_url,
            "found": false,
            "error": err.to_string(),
        }),
    }
}

async fn audit_single_url_http(client: &Client, url: &str) -> Value {
    let started = Instant::now();
    let resp = match client
        .get(url)
        .header(reqwest::header::USER_AGENT, AUDIT_USER_AGENT)
        .header(
            reqwest::header::ACCEPT,
            "text/html,application/xhtml+xml;q=0.9,*/*;q=0.8",
        )
        .timeout(Duration::from_secs(25))
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            return json!({
                "http": {
                    "ok": false,
                    "error": err.to_string(),
                    "responseMs": started.elapsed().as_millis() as u64,
                },
                "onPageSeo": {
                    "score": 0,
                    "issues": [{
                        "severity": "error",
                        "code": "http_unreachable",
                        "message": format!("Failed to fetch URL: {err}"),
                    }],
                },
            });
        }
    };

    let ttfb_ms = started.elapsed().as_millis() as u64;
    let status = resp.status().as_u16();
    let final_url = resp.url().to_string();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let x_robots_tag = resp
        .headers()
        .get("x-robots-tag")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let cache_control = resp
        .headers()
        .get(reqwest::header::CACHE_CONTROL)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);

    let bytes = resp.bytes().await.unwrap_or_default();
    let total_ms = started.elapsed().as_millis() as u64;
    let content_bytes = bytes.len();
    let capped = if bytes.len() > MAX_AUDIT_HTML_BYTES {
        &bytes[..MAX_AUDIT_HTML_BYTES]
    } else {
        &bytes[..]
    };
    let html = String::from_utf8_lossy(capped);
    let mut seo = analyze_html_seo(&final_url, &html, status, x_robots_tag.as_deref());
    if let Some(obj) = seo.as_object_mut() {
        obj.insert("ttfbMs".to_string(), json!(ttfb_ms));
    }

    json!({
        "http": {
            "ok": (200..300).contains(&status),
            "status": status,
            "finalUrl": final_url,
            "redirected": final_url != url,
            "ttfbMs": ttfb_ms,
            "totalMs": total_ms,
            "contentBytes": content_bytes,
            "contentType": content_type,
            "cacheControl": cache_control,
            "xRobotsTag": x_robots_tag,
        },
        "onPageSeo": seo,
    })
}

/// Parses key on-page SEO elements from HTML and computes a deterministic 0–100 score + issues list.
pub fn analyze_html_seo(
    url: &str,
    html: &str,
    http_status: u16,
    x_robots_tag: Option<&str>,
) -> Value {
    let mut issues: Vec<Value> = Vec::new();
    let mut score: i32 = 100;

    let mut add_issue = |severity: &str, code: &str, message: &str, penalty: i32| {
        score = (score - penalty).max(0);
        issues.push(json!({
            "severity": severity,
            "code": code,
            "message": message,
        }));
    };

    if !(200..300).contains(&http_status) {
        add_issue(
            "error",
            "non_2xx_status",
            &format!("Page returned HTTP {http_status} instead of 200 OK."),
            35,
        );
    }

    let title = extract_tag_text(html, title_regex());
    let title_len = title.as_ref().map(|t| t.chars().count()).unwrap_or(0);
    if title_len == 0 {
        add_issue("error", "missing_title", "Missing <title> tag.", 15);
    } else if title_len < 15 {
        add_issue(
            "warning",
            "title_too_short",
            &format!("Title is very short ({title_len} chars; recommended 30–60)."),
            5,
        );
    } else if title_len > 65 {
        add_issue(
            "warning",
            "title_too_long",
            &format!("Title may be truncated in SERPs ({title_len} chars; recommended <= 60)."),
            5,
        );
    }

    let meta_desc = extract_meta_content(html, "description");
    let desc_len = meta_desc.as_ref().map(|d| d.chars().count()).unwrap_or(0);
    if desc_len == 0 {
        add_issue(
            "warning",
            "missing_meta_description",
            "Missing <meta name=\"description\">.",
            10,
        );
    } else if desc_len < 50 {
        add_issue(
            "warning",
            "meta_description_too_short",
            &format!("Meta description is short ({desc_len} chars; recommended 120–160)."),
            4,
        );
    } else if desc_len > 165 {
        add_issue(
            "warning",
            "meta_description_too_long",
            &format!("Meta description may be truncated ({desc_len} chars; recommended <= 160)."),
            4,
        );
    }

    let meta_robots = extract_meta_content(html, "robots");
    let noindex_detected = meta_robots
        .as_deref()
        .is_some_and(|v| v.to_ascii_lowercase().contains("noindex"))
        || x_robots_tag.is_some_and(|v| v.to_ascii_lowercase().contains("noindex"));
    if noindex_detected {
        add_issue(
            "error",
            "noindex_detected",
            "Page contains a noindex directive (meta robots or X-Robots-Tag).",
            20,
        );
    }

    let canonical = extract_canonical(html);
    if canonical.is_none() {
        add_issue(
            "warning",
            "missing_canonical",
            "Missing <link rel=\"canonical\"> tag.",
            8,
        );
    }

    let viewport = extract_meta_content(html, "viewport");
    if viewport.is_none() {
        add_issue(
            "warning",
            "missing_viewport",
            "Missing <meta name=\"viewport\"> for mobile responsiveness.",
            8,
        );
    }

    let h1s = extract_all_tag_texts(html, h1_regex(), 10);
    let h2_count = h2_regex().find_iter(html).count();
    if h1s.is_empty() {
        add_issue("error", "missing_h1", "Missing <h1> heading.", 12);
    } else if h1s.len() > 1 {
        add_issue(
            "warning",
            "multiple_h1",
            &format!(
                "Found {} <h1> headings (recommended 1 per page).",
                h1s.len()
            ),
            5,
        );
    }

    let (img_total, img_missing_alt, missing_alt_samples) = inspect_images(html);
    if img_missing_alt > 0 {
        add_issue(
            "warning",
            "images_missing_alt",
            &format!("{img_missing_alt}/{img_total} <img> elements are missing alt text."),
            (img_missing_alt.min(5) as i32) * 2,
        );
    }

    let og_title = extract_meta_property(html, "og:title");
    let og_description = extract_meta_property(html, "og:description");
    let og_image = extract_meta_property(html, "og:image");
    if og_title.is_none() || og_description.is_none() {
        add_issue(
            "info",
            "incomplete_open_graph",
            "Open Graph tags (og:title / og:description) are incomplete.",
            2,
        );
    }

    let json_ld_count = json_ld_regex().find_iter(html).count();
    if json_ld_count == 0 {
        add_issue(
            "info",
            "no_structured_data",
            "No JSON-LD structured data (<script type=\"application/ld+json\">) detected.",
            2,
        );
    }

    json!({
        "url": url,
        "score": score,
        "title": title,
        "titleLength": title_len,
        "metaDescription": meta_desc,
        "metaDescriptionLength": desc_len,
        "canonical": canonical,
        "metaRobots": meta_robots,
        "noindex": noindex_detected,
        "hasViewport": viewport.is_some(),
        "h1Count": h1s.len(),
        "h1Texts": h1s,
        "h2Count": h2_count,
        "images": {
            "total": img_total,
            "missingAlt": img_missing_alt,
            "missingAltSamples": missing_alt_samples,
        },
        "openGraph": {
            "title": og_title,
            "description": og_description,
            "image": og_image,
        },
        "jsonLdCount": json_ld_count,
        "issues": issues,
    })
}

async fn fetch_pagespeed_lighthouse(
    client: &Client,
    pagespeed_base_url: &str,
    target_url: &str,
    strategy: &str,
    api_key: Option<&str>,
) -> Value {
    let base = pagespeed_base_url.trim_end_matches('/');
    let encoded_url =
        percent_encoding::utf8_percent_encode(target_url, percent_encoding::NON_ALPHANUMERIC)
            .to_string();
    let mut endpoint = format!(
        "{base}/pagespeedonline/v5/runPagespeed?url={encoded_url}&strategy={strategy}&category=performance&category=seo&category=accessibility&category=best-practices"
    );
    if let Some(key) = api_key {
        let encoded_key =
            percent_encoding::utf8_percent_encode(key, percent_encoding::NON_ALPHANUMERIC)
                .to_string();
        endpoint.push_str("&key=");
        endpoint.push_str(&encoded_key);
    }

    let resp = match client
        .get(&endpoint)
        .timeout(Duration::from_secs(45))
        .send()
        .await
    {
        Ok(r) => r,
        Err(err) => {
            return json!({
                "status": "unavailable",
                "strategy": strategy,
                "reason": format!("PageSpeed Insights request failed: {err}"),
            });
        }
    };

    let status = resp.status().as_u16();
    let body_text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        let hint = if status == 429 {
            " (set GOOGLE_PAGESPEED_API_KEY in environment variables for higher quota)"
        } else {
            ""
        };
        return json!({
            "status": "unavailable",
            "strategy": strategy,
            "httpStatus": status,
            "reason": format!(
                "PageSpeed Insights returned HTTP {status}{hint}: {}",
                truncate_str(&body_text, 240)
            ),
        });
    }

    let parsed: Value = match serde_json::from_str(&body_text) {
        Ok(v) => v,
        Err(err) => {
            return json!({
                "status": "unavailable",
                "strategy": strategy,
                "reason": format!("Failed to parse PageSpeed Insights JSON: {err}"),
            });
        }
    };

    parse_pagespeed_lighthouse_payload(&parsed, strategy)
}

/// Extracts normalized category scores, Core Web Vitals lab metrics (LCP/CLS/TBT/FCP/SI),
/// and top improvement opportunities from a Google PageSpeed Insights v5 JSON response.
pub fn parse_pagespeed_lighthouse_payload(payload: &Value, strategy: &str) -> Value {
    let Some(lr) = payload.get("lighthouseResult") else {
        return json!({
            "status": "unavailable",
            "strategy": strategy,
            "reason": "Missing lighthouseResult in PageSpeed Insights payload.",
        });
    };

    let score_pct = |cat: &str| -> Option<u64> {
        lr.get("categories")
            .and_then(|c| c.get(cat))
            .and_then(|c| c.get("score"))
            .and_then(Value::as_f64)
            .map(|s| (s * 100.0).round().clamp(0.0, 100.0) as u64)
    };

    let audit_num = |id: &str| -> Option<f64> {
        lr.get("audits")
            .and_then(|a| a.get(id))
            .and_then(|a| a.get("numericValue"))
            .and_then(Value::as_f64)
    };

    let mut opportunities: Vec<(f64, Value)> = Vec::new();
    if let Some(audits) = lr.get("audits").and_then(Value::as_object) {
        for (id, audit) in audits {
            let mode = audit
                .get("scoreDisplayMode")
                .and_then(Value::as_str)
                .unwrap_or("");
            if !matches!(mode, "numeric" | "binary" | "metricSavings") {
                continue;
            }
            if let Some(sc) = audit.get("score").and_then(Value::as_f64) {
                if sc < 0.9 {
                    opportunities.push((
                        sc,
                        json!({
                            "id": id,
                            "title": audit.get("title").and_then(Value::as_str).unwrap_or(id),
                            "score": (sc * 100.0).round() as u64,
                            "displayValue": audit.get("displayValue").and_then(Value::as_str),
                        }),
                    ));
                }
            }
        }
    }
    opportunities.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    let top_findings: Vec<Value> = opportunities.into_iter().take(8).map(|(_, v)| v).collect();

    json!({
        "status": "ok",
        "strategy": strategy,
        "fetchTime": lr.get("fetchTime").and_then(Value::as_str),
        "scores": {
            "performance": score_pct("performance"),
            "seo": score_pct("seo"),
            "accessibility": score_pct("accessibility"),
            "bestPractices": score_pct("best-practices"),
        },
        "metrics": {
            "lcpMs": audit_num("largest-contentful-paint").map(|v| v.round() as u64),
            "cls": audit_num("cumulative-layout-shift").map(|v| (v * 1000.0).round() / 1000.0),
            "tbtMs": audit_num("total-blocking-time").map(|v| v.round() as u64),
            "fcpMs": audit_num("first-contentful-paint").map(|v| v.round() as u64),
            "speedIndexMs": audit_num("speed-index").map(|v| v.round() as u64),
        },
        "findings": top_findings,
    })
}

fn title_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").expect("valid title regex"))
}

fn h1_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<h1\b[^>]*>(.*?)</h1>").expect("valid h1 regex"))
}

fn h2_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<h2\b[^>]*>").expect("valid h2 regex"))
}

fn meta_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<meta\b[^>]*>").expect("valid meta regex"))
}

fn link_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<link\b[^>]*>").expect("valid link regex"))
}

fn img_tag_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<img\b[^>]*>").expect("valid img regex"))
}

fn json_ld_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r#"(?is)<script\b[^>]*type\s*=\s*["']application/ld\+json["'][^>]*>"#)
            .expect("valid json-ld regex")
    })
}

fn strip_tags_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?is)<[^>]+>").expect("valid strip tags regex"))
}

fn attr_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(
            r#"(?is)\b([a-zA-Z_:][-a-zA-Z0-9_:.]*)\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'=<>`]+))"#,
        )
        .expect("valid attr regex")
    })
}

fn extract_tag_text(html: &str, re: &Regex) -> Option<String> {
    let cap = re.captures(html)?;
    let cleaned = clean_html_text(cap.get(1)?.as_str());
    (!cleaned.is_empty()).then_some(cleaned)
}

fn extract_all_tag_texts(html: &str, re: &Regex, max_items: usize) -> Vec<String> {
    re.captures_iter(html)
        .filter_map(|cap| cap.get(1).map(|m| clean_html_text(m.as_str())))
        .filter(|s| !s.is_empty())
        .take(max_items)
        .collect()
}

fn extract_attr(tag: &str, attr_name: &str) -> Option<String> {
    for cap in attr_regex().captures_iter(tag) {
        let name = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        if name.eq_ignore_ascii_case(attr_name) {
            let val = cap
                .get(2)
                .or_else(|| cap.get(3))
                .or_else(|| cap.get(4))
                .map(|m| m.as_str())
                .unwrap_or("");
            return Some(decode_html_entities(val.trim()));
        }
    }
    None
}

fn extract_meta_content(html: &str, name: &str) -> Option<String> {
    for m in meta_tag_regex().find_iter(html) {
        let tag = m.as_str();
        if extract_attr(tag, "name").is_some_and(|n| n.eq_ignore_ascii_case(name)) {
            if let Some(content) = extract_attr(tag, "content") {
                if !content.is_empty() {
                    return Some(content);
                }
            }
        }
    }
    None
}

fn extract_meta_property(html: &str, property: &str) -> Option<String> {
    for m in meta_tag_regex().find_iter(html) {
        let tag = m.as_str();
        if extract_attr(tag, "property").is_some_and(|p| p.eq_ignore_ascii_case(property)) {
            if let Some(content) = extract_attr(tag, "content") {
                if !content.is_empty() {
                    return Some(content);
                }
            }
        }
    }
    None
}

fn extract_canonical(html: &str) -> Option<String> {
    for m in link_tag_regex().find_iter(html) {
        let tag = m.as_str();
        let is_canonical = extract_attr(tag, "rel").is_some_and(|rel| {
            rel.split_whitespace()
                .any(|tok| tok.eq_ignore_ascii_case("canonical"))
        });
        if is_canonical {
            if let Some(href) = extract_attr(tag, "href") {
                if !href.is_empty() {
                    return Some(href);
                }
            }
        }
    }
    None
}

fn inspect_images(html: &str) -> (usize, usize, Vec<String>) {
    let mut total = 0usize;
    let mut missing_alt = 0usize;
    let mut samples = Vec::new();
    for m in img_tag_regex().find_iter(html) {
        total += 1;
        let tag = m.as_str();
        let alt = extract_attr(tag, "alt").unwrap_or_default();
        if alt.trim().is_empty() {
            missing_alt += 1;
            if samples.len() < 10 {
                let src = extract_attr(tag, "src")
                    .or_else(|| extract_attr(tag, "data-src"))
                    .unwrap_or_else(|| "(inline/unknown src)".to_string());
                samples.push(truncate_str(&src, 160));
            }
        }
    }
    (total, missing_alt, samples)
}

fn clean_html_text(raw: &str) -> String {
    let no_tags = strip_tags_regex().replace_all(raw, " ");
    let decoded = decode_html_entities(&no_tags);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_html_entities(input: &str) -> String {
    input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_audit_urls_enforces_same_origin_and_limit() {
        let defaults = resolve_audit_urls("https://example.com", &json!({})).unwrap();
        assert_eq!(defaults, vec!["https://example.com/".to_string()]);

        let same = resolve_audit_urls(
            "https://example.com",
            &json!({ "urls": ["https://example.com/blog", "https://example.com/pricing"] }),
        )
        .unwrap();
        assert_eq!(same.len(), 2);

        let cross = resolve_audit_urls(
            "https://example.com",
            &json!({ "urls": ["https://evil.example.net/steal"] }),
        );
        assert!(cross.is_err());

        let too_many = resolve_audit_urls(
            "https://example.com",
            &json!({
                "urls": [
                    "https://example.com/1",
                    "https://example.com/2",
                    "https://example.com/3",
                    "https://example.com/4",
                    "https://example.com/5",
                    "https://example.com/6"
                ]
            }),
        );
        assert!(too_many.is_err());
    }

    #[test]
    fn analyze_html_seo_scores_clean_and_broken_pages() {
        let good_html = r#"<!doctype html>
        <html>
          <head>
            <title>Marketing Agent Platform for Vietnamese Teams</title>
            <meta name="description" content="Self-hosted multi-agent marketing platform with strict source verification, SEO workflows, and SQLite persistence." />
            <meta name="viewport" content="width=device-width, initial-scale=1" />
            <link rel="canonical" href="https://example.com/platform" />
            <meta property="og:title" content="Marketing Agent Platform" />
            <meta property="og:description" content="Multi-agent marketing platform." />
            <script type="application/ld+json">{"@context":"https://schema.org"}</script>
          </head>
          <body>
            <h1>Marketing Agent Platform</h1>
            <h2>Core Features</h2>
            <img src="/hero.webp" alt="Dashboard overview" />
          </body>
        </html>"#;

        let good = analyze_html_seo("https://example.com/platform", good_html, 200, None);
        assert_eq!(good["score"], json!(100));
        assert_eq!(good["h1Count"], json!(1));
        assert_eq!(good["images"]["missingAlt"], json!(0));
        assert_eq!(good["noindex"], json!(false));

        let weak_html = r#"<html><head><meta name="robots" content="noindex,nofollow"></head><body><img src="/a.png"></body></html>"#;
        let weak = analyze_html_seo("https://example.com/draft", weak_html, 200, None);
        assert_eq!(weak["noindex"], json!(true));
        assert_eq!(weak["images"]["missingAlt"], json!(1));
        assert!(weak["score"].as_i64().unwrap() < 50);
    }

    #[test]
    fn parses_pagespeed_lighthouse_metrics_and_findings() {
        let psi = json!({
            "lighthouseResult": {
                "fetchTime": "2026-12-17T03:00:00.000Z",
                "categories": {
                    "performance": { "score": 0.87 },
                    "seo": { "score": 0.96 },
                    "accessibility": { "score": 0.91 },
                    "best-practices": { "score": 1.0 }
                },
                "audits": {
                    "largest-contentful-paint": { "numericValue": 2410.6, "score": 0.82, "scoreDisplayMode": "numeric", "title": "Largest Contentful Paint", "displayValue": "2.4 s" },
                    "cumulative-layout-shift": { "numericValue": 0.0423, "score": 0.99, "scoreDisplayMode": "numeric", "title": "Cumulative Layout Shift" },
                    "total-blocking-time": { "numericValue": 145.2, "score": 0.94, "scoreDisplayMode": "numeric", "title": "Total Blocking Time" },
                    "render-blocking-resources": { "score": 0.35, "scoreDisplayMode": "metricSavings", "title": "Eliminate render-blocking resources", "displayValue": "Potential savings of 420 ms" }
                }
            }
        });

        let parsed = parse_pagespeed_lighthouse_payload(&psi, "mobile");
        assert_eq!(parsed["status"], json!("ok"));
        assert_eq!(parsed["scores"]["performance"], json!(87));
        assert_eq!(parsed["scores"]["seo"], json!(96));
        assert_eq!(parsed["metrics"]["lcpMs"], json!(2411));
        assert_eq!(parsed["metrics"]["cls"], json!(0.042));
        assert_eq!(parsed["metrics"]["tbtMs"], json!(145));
        assert_eq!(
            parsed["findings"][0]["id"],
            json!("render-blocking-resources")
        );
    }

    #[test]
    fn bridge_404_rest_no_route_returns_actionable_hint() {
        let msg = format_bridge_http_error(
            "https://site.example.com",
            "https://site.example.com/wp-json/marketing-agent/v1/content",
            404,
            r#"{"code":"rest_no_route","message":"No route was found"}"#,
        );
        assert!(msg.contains("WordPress Bridge plugin is not installed or active"));
        assert!(msg.contains("plugins/marketing-agent-wordpress"));
    }

    #[test]
    fn normalize_restore_before_merges_seo_snapshot() {
        let merged = normalize_restore_before(json!({
            "resource": { "title": { "raw": "Old title" }, "status": "publish" },
            "seo": { "title": "Old SEO title", "description": "Old meta" }
        }));
        assert_eq!(merged["status"], json!("publish"));
        assert_eq!(merged["_ma_seo"]["title"], json!("Old SEO title"));
    }

    #[test]
    fn redact_secret_handles_empty_and_non_empty_secrets() {
        assert_eq!(
            redact_secret("auth failed for secret-pw-123 on /wp-json", "secret-pw-123"),
            "auth failed for [REDACTED] on /wp-json"
        );
        assert_eq!(
            redact_secret("do not corrupt empty secret", ""),
            "do not corrupt empty secret"
        );
        assert_eq!(redact_secret("", "secret-pw-123"), "");
    }

    #[tokio::test]
    async fn assert_wordpress_url_enforces_userinfo_allowlist_and_ssrf() {
        let allowed = vec!["http://127.0.0.1:8080".to_string()];

        // Embedded credentials are always forbidden, even on an allowlisted origin.
        let err = assert_wordpress_url("http://user:pass@127.0.0.1:8080/wp-json", &allowed)
            .await
            .expect_err("userinfo must be rejected");
        assert_eq!(err.code, ma_core::AppErrorCode::Forbidden);

        // Allowlisted origin matches regardless of path/query.
        let ok = assert_wordpress_url(
            "http://127.0.0.1:8080/wp-json/wp/v2/posts?per_page=5",
            &allowed,
        )
        .await
        .expect("allowlisted origin should pass");
        assert_eq!(ok.port(), Some(8080));

        // Different port or private IP must still fail SSRF even when another origin is allowlisted.
        assert!(
            assert_wordpress_url("http://127.0.0.1:9090/wp-json", &allowed)
                .await
                .is_err()
        );
        assert!(
            assert_wordpress_url("https://169.254.169.254/latest/meta-data", &allowed)
                .await
                .is_err()
        );
        assert!(assert_wordpress_url("https://localhost/wp-json", &allowed)
            .await
            .is_err());
        assert!(assert_wordpress_url("http://127.0.0.1:8080/wp-json", &[])
            .await
            .is_err());
    }

    #[derive(Debug, Clone)]
    struct MockHttpReq {
        method: String,
        target: String,
        auth: Option<String>,
        body: String,
    }

    struct MockHttpRes {
        status: u16,
        content_type: &'static str,
        body: String,
    }

    impl MockHttpRes {
        fn json(status: u16, value: Value) -> Self {
            Self {
                status,
                content_type: "application/json",
                body: value.to_string(),
            }
        }

        fn text(status: u16, content_type: &'static str, body: impl Into<String>) -> Self {
            Self {
                status,
                content_type,
                body: body.into(),
            }
        }
    }

    async fn spawn_mock_http_server<F>(
        handler: F,
    ) -> (
        String,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
        std::sync::Arc<parking_lot::Mutex<Vec<MockHttpReq>>>,
        tokio::task::JoinHandle<()>,
    )
    where
        F: Fn(&MockHttpReq) -> MockHttpRes + Send + Sync + 'static,
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let port = listener.local_addr().unwrap().port();
        let origin = format!("http://127.0.0.1:{port}");
        let hits = Arc::new(AtomicUsize::new(0));
        let recorded = Arc::new(parking_lot::Mutex::new(Vec::new()));
        let hits_bg = Arc::clone(&hits);
        let rec_bg = Arc::clone(&recorded);
        let handler = Arc::new(handler);

        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut socket, _)) = listener.accept().await else {
                    break;
                };
                let hits_req = Arc::clone(&hits_bg);
                let rec_req = Arc::clone(&rec_bg);
                let handler_req = Arc::clone(&handler);
                tokio::spawn(async move {
                    let mut buf = Vec::with_capacity(4096);
                    let mut tmp = [0u8; 2048];
                    let header_end;
                    loop {
                        let n = match socket.read(&mut tmp).await {
                            Ok(0) | Err(_) => return,
                            Ok(n) => n,
                        };
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            header_end = pos + 4;
                            break;
                        }
                    }
                    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
                    let mut lines = head.lines();
                    let req_line = lines.next().unwrap_or("");
                    let mut parts = req_line.split_whitespace();
                    let method = parts.next().unwrap_or("GET").to_string();
                    let target = parts.next().unwrap_or("/").to_string();
                    let mut auth = None;
                    let mut content_len = 0usize;
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':') {
                            let kl = k.trim().to_ascii_lowercase();
                            if kl == "authorization" {
                                auth = Some(v.trim().to_string());
                            } else if kl == "content-length" {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                    while buf.len() < header_end + content_len {
                        let n = match socket.read(&mut tmp).await {
                            Ok(0) | Err(_) => break,
                            Ok(n) => n,
                        };
                        buf.extend_from_slice(&tmp[..n]);
                    }
                    let body = String::from_utf8_lossy(
                        &buf[header_end..(header_end + content_len).min(buf.len())],
                    )
                    .to_string();
                    let req = MockHttpReq {
                        method,
                        target,
                        auth,
                        body,
                    };
                    hits_req.fetch_add(1, Ordering::SeqCst);
                    rec_req.lock().push(req.clone());
                    let res = handler_req(&req);
                    let reason = match res.status {
                        200 => "OK",
                        401 => "Unauthorized",
                        404 => "Not Found",
                        500 => "Internal Server Error",
                        _ => "Status",
                    };
                    let raw = format!(
                        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        res.status,
                        reason,
                        res.content_type,
                        res.body.len(),
                        res.body
                    );
                    let _ = socket.write_all(raw.as_bytes()).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        (origin, hits, recorded, handle)
    }

    fn setup_wp_repos(
        site_url: &str,
        password: &str,
    ) -> (Repos, String, WordpressSiteView, String) {
        use ma_db::repos::auth::CreateUserInput;

        let repos =
            Repos::open(":memory:", "unit-test-secret-key-at-least-16").expect("open repos");
        let user = repos
            .auth
            .create_user(CreateUserInput {
                email: "wp-unit@example.com".to_string(),
                password: "StrongPassword123!".to_string(),
                name: "WP Unit".to_string(),
                is_admin: false,
                approval_status: "approved".to_string(),
                account_type: "user".to_string(),
                must_change_password: false,
            })
            .expect("create user");
        let company = repos
            .auth
            .create_company("WP Unit Co", &user.id)
            .expect("create company");
        let site = repos
            .wordpress
            .create_site(
                &company.id,
                "Mock WP",
                site_url,
                "production",
                "wpbot",
                password,
                None,
                Some("yoast"),
            )
            .expect("create site");
        (repos, company.id, site, user.id)
    }

    #[tokio::test]
    async fn read_wordpress_resource_with_origins_handles_rest_bridge_db_and_redaction() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;

        let secret_pw = "super-secret-wp-app-pw-987";
        let fail_users_me = Arc::new(AtomicBool::new(false));
        let fail_users_me_srv = Arc::clone(&fail_users_me);

        let (origin, hits, recorded, server_task) = spawn_mock_http_server(move |req| {
            let path = req.target.split('?').next().unwrap_or(&req.target);
            match (req.method.as_str(), path) {
                ("GET", "/wp-json/wp/v2/posts") => MockHttpRes::json(
                    200,
                    json!([{
                        "id": 101,
                        "title": { "rendered": "SEO Guide" },
                        "slug": "seo-guide",
                        "status": "publish",
                        "link": "https://mock.local/seo-guide"
                    }]),
                ),
                ("GET", "/wp-json/wp/v2/pages/42") => MockHttpRes::json(
                    200,
                    json!({ "id": 42, "title": { "raw": "About Us" }, "status": "publish" }),
                ),
                ("GET", "/wp-json/wp/v2/templates/twentytwentyfour//home") => MockHttpRes::json(
                    200,
                    json!({ "id": "twentytwentyfour//home", "slug": "home", "theme": "twentytwentyfour" }),
                ),
                ("GET", "/wp-json/wp/v2/users/me") => {
                    if fail_users_me_srv.load(Ordering::SeqCst) {
                        MockHttpRes::json(
                            401,
                            json!({ "code": "rest_forbidden", "message": format!("bad pass {secret_pw}") }),
                        )
                    } else {
                        MockHttpRes::json(200, json!({ "id": 1, "name": "wpbot" }))
                    }
                }
                ("GET", "/wp-json/marketing-agent/v1/capabilities") => MockHttpRes::json(
                    200,
                    json!({ "version": "1.2.0", "seoPlugin": "yoast" }),
                ),
                ("GET", "/wp-json/marketing-agent/v1/backup-status") => {
                    MockHttpRes::json(200, json!({ "ok": true, "provider": "updraftplus" }))
                }
                ("POST", "/wp-json/marketing-agent/v1/seo-state") => MockHttpRes::json(
                    200,
                    json!({ "title": "Meta SEO Title", "description": "Meta description" }),
                ),
                ("POST", "/wp-json/marketing-agent/v1/admin-state") => {
                    let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
                    let op = parsed["operation"].as_str().unwrap_or("");
                    MockHttpRes::json(200, json!({ "ok": true, "operation": op, "values": parsed["values"] }))
                }
                _ => MockHttpRes::json(404, json!({ "code": "rest_no_route" })),
            }
        })
        .await;

        let (repos, company_id, site, user_id) = setup_wp_repos(&origin, secret_pw);
        let allowed = vec![origin.clone()];
        let client = Client::new();

        // 1. WP REST list (`posts` with search + limit)
        let posts = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "posts", "search": "seo", "limit": 10 }),
            &allowed,
        )
        .await
        .expect("read posts");
        assert_eq!(posts["items"][0]["id"], json!(101));
        assert_eq!(posts["items"][0]["title"], json!("SEO Guide"));

        // 2. WP REST single `pages`
        let page = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "pages", "resourceId": 42 }),
            &allowed,
        )
        .await
        .expect("read page");
        assert_eq!(page["id"], json!(42));

        // 3. WP REST `templates` with `theme//slug` preserving `/`
        let tpl = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "templates", "resourceId": "twentytwentyfour//home" }),
            &allowed,
        )
        .await
        .expect("read template");
        assert_eq!(tpl["id"], json!("twentytwentyfour//home"));
        assert!(recorded.lock().iter().any(|r| r.target
            == "/wp-json/wp/v2/templates/twentytwentyfour//home?context=edit"
            && r.auth.as_deref().is_some_and(|a| a.starts_with("Basic "))));

        // 4. Bridge `capabilities` 200 updates DB capabilities
        let caps = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "capabilities" }),
            &allowed,
        )
        .await
        .expect("capabilities 200");
        assert_eq!(caps["restOk"], json!(true));
        assert_eq!(caps["bridgeInstalled"], json!(true));

        // 5. Bridge `capabilities` 401 returns deterministic error and redacts secret
        fail_users_me.store(true, Ordering::SeqCst);
        let cap_err = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "capabilities" }),
            &allowed,
        )
        .await
        .expect_err("capabilities 401 must fail");
        let err_msg = cap_err.to_string();
        assert!(err_msg.contains("401"));
        assert!(err_msg.contains("[REDACTED]"));
        assert!(!err_msg.contains(secret_pw));
        fail_users_me.store(false, Ordering::SeqCst);

        // 6. Bridge `backup_status`, `seo`, `settings`, `plugins`, `themes`, `menu`
        let backup = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "backup_status" }),
            &allowed,
        )
        .await
        .expect("backup_status");
        assert_eq!(backup["provider"], json!("updraftplus"));

        let seo_missing = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "seo" }),
            &allowed,
        )
        .await
        .expect_err("seo without resourceId must fail");
        assert_eq!(seo_missing.code, ma_core::AppErrorCode::Validation);

        let seo = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "seo", "resourceId": 101 }),
            &allowed,
        )
        .await
        .expect("seo");
        assert_eq!(seo["title"], json!("Meta SEO Title"));

        for (res_name, expected_op) in [
            ("settings", "settings"),
            ("plugins", "plugin_list"),
            ("themes", "theme_list"),
            ("widget", "widget"),
        ] {
            let out = read_wordpress_resource_with_origins(
                &client,
                &repos,
                &company_id,
                &site,
                &json!({ "resource": res_name }),
                &allowed,
            )
            .await
            .expect(res_name);
            assert_eq!(out["operation"], json!(expected_op));
        }

        let menu = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "menu", "menuId": 7 }),
            &allowed,
        )
        .await
        .expect("menu");
        assert_eq!(menu["operation"], json!("menu"));
        assert_eq!(menu["values"]["menuId"], json!(7));

        // 7. Local DB `jobs` and `events` make zero HTTP calls
        let (job, _) = repos
            .wordpress
            .create_pending_approval_job(
                &company_id,
                &site.id,
                &user_id,
                "create",
                &json!({ "resource": "posts", "data": { "title": "Queued" } }),
                "idem-local-job",
                "hash-local-1",
            )
            .expect("create job");
        repos
            .wordpress
            .add_event(
                &company_id,
                &site.id,
                Some(&job.id),
                "create",
                &json!({ "ok": true }),
            )
            .expect("add event");

        let hits_before_local = hits.load(Ordering::SeqCst);
        let jobs_list = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "jobs" }),
            &allowed,
        )
        .await
        .expect("local jobs list");
        assert_eq!(jobs_list["jobs"].as_array().unwrap().len(), 1);

        let single_job = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "jobs", "resourceId": job.id }),
            &allowed,
        )
        .await
        .expect("local single job");
        assert_eq!(single_job["job"]["status"], json!("awaiting_approval"));

        let events = read_wordpress_resource_with_origins(
            &client,
            &repos,
            &company_id,
            &site,
            &json!({ "resource": "events" }),
            &allowed,
        )
        .await
        .expect("local events");
        assert_eq!(events["events"].as_array().unwrap().len(), 1);
        assert_eq!(
            hits.load(Ordering::SeqCst),
            hits_before_local,
            "local DB reads must not make HTTP calls"
        );

        server_task.abort();
    }

    #[tokio::test]
    async fn run_wordpress_audit_with_options_audits_mock_html_robots_and_psi() {
        use std::sync::atomic::Ordering;

        let (wp_origin, _wp_hits, _wp_rec, wp_task) = spawn_mock_http_server(|req| {
            let path = req.target.split('?').next().unwrap_or(&req.target);
            match path {
                "/robots.txt" => MockHttpRes::text(
                    200,
                    "text/plain",
                    "User-agent: *\nAllow: /\nSitemap: https://example.com/sitemap.xml\n",
                ),
                "/" => MockHttpRes::text(
                    200,
                    "text/html",
                    r#"<html><head><title>Home Page Title For Testing SEO Audit</title><meta name="description" content="A thorough description covering more than fifty characters for testing SEO rules." /><meta name="viewport" content="width=device-width" /><link rel="canonical" href="http://127.0.0.1/" /></head><body><h1>Welcome</h1></body></html>"#,
                ),
                _ => MockHttpRes::text(404, "text/plain", "Not Found"),
            }
        })
        .await;

        let (psi_origin, psi_hits, _psi_rec, psi_task) = spawn_mock_http_server(|req| {
            let path = req.target.split('?').next().unwrap_or(&req.target);
            if path == "/pagespeedonline/v5/runPagespeed" {
                MockHttpRes::json(
                    200,
                    json!({
                        "lighthouseResult": {
                            "fetchTime": "2026-12-17T07:00:00.000Z",
                            "categories": {
                                "performance": { "score": 0.92 },
                                "seo": { "score": 0.98 },
                                "accessibility": { "score": 0.95 },
                                "best-practices": { "score": 1.0 }
                            },
                            "audits": {
                                "largest-contentful-paint": { "numericValue": 1800.0, "score": 0.95, "scoreDisplayMode": "numeric" }
                            }
                        }
                    }),
                )
            } else {
                MockHttpRes::json(404, json!({}))
            }
        })
        .await;

        let client = Client::new();
        let allowed = vec![wp_origin.clone()];

        // 1. With mocked PSI
        let report = run_wordpress_audit_with_options(
            &client,
            &wp_origin,
            &json!({ "includeLighthouse": true }),
            &allowed,
            Some(&psi_origin),
        )
        .await
        .expect("audit with mocked PSI");
        assert_eq!(report["summary"]["urlsAudited"], json!(1));
        assert_eq!(report["robotsTxt"]["found"], json!(true));
        assert_eq!(
            report["summary"]["avgLighthouseMobilePerformance"],
            json!(92)
        );
        assert_eq!(psi_hits.load(Ordering::SeqCst), 2);

        // 2. With includeLighthouse: false (no extra PSI hits)
        let fast = run_wordpress_audit_with_options(
            &client,
            &wp_origin,
            &json!({ "includeLighthouse": false }),
            &allowed,
            Some(&psi_origin),
        )
        .await
        .expect("audit HTTP-only");
        assert_eq!(
            fast["pages"][0]["lighthouse"]["mobile"]["status"],
            json!("skipped")
        );
        assert_eq!(psi_hits.load(Ordering::SeqCst), 2);

        // 3. With pagespeed_base_url = "disabled"
        let disabled = run_wordpress_audit_with_options(
            &client,
            &wp_origin,
            &json!({ "includeLighthouse": true }),
            &allowed,
            Some("disabled"),
        )
        .await
        .expect("audit with disabled PSI");
        assert_eq!(
            disabled["pages"][0]["lighthouse"]["desktop"]["status"],
            json!("skipped")
        );
        assert_eq!(psi_hits.load(Ordering::SeqCst), 2);

        // 4. Cross-origin and SSRF rejections
        assert!(run_wordpress_audit_with_options(
            &client,
            &wp_origin,
            &json!({ "urls": ["https://evil.example.net/pwn"], "includeLighthouse": false }),
            &allowed,
            None,
        )
        .await
        .is_err());

        assert!(run_wordpress_audit_with_options(
            &client,
            &wp_origin,
            &json!({ "includeLighthouse": false }),
            &[],
            None,
        )
        .await
        .is_err());

        wp_task.abort();
        psi_task.abort();
    }
}
