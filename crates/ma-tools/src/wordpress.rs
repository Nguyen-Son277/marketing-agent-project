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
use ma_db::Repos;

use crate::ssrf::assert_public_url;

const MAX_AUDIT_URLS: usize = 5;
const MAX_AUDIT_HTML_BYTES: usize = 2 * 1024 * 1024;
const AUDIT_USER_AGENT: &str = "MarketingAgent-SEO-Audit/1.0 (+https://marketing.nguyenminhson.me)";

/// Probes a WordPress site's REST API and `marketing-agent/v1/capabilities` bridge endpoint.
pub async fn probe_wordpress_site(
    client: &Client,
    repos: &Repos,
    company_id: &str,
    site_id: &str,
) -> AppResult<Value> {
    let site = repos
        .wordpress
        .find_site(company_id, site_id)?
        .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
    let password = repos.wordpress.decrypt_password(company_id, site_id)?;
    let _ = assert_public_url(&site.url, true).await?;

    let base = site.url.trim_end_matches('/');
    let rest_resp = client
        .get(format!("{base}/wp-json/wp/v2/users/me"))
        .basic_auth(&site.username, Some(&password))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("WordPress REST probe failed: {e}")))?;

    let rest_ok = rest_resp.status().is_success();
    let user_info: Value = rest_resp.json().await.unwrap_or(Value::Null);

    let bridge_resp = client
        .get(format!("{base}/wp-json/marketing-agent/v1/capabilities"))
        .basic_auth(&site.username, Some(&password))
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
        .update_site_capabilities(company_id, site_id, &capabilities)?;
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
    let site = repos
        .wordpress
        .find_site(company_id, site_id)?
        .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
    let password = repos.wordpress.decrypt_password(company_id, site_id)?;
    let _ = assert_public_url(&site.url, true).await?;

    let base = site.url.trim_end_matches('/');
    let mut url = format!("{base}/wp-json/wp/v2/{resource}?per_page=25");
    if let Some(q) = search.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str("&search=");
        url.push_str(
            &percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
                .to_string(),
        );
    }
    let resp = client
        .get(&url)
        .basic_auth(&site.username, Some(&password))
        .timeout(Duration::from_secs(20))
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("WordPress resource list failed: {e}")))?;
    let status = resp.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(format!(
            "WordPress returned HTTP {status} listing {resource}."
        )));
    }
    let raw: Value = resp.json().await.unwrap_or(Value::Array(Vec::new()));
    let arr = raw.as_array().cloned().unwrap_or_default();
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

    let resource = source_job
        .input
        .get("resource")
        .or_else(|| job.input.get("resource"))
        .and_then(Value::as_str)
        .unwrap_or("posts");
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

async fn fetch_wp_rest_resource(
    client: &Client,
    base: &str,
    username: &str,
    password: &str,
    resource: &str,
    resource_id: &Value,
) -> AppResult<Value> {
    let id_str = match resource_id {
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.trim().to_string(),
        _ => {
            return Err(AppError::validation(
                "WordPress resourceId must be a number or string.",
            ))
        }
    };
    if id_str.is_empty() {
        return Err(AppError::validation(
            "WordPress resourceId cannot be empty.",
        ));
    }
    let encoded_id =
        percent_encoding::utf8_percent_encode(&id_str, percent_encoding::NON_ALPHANUMERIC)
            .to_string();
    let url = format!("{base}/wp-json/wp/v2/{resource}/{encoded_id}?context=edit");
    let resp = client
        .get(&url)
        .basic_auth(username, Some(password))
        .timeout(Duration::from_secs(25))
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("WordPress snapshot fetch failed: {e}")))?;
    let status = resp.status().as_u16();
    let body_text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(format!(
            "WordPress returned HTTP {status} reading {resource}/{id_str}: {}",
            truncate_str(&body_text, 400)
        )));
    }
    serde_json::from_str(&body_text).map_err(|e| {
        AppError::tool_error(format!(
            "WordPress returned non-JSON snapshot for {resource}/{id_str}: {e}"
        ))
    })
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
        .map_err(|e| AppError::tool_error(format!("WordPress execution failed: {e}")))?;
    let status = resp.status().as_u16();
    let body_text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(format_bridge_http_error(
            base, &endpoint, status, &body_text,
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
    let urls = resolve_audit_urls(site_url, input)?;
    for target in &urls {
        let _ = assert_public_url(target, true).await?;
    }

    let robots_txt = fetch_robots_txt(client, site_url).await;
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
        let (lh_mobile, lh_desktop) = tokio::join!(
            fetch_pagespeed_lighthouse(client, target, "mobile", psi_api_key.as_deref()),
            fetch_pagespeed_lighthouse(client, target, "desktop", psi_api_key.as_deref()),
        );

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
    target_url: &str,
    strategy: &str,
    api_key: Option<&str>,
) -> Value {
    let encoded_url =
        percent_encoding::utf8_percent_encode(target_url, percent_encoding::NON_ALPHANUMERIC)
            .to_string();
    let mut endpoint = format!(
        "https://www.googleapis.com/pagespeedonline/v5/runPagespeed?url={encoded_url}&strategy={strategy}&category=performance&category=seo&category=accessibility&category=best-practices"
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
}
