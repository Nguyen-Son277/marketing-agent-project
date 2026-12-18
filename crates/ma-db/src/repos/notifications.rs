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
            let link = "/cai-dat";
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
    ///
    /// Success and failure notifications deep-link to the run's owning task
    /// (`/cong-viec?task=…`) or conversation (`/trao-doi?conversation=…`);
    /// standalone runs carry no link. Budget stops keep linking to the costs screen.
    pub fn observe_run_finished(&self, run: &RunRecord) -> AppResult<()> {
        let (label, task_title): (String, Option<String>) = self.db.with_conn(|conn| {
            let label: Option<String> = conn
                .query_row(
                    "SELECT name FROM agent_defs WHERE id = ?1",
                    [run.agent_def_id.as_str()],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let task_title: Option<String> = match run.task_id.as_deref() {
                Some(task_id) => conn
                    .query_row(
                        "SELECT title FROM tasks WHERE company_id = ?1 AND id = ?2",
                        params![run.company_id, task_id],
                        |r| r.get(0),
                    )
                    .optional()
                    .map_err(map_sqlite_err)?,
                None => None,
            };
            Ok((
                label.unwrap_or_else(|| run.agent_def_id.clone()),
                task_title,
            ))
        })?;

        let subject = match task_title
            .as_deref()
            .map(str::trim)
            .filter(|t| !t.is_empty())
        {
            Some(title) => format!("{label} — \"{title}\""),
            None => label,
        };
        let detail_link = run_detail_link(run);
        let dedupe = format!("run:{}:terminal", run.id);
        match run.status.as_str() {
            "succeeded" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::Agent,
                "agent_success",
                "info",
                "Agent completed / Agent hoàn tất",
                &format!("{subject}: An agent run completed successfully. / Một lượt chạy agent đã hoàn tất."),
                detail_link.as_deref(),
            ),
            "budget_exceeded" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::Budget,
                "budget_exceeded",
                "error",
                "Budget stopped run / Dừng do ngân sách",
                &format!("{subject}: This run stopped at an operating cost limit. / Lượt chạy đã dừng do giới hạn chi phí."),
                Some("/chi-phi"),
            ),
            "failed" => self.emit(
                &run.company_id,
                &dedupe,
                NotificationCategory::ActionRequired,
                "agent_failure",
                "error",
                "Agent needs attention / Agent cần kiểm tra",
                &format!("{subject}: An agent run did not complete successfully. Check the run history. / Lượt chạy chưa hoàn tất thành công. Hãy kiểm tra lịch sử."),
                detail_link.as_deref(),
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
        let link = format!("/cong-viec?task={task_id}");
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
        let link = format!("/wordpress?siteId={site_id}");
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

    /// Emits an action-required notification when an AI agent proposes an edit to an SEO Content Plan Google Sheet.
    pub fn observe_sheet_proposal_pending(
        &self,
        company_id: &str,
        proposal_id: &str,
        website: &str,
        tab_name: &str,
        summary: &str,
        proposed_by_role: &str,
    ) -> AppResult<()> {
        let dedupe = format!("sheet-proposal:{proposal_id}:pending");
        let link = format!("/noi-dung?proposal={proposal_id}");
        let heading = "SEO Sheet edit awaiting approval / Cần duyệt sửa Google Sheet Kế hoạch SEO";
        let detail = format!(
            "{proposed_by_role} proposed an update on {website} ({tab_name}): {summary}"
        );
        self.emit(
            company_id,
            &dedupe,
            NotificationCategory::ActionRequired,
            "sheet_proposal_approval",
            "warning",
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
            Some("/trinh-duyet-xa-hoi"),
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
            Some("/kho-kien-thuc"),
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
                    Some("/chi-phi"),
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

/// Resolves the most specific in-app destination for a finished agent run.
///
/// Prefers the owning task (`/cong-viec?task=…`), then the owning conversation
/// (`/trao-doi?conversation=…`). Standalone runs (ideas generation, email
/// analysis, skill trials) return `None`, so the notification carries no link.
fn run_detail_link(run: &RunRecord) -> Option<String> {
    if let Some(task_id) = run.task_id.as_deref().filter(|id| !id.is_empty()) {
        return Some(format!("/cong-viec?task={task_id}"));
    }
    run.conversation_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|conv_id| format!("/trao-doi?conversation={conv_id}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::auth::CreateUserInput;
    use crate::repos::work::CreateTaskInput;
    use crate::Repos;

    struct Fixture {
        repos: Repos,
        company_a: String,
        company_b: String,
        user_a: String,
        agent_def_id: String,
    }

    fn setup() -> Fixture {
        let repos = Repos::open(":memory:", "test-secret-key-at-least-16-chars").unwrap();
        let mk_user = |email: &str| {
            repos
                .auth
                .create_user(CreateUserInput {
                    email: email.into(),
                    password: "password-long-123".into(),
                    name: "Owner".into(),
                    is_admin: false,
                    approval_status: "approved".into(),
                    account_type: "user".into(),
                    must_change_password: false,
                })
                .unwrap()
        };
        let user_a = mk_user("a@notif.test");
        let user_b = mk_user("b@notif.test");
        let company_a = repos.auth.create_company("Alpha", &user_a.id).unwrap().id;
        let company_b = repos.auth.create_company("Beta", &user_b.id).unwrap().id;
        let agent_def_id = new_id();
        repos
            .db
            .with_conn(|conn| {
                conn.execute(
                    "INSERT INTO agent_defs (id, role, name, description, system_prompt, created_at)
                     VALUES (?1, 'seo-technical', 'SEO Technical', '', 'prompt', ?2)",
                    params![agent_def_id, now_iso()],
                )
                .map_err(map_sqlite_err)?;
                Ok(())
            })
            .unwrap();
        Fixture {
            repos,
            company_a,
            company_b,
            user_a: user_a.id,
            agent_def_id,
        }
    }

    fn task(fx: &Fixture, company_id: &str, title: &str) -> String {
        fx.repos
            .work
            .create_task(CreateTaskInput {
                company_id: company_id.to_string(),
                conversation_id: None,
                parent_task_id: None,
                title: title.to_string(),
                brief_md: "brief".to_string(),
                assignee_agent_def_id: None,
                status: None,
                priority: 3,
                deadline: None,
                deliverable_spec: None,
            })
            .unwrap()
            .id
    }

    fn finish(
        fx: &Fixture,
        task_id: Option<&str>,
        conversation_id: Option<&str>,
        status: &str,
    ) -> NotificationItem {
        let inbox = |fx: &Fixture| {
            fx.repos
                .notifications
                .list(&fx.company_a, &fx.user_a, 100, None)
                .unwrap()
                .0
        };
        let before: std::collections::HashSet<String> =
            inbox(fx).into_iter().map(|item| item.id).collect();
        let run = fx
            .repos
            .accounting
            .open_run(
                &fx.company_a,
                task_id,
                conversation_id,
                &fx.agent_def_id,
                None,
                None,
            )
            .unwrap();
        let finished = fx
            .repos
            .accounting
            .finish_run(&run.id, status, 1, 1, 0.0, 1, 1, None, None, None)
            .unwrap();
        fx.repos
            .notifications
            .observe_run_finished(&finished)
            .unwrap();
        // Same-millisecond inserts tie on `created_at`, so pick the newly added row by id diff.
        let mut fresh: Vec<NotificationItem> = inbox(fx)
            .into_iter()
            .filter(|item| !before.contains(&item.id))
            .collect();
        assert_eq!(fresh.len(), 1, "exactly one notification per finished run");
        fresh.remove(0)
    }

    fn sample_run(task_id: Option<&str>, conversation_id: Option<&str>) -> RunRecord {
        RunRecord {
            id: "r1".into(),
            company_id: "c1".into(),
            task_id: task_id.map(str::to_string),
            conversation_id: conversation_id.map(str::to_string),
            agent_def_id: "a1".into(),
            provider_id: None,
            model_id: None,
            status: "succeeded".into(),
            tokens_in: 0,
            tokens_out: 0,
            cost_usd: 0.0,
            latency_ms: 0,
            steps: 0,
            error: None,
            created_at: now_iso(),
        }
    }

    #[test]
    fn run_detail_link_prefers_task_then_conversation_then_none() {
        assert_eq!(
            run_detail_link(&sample_run(Some("t1"), Some("c9"))).as_deref(),
            Some("/cong-viec?task=t1")
        );
        assert_eq!(
            run_detail_link(&sample_run(None, Some("c9"))).as_deref(),
            Some("/trao-doi?conversation=c9")
        );
        assert_eq!(run_detail_link(&sample_run(Some(""), Some(""))), None);
        assert_eq!(run_detail_link(&sample_run(None, None)), None);
    }

    #[test]
    fn agent_run_notifications_link_to_task_or_conversation_and_budget_keeps_costs() {
        let fx = setup();
        let task_id = task(&fx, &fx.company_a, "Audit tốc độ trang chủ");

        let success = finish(&fx, Some(&task_id), None, "succeeded");
        assert_eq!(success.kind, "agent_success");
        assert_eq!(
            success.link.as_deref(),
            Some(format!("/cong-viec?task={task_id}").as_str())
        );
        assert!(success
            .body
            .contains("SEO Technical — \"Audit tốc độ trang chủ\""));

        let failure = finish(&fx, Some(&task_id), None, "failed");
        assert_eq!(failure.kind, "agent_failure");
        assert_eq!(
            failure.link.as_deref(),
            Some(format!("/cong-viec?task={task_id}").as_str())
        );

        let conv = fx
            .repos
            .work
            .create_conversation(&fx.company_a, &fx.user_a, "Brainstorm", "vi")
            .unwrap();
        let chat = finish(&fx, None, Some(&conv.id), "succeeded");
        assert_eq!(
            chat.link.as_deref(),
            Some(format!("/trao-doi?conversation={}", conv.id).as_str())
        );
        assert!(chat.body.starts_with("SEO Technical:"));

        let standalone = finish(&fx, None, None, "succeeded");
        assert_eq!(standalone.link, None);

        let budget = finish(&fx, Some(&task_id), None, "budget_exceeded");
        assert_eq!(budget.kind, "budget_exceeded");
        assert_eq!(budget.link.as_deref(), Some("/chi-phi"));
    }

    #[test]
    fn task_title_lookup_is_tenant_scoped() {
        let fx = setup();
        // A task owned by another company must never leak its title into this company's notification.
        let foreign_task = task(&fx, &fx.company_b, "Beta secret launch");
        let item = finish(&fx, Some(&foreign_task), None, "succeeded");
        assert!(!item.body.contains("Beta secret launch"));
        assert!(item.body.starts_with("SEO Technical:"));
    }

    #[test]
    fn migration_0039_backfills_legacy_agent_notification_links_cleanly() {
        let tmp = std::env::temp_dir().join(format!("ma-notif-0039-{}.db", new_id()));
        let db_path = tmp.to_string_lossy().to_string();
        let secret = "test-secret-key-at-least-16-chars";

        let (company_id, user_id, task_id, conv_id) = {
            let repos = Repos::open(&db_path, secret).unwrap();
            let user = repos
                .auth
                .create_user(CreateUserInput {
                    email: "backfill@notif.test".into(),
                    password: "password-long-123".into(),
                    name: "Owner".into(),
                    is_admin: false,
                    approval_status: "approved".into(),
                    account_type: "user".into(),
                    must_change_password: false,
                })
                .unwrap();
            let co = repos.auth.create_company("Backfill Co", &user.id).unwrap();
            let agent_id = new_id();
            repos
                .db
                .with_conn(|conn| {
                    conn.execute(
                        "INSERT INTO agent_defs (id, role, name, description, system_prompt, created_at)
                         VALUES (?1, 'market-research', 'Market Research', '', 'p', ?2)",
                        params![agent_id, now_iso()],
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            let t = repos
                .work
                .create_task(CreateTaskInput {
                    company_id: co.id.clone(),
                    conversation_id: None,
                    parent_task_id: None,
                    title: "Legacy task".into(),
                    brief_md: "brief".into(),
                    assignee_agent_def_id: Some(agent_id.clone()),
                    status: Some("done".into()),
                    priority: 2,
                    deadline: None,
                    deliverable_spec: None,
                })
                .unwrap();
            let c = repos
                .work
                .create_conversation(&co.id, &user.id, "Legacy conv", "vi")
                .unwrap();
            let r_task = repos
                .accounting
                .open_run(&co.id, Some(&t.id), None, &agent_id, None, None)
                .unwrap();
            let r_conv = repos
                .accounting
                .open_run(&co.id, None, Some(&c.id), &agent_id, None, None)
                .unwrap();
            let r_solo = repos
                .accounting
                .open_run(&co.id, None, None, &agent_id, None, None)
                .unwrap();

            // Simulate pre-0039 persisted rows with legacy `/chi-phi` links and remove migration marker.
            repos
                .db
                .with_conn(|conn| {
                    let ts_task = "2026-12-18T01:40:00.001Z";
                    let ts_conv = "2026-12-18T01:41:00.002Z";
                    let ts_solo = "2026-12-18T01:42:00.003Z";
                    let ts_budget = "2026-12-18T01:43:00.004Z";
                    for (dedupe, ts, kind, sev) in [
                        (format!("run:{}:terminal", r_task.id), ts_task, "agent_success", "info"),
                        (format!("run:{}:terminal", r_conv.id), ts_conv, "agent_failure", "error"),
                        (format!("run:{}:terminal", r_solo.id), ts_solo, "agent_success", "info"),
                        ("budget:daily:2026-12-18:10:80".to_string(), ts_budget, "budget_warning", "warning"),
                    ] {
                        conn.execute(
                            "INSERT INTO notification_events (company_id, dedupe_key, created_at) VALUES (?1, ?2, ?3)",
                            params![co.id, dedupe, ts],
                        )
                        .unwrap();
                        conn.execute(
                            "INSERT INTO notifications (id, company_id, user_id, type, severity, created_at, title, body, link)
                             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'T', 'B', '/chi-phi')",
                            params![new_id(), co.id, user.id, kind, sev, ts],
                        )
                        .unwrap();
                    }
                    conn.execute(
                        "DELETE FROM schema_migrations WHERE id = '0039_backfill_agent_notification_links'",
                        [],
                    )
                    .unwrap();
                    Ok(())
                })
                .unwrap();
            (co.id, user.id, t.id, c.id)
        };

        // Reopen DB to apply migration 0039 cleanly.
        {
            let repos = Repos::open(&db_path, secret).unwrap();
            let (items, _) = repos
                .notifications
                .list(&company_id, &user_id, 20, None)
                .unwrap();
            let by_ts: std::collections::HashMap<String, Option<String>> = items
                .into_iter()
                .map(|item| (item.created_at, item.link))
                .collect();
            assert_eq!(
                by_ts
                    .get("2026-12-18T01:40:00.001Z")
                    .and_then(|v| v.as_deref()),
                Some(format!("/cong-viec?task={task_id}").as_str())
            );
            assert_eq!(
                by_ts
                    .get("2026-12-18T01:41:00.002Z")
                    .and_then(|v| v.as_deref()),
                Some(format!("/trao-doi?conversation={conv_id}").as_str())
            );
            assert_eq!(by_ts.get("2026-12-18T01:42:00.003Z"), Some(&None));
            // Budget notifications must stay on `/chi-phi`.
            assert_eq!(
                by_ts
                    .get("2026-12-18T01:43:00.004Z")
                    .and_then(|v| v.as_deref()),
                Some("/chi-phi")
            );
        }

        let _ = std::fs::remove_file(&tmp);
    }
}
