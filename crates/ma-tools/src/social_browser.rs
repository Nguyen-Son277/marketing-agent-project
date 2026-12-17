//! Per-desktop mutex-serialized HTTP client communicating with `apps/browser-worker`.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex as SyncMutex;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use reqwest::Client;
use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

use ma_core::{AppError, AppResult};
use ma_db::Repos;

use crate::ssrf::assert_browser_worker_origin;

/// Thread-safe client enforcing exclusive per-desktop access to Playwright worker instances.
#[derive(Clone)]
pub struct BrowserWorkerClient {
    client: Client,
    allowed_origins: Vec<String>,
    locks: Arc<SyncMutex<HashMap<String, Arc<AsyncMutex<()>>>>>,
}

impl BrowserWorkerClient {
    /// Creates a new `BrowserWorkerClient` enforcing `allowed_origins`.
    pub fn new(client: Client, allowed_origins: Vec<String>) -> Self {
        Self {
            client,
            allowed_origins,
            locks: Arc::new(SyncMutex::new(HashMap::new())),
        }
    }

    fn desktop_lock(&self, desktop_id: &str) -> Arc<AsyncMutex<()>> {
        let mut map = self.locks.lock();
        map.entry(desktop_id.to_string())
            .or_insert_with(|| Arc::new(AsyncMutex::new(())))
            .clone()
    }

    /// Probes `GET /health` on a configured remote desktop.
    pub async fn health(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
    ) -> AppResult<Value> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/health", base.as_str().trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker health failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(AppError::tool_error(format!(
                "Browser worker health returned HTTP {status}: {text}"
            )));
        }
        serde_json::from_str(&text).map_err(|_| AppError::tool_error("Invalid worker health JSON"))
    }

    /// Switches remote desktop mode (`human|agent|paused`) via `POST /mode`.
    pub async fn set_mode(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
        mode: &str,
    ) -> AppResult<Value> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/mode", base.as_str().trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(20))
            .json(&serde_json::json!({ "mode": mode }))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker /mode failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(AppError::tool_error(format!(
                "Browser worker /mode returned HTTP {status}: {text}"
            )));
        }
        Ok(serde_json::from_str(&text).unwrap_or_else(|_| serde_json::json!({ "ok": true })))
    }

    /// Fetches a raw PNG screenshot (`GET /screen`) when desktop is in `human` mode.
    pub async fn screen(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
    ) -> AppResult<Vec<u8>> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        if desktop.mode != "human" {
            return Err(AppError::conflict(
                "Desktop must be in 'human' mode to view screen.",
            ));
        }
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/screen", base.as_str().trim_end_matches('/'));
        let resp = self
            .client
            .get(&url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(20))
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker /screen failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::tool_error(format!(
                "Browser worker /screen returned HTTP {}",
                resp.status()
            )));
        }
        resp.bytes()
            .await
            .map(|b| b.to_vec())
            .map_err(|e| AppError::tool_error(format!("Reading screenshot bytes failed: {e}")))
    }

    /// Forwards human pointer/keyboard input (`POST /human`) when desktop is in `human` mode.
    pub async fn send_human_input(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
        input: &Value,
    ) -> AppResult<()> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        if desktop.mode != "human" {
            return Err(AppError::conflict(
                "Desktop must be in 'human' mode for human input.",
            ));
        }
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/human", base.as_str().trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(20))
            .json(input)
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker /human failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::tool_error(format!(
                "Browser worker /human returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    /// Streams a media asset to `PUT /uploads/:assetId` on the browser worker.
    #[allow(clippy::too_many_arguments)]
    pub async fn upload_asset(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
        asset_id: &str,
        filename: &str,
        mime_type: &str,
        bytes: Vec<u8>,
    ) -> AppResult<()> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/uploads/{asset_id}", base.as_str().trim_end_matches('/'));
        let encoded_name = utf8_percent_encode(filename, NON_ALPHANUMERIC).to_string();
        let resp = self
            .client
            .put(&url)
            .bearer_auth(&token)
            .header("content-type", mime_type)
            .header("x-asset-name", encoded_name)
            .timeout(Duration::from_secs(300))
            .body(bytes)
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker upload failed: {e}")))?;
        if !resp.status().is_success() {
            return Err(AppError::tool_error(format!(
                "Browser worker upload returned HTTP {}",
                resp.status()
            )));
        }
        Ok(())
    }

    /// Dispatches a single structured agent action (`POST /agent`) on the worker.
    pub async fn agent_step(
        &self,
        repos: &Repos,
        company_id: &str,
        desktop_id: &str,
        payload: &Value,
    ) -> AppResult<Value> {
        let desktop = repos
            .social_browser
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        let token = repos.social_browser.desktop_token(company_id, desktop_id)?;
        let base = assert_browser_worker_origin(&desktop.endpoint, &self.allowed_origins)?;
        let lock = self.desktop_lock(desktop_id);
        let _guard = lock.lock().await;

        let url = format!("{}/agent", base.as_str().trim_end_matches('/'));
        let resp = self
            .client
            .post(&url)
            .bearer_auth(&token)
            .timeout(Duration::from_secs(20))
            .json(payload)
            .send()
            .await
            .map_err(|e| AppError::tool_error(format!("Browser worker /agent failed: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.text().await.unwrap_or_default();
        if !(200..300).contains(&status) {
            return Err(AppError::tool_error(format!(
                "Browser worker /agent returned HTTP {status}: {text}"
            )));
        }
        serde_json::from_str(&text)
            .map_err(|_| AppError::tool_error("Invalid JSON from browser worker /agent"))
    }
}
