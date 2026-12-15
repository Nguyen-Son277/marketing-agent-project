//! WordPress REST API + bridge plugin client and single-writer background worker.

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use tokio::sync::watch;
use tracing::{info, warn};

use ma_core::{sha256_hex, AppError, AppResult};
use ma_db::Repos;

use crate::ssrf::assert_public_url;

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
    });
    repos
        .wordpress
        .update_site_capabilities(company_id, site_id, &capabilities)?;
    Ok(capabilities)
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
    let password = repos.wordpress.decrypt_password(&job.company_id, &job.site_id)?;
    let _ = assert_public_url(&site.url, true).await?;

    // Production destructive mutations require owner/admin approval hash before executing.
    let is_destructive = job.action.contains("delete") || job.action.contains("trash");
    if site.environment == "production" && is_destructive && job.approved_by.is_none() {
        let snapshot = json!({
            "siteUrl": site.url,
            "action": job.action,
            "input": job.input,
        });
        let approval_hash = sha256_hex(snapshot.to_string());
        repos.wordpress.finish_job(
            &job.id,
            "awaiting_approval",
            Some(&snapshot),
            None,
            None,
            Some(&approval_hash),
        )?;
        return Ok(());
    }

    let base = site.url.trim_end_matches('/');
    let endpoint = format!("{base}/wp-json/marketing-agent/v1/content");
    let resp = client
        .post(&endpoint)
        .basic_auth(&site.username, Some(&password))
        .timeout(Duration::from_secs(45))
        .json(&json!({
            "action": job.action,
            "input": job.input,
            "idempotencyKey": job.idempotency_key,
        }))
        .send()
        .await
        .map_err(|e| AppError::tool_error(format!("WordPress execution failed: {e}")))?;
    let status = resp.status().as_u16();
    let body_text = resp.text().await.unwrap_or_default();
    if !(200..300).contains(&status) {
        return Err(AppError::tool_error(format!(
            "WordPress returned HTTP {status}: {body_text}"
        )));
    }
    let result: Value = serde_json::from_str(&body_text)
        .unwrap_or_else(|_| json!({ "raw": body_text }));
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
