//! Social browser remote desktops, channels, content drafts, media assets, and job queue repository.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::crypto::SecretBox;
use crate::database::{map_sqlite_err, Database};

/// Configured remote Playwright desktop container.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserDesktopRecord {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub endpoint: String,
    pub region: String,
    pub mode: String,
    pub active_job_id: Option<String>,
    pub created_at: String,
}

/// Configured social platform channel attached to a remote desktop.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserChannelRecord {
    pub id: String,
    pub company_id: String,
    pub desktop_id: String,
    pub name: String,
    pub platform: String,
    pub entry_url: String,
    pub allowed_hosts: Vec<String>,
    pub instructions: String,
    pub can_post: bool,
    pub created_at: String,
}

/// Media asset attached to a social browser content draft.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserAssetRecord {
    pub id: String,
    pub company_id: String,
    pub content_id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub created_at: String,
}

/// Social content draft with attached media assets.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserContentRecord {
    pub id: String,
    pub company_id: String,
    pub title: String,
    pub body: String,
    pub assets: Vec<BrowserAssetRecord>,
    pub created_at: String,
    pub updated_at: String,
}

/// Browser automation publish/read job.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserJobRecord {
    pub id: String,
    pub company_id: String,
    pub channel_id: String,
    pub content_id: Option<String>,
    pub kind: String,
    pub status: String,
    pub instructions: String,
    pub result_url: Option<String>,
    pub result: Option<String>,
    pub idempotency_key: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Browser job event log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserJobEventRecord {
    pub id: String,
    pub job_id: String,
    pub operation: String,
    pub outcome: String,
    pub created_at: String,
}

/// Repository managing `browser_*` tables.
#[derive(Clone)]
pub struct SocialBrowserRepo {
    db: Database,
    secrets: SecretBox,
}

