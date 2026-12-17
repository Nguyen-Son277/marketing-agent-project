//! In-app notification inbox, deduplication tombstones, and per-user preferences repository.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use chrono::Utc;
use rusqlite::{params, OptionalExtension};

use ma_core::{new_id, now_iso, sha256_hex, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::{NotificationItem, NotificationPreferences, RunRecord};

/// Notification delivery category matching `notification_preferences` columns.
#[derive(Debug, Clone, Copy)]
pub enum NotificationCategory {
    Agent,
    ActionRequired,
    Budget,
}

/// Repository managing `notifications`, `notification_events`, and `notification_preferences`.
#[derive(Clone)]
pub struct NotificationsRepo {
    db: Database,
}

impl NotificationsRepo {
    /// Creates a new `NotificationsRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Reads notification preferences for `(company_id, user_id)`, defaulting all flags to `true`.
    pub fn preferences(
        &self,
        company_id: &str,
        user_id: &str,
    ) -> AppResult<NotificationPreferences> {
        self.db.with_conn(|conn| {
            let row = conn
                .query_row(
                    "SELECT agent, action_required, budget FROM notification_preferences
                      WHERE company_id = ?1 AND user_id = ?2",
                    params![company_id, user_id],
                    |r| {
                        Ok(NotificationPreferences {
                            agent: r.get::<_, i64>(0)? == 1,
                            action_required: r.get::<_, i64>(1)? == 1,
                            budget: r.get::<_, i64>(2)? == 1,
                        })
                    },
                )
                .optional()
                .map_err(map_sqlite_err)?;
            Ok(row.unwrap_or(NotificationPreferences {
                agent: true,
                action_required: true,
                budget: true,
            }))
        })
    }

    /// Saves partial or full notification preferences for `(company_id, user_id)`.
    pub fn save_preferences(
        &self,
        company_id: &str,
        user_id: &str,
        agent: Option<bool>,
        action_required: Option<bool>,
        budget: Option<bool>,
    ) -> AppResult<NotificationPreferences> {
        let mut prefs = self.preferences(company_id, user_id)?;
        if let Some(v) = agent {
            prefs.agent = v;
        }
        if let Some(v) = action_required {
            prefs.action_required = v;
        }
        if let Some(v) = budget {
            prefs.budget = v;
        }
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO notification_preferences (company_id, user_id, agent, action_required, budget)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (company_id, user_id) DO UPDATE SET
                   agent = excluded.agent,
                   action_required = excluded.action_required,
                   budget = excluded.budget",
                params![
                    company_id,
                    user_id,
                    if prefs.agent { 1 } else { 0 },
                    if prefs.action_required { 1 } else { 0 },
                    if prefs.budget { 1 } else { 0 }
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(prefs)
        })
    }

    /// Cursor-paginated inbox listing for `(company_id, user_id)`.
    pub fn list(
        &self,
        company_id: &str,
        user_id: &str,
        limit: usize,
        cursor: Option<&str>,
    ) -> AppResult<(Vec<NotificationItem>, Option<String>)> {
        if !(1..=100).contains(&limit) {
            return Err(AppError::validation(
                "limit must be an integer from 1 to 100",
            ));
        }
        let decoded_cursor: Option<(String, String)> = match cursor {
            Some(c) if !c.is_empty() => {
                let raw = URL_SAFE_NO_PAD
                    .decode(c)
                    .map_err(|_| AppError::validation("Invalid notification cursor"))?;
                let parsed: Vec<String> = serde_json::from_slice(&raw)
                    .map_err(|_| AppError::validation("Invalid notification cursor"))?;
                if parsed.len() != 2 {
                    return Err(AppError::validation("Invalid notification cursor"));
                }
                Some((parsed[0].clone(), parsed[1].clone()))
            }
            _ => None,
        };

        let fetch = (limit + 1) as i64;
        let rows = self.db.with_conn(|conn| {
            if let Some((ref cur_at, ref cur_id)) = decoded_cursor {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, type, severity, created_at, read_at, title, body, link
                           FROM notifications
                          WHERE company_id = ?1 AND user_id = ?2
                            AND (created_at < ?3 OR (created_at = ?3 AND id < ?4))
                          ORDER BY created_at DESC, id DESC LIMIT ?5",
                    )
                    .map_err(map_sqlite_err)?;
                let iter = stmt
                    .query_map(
                        params![company_id, user_id, cur_at, cur_id, fetch],
                        row_to_item,
                    )
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in iter {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, type, severity, created_at, read_at, title, body, link
                           FROM notifications
                          WHERE company_id = ?1 AND user_id = ?2
                          ORDER BY created_at DESC, id DESC LIMIT ?3",
                    )
                    .map_err(map_sqlite_err)?;
                let iter = stmt
                    .query_map(params![company_id, user_id, fetch], row_to_item)
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in iter {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            }
        })?;

        let has_more = rows.len() > limit;
        let items: Vec<NotificationItem> = rows.into_iter().take(limit).collect();
        let next_cursor = if has_more {
            items.last().map(|last| {
                let json = serde_json::json!([last.created_at, last.id]).to_string();
                URL_SAFE_NO_PAD.encode(json.as_bytes())
            })
        } else {
            None
        };
        Ok((items, next_cursor))
    }

    /// Counts unread notifications for `(company_id, user_id)`.
    pub fn unread_count(&self, company_id: &str, user_id: &str) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM notifications WHERE company_id = ?1 AND user_id = ?2 AND read_at IS NULL",
                params![company_id, user_id],
                |r| r.get(0),
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Marks a single notification read.
    pub fn mark_read(&self, company_id: &str, user_id: &str, id: &str) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE notifications SET read_at = COALESCE(read_at, ?1)
                      WHERE company_id = ?2 AND user_id = ?3 AND id = ?4",
                    params![now, company_id, user_id, id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Notification not found."));
            }
            Ok(())
        })
    }

    /// Marks all unread notifications up to `through` timestamp read.
    pub fn mark_all_read(
        &self,
        company_id: &str,
        user_id: &str,
        through: &str,
        through_ids: Option<&[String]>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            if let Some(ids) = through_ids {
                conn.execute(
                    "UPDATE notifications SET read_at = ?1
                      WHERE company_id = ?2 AND user_id = ?3 AND read_at IS NULL AND created_at < ?4",
                    params![now, company_id, user_id, through],
                )
                .map_err(map_sqlite_err)?;
                for id in ids {
                    conn.execute(
                        "UPDATE notifications SET read_at = ?1
                          WHERE company_id = ?2 AND user_id = ?3 AND read_at IS NULL AND created_at = ?4 AND id = ?5",
                        params![now, company_id, user_id, through, id],
                    )
                    .map_err(map_sqlite_err)?;
                }
            } else {
                conn.execute(
                    "UPDATE notifications SET read_at = ?1
                      WHERE company_id = ?2 AND user_id = ?3 AND read_at IS NULL AND created_at <= ?4",
                    params![now, company_id, user_id, through],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }

    /// Records a self-only settings operation outcome notification idempotently.
    pub fn record_settings_result(
        &self,
        company_id: &str,
        user_id: &str,
        operation: &str,
        operation_id: &str,
        status: &str,
    ) -> AppResult<NotificationItem> {
        let key_json = serde_json::json!([company_id, user_id, operation_id]).to_string();
        let id = format!("settings_{}", sha256_hex(key_json));
        let now = now_iso();
        self.db.transaction(|conn| {
            if let Some(existing) = conn
                .query_row(
                    "SELECT id, type, severity, created_at, read_at, title, body, link
                       FROM notifications WHERE id = ?1 AND company_id = ?2 AND user_id = ?3",
                    params![id, company_id, user_id],
                    row_to_item,
                )
                .optional()
                .map_err(map_sqlite_err)?
            {
                return Ok(existing);
            }
            let (severity, title, msg_body) = match status {
                "success" => (
                    "info",
                    "Settings updated / Đã cập nhật cài đặt",
                    "Settings operation completed successfully. / Thao tác cài đặt đã hoàn tất.",
                ),
                "warning" => (
                    "warning",
                    "Settings need attention / Cần kiểm tra cài đặt",
                    "Settings operation completed with a warning. Check settings. / Thao tác cài đặt có cảnh báo. Hãy kiểm tra cài đặt.",
                ),
                _ => (
                    "error",
                    "Settings operation failed / Thao tác cài đặt thất bại",
                    "Settings operation did not complete successfully. Check settings. / Thao tác cài đặt chưa hoàn tất thành công. Hãy kiểm tra cài đặt.",
                ),
            };
            let kind = format!("settings_{status}");
            let body = format!("{operation}: {msg_body}");
            let link = "#/cai-dat";
            conn.execute(
                "INSERT INTO notifications (id, company_id, user_id, type, severity, created_at, title, body, link)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, company_id, user_id, kind, severity, now, title, body, link],
            )
            .map_err(map_sqlite_err)?;
            Ok(NotificationItem {
                id,
                kind,
                severity: severity.to_string(),
                created_at: now,
                read_at: None,
                title: title.to_string(),
                body,
                link: Some(link.to_string()),
            })
        })
    }

    /// Fans out a deduplicated notification event to eligible opted-in company members.
    #[allow(clippy::too_many_arguments)]
    pub fn emit(
        &self,
        company_id: &str,
        dedupe_key: &str,
        category: NotificationCategory,
        kind: &str,
        severity: &str,
        title: &str,
        body: &str,
        link: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let inserted = conn
                .execute(
                    "INSERT OR IGNORE INTO notification_events (company_id, dedupe_key, created_at)
                     VALUES (?1, ?2, ?3)",
                    params![company_id, dedupe_key, now],
                )
                .map_err(map_sqlite_err)?;
            if inserted == 0 {
                return Ok(());
            }
            let mut stmt = conn
                .prepare(
                    "SELECT m.user_id FROM memberships m
                       JOIN users u ON u.id = m.user_id
                      WHERE m.company_id = ?1 AND u.approval_status = 'approved'
                        AND u.is_admin = 0 AND u.account_type = 'user' AND u.must_change_password = 0",
                )
                .map_err(map_sqlite_err)?;
            let recipients: Vec<String> = stmt
                .query_map([company_id], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;

            for uid in recipients {
                let prefs = conn
                    .query_row(
                        "SELECT agent, action_required, budget FROM notification_preferences
                          WHERE company_id = ?1 AND user_id = ?2",
                        params![company_id, uid],
                        |r| Ok((r.get::<_, i64>(0)? == 1, r.get::<_, i64>(1)? == 1, r.get::<_, i64>(2)? == 1)),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?
                    .unwrap_or((true, true, true));

                let enabled = match category {
                    NotificationCategory::Agent => prefs.0,
                    NotificationCategory::ActionRequired => prefs.1,
                    NotificationCategory::Budget => prefs.2,
                };
                if !enabled {
                    continue;
                }
                conn.execute(
                    "INSERT INTO notifications (id, company_id, user_id, type, severity, created_at, title, body, link)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![new_id(), company_id, uid, kind, severity, now, title, body, link],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }

    /// Emits terminal run notifications when an agent run finishes.
    pub fn observe_run_finished(&self, run: &RunRecord) -> AppResult<()> {
        let label: String = self
            .db
            .with_conn(|conn| {
                conn.query_row(
                    "SELECT name FROM agent_defs WHERE id = ?1",
                    [run.agent_def_id.as_str()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)
            })?
            .unwrap_or_else(|| run.agent_def_id.clone());

        let dedupe = format!("run:{}:terminal", run.id);
        match run.status.as_str() {
            "succeeded" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::Agent,
                "agent_success",
                "info",
                "Agent completed / Agent hoàn tất",
                &format!("{label}: An agent run completed successfully. / Một lượt chạy agent đã hoàn tất."),
                Some("#/chi-phi"),
            ),
            "budget_exceeded" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::Budget,
                "budget_exceeded",
                "error",
                "Budget stopped run / Dừng do ngân sách",
                &format!("{label}: This run stopped at an operating cost limit. / Lượt chạy đã dừng do giới hạn chi phí."),
                Some("#/chi-phi"),
            ),
            "failed" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::ActionRequired,
                "agent_failure",
                "error",
                "Agent needs attention / Agent cần kiểm tra",
                &format!("{label}: An agent run did not complete successfully. Check the run history. / Lượt chạy chưa hoàn tất thành công. Hãy kiểm tra lịch sử."),
                Some("#/chi-phi"),
            ),
            _ => Ok(()),
        }
    }

    /// Emits a deduplicated action-required notification when a task needs human review or is blocked.
    pub fn observe_task_attention(
        &self,
        company_id: &str,
        task_id: &str,
        title: &str,
        status: &str,
    ) -> AppResult<()> {
        let (kind, severity, heading, detail) = match status {
            "review" => (
                "task_review",
                "warning",
                "Task awaiting review / Công việc chờ duyệt",
                format!("Task \"{title}\" is waiting for your approval. / Công việc \"{title}\" đang chờ bạn phê duyệt."),
            ),
            "blocked" => (
                "task_blocked",
                "error",
                "Task blocked / Công việc bị chặn",
                format!("Task \"{title}\" is blocked and needs your attention. / Công việc \"{title}\" đang bị chặn và cần xử lý."),
            ),
            _ => return Ok(()),
        };
        let dedupe = format!("task:{task_id}:{status}");
        let link = format!("#/cong-viec?task={task_id}");
        self.emit(
            company_id,
            &dedupe,
            NotificationCategory::ActionRequired,
            kind,
            severity,
            heading,
            &detail,
            Some(&link),
        )
    }

    /// Emits an action-required notification when a WordPress job needs approval or manual verification.
    pub fn observe_wordpress_attention(
        &self,
        company_id: &str,
        site_id: &str,
        job_id: &str,
        action: &str,
        status: &str,
    ) -> AppResult<()> {
        let (kind, severity, heading, detail) = match status {
            "awaiting_approval" => (
                "wordpress_approval",
                "warning",
                "WordPress approval required / Cần duyệt thao tác WordPress",
                format!("WordPress action \"{action}\" requires approval before executing on production. / Thao tác WordPress \"{action}\" cần xác nhận duyệt trước khi chạy."),
            ),
            "uncertain" => (
                "wordpress_uncertain",
                "error",
                "WordPress job needs check / Cần kiểm tra tác vụ WordPress",
                format!("WordPress action \"{action}\" ended in an uncertain state. Inspect before retrying. / Thao tác WordPress \"{action}\" ở trạng thái cần kiểm tra."),
            ),
            _ => return Ok(()),
        };
        let dedupe = format!("wp:{job_id}:{status}");
        let link = format!("#/wordpress?siteId={site_id}");
        self.emit(
            company_id,
            &dedupe,
            NotificationCategory::ActionRequired,
            kind,
            severity,
            heading,
            &detail,
            Some(&link),
        )
    }

    /// Emits an action-required notification when a browser automation job pauses for human intervention.
    pub fn observe_browser_waiting_human(&self, company_id: &str, job_id: &str) -> AppResult<()> {
        let dedupe = format!("browser:{job_id}:waiting_human");
        self.emit(
            company_id,
            &dedupe,
            NotificationCategory::ActionRequired,
            "browser_waiting_human",
            "warning",
            "Browser job needs human action / Trình duyệt cần người can thiệp",
            "A browser automation job paused and requires manual login or verification. / Một tác vụ trình duyệt đã tạm dừng và cần bạn đăng nhập hoặc xác nhận.",
            Some("#/trinh-duyet-xa-hoi"),
        )
    }

    /// Emits an action-required notification when knowledge base classification fails permanently.
    pub fn observe_kb_classification_failed(
        &self,
        company_id: &str,
        doc_id: &str,
        title: &str,
    ) -> AppResult<()> {
        let dedupe = format!("kb:{doc_id}:failed");
        self.emit(
            company_id,
            &dedupe,
            NotificationCategory::ActionRequired,
            "kb_classification_failed",
            "error",
            "Knowledge classification failed / Lỗi phân loại tài liệu",
            &format!("Document \"{title}\" failed automatic classification. Review model settings and retry. / Tài liệu \"{title}\" phân loại thất bại. Hãy kiểm tra model và thử lại."),
            Some("#/kho-kien-thuc"),
        )
    }

    /// Emits 80% warning and 100% budget-exceeded notifications for daily and per-task limits.
    pub fn observe_budget(
        &self,
        company_id: &str,
        run_id: &str,
        run_cost: f64,
        daily_limit: Option<f64>,
        task_limit: Option<f64>,
    ) -> AppResult<()> {
        let day = Utc::now().format("%Y-%m-%d").to_string();
        let day_start = format!("{day}T00:00:00.000Z");
        let prior_spent: f64 = self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0) FROM runs
                  WHERE company_id = ?1 AND created_at >= ?2 AND id <> ?3",
                params![company_id, day_start, run_id],
                |r| r.get(0),
            )
            .map_err(map_sqlite_err)
        })?;
        let daily_spent = prior_spent + run_cost;

        for (kind, used, limit_opt, scope) in [
            ("daily", daily_spent, daily_limit, day.as_str()),
            ("task", run_cost, task_limit, run_id),
        ] {
            let Some(limit) = limit_opt.filter(|l| l.is_finite() && *l > 0.0) else {
                continue;
            };
            if used >= limit && used > 0.0 {
                let key80 = format!("budget:{kind}:{scope}:{limit}:80");
                let _ = self.db.with_conn(|conn| {
                    conn.execute(
                        "INSERT OR IGNORE INTO notification_events (company_id, dedupe_key, created_at)
                         VALUES (?1, ?2, ?3)",
                        params![company_id, key80, now_iso()],
                    )
                    .map_err(map_sqlite_err)?;
                    Ok(())
                });
            }
            for threshold in [80u32, 100u32] {
                if used < limit * (f64::from(threshold) / 100.0) {
                    continue;
                }
                let dedupe = format!("budget:{kind}:{scope}:{limit}:{threshold}");
                let ntype = if threshold == 100 {
                    "budget_exceeded"
                } else {
                    "budget_warning"
                };
                let sev = if threshold == 100 { "error" } else { "warning" };
                let scope_label = if kind == "daily" {
                    "Daily / Trong ngày"
                } else {
                    "Per-run / Mỗi lượt chạy"
                };
                let _ = self.emit(
                    company_id,
                    &dedupe,
                    NotificationCategory::Budget,
                    ntype,
                    sev,
                    &format!("Budget {threshold}% / Ngân sách {threshold}%"),
                    &format!("{scope_label}: {used:.4} / {limit} USD ({threshold}%)."),
                    Some("#/chi-phi"),
                );
            }
        }
        Ok(())
    }
}

fn row_to_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<NotificationItem> {
    Ok(NotificationItem {
        id: r.get(0)?,
        kind: r.get(1)?,
        severity: r.get(2)?,
        created_at: r.get(3)?,
        read_at: r.get(4)?,
        title: r.get(5)?,
        body: r.get(6)?,
        link: r.get(7)?,
    })
}
