//! Runs, daily usage rollups, encrypted integrations, audit log, and key-value `app_settings`.

use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::crypto::SecretBox;
use crate::database::{map_sqlite_err, Database};
use crate::models::{AuditLogRecord, IntegrationRecord, RunRecord, UsageDailyRow};

/// Repository managing `runs`, `usage_daily`, `integrations`, `audit_log`, and `app_settings`.
#[derive(Clone)]
pub struct AccountingRepo {
    db: Database,
    secrets: SecretBox,
}

impl AccountingRepo {
    /// Creates a new `AccountingRepo`.
    pub fn new(db: Database, secrets: SecretBox) -> Self {
        Self { db, secrets }
    }

    /* ---------------------------------------------------------------- runs */

    /// Opens a `'running'` run row before executing an agent turn.
    pub fn open_run(
        &self,
        company_id: &str,
        task_id: Option<&str>,
        conversation_id: Option<&str>,
        agent_def_id: &str,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> AppResult<RunRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO runs
                   (id, company_id, task_id, conversation_id, agent_def_id, provider_id, model_id,
                    status, tokens_in, tokens_out, cost_usd, latency_ms, steps, error, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'running', 0, 0, 0, 0, 0, NULL, ?8)",
                params![
                    id,
                    company_id,
                    task_id,
                    conversation_id,
                    agent_def_id,
                    provider_id,
                    model_id,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(RunRecord {
                id,
                company_id: company_id.to_string(),
                task_id: task_id.map(str::to_string),
                conversation_id: conversation_id.map(str::to_string),
                agent_def_id: agent_def_id.to_string(),
                provider_id: provider_id.map(str::to_string),
                model_id: model_id.map(str::to_string),
                status: "running".to_string(),
                tokens_in: 0,
                tokens_out: 0,
                cost_usd: 0.0,
                latency_ms: 0,
                steps: 0,
                error: None,
                created_at: now,
            })
        })
    }

    /// Commits final run metrics and rolls up token/cost totals into `usage_daily`.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_run(
        &self,
        run_id: &str,
        status: &str,
        tokens_in: i64,
        tokens_out: i64,
        cost_usd: f64,
        latency_ms: i64,
        steps: i64,
        error: Option<&str>,
        provider_id: Option<&str>,
        model_id: Option<&str>,
    ) -> AppResult<RunRecord> {
        let rounded_cost = (cost_usd * 1_000_000.0).round() / 1_000_000.0;
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE runs
                    SET status = ?1, tokens_in = ?2, tokens_out = ?3, cost_usd = ?4,
                        latency_ms = ?5, steps = ?6, error = ?7,
                        provider_id = COALESCE(?8, provider_id),
                        model_id = COALESCE(?9, model_id)
                  WHERE id = ?10",
                params![
                    status,
                    tokens_in,
                    tokens_out,
                    rounded_cost,
                    latency_ms,
                    steps,
                    error,
                    provider_id,
                    model_id,
                    run_id
                ],
            )
            .map_err(map_sqlite_err)?;

            let run = conn
                .query_row(
                    "SELECT id, company_id, task_id, conversation_id, agent_def_id, provider_id,
                            model_id, status, tokens_in, tokens_out, cost_usd, latency_ms, steps,
                            error, created_at
                       FROM runs WHERE id = ?1",
                    [run_id],
                    row_to_run,
                )
                .map_err(map_sqlite_err)?;

            let day = run.created_at.get(..10).unwrap_or("1970-01-01");
            let model_key = run.model_id.as_deref().unwrap_or("unknown");
            conn.execute(
                "INSERT INTO usage_daily (company_id, day, agent_def_id, model_id, tokens_in, tokens_out, cost_usd, runs)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1)
                 ON CONFLICT (company_id, day, agent_def_id, model_id) DO UPDATE SET
                   tokens_in = usage_daily.tokens_in + excluded.tokens_in,
                   tokens_out = usage_daily.tokens_out + excluded.tokens_out,
                   cost_usd = usage_daily.cost_usd + excluded.cost_usd,
                   runs = usage_daily.runs + 1",
                params![
                    run.company_id,
                    day,
                    run.agent_def_id,
                    model_key,
                    tokens_in,
                    tokens_out,
                    rounded_cost
                ],
            )
            .map_err(map_sqlite_err)?;

            Ok(run)
        })
    }

    /// Returns total USD cost spent by `company_id` during the current UTC day.
    pub fn daily_cost_usd(&self, company_id: &str) -> AppResult<f64> {
        let day_start = format!("{}T00:00:00.000Z", Utc::now().format("%Y-%m-%d"));
        self.db.with_conn(|conn| {
            let total: f64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(cost_usd), 0.0) FROM runs WHERE company_id = ?1 AND created_at >= ?2",
                    params![company_id, day_start],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(total)
        })
    }

    /// Returns total USD cost spent by `company_id` over the past `days` days.
    pub fn recent_cost_usd(&self, company_id: &str, days: i64) -> AppResult<f64> {
        let cutoff = (Utc::now() - Duration::days(days)).to_rfc3339();
        self.db.with_conn(|conn| {
            let total: f64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(cost_usd), 0.0) FROM runs WHERE company_id = ?1 AND created_at >= ?2",
                    params![company_id, cutoff],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(total)
        })
    }

    /// Returns total USD cost across all persisted runs associated with `(company_id, task_id)`.
    pub fn task_cost_usd(&self, company_id: &str, task_id: &str) -> AppResult<f64> {
        self.db.with_conn(|conn| {
            let total: f64 = conn
                .query_row(
                    "SELECT COALESCE(SUM(cost_usd), 0.0)
                       FROM runs WHERE company_id = ?1 AND task_id = ?2",
                    params![company_id, task_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(total)
        })
    }

    /// Returns total tokens, cost, and run count for a single conversation.
    pub fn conversation_usage(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<(i64, i64, f64, i64)> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COALESCE(SUM(tokens_in), 0), COALESCE(SUM(tokens_out), 0),
                        COALESCE(SUM(cost_usd), 0.0), COUNT(*)
                   FROM runs WHERE company_id = ?1 AND conversation_id = ?2",
                params![company_id, conversation_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Lists recent runs for a company, optionally filtered by conversation.
    pub fn list_runs(
        &self,
        company_id: &str,
        conversation_id: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<RunRecord>> {
        self.db.with_conn(|conn| {
            if let Some(cid) = conversation_id {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, company_id, task_id, conversation_id, agent_def_id, provider_id,
                                model_id, status, tokens_in, tokens_out, cost_usd, latency_ms, steps,
                                error, created_at
                           FROM runs WHERE company_id = ?1 AND conversation_id = ?2
                          ORDER BY created_at DESC, id DESC LIMIT ?3",
                    )
                    .map_err(map_sqlite_err)?;
                let rows = stmt
                    .query_map(params![company_id, cid, limit as i64], row_to_run)
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, company_id, task_id, conversation_id, agent_def_id, provider_id,
                                model_id, status, tokens_in, tokens_out, cost_usd, latency_ms, steps,
                                error, created_at
                           FROM runs WHERE company_id = ?1
                          ORDER BY created_at DESC, id DESC LIMIT ?2",
                    )
                    .map_err(map_sqlite_err)?;
                let rows = stmt
                    .query_map(params![company_id, limit as i64], row_to_run)
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            }
        })
    }

    /// Lists recent runs for a company filtered by optional inclusive `from_day`..=`to_day` (`YYYY-MM-DD`).
    pub fn list_runs_in_range(
        &self,
        company_id: &str,
        from_day: Option<&str>,
        to_day: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<RunRecord>> {
        self.db.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, company_id, task_id, conversation_id, agent_def_id, provider_id,
                        model_id, status, tokens_in, tokens_out, cost_usd, latency_ms, steps,
                        error, created_at
                   FROM runs WHERE company_id = ?1",
            );
            let mut vals: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(company_id.to_string())];
            if let Some(f) = from_day.filter(|s| !s.is_empty()) {
                vals.push(rusqlite::types::Value::Text(f.to_string()));
                sql.push_str(&format!(
                    " AND substr(created_at, 1, 10) >= ?{}",
                    vals.len()
                ));
            }
            if let Some(t) = to_day.filter(|s| !s.is_empty()) {
                vals.push(rusqlite::types::Value::Text(t.to_string()));
                sql.push_str(&format!(
                    " AND substr(created_at, 1, 10) <= ?{}",
                    vals.len()
                ));
            }
            vals.push(rusqlite::types::Value::Integer(limit.clamp(1, 500) as i64));
            sql.push_str(&format!(
                " ORDER BY created_at DESC, id DESC LIMIT ?{}",
                vals.len()
            ));
            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(vals), row_to_run)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Queries daily usage rollups for `company_id` within optional inclusive `from`..=`to` dates.
    pub fn list_usage_daily(
        &self,
        company_id: &str,
        from_day: Option<&str>,
        to_day: Option<&str>,
    ) -> AppResult<Vec<UsageDailyRow>> {
        self.db.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT day, agent_def_id, model_id, tokens_in, tokens_out, cost_usd, runs
                   FROM usage_daily WHERE company_id = ?1",
            );
            let mut vals: Vec<String> = vec![company_id.to_string()];
            if let Some(f) = from_day.filter(|s| !s.is_empty()) {
                vals.push(f.to_string());
                sql.push_str(&format!(" AND day >= ?{}", vals.len()));
            }
            if let Some(t) = to_day.filter(|s| !s.is_empty()) {
                vals.push(t.to_string());
                sql.push_str(&format!(" AND day <= ?{}", vals.len()));
            }
            sql.push_str(" ORDER BY day ASC, agent_def_id ASC");
            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(vals.iter()), |r| {
                    Ok(UsageDailyRow {
                        day: r.get(0)?,
                        agent_def_id: r.get(1)?,
                        model_id: r.get(2)?,
                        tokens_in: r.get(3)?,
                        tokens_out: r.get(4)?,
                        cost_usd: r.get(5)?,
                        runs: r.get(6)?,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /* -------------------------------------------------------- integrations */

    /// Encrypts and upserts an external integration configuration keyed by `(company_id, kind, name)`.
    pub fn upsert_integration(
        &self,
        company_id: &str,
        kind: &str,
        name: &str,
        config: &Value,
        status: &str,
    ) -> AppResult<IntegrationRecord> {
        let encrypted = self.secrets.encrypt_json(config)?;
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO integrations (id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8)
                 ON CONFLICT (company_id, kind, name) DO UPDATE SET
                   config_enc = excluded.config_enc,
                   config_iv = excluded.config_iv,
                   status = excluded.status",
                params![id, company_id, kind, name, encrypted.enc, encrypted.iv, status, now],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                   FROM integrations WHERE company_id = ?1 AND kind = ?2 AND name = ?3",
                params![company_id, kind, name],
                row_to_integration,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all integrations configured for `company_id`.
    pub fn list_integrations(&self, company_id: &str) -> AppResult<Vec<IntegrationRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                       FROM integrations WHERE company_id = ?1 ORDER BY kind ASC, name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_integration)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds an integration by `(company_id, id)`.
    pub fn find_integration(
        &self,
        company_id: &str,
        id: &str,
    ) -> AppResult<Option<IntegrationRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                   FROM integrations WHERE company_id = ?1 AND id = ?2",
                params![company_id, id],
                row_to_integration,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds the first configured integration of a given `kind` for `company_id`.
    pub fn find_integration_by_kind(
        &self,
        company_id: &str,
        kind: &str,
    ) -> AppResult<Option<IntegrationRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                   FROM integrations WHERE company_id = ?1 AND kind = ?2 ORDER BY created_at ASC LIMIT 1",
                params![company_id, kind],
                row_to_integration,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all configured integrations of a given `kind` for `company_id`.
    pub fn list_integrations_by_kind(
        &self,
        company_id: &str,
        kind: &str,
    ) -> AppResult<Vec<IntegrationRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                       FROM integrations WHERE company_id = ?1 AND kind = ?2 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, kind], row_to_integration)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Lists all configured integrations of a given `kind` across all companies (for background pollers).
    pub fn list_all_integrations_by_kind(&self, kind: &str) -> AppResult<Vec<IntegrationRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, kind, name, config_enc, config_iv, status, last_check_at, created_at
                       FROM integrations WHERE kind = ?1 ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([kind], row_to_integration)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Decrypts the JSON configuration stored inside an `IntegrationRecord`.
    pub fn decrypt_integration_config(
        &self,
        integration: &IntegrationRecord,
    ) -> AppResult<Option<Value>> {
        self.secrets.decrypt_json(
            integration.config_enc.as_deref(),
            integration.config_iv.as_deref(),
        )
    }

    /// Updates an integration's status and `last_check_at` timestamp.
    pub fn set_integration_status(
        &self,
        company_id: &str,
        id: &str,
        status: &str,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE integrations SET status = ?1, last_check_at = ?2 WHERE company_id = ?3 AND id = ?4",
                params![status, now, company_id, id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Deletes an integration scoped to `company_id`.
    pub fn delete_integration(&self, company_id: &str, id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "DELETE FROM integrations WHERE company_id = ?1 AND id = ?2",
                    params![company_id, id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Integration not found."));
            }
            Ok(())
        })
    }

    /* --------------------------------------------------- audit & settings */

    /// Appends an entry to `audit_log`.
    pub fn write_audit(
        &self,
        company_id: Option<&str>,
        user_id: Option<&str>,
        action: &str,
        target: Option<&str>,
        payload: Option<Value>,
    ) -> AppResult<()> {
        let id = new_id();
        let now = now_iso();
        let payload_json = payload.map(|v| v.to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO audit_log (id, company_id, user_id, action, target, payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![id, company_id, user_id, action, target, payload_json, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists recent audit log entries for `company_id`.
    pub fn list_audit(&self, company_id: &str, limit: usize) -> AppResult<Vec<AuditLogRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, user_id, action, target, payload_json, created_at
                       FROM audit_log WHERE company_id = ?1 ORDER BY created_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], |r| {
                    Ok(AuditLogRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        user_id: r.get(2)?,
                        action: r.get(3)?,
                        target: r.get(4)?,
                        payload_json: r.get(5)?,
                        created_at: r.get(6)?,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Reads and deserializes a JSON setting from `app_settings`.
    pub fn get_setting<T: DeserializeOwned>(&self, key: &str) -> AppResult<Option<T>> {
        let raw: Option<String> = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT value_json FROM app_settings WHERE key = ?1",
                [key],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })?;
        match raw {
            Some(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|e| AppError::internal(format!("Corrupt setting '{key}': {e}"))),
            None => Ok(None),
        }
    }

    /// Serializes and upserts a JSON setting into `app_settings`.
    pub fn set_setting<T: Serialize>(&self, key: &str, value: &T) -> AppResult<()> {
        let raw = serde_json::to_string(value)
            .map_err(|e| AppError::internal(format!("Failed to serialize setting '{key}': {e}")))?;
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO app_settings (key, value_json, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json, updated_at = excluded.updated_at",
                params![key, raw, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }
}

fn row_to_run(r: &rusqlite::Row<'_>) -> rusqlite::Result<RunRecord> {
    Ok(RunRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        task_id: r.get(2)?,
        conversation_id: r.get(3)?,
        agent_def_id: r.get(4)?,
        provider_id: r.get(5)?,
        model_id: r.get(6)?,
        status: r.get(7)?,
        tokens_in: r.get(8)?,
        tokens_out: r.get(9)?,
        cost_usd: r.get(10)?,
        latency_ms: r.get(11)?,
        steps: r.get(12)?,
        error: r.get(13)?,
        created_at: r.get(14)?,
    })
}

fn row_to_integration(r: &rusqlite::Row<'_>) -> rusqlite::Result<IntegrationRecord> {
    Ok(IntegrationRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        kind: r.get(2)?,
        name: r.get(3)?,
        config_enc: r.get(4)?,
        config_iv: r.get(5)?,
        status: r.get(6)?,
        last_check_at: r.get(7)?,
        created_at: r.get(8)?,
    })
}