impl SocialBrowserRepo {
    /// Creates a new `SocialBrowserRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /// Lists all desktops for a company.
    pub fn list_desktops(&self, company_id: &str) -> AppResult<Vec<BrowserDesktopRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, name, endpoint, region, mode, active_job_id, created_at
                       FROM browser_desktops WHERE company_id = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_desktop)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Finds a desktop by `(company_id, id)`.
    pub fn find_desktop(
        &self,
        company_id: &str,
        desktop_id: &str,
    ) -> AppResult<Option<BrowserDesktopRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, name, endpoint, region, mode, active_job_id, created_at
                   FROM browser_desktops WHERE company_id = ?1 AND id = ?2",
                params![company_id, desktop_id],
                row_to_desktop,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Decrypts the bearer token for a desktop.
    pub fn desktop_token(&self, company_id: &str, desktop_id: &str) -> AppResult<String> {
        let (enc, iv): (String, String) = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT token_enc, token_iv FROM browser_desktops WHERE company_id = ?1 AND id = ?2",
                params![company_id, desktop_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))
        })?;
        self.secrets.decrypt(&enc, &iv)
    }

    /// Registers a new remote browser desktop with an encrypted bearer token.
    pub fn create_desktop(
        &self,
        company_id: &str,
        name: &str,
        endpoint: &str,
        token: &str,
        region: &str,
    ) -> AppResult<BrowserDesktopRecord> {
        let id = new_id();
        let now = now_iso();
        let encrypted = self.secrets.encrypt(token)?;
        let clean_endpoint = endpoint.trim_end_matches('/').to_string();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO browser_desktops
                   (id, company_id, name, endpoint, token_enc, token_iv, region, mode, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'human', ?8)",
                params![
                    id,
                    company_id,
                    name,
                    clean_endpoint,
                    encrypted.enc,
                    encrypted.iv,
                    region,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_desktop(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created desktop not found."))
    }

    /// Updates a desktop's metadata or token.
    pub fn update_desktop(
        &self,
        company_id: &str,
        desktop_id: &str,
        name: Option<&str>,
        endpoint: Option<&str>,
        token: Option<&str>,
        region: Option<&str>,
    ) -> AppResult<BrowserDesktopRecord> {
        let cur = self
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        let next_name = name.unwrap_or(&cur.name);
        let next_ep = endpoint
            .map(|e| e.trim_end_matches('/'))
            .unwrap_or(&cur.endpoint);
        let next_region = region.unwrap_or(&cur.region);
        self.db.with_conn(|conn| {
            if let Some(raw) = token {
                let enc = self.secrets.encrypt(raw)?;
                conn.execute(
                    "UPDATE browser_desktops
                        SET name = ?1, endpoint = ?2, token_enc = ?3, token_iv = ?4, region = ?5
                      WHERE company_id = ?6 AND id = ?7",
                    params![
                        next_name,
                        next_ep,
                        enc.enc,
                        enc.iv,
                        next_region,
                        company_id,
                        desktop_id
                    ],
                )
                .map_err(map_sqlite_err)?;
            } else {
                conn.execute(
                    "UPDATE browser_desktops SET name = ?1, endpoint = ?2, region = ?3
                      WHERE company_id = ?4 AND id = ?5",
                    params![next_name, next_ep, next_region, company_id, desktop_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))
    }

    /// Updates a desktop's mode (`human|agent|paused`) and optional `active_job_id`.
    pub fn set_desktop_mode(
        &self,
        company_id: &str,
        desktop_id: &str,
        mode: &str,
        active_job_id: Option<&str>,
    ) -> AppResult<BrowserDesktopRecord> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE browser_desktops SET mode = ?1, active_job_id = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![mode, active_job_id, company_id, desktop_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Browser desktop not found."));
            }
            Ok(())
        })?;
        self.find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))
    }

    /// Lists all configured channels for a company.
    pub fn list_channels(&self, company_id: &str) -> AppResult<Vec<BrowserChannelRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, desktop_id, name, platform, entry_url,
                            allowed_hosts_json, instructions, can_post, created_at
                       FROM browser_channels WHERE company_id = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_channel)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Finds a channel by `(company_id, id)`.
    pub fn find_channel(
        &self,
        company_id: &str,
        channel_id: &str,
    ) -> AppResult<Option<BrowserChannelRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, desktop_id, name, platform, entry_url,
                        allowed_hosts_json, instructions, can_post, created_at
                   FROM browser_channels WHERE company_id = ?1 AND id = ?2",
                params![company_id, channel_id],
                row_to_channel,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Creates a new social browser channel.
    #[allow(clippy::too_many_arguments)]
    pub fn create_channel(
        &self,
        company_id: &str,
        desktop_id: &str,
        name: &str,
        platform: &str,
        entry_url: &str,
        allowed_hosts: &[String],
        instructions: &str,
        can_post: bool,
    ) -> AppResult<BrowserChannelRecord> {
        let id = new_id();
        let now = now_iso();
        let hosts_json = serde_json::to_string(allowed_hosts).unwrap_or_else(|_| "[]".to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO browser_channels
                   (id, company_id, desktop_id, name, platform, entry_url, allowed_hosts_json,
                    instructions, can_post, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    company_id,
                    desktop_id,
                    name,
                    platform,
                    entry_url,
                    hosts_json,
                    instructions,
                    if can_post { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_channel(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created channel not found."))
    }

    /// Updates a social browser channel.
    #[allow(clippy::too_many_arguments)]
    pub fn update_channel(
        &self,
        company_id: &str,
        channel_id: &str,
        desktop_id: Option<&str>,
        name: Option<&str>,
        platform: Option<&str>,
        entry_url: Option<&str>,
        allowed_hosts: Option<&[String]>,
        instructions: Option<&str>,
        can_post: Option<bool>,
    ) -> AppResult<BrowserChannelRecord> {
        let cur = self
            .find_channel(company_id, channel_id)?
            .ok_or_else(|| AppError::not_found("Browser channel not found."))?;
        let next_hosts = allowed_hosts
            .map(|h| serde_json::to_string(h).unwrap_or_else(|_| "[]".to_string()))
            .unwrap_or_else(|| {
                serde_json::to_string(&cur.allowed_hosts).unwrap_or_else(|_| "[]".to_string())
            });
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE browser_channels
                    SET desktop_id = ?1, name = ?2, platform = ?3, entry_url = ?4,
                        allowed_hosts_json = ?5, instructions = ?6, can_post = ?7
                  WHERE company_id = ?8 AND id = ?9",
                params![
                    desktop_id.unwrap_or(&cur.desktop_id),
                    name.unwrap_or(&cur.name),
                    platform.unwrap_or(&cur.platform),
                    entry_url.unwrap_or(&cur.entry_url),
                    next_hosts,
                    instructions.unwrap_or(&cur.instructions),
                    if can_post.unwrap_or(cur.can_post) {
                        1
                    } else {
                        0
                    },
                    company_id,
                    channel_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_channel(company_id, channel_id)?
            .ok_or_else(|| AppError::not_found("Browser channel not found."))
    }

    /// Lists all social content drafts with their attached media assets.
    pub fn list_contents(&self, company_id: &str) -> AppResult<Vec<BrowserContentRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, title, body, created_at, updated_at
                       FROM browser_contents WHERE company_id = ?1 ORDER BY updated_at DESC",
                )
                .map_err(map_sqlite_err)?;
            let mut contents: Vec<BrowserContentRecord> = stmt
                .query_map([company_id], |r| {
                    Ok(BrowserContentRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        title: r.get(2)?,
                        body: r.get(3)?,
                        assets: Vec::new(),
                        created_at: r.get(4)?,
                        updated_at: r.get(5)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;

            for item in &mut contents {
                let mut astmt = conn
                    .prepare(
                        "SELECT id, company_id, content_id, filename, mime_type, size_bytes, created_at
                           FROM browser_assets WHERE company_id = ?1 AND content_id = ?2 ORDER BY created_at ASC",
                    )
                    .map_err(map_sqlite_err)?;
                item.assets = astmt
                    .query_map(params![company_id, item.id.as_str()], row_to_asset)
                    .map_err(map_sqlite_err)?
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(map_sqlite_err)?;
            }
            Ok(contents)
        })
    }

    /// Creates a new social content draft.
    pub fn create_content(
        &self,
        company_id: &str,
        title: &str,
        body: &str,
    ) -> AppResult<BrowserContentRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO browser_contents (id, company_id, title, body, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, company_id, title, body, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(BrowserContentRecord {
                id,
                company_id: company_id.to_string(),
                title: title.to_string(),
                body: body.to_string(),
                assets: Vec::new(),
                created_at: now.clone(),
                updated_at: now,
            })
        })
    }

    /// Updates a social content draft.
    pub fn update_content(
        &self,
        company_id: &str,
        content_id: &str,
        title: Option<&str>,
        body: Option<&str>,
    ) -> AppResult<BrowserContentRecord> {
        let list = self.list_contents(company_id)?;
        let cur = list
            .into_iter()
            .find(|c| c.id == content_id)
            .ok_or_else(|| AppError::not_found("Browser content not found."))?;
        let next_title = title.unwrap_or(&cur.title).to_string();
        let next_body = body.unwrap_or(&cur.body).to_string();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE browser_contents SET title = ?1, body = ?2, updated_at = ?3
                  WHERE company_id = ?4 AND id = ?5",
                params![next_title, next_body, now, company_id, content_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        Ok(BrowserContentRecord {
            title: next_title,
            body: next_body,
            updated_at: now,
            ..cur
        })
    }

    /// Records an uploaded media asset belonging to a content draft.
    pub fn add_asset(
        &self,
        company_id: &str,
        content_id: &str,
        asset_id: &str,
        filename: &str,
        mime_type: &str,
        size_bytes: i64,
    ) -> AppResult<BrowserAssetRecord> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM browser_assets WHERE company_id = ?1 AND content_id = ?2",
                    params![company_id, content_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if count >= 20 {
                return Err(AppError::validation("Maximum 20 media assets per content item."));
            }
            conn.execute(
                "INSERT INTO browser_assets (id, company_id, content_id, filename, mime_type, size_bytes, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![asset_id, company_id, content_id, filename, mime_type, size_bytes, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(BrowserAssetRecord {
                id: asset_id.to_string(),
                company_id: company_id.to_string(),
                content_id: content_id.to_string(),
                filename: filename.to_string(),
                mime_type: mime_type.to_string(),
                size_bytes,
                created_at: now,
            })
        })
    }

    /// Finds a media asset by `(company_id, asset_id)`.
    pub fn find_asset(
        &self,
        company_id: &str,
        asset_id: &str,
    ) -> AppResult<Option<BrowserAssetRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, content_id, filename, mime_type, size_bytes, created_at
                   FROM browser_assets WHERE company_id = ?1 AND id = ?2",
                params![company_id, asset_id],
                row_to_asset,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Deletes a media asset record.
    pub fn delete_asset(&self, company_id: &str, asset_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "DELETE FROM browser_assets WHERE company_id = ?1 AND id = ?2",
                    params![company_id, asset_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Browser asset not found."));
            }
            Ok(())
        })
    }

    /// Creates or retrieves an idempotent browser job.
    #[allow(clippy::too_many_arguments)]
    pub fn create_job(
        &self,
        company_id: &str,
        channel_id: &str,
        content_id: Option<&str>,
        kind: &str,
        instructions: &str,
        idempotency_key: &str,
        created_by: &str,
    ) -> AppResult<BrowserJobRecord> {
        if let Some(existing) = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, channel_id, content_id, kind, status, instructions,
                        result_url, result, idempotency_key, created_by, created_at, updated_at
                   FROM browser_jobs WHERE company_id = ?1 AND idempotency_key = ?2",
                params![company_id, idempotency_key],
                row_to_job,
            )
            .optional()
            .map_err(map_sqlite_err)
        })? {
            return Ok(existing);
        }
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO browser_jobs
                   (id, company_id, channel_id, content_id, kind, status, instructions,
                    idempotency_key, created_by, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'queued', ?6, ?7, ?8, ?9, ?9)",
                params![
                    id,
                    company_id,
                    channel_id,
                    content_id,
                    kind,
                    instructions,
                    idempotency_key,
                    created_by,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_job(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created browser job not found."))
    }

    /// Finds a browser job by `(company_id, job_id)`.
    pub fn find_job(&self, company_id: &str, job_id: &str) -> AppResult<Option<BrowserJobRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, channel_id, content_id, kind, status, instructions,
                        result_url, result, idempotency_key, created_by, created_at, updated_at
                   FROM browser_jobs WHERE company_id = ?1 AND id = ?2",
                params![company_id, job_id],
                row_to_job,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists browser jobs for a company ordered by most recent.
    pub fn list_jobs(&self, company_id: &str, limit: usize) -> AppResult<Vec<BrowserJobRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, channel_id, content_id, kind, status, instructions,
                            result_url, result, idempotency_key, created_by, created_at, updated_at
                       FROM browser_jobs WHERE company_id = ?1
                      ORDER BY created_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], row_to_job)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Updates a browser job's status and result payload.
    pub fn update_job_status(
        &self,
        company_id: &str,
        job_id: &str,
        status: &str,
        result_url: Option<&str>,
        result: Option<&str>,
    ) -> AppResult<BrowserJobRecord> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE browser_jobs
                    SET status = ?1, result_url = COALESCE(?2, result_url),
                        result = COALESCE(?3, result), updated_at = ?4
                  WHERE company_id = ?5 AND id = ?6",
                params![status, result_url, result, now, company_id, job_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        if status == "waiting_human" {
            let _ = crate::repos::notifications::NotificationsRepo::new(self.db.clone())
                .observe_browser_waiting_human(company_id, job_id);
        }
        self.find_job(company_id, job_id)?
            .ok_or_else(|| AppError::not_found("Browser job not found."))
    }

    /// Appends an event row to `browser_job_events`.
    pub fn add_job_event(&self, job_id: &str, operation: &str, outcome: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO browser_job_events (id, job_id, operation, outcome, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new_id(), job_id, operation, outcome, now_iso()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists events recorded for a browser job.
    pub fn list_job_events(&self, job_id: &str) -> AppResult<Vec<BrowserJobEventRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, job_id, operation, outcome, created_at
                       FROM browser_job_events WHERE job_id = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([job_id], |r| {
                    Ok(BrowserJobEventRecord {
                        id: r.get(0)?,
                        job_id: r.get(1)?,
                        operation: r.get(2)?,
                        outcome: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Deletes a browser desktop if it has no attached channels or active job.
    pub fn delete_desktop(&self, company_id: &str, desktop_id: &str) -> AppResult<()> {
        let desktop = self
            .find_desktop(company_id, desktop_id)?
            .ok_or_else(|| AppError::not_found("Browser desktop not found."))?;
        if desktop.active_job_id.is_some() {
            return Err(AppError::conflict(
                "Cannot delete an environment while a job is active.",
            ));
        }
        self.db.transaction(|conn| {
            let channel_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM browser_channels WHERE company_id = ?1 AND desktop_id = ?2",
                    params![company_id, desktop_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if channel_count > 0 {
                return Err(AppError::conflict(
                    "Remove channels linked to this environment before deleting it.",
                ));
            }
            let changed = conn
                .execute(
                    "DELETE FROM browser_desktops WHERE company_id = ?1 AND id = ?2",
                    params![company_id, desktop_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Browser desktop not found."));
            }
            Ok(())
        })
    }

    /// Deletes a browser channel when no active jobs reference it, clearing terminal job history
    /// and detaching any WordPress site link.
    pub fn delete_channel(&self, company_id: &str, channel_id: &str) -> AppResult<()> {
        self.db.transaction(|conn| {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM browser_channels WHERE company_id = ?1 AND id = ?2",
                    params![company_id, channel_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            if exists.is_none() {
                return Err(AppError::not_found("Browser channel not found."));
            }
            let active_jobs: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM browser_jobs
                      WHERE company_id = ?1 AND channel_id = ?2
                        AND status IN ('queued','running','waiting_human')",
                    params![company_id, channel_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if active_jobs > 0 {
                return Err(AppError::conflict(
                    "Cannot delete a channel with active or waiting jobs.",
                ));
            }
            conn.execute(
                "UPDATE wordpress_sites SET browser_channel_id = NULL
                  WHERE company_id = ?1 AND browser_channel_id = ?2",
                params![company_id, channel_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM browser_jobs WHERE company_id = ?1 AND channel_id = ?2",
                params![company_id, channel_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM browser_channels WHERE company_id = ?1 AND id = ?2",
                params![company_id, channel_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Deletes a browser content draft when no active jobs reference it, returning removed
    /// asset IDs so the caller can remove files from disk.
    pub fn delete_content(&self, company_id: &str, content_id: &str) -> AppResult<Vec<String>> {
        self.db.transaction(|conn| {
            let exists: Option<String> = conn
                .query_row(
                    "SELECT id FROM browser_contents WHERE company_id = ?1 AND id = ?2",
                    params![company_id, content_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            if exists.is_none() {
                return Err(AppError::not_found("Browser content not found."));
            }
            let active_jobs: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM browser_jobs
                      WHERE company_id = ?1 AND content_id = ?2
                        AND status IN ('queued','running','waiting_human')",
                    params![company_id, content_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if active_jobs > 0 {
                return Err(AppError::conflict(
                    "Cannot delete content while an active or waiting job uses it.",
                ));
            }
            let mut stmt = conn
                .prepare("SELECT id FROM browser_assets WHERE company_id = ?1 AND content_id = ?2")
                .map_err(map_sqlite_err)?;
            let asset_ids = stmt
                .query_map(params![company_id, content_id], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            drop(stmt);
            conn.execute(
                "UPDATE browser_jobs SET content_id = NULL
                  WHERE company_id = ?1 AND content_id = ?2",
                params![company_id, content_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM browser_contents WHERE company_id = ?1 AND id = ?2",
                params![company_id, content_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(asset_ids)
        })
    }

    /// Recovers interrupted `'running'` browser jobs and `'agent'` desktops on startup.
    pub fn recover_on_boot(&self) -> AppResult<()> {
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE browser_jobs SET status = 'waiting_human', updated_at = ?1 WHERE status = 'running'",
                [now],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "UPDATE browser_desktops SET mode = 'paused', active_job_id = NULL WHERE mode = 'agent'",
                [],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }
}

fn row_to_desktop(r: &rusqlite::Row<'_>) -> rusqlite::Result<BrowserDesktopRecord> {
    Ok(BrowserDesktopRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        name: r.get(2)?,
        endpoint: r.get(3)?,
        region: r.get(4)?,
        mode: r.get(5)?,
        active_job_id: r.get(6)?,
        created_at: r.get(7)?,
    })
}

fn row_to_channel(r: &rusqlite::Row<'_>) -> rusqlite::Result<BrowserChannelRecord> {
    let hosts_json: String = r.get(6)?;
    let allowed_hosts: Vec<String> = serde_json::from_str(&hosts_json).unwrap_or_default();
    Ok(BrowserChannelRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        desktop_id: r.get(2)?,
        name: r.get(3)?,
        platform: r.get(4)?,
        entry_url: r.get(5)?,
        allowed_hosts,
        instructions: r.get(7)?,
        can_post: r.get::<_, i64>(8)? == 1,
        created_at: r.get(9)?,
    })
}

fn row_to_asset(r: &rusqlite::Row<'_>) -> rusqlite::Result<BrowserAssetRecord> {
    Ok(BrowserAssetRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        content_id: r.get(2)?,
        filename: r.get(3)?,
        mime_type: r.get(4)?,
        size_bytes: r.get(5)?,
        created_at: r.get(6)?,
    })
}

fn row_to_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<BrowserJobRecord> {
    Ok(BrowserJobRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        channel_id: r.get(2)?,
        content_id: r.get(3)?,
        kind: r.get(4)?,
        status: r.get(5)?,
        instructions: r.get(6)?,
        result_url: r.get(7)?,
        result: r.get(8)?,
        idempotency_key: r.get(9)?,
        created_by: r.get(10)?,
        created_at: r.get(11)?,
        updated_at: r.get(12)?,
    })
}
