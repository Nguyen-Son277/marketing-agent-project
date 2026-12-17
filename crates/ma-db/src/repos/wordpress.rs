//! WordPress sites, single-writer per-site job queue, approval hashes, backups, and events repository.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::crypto::SecretBox;
use crate::database::{map_sqlite_err, Database};

/// Configured WordPress site view returned to API clients.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordpressSiteView {
    pub id: String,
    pub company_id: String,
    pub name: String,
    pub url: String,
    pub environment: String,
    pub username: String,
    pub browser_channel_id: Option<String>,
    pub seo_plugin: Option<String>,
    pub enabled: bool,
    pub capabilities: Value,
    pub checked_at: Option<String>,
    pub created_at: String,
}

/// WordPress mutation/audit job row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordpressJobView {
    pub id: String,
    pub company_id: String,
    pub site_id: String,
    pub actor_id: String,
    pub action: String,
    pub input: Value,
    pub status: String,
    pub idempotency_key: String,
    pub snapshot: Option<Value>,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub approval_hash: Option<String>,
    pub approved_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// WordPress audit event entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WordpressEventView {
    pub id: String,
    pub site_id: String,
    pub job_id: Option<String>,
    pub action: String,
    pub details: Value,
    pub created_at: String,
}

/// Repository managing `wordpress_sites`, `wordpress_jobs`, `wordpress_backups`, and `wordpress_events`.
#[derive(Clone)]
pub struct WordpressRepo {
    db: Database,
    secrets: SecretBox,
}

impl WordpressRepo {
    /// Creates a new `WordpressRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /// Lists WordPress sites configured for `company_id`.
    pub fn list_sites(&self, company_id: &str) -> AppResult<Vec<WordpressSiteView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, name, url, environment, username, browser_channel_id,
                            seo_plugin, enabled, capabilities_json, checked_at, created_at
                       FROM wordpress_sites WHERE company_id = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_site)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Finds a WordPress site by `(company_id, site_id)`.
    pub fn find_site(
        &self,
        company_id: &str,
        site_id: &str,
    ) -> AppResult<Option<WordpressSiteView>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, name, url, environment, username, browser_channel_id,
                        seo_plugin, enabled, capabilities_json, checked_at, created_at
                   FROM wordpress_sites WHERE company_id = ?1 AND id = ?2",
                params![company_id, site_id],
                row_to_site,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Decrypts the WordPress Application Password for a site.
    pub fn decrypt_password(&self, company_id: &str, site_id: &str) -> AppResult<String> {
        let (enc, iv): (String, String) = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT password_enc, password_iv FROM wordpress_sites WHERE company_id = ?1 AND id = ?2",
                params![company_id, site_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(|| AppError::not_found("WordPress site not found."))
        })?;
        self.secrets.decrypt(&enc, &iv)
    }

    /// Creates a new WordPress site with encrypted Application Password.
    #[allow(clippy::too_many_arguments)]
    pub fn create_site(
        &self,
        company_id: &str,
        name: &str,
        url: &str,
        environment: &str,
        username: &str,
        password: &str,
        browser_channel_id: Option<&str>,
        seo_plugin: Option<&str>,
    ) -> AppResult<WordpressSiteView> {
        let id = new_id();
        let now = now_iso();
        let enc = self.secrets.encrypt(password)?;
        let clean_url = url.trim_end_matches('/').to_string();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO wordpress_sites
                   (id, company_id, name, url, environment, username, password_enc, password_iv,
                    browser_channel_id, seo_plugin, enabled, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 1, ?11)",
                params![
                    id,
                    company_id,
                    name,
                    clean_url,
                    environment,
                    username,
                    enc.enc,
                    enc.iv,
                    browser_channel_id,
                    seo_plugin,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_site(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created WordPress site not found."))
    }

    /// Updates mutable fields on a WordPress site.
    #[allow(clippy::too_many_arguments)]
    pub fn update_site(
        &self,
        company_id: &str,
        site_id: &str,
        name: Option<&str>,
        url: Option<&str>,
        environment: Option<&str>,
        username: Option<&str>,
        password: Option<&str>,
        browser_channel_id: Option<Option<&str>>,
        seo_plugin: Option<Option<&str>>,
        enabled: Option<bool>,
    ) -> AppResult<WordpressSiteView> {
        let cur = self
            .find_site(company_id, site_id)?
            .ok_or_else(|| AppError::not_found("WordPress site not found."))?;
        let next_browser = match browser_channel_id {
            Some(opt) => opt.map(str::to_string),
            None => cur.browser_channel_id,
        };
        let next_seo = match seo_plugin {
            Some(opt) => opt.map(str::to_string),
            None => cur.seo_plugin,
        };
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_sites
                    SET name = ?1, url = ?2, environment = ?3, username = ?4,
                        browser_channel_id = ?5, seo_plugin = ?6, enabled = ?7
                  WHERE company_id = ?8 AND id = ?9",
                params![
                    name.unwrap_or(&cur.name),
                    url.map(|u| u.trim_end_matches('/')).unwrap_or(&cur.url),
                    environment.unwrap_or(&cur.environment),
                    username.unwrap_or(&cur.username),
                    next_browser,
                    next_seo,
                    if enabled.unwrap_or(cur.enabled) { 1 } else { 0 },
                    company_id,
                    site_id
                ],
            )
            .map_err(map_sqlite_err)?;
            if let Some(pw) = password {
                let enc = self.secrets.encrypt(pw)?;
                conn.execute(
                    "UPDATE wordpress_sites SET password_enc = ?1, password_iv = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![enc.enc, enc.iv, company_id, site_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.find_site(company_id, site_id)?
            .ok_or_else(|| AppError::not_found("WordPress site not found."))
    }

    /// Disables (soft-revokes) a WordPress site.
    pub fn disable_site(&self, company_id: &str, site_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE wordpress_sites SET enabled = 0 WHERE company_id = ?1 AND id = ?2",
                    params![company_id, site_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("WordPress site not found."));
            }
            Ok(())
        })
    }

    /// Persists probed capabilities JSON and `checked_at` timestamp on a site.
    pub fn update_site_capabilities(
        &self,
        company_id: &str,
        site_id: &str,
        capabilities: &Value,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_sites SET capabilities_json = ?1, checked_at = ?2
                  WHERE company_id = ?3 AND id = ?4",
                params![capabilities.to_string(), now, company_id, site_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Creates or retrieves an idempotent WordPress job.
    pub fn create_job(
        &self,
        company_id: &str,
        site_id: &str,
        actor_id: &str,
        action: &str,
        input: &Value,
        idempotency_key: &str,
    ) -> AppResult<WordpressJobView> {
        if let Some(existing) = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, site_id, actor_id, action, input_json, status,
                        idempotency_key, snapshot_json, result_json, error, approval_hash,
                        approved_by, created_at, updated_at
                   FROM wordpress_jobs
                  WHERE company_id = ?1 AND site_id = ?2 AND idempotency_key = ?3",
                params![company_id, site_id, idempotency_key],
                row_to_wp_job,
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
                "INSERT INTO wordpress_jobs
                   (id, company_id, site_id, actor_id, action, input_json, status,
                    idempotency_key, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'queued', ?7, ?8, ?8)",
                params![
                    id,
                    company_id,
                    site_id,
                    actor_id,
                    action,
                    input.to_string(),
                    idempotency_key,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_job(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created WordPress job not found."))
    }

    /// Atomically creates an idempotent WordPress job in `'awaiting_approval'` status.
    ///
    /// Returns `(job, true)` when a new pending-approval job was inserted, or
    /// `(existing_job, false)` on an idempotent replay for `(company_id, site_id, idempotency_key)`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_pending_approval_job(
        &self,
        company_id: &str,
        site_id: &str,
        actor_id: &str,
        action: &str,
        input: &Value,
        idempotency_key: &str,
        approval_hash: &str,
    ) -> AppResult<(WordpressJobView, bool)> {
        if approval_hash.trim().is_empty() {
            return Err(AppError::validation("Approval hash must not be empty."));
        }
        let id = new_id();
        let now = now_iso();
        self.db.transaction(|conn| {
            let inserted = conn
                .execute(
                    "INSERT INTO wordpress_jobs
                       (id, company_id, site_id, actor_id, action, input_json, status,
                        idempotency_key, approval_hash, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'awaiting_approval', ?7, ?8, ?9, ?9)
                     ON CONFLICT(company_id, site_id, idempotency_key) DO NOTHING",
                    params![
                        id,
                        company_id,
                        site_id,
                        actor_id,
                        action,
                        input.to_string(),
                        idempotency_key,
                        approval_hash,
                        now
                    ],
                )
                .map_err(map_sqlite_err)?;
            let job = conn
                .query_row(
                    "SELECT id, company_id, site_id, actor_id, action, input_json, status,
                            idempotency_key, snapshot_json, result_json, error, approval_hash,
                            approved_by, created_at, updated_at
                       FROM wordpress_jobs
                      WHERE company_id = ?1 AND site_id = ?2 AND idempotency_key = ?3",
                    params![company_id, site_id, idempotency_key],
                    row_to_wp_job,
                )
                .map_err(map_sqlite_err)?;
            Ok((job, inserted > 0))
        })
    }

    /// Finds a WordPress job by `(company_id, job_id)`.
    pub fn find_job(&self, company_id: &str, job_id: &str) -> AppResult<Option<WordpressJobView>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, site_id, actor_id, action, input_json, status,
                        idempotency_key, snapshot_json, result_json, error, approval_hash,
                        approved_by, created_at, updated_at
                   FROM wordpress_jobs WHERE company_id = ?1 AND id = ?2",
                params![company_id, job_id],
                row_to_wp_job,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists WordPress jobs for `company_id`.
    pub fn list_jobs(&self, company_id: &str, limit: usize) -> AppResult<Vec<WordpressJobView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, site_id, actor_id, action, input_json, status,
                            idempotency_key, snapshot_json, result_json, error, approval_hash,
                            approved_by, created_at, updated_at
                       FROM wordpress_jobs WHERE company_id = ?1
                      ORDER BY created_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], row_to_wp_job)
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }

    /// Approves a WordPress job awaiting approval after verifying its snapshot hash.
    pub fn approve_job(
        &self,
        company_id: &str,
        job_id: &str,
        user_id: &str,
        expected_hash: Option<&str>,
    ) -> AppResult<WordpressJobView> {
        let job = self
            .find_job(company_id, job_id)?
            .ok_or_else(|| AppError::not_found("WordPress job not found."))?;
        if job.status != "awaiting_approval" {
            return Err(AppError::conflict("Job is not awaiting approval."));
        }
        if let (Some(req_hash), Some(stored_hash)) = (expected_hash, job.approval_hash.as_deref()) {
            if req_hash != stored_hash {
                return Err(AppError::conflict("Approval snapshot hash mismatch."));
            }
        }
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_jobs SET status = 'queued', approved_by = ?1, updated_at = ?2
                  WHERE company_id = ?3 AND id = ?4",
                params![user_id, now, company_id, job_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_job(company_id, job_id)?
            .ok_or_else(|| AppError::not_found("WordPress job not found."))
    }

    /// Cancels a queued/awaiting job immediately or marks a running job `'cancelling'`.
    pub fn cancel_job(
        &self,
        company_id: &str,
        job_id: &str,
    ) -> AppResult<(&'static str, WordpressJobView)> {
        let job = self
            .find_job(company_id, job_id)?
            .ok_or_else(|| AppError::not_found("WordPress job not found."))?;
        let next = if job.status == "running" {
            "cancelling"
        } else {
            "cancelled"
        };
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_jobs SET status = ?1, updated_at = ?2
                  WHERE company_id = ?3 AND id = ?4",
                params![next, now, company_id, job_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        let updated = self
            .find_job(company_id, job_id)?
            .ok_or_else(|| AppError::not_found("WordPress job not found."))?;
        Ok((next, updated))
    }

    /// Claims the next queued job whose site has no currently running writer job.
    pub fn claim_next_job(&self) -> AppResult<Option<WordpressJobView>> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let candidate = conn
                .query_row(
                    "SELECT id, company_id, site_id, actor_id, action, input_json, status,
                            idempotency_key, snapshot_json, result_json, error, approval_hash,
                            approved_by, created_at, updated_at
                       FROM wordpress_jobs j
                      WHERE j.status = 'queued'
                        AND NOT EXISTS (
                          SELECT 1 FROM wordpress_jobs r
                           WHERE r.site_id = j.site_id AND r.status = 'running'
                        )
                      ORDER BY j.created_at ASC LIMIT 1",
                    [],
                    row_to_wp_job,
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(mut job) = candidate else {
                return Ok(None);
            };
            conn.execute(
                "UPDATE wordpress_jobs SET status = 'running', updated_at = ?1 WHERE id = ?2",
                params![now, job.id],
            )
            .map_err(map_sqlite_err)?;
            job.status = "running".to_string();
            Ok(Some(job))
        })
    }

    /// Updates a WordPress job's terminal or intermediate state.
    pub fn finish_job(
        &self,
        job_id: &str,
        status: &str,
        snapshot: Option<&Value>,
        result: Option<&Value>,
        error: Option<&str>,
        approval_hash: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_jobs
                    SET status = ?1,
                        snapshot_json = COALESCE(?2, snapshot_json),
                        result_json = COALESCE(?3, result_json),
                        error = ?4,
                        approval_hash = COALESCE(?5, approval_hash),
                        updated_at = ?6
                  WHERE id = ?7",
                params![
                    status,
                    snapshot.map(|v| v.to_string()),
                    result.map(|v| v.to_string()),
                    error,
                    approval_hash,
                    now,
                    job_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Marks interrupted `'running'` WordPress jobs as `'failed'` on server startup.
    pub fn recover_on_boot(&self) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE wordpress_jobs SET status = 'failed', error = 'Interrupted by server restart', updated_at = ?1
                  WHERE status IN ('running','cancelling')",
                [now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Appends an audit event to `wordpress_events`.
    pub fn add_event(
        &self,
        company_id: &str,
        site_id: &str,
        job_id: Option<&str>,
        action: &str,
        details: &Value,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO wordpress_events (id, company_id, site_id, job_id, action, details_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![new_id(), company_id, site_id, job_id, action, details.to_string(), now_iso()],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists events for a WordPress site.
    pub fn list_events(
        &self,
        company_id: &str,
        site_id: &str,
        limit: usize,
    ) -> AppResult<Vec<WordpressEventView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, site_id, job_id, action, details_json, created_at
                       FROM wordpress_events WHERE company_id = ?1 AND site_id = ?2
                      ORDER BY created_at DESC LIMIT ?3",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, site_id, limit as i64], |r| {
                    let raw: String = r.get(4)?;
                    let details =
                        serde_json::from_str(&raw).unwrap_or(Value::Object(Default::default()));
                    Ok(WordpressEventView {
                        id: r.get(0)?,
                        site_id: r.get(1)?,
                        job_id: r.get(2)?,
                        action: r.get(3)?,
                        details,
                        created_at: r.get(5)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })
    }
}

fn row_to_site(r: &rusqlite::Row<'_>) -> rusqlite::Result<WordpressSiteView> {
    let cap_raw: String = r.get(9)?;
    let capabilities = serde_json::from_str(&cap_raw).unwrap_or(Value::Object(Default::default()));
    Ok(WordpressSiteView {
        id: r.get(0)?,
        company_id: r.get(1)?,
        name: r.get(2)?,
        url: r.get(3)?,
        environment: r.get(4)?,
        username: r.get(5)?,
        browser_channel_id: r.get(6)?,
        seo_plugin: r.get(7)?,
        enabled: r.get::<_, i64>(8)? == 1,
        capabilities,
        checked_at: r.get(10)?,
        created_at: r.get(11)?,
    })
}

fn row_to_wp_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<WordpressJobView> {
    let input_raw: String = r.get(5)?;
    let snap_raw: Option<String> = r.get(8)?;
    let res_raw: Option<String> = r.get(9)?;
    Ok(WordpressJobView {
        id: r.get(0)?,
        company_id: r.get(1)?,
        site_id: r.get(2)?,
        actor_id: r.get(3)?,
        action: r.get(4)?,
        input: serde_json::from_str(&input_raw).unwrap_or(Value::Object(Default::default())),
        status: r.get(6)?,
        idempotency_key: r.get(7)?,
        snapshot: snap_raw.and_then(|s| serde_json::from_str(&s).ok()),
        result: res_raw.and_then(|s| serde_json::from_str(&s).ok()),
        error: r.get(10)?,
        approval_hash: r.get(11)?,
        approved_by: r.get(12)?,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;

    use ma_core::AppErrorCode;
    use serde_json::json;

    use crate::repos::auth::CreateUserInput;
    use crate::Repos;

    fn setup_fixture(db_path: &str) -> (Repos, String, String, String) {
        let repos = Repos::open(db_path, "test-secret-key-at-least-16-chars").expect("open repos");
        let user = repos
            .auth
            .create_user(CreateUserInput {
                email: "wp-owner@example.com".to_string(),
                password: "StrongPassword123!".to_string(),
                name: "WP Owner".to_string(),
                is_admin: false,
                approval_status: "approved".to_string(),
                account_type: "user".to_string(),
                must_change_password: false,
            })
            .expect("create user");
        let company = repos
            .auth
            .create_company("WP Test Co", &user.id)
            .expect("create company");
        let site = repos
            .wordpress
            .create_site(
                &company.id,
                "Production Site",
                "https://example.com",
                "production",
                "wpadmin",
                "app-pass-secret",
                None,
                Some("yoast"),
            )
            .expect("create site");
        (repos, company.id, site.id, user.id)
    }

    #[test]
    fn pending_approval_job_lifecycle_validation_and_claim_behavior() {
        let (repos, company_id, site_id, user_id) = setup_fixture(":memory:");
        let input = json!({
            "resource": "posts",
            "data": { "title": "Draft Post", "status": "draft" }
        });

        // Empty and whitespace-only approval hashes must be rejected with Validation.
        for bad_hash in ["", "   ", "\t\n"] {
            let err = repos
                .wordpress
                .create_pending_approval_job(
                    &company_id,
                    &site_id,
                    &user_id,
                    "create",
                    &input,
                    "idem-bad-hash",
                    bad_hash,
                )
                .expect_err("empty approval hash should fail");
            assert_eq!(err.code, AppErrorCode::Validation);
        }

        // First call creates the job in awaiting_approval status.
        let (job, created) = repos
            .wordpress
            .create_pending_approval_job(
                &company_id,
                &site_id,
                &user_id,
                "create",
                &input,
                "idem-create-1",
                "hash-abc123",
            )
            .expect("create pending approval job");
        assert!(created);
        assert_eq!(job.status, "awaiting_approval");
        assert_eq!(job.approval_hash.as_deref(), Some("hash-abc123"));
        assert!(job.approved_by.is_none());

        // Worker queue must skip awaiting_approval jobs.
        assert!(
            repos
                .wordpress
                .claim_next_job()
                .expect("claim_next_job")
                .is_none(),
            "awaiting_approval job must not be claimed"
        );

        // Sequential idempotent replay returns the same row with created == false.
        let (replayed, replayed_created) = repos
            .wordpress
            .create_pending_approval_job(
                &company_id,
                &site_id,
                &user_id,
                "create",
                &input,
                "idem-create-1",
                "hash-abc123",
            )
            .expect("idempotent replay");
        assert!(!replayed_created);
        assert_eq!(replayed.id, job.id);
        assert_eq!(replayed.status, "awaiting_approval");

        // Mismatched hash cannot approve.
        let mismatch = repos
            .wordpress
            .approve_job(&company_id, &job.id, &user_id, Some("wrong-hash"))
            .expect_err("wrong approval hash must fail");
        assert_eq!(mismatch.code, AppErrorCode::Conflict);

        // Matching hash transitions awaiting_approval -> queued.
        let approved = repos
            .wordpress
            .approve_job(&company_id, &job.id, &user_id, Some("hash-abc123"))
            .expect("approve job");
        assert_eq!(approved.status, "queued");
        assert_eq!(approved.approved_by.as_deref(), Some(user_id.as_str()));

        // Worker can now claim the approved job.
        let claimed = repos
            .wordpress
            .claim_next_job()
            .expect("claim_next_job after approval")
            .expect("approved job should be claimable");
        assert_eq!(claimed.id, job.id);
        assert_eq!(claimed.status, "running");
    }

    #[test]
    fn pending_approval_job_is_idempotent_across_concurrent_connections() {
        let dir = std::env::temp_dir().join(format!("ma-db-wp-idem-{}", ma_core::new_id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let db_path = dir.join("wp.db");
        let db_str = db_path.to_str().expect("utf-8 temp path");

        let (repos_a, company_id, site_id, user_id) = setup_fixture(db_str);
        let repos_b =
            Repos::open(db_str, "test-secret-key-at-least-16-chars").expect("open second conn");

        let input = json!({
            "resource": "posts",
            "resourceId": 42,
            "data": { "title": "Updated" }
        });
        let barrier = Barrier::new(4);

        let outcomes = std::thread::scope(|s| {
            let mut handles = Vec::new();
            for idx in 0..4 {
                let wp = if idx % 2 == 0 {
                    repos_a.wordpress.clone()
                } else {
                    repos_b.wordpress.clone()
                };
                let cid = company_id.as_str();
                let sid = site_id.as_str();
                let uid = user_id.as_str();
                let payload = &input;
                let bar = &barrier;
                handles.push(s.spawn(move || {
                    bar.wait();
                    wp.create_pending_approval_job(
                        cid,
                        sid,
                        uid,
                        "update",
                        payload,
                        "concurrent-idem-key",
                        "hash-concurrent",
                    )
                    .expect("concurrent create_pending_approval_job")
                }));
            }
            handles
                .into_iter()
                .map(|h| h.join().expect("thread join"))
                .collect::<Vec<_>>()
        });

        let created_count = outcomes.iter().filter(|(_, created)| *created).count();
        assert_eq!(created_count, 1, "exactly one caller should insert");
        let first_id = &outcomes[0].0.id;
        for (job, _) in &outcomes {
            assert_eq!(&job.id, first_id);
            assert_eq!(job.status, "awaiting_approval");
            assert_eq!(job.approval_hash.as_deref(), Some("hash-concurrent"));
        }

        drop(repos_a);
        drop(repos_b);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
