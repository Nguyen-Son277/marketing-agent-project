//! Employee workforce accounts, cross-company assignments, optimistic-lock tasks,
//! progress reports, and task lifecycle events repository.

use std::collections::{BTreeMap, HashSet};

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use ma_core::{new_id, now_iso, vietnam_date, workforce_week, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::PublicUser;
use crate::repos::auth::{AuthRepo, CreateUserInput};

/// Company entry visible to a workforce actor.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceCompany {
    pub id: String,
    pub name: String,
}

/// Designer / employee account view returned to managers.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmployeeView {
    pub id: String,
    pub name: String,
    pub email: String,
    pub active: bool,
    pub approval_status: String,
    pub must_change_password: bool,
    pub company_ids: Vec<String>,
}

/// Employee task row with joined company and assignee display names.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceTask {
    pub id: String,
    pub company_id: String,
    pub company_name: String,
    pub manager_id: String,
    pub assignee_user_id: String,
    pub assignee_name: String,
    pub title: String,
    pub brief: String,
    pub kind: String,
    pub priority: i64,
    pub planned_week: String,
    pub planned_date: Option<String>,
    pub deadline: String,
    pub status: String,
    pub source: String,
    pub source_conversation_id: Option<String>,
    pub version: i64,
    pub created_at: String,
    pub updated_at: String,
    pub completed_at: Option<String>,
}

/// Paginated workforce task list response.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceList {
    pub tasks: Vec<WorkforceTask>,
    pub total: i64,
    pub page: usize,
    pub page_size: usize,
    pub counts: BTreeMap<String, i64>,
    pub overdue: i64,
}

/// Employee progress/deliverable report row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceReportView {
    pub id: String,
    pub author_id: String,
    pub author_name: String,
    pub kind: String,
    pub content: String,
    pub links: Vec<String>,
    pub created_at: String,
}

/// Workforce task audit event row.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceEventView {
    pub id: String,
    pub actor_name: String,
    pub kind: String,
    pub note: String,
    pub created_at: String,
}

/// Detailed workforce task view including reports and event history.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceDetail {
    pub task: WorkforceTask,
    pub reports: Vec<WorkforceReportView>,
    pub events: Vec<WorkforceEventView>,
}

/// Input payload for creating or editing a workforce task.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkforceTaskInput {
    pub company_id: String,
    pub assignee_user_id: String,
    pub title: String,
    pub brief: String,
    pub kind: String,
    pub priority: i64,
    pub planned_week: String,
    pub planned_date: Option<String>,
    pub deadline: String,
}

/// Filter options for listing workforce tasks.
#[derive(Debug, Clone, Default)]
pub struct WorkforceFilter {
    pub company_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub week: Option<String>,
    pub day: Option<String>,
    pub status: Option<String>,
    pub overdue: bool,
    pub page: usize,
    pub page_size: usize,
}

const TASK_SELECT: &str = "SELECT t.id, t.company_id, c.name, t.manager_id, t.assignee_user_id, u.name,
  t.title, t.brief, t.kind, t.priority, t.planned_week, t.planned_date, t.deadline, t.status,
  t.source, t.source_conversation_id, t.version, t.created_at, t.updated_at, t.completed_at
  FROM employee_tasks t
  JOIN companies c ON c.id = t.company_id
  JOIN users u ON u.id = t.assignee_user_id";

/// Repository managing `employee_profiles`, `employee_company_access`, `employee_tasks`,
/// `employee_task_reports`, and `employee_task_events`.
#[derive(Clone)]
pub struct WorkforceRepo {
    db: Database,
    auth: AuthRepo,
}

impl WorkforceRepo {
    /// Creates a new `WorkforceRepo`.
    pub fn new(db: Database, auth: AuthRepo) -> Self {
        Self { db, auth }
    }

    fn require_actor(&self, actor_id: &str) -> AppResult<PublicUser> {
        let user = self
            .auth
            .find_user_by_id(actor_id)?
            .ok_or_else(|| AppError::forbidden("Workforce access denied."))?;
        if user.approval_status != "approved" || user.must_change_password || user.is_admin {
            return Err(AppError::forbidden("Workforce access denied."));
        }
        Ok(PublicUser::from(&user))
    }

    fn require_manager(&self, actor_id: &str) -> AppResult<PublicUser> {
        let user = self.require_actor(actor_id)?;
        if user.account_type != "user" {
            return Err(AppError::forbidden("Only managers can assign workforce tasks."));
        }
        Ok(user)
    }

    fn require_managed_company(&self, actor_id: &str, company_id: &str) -> AppResult<()> {
        self.require_manager(actor_id)?;
        let member = self.auth.membership(company_id, actor_id)?;
        match member {
            Some(m) if m.role == "owner" || m.role == "admin" => Ok(()),
            _ => Err(AppError::not_found("Company not found in managed scope.")),
        }
    }

    /// Lists companies accessible to the workforce actor (manager's owner/admin companies
    /// or an employee's active granted companies).
    pub fn companies(&self, actor_id: &str) -> AppResult<Vec<WorkforceCompany>> {
        let user = self.require_actor(actor_id)?;
        if user.account_type == "user" {
            let list = self.auth.list_companies_for_user(actor_id)?;
            return Ok(list
                .into_iter()
                .filter(|c| c.role == "owner" || c.role == "admin")
                .map(|c| WorkforceCompany {
                    id: c.id,
                    name: c.name,
                })
                .collect());
        }
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.name
                       FROM employee_company_access a
                       JOIN companies c ON c.id = a.company_id
                       JOIN employee_profiles p ON p.user_id = a.user_id
                      WHERE a.user_id = ?1 AND p.active = 1
                        AND EXISTS (
                          SELECT 1 FROM memberships m
                           WHERE m.user_id = p.manager_id AND m.company_id = c.id
                             AND m.role IN ('owner','admin')
                        )
                      ORDER BY c.name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([actor_id], |r| {
                    Ok(WorkforceCompany {
                        id: r.get(0)?,
                        name: r.get(1)?,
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

    /// Lists employees managed by `actor_id`.
    pub fn employees(&self, actor_id: &str) -> AppResult<Vec<EmployeeView>> {
        self.require_manager(actor_id)?;
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT u.id, u.name, u.email, p.active, u.approval_status, u.must_change_password
                       FROM employee_profiles p
                       JOIN users u ON u.id = p.user_id
                      WHERE p.manager_id = ?1
                      ORDER BY u.name ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([actor_id], |r| {
                    Ok(EmployeeView {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        active: r.get::<_, i64>(3)? == 1,
                        approval_status: r.get(4)?,
                        must_change_password: r.get::<_, i64>(5)? == 1,
                        company_ids: Vec::new(),
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                let mut emp = r.map_err(map_sqlite_err)?;
                let mut cstmt = conn
                    .prepare("SELECT company_id FROM employee_company_access WHERE user_id = ?1")
                    .map_err(map_sqlite_err)?;
                emp.company_ids = cstmt
                    .query_map([emp.id.as_str()], |cr| cr.get::<_, String>(0))
                    .map_err(map_sqlite_err)?
                    .collect::<Result<_, _>>()
                    .map_err(map_sqlite_err)?;
                out.push(emp);
            }
            Ok(out)
        })
    }

    /// Creates a new employee user (requiring password change on first login) and binds company access.
    pub fn create_employee(
        &self,
        actor_id: &str,
        name: &str,
        email: &str,
        password: &str,
        company_ids: &[String],
    ) -> AppResult<EmployeeView> {
        self.require_manager(actor_id)?;
        for cid in company_ids {
            self.require_managed_company(actor_id, cid)?;
        }
        let user = self.auth.create_user(CreateUserInput {
            email: email.to_string(),
            password: password.to_string(),
            name: name.to_string(),
            is_admin: false,
            approval_status: "pending".to_string(),
            account_type: "employee".to_string(),
            must_change_password: true,
        })?;
        let now = now_iso();
        let unique_cids: HashSet<&str> = company_ids.iter().map(String::as_str).collect();
        self.db.transaction(|conn| {
            conn.execute(
                "INSERT INTO employee_profiles (user_id, manager_id, role, active, created_at)
                 VALUES (?1, ?2, 'designer', 1, ?3)",
                params![user.id, actor_id, now],
            )
            .map_err(map_sqlite_err)?;
            for cid in unique_cids {
                conn.execute(
                    "INSERT INTO employee_company_access (user_id, company_id) VALUES (?1, ?2)",
                    params![user.id, cid],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.employees(actor_id)?
            .into_iter()
            .find(|e| e.id == user.id)
            .ok_or_else(|| AppError::internal("Created employee not found."))
    }

    /// Updates an employee's active state and company access grants, revoking sessions on change.
    pub fn update_employee(
        &self,
        actor_id: &str,
        employee_id: &str,
        company_ids: &[String],
        active: bool,
        confirm_removal: bool,
    ) -> AppResult<EmployeeView> {
        if !self.employees(actor_id)?.iter().any(|e| e.id == employee_id) {
            return Err(AppError::not_found("Employee not found."));
        }
        for cid in company_ids {
            self.require_managed_company(actor_id, cid)?;
        }
        let pending_companies: Vec<String> = self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT company_id FROM employee_tasks
                      WHERE assignee_user_id = ?1 AND status IN ('assigned','in_progress','review')",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([employee_id], |r| r.get::<_, String>(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;
            Ok(rows)
        })?;

        if !confirm_removal
            && pending_companies
                .iter()
                .any(|cid| !active || !company_ids.contains(cid))
        {
            return Err(AppError::conflict(
                "Employee has open tasks in revoked companies; confirmation is required.",
            ));
        }

        let unique_cids: HashSet<&str> = company_ids.iter().map(String::as_str).collect();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE employee_profiles SET active = ?1 WHERE user_id = ?2",
                params![if active { 1 } else { 0 }, employee_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM employee_company_access WHERE user_id = ?1",
                [employee_id],
            )
            .map_err(map_sqlite_err)?;
            for cid in unique_cids {
                conn.execute(
                    "INSERT INTO employee_company_access (user_id, company_id) VALUES (?1, ?2)",
                    params![employee_id, cid],
                )
                .map_err(map_sqlite_err)?;
            }
            conn.execute("DELETE FROM auth_sessions WHERE user_id = ?1", [employee_id])
                .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        self.employees(actor_id)?
            .into_iter()
            .find(|e| e.id == employee_id)
            .ok_or_else(|| AppError::not_found("Employee not found."))
    }

    fn scope_sql(&self, actor_id: &str) -> AppResult<&'static str> {
        let user = self.require_actor(actor_id)?;
        if user.account_type == "employee" {
            Ok("t.assignee_user_id = ?1 AND t.status <> 'draft' AND EXISTS (
                  SELECT 1 FROM employee_profiles ep
                    JOIN employee_company_access ea ON ea.user_id = ep.user_id
                   WHERE ep.user_id = ?1 AND ep.active = 1 AND ea.company_id = t.company_id
                     AND EXISTS (
                       SELECT 1 FROM memberships m
                        WHERE m.user_id = ep.manager_id AND m.company_id = t.company_id
                          AND m.role IN ('owner','admin')
                     )
                )")
        } else {
            Ok("t.manager_id = ?1 AND EXISTS (
                  SELECT 1 FROM memberships m
                   WHERE m.user_id = ?1 AND m.company_id = t.company_id
                     AND m.role IN ('owner','admin')
                )")
        }
    }

    /// Loads a single workforce task visible to `actor_id`.
    pub fn find_task(&self, actor_id: &str, id: &str) -> AppResult<WorkforceTask> {
        let scope = self.scope_sql(actor_id)?;
        let sql = format!("{TASK_SELECT} WHERE t.id = ?2 AND ({scope})");
        self.db.with_conn(|conn| {
            conn.query_row(&sql, params![actor_id, id], row_to_wf_task)
                .optional()
                .map_err(map_sqlite_err)?
                .ok_or_else(|| AppError::not_found("Workforce task not found."))
        })
    }

    /// Lists paginated workforce tasks with status counts and overdue count.
    pub fn list_tasks(&self, actor_id: &str, filter: &WorkforceFilter) -> AppResult<WorkforceList> {
        let scope = self.scope_sql(actor_id)?;
        let page = filter.page.max(1);
        let page_size = if filter.page_size == 0 {
            25
        } else {
            filter.page_size.clamp(1, 100)
        };
        let now = now_iso();
        let cur_week = workforce_week(&vietnam_date());

        let mut parts = vec![format!("({scope})")];
        let mut vals: Vec<rusqlite::types::Value> =
            vec![rusqlite::types::Value::Text(actor_id.to_string())];

        if let Some(ref cid) = filter.company_id {
            if !cid.is_empty() {
                vals.push(rusqlite::types::Value::Text(cid.clone()));
                parts.push(format!("t.company_id = ?{}", vals.len()));
            }
        }
        if let Some(ref aid) = filter.assignee_user_id {
            if !aid.is_empty() {
                vals.push(rusqlite::types::Value::Text(aid.clone()));
                parts.push(format!("t.assignee_user_id = ?{}", vals.len()));
            }
        }
        if filter.overdue {
            vals.push(rusqlite::types::Value::Text(now.clone()));
            let now_idx = vals.len();
            vals.push(rusqlite::types::Value::Text(cur_week));
            let wk_idx = vals.len();
            parts.push(format!(
                "(t.deadline < ?{now_idx} OR t.planned_week < ?{wk_idx}) AND t.status IN ('assigned','in_progress','review')"
            ));
        } else if let Some(ref wk) = filter.week {
            if !wk.is_empty() {
                vals.push(rusqlite::types::Value::Text(wk.clone()));
                parts.push(format!("t.planned_week = ?{}", vals.len()));
            }
        }
        if let Some(ref day) = filter.day {
            if !day.is_empty() {
                vals.push(rusqlite::types::Value::Text(day.clone()));
                parts.push(format!("t.planned_date = ?{}", vals.len()));
            }
        }

        let base_where = parts.join(" AND ");
        let mut counts = BTreeMap::new();
        for st in ["draft", "assigned", "in_progress", "review", "done", "cancelled"] {
            counts.insert(st.to_string(), 0);
        }

        self.db.with_conn(|conn| {
            let group_sql = format!(
                "SELECT t.status, COUNT(*) FROM employee_tasks t WHERE {base_where} GROUP BY t.status"
            );
            let mut gstmt = conn.prepare(&group_sql).map_err(map_sqlite_err)?;
            let grows = gstmt
                .query_map(rusqlite::params_from_iter(vals.iter().cloned()), |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(map_sqlite_err)?;
            for gr in grows {
                let (st, n) = gr.map_err(map_sqlite_err)?;
                counts.insert(st, n);
            }

            let mut overdue_vals = vals.clone();
            overdue_vals.push(rusqlite::types::Value::Text(now.clone()));
            let overdue_sql = format!(
                "SELECT COUNT(*) FROM employee_tasks t WHERE {base_where} AND t.deadline < ?{} AND t.status IN ('assigned','in_progress','review')",
                overdue_vals.len()
            );
            let overdue: i64 = conn
                .query_row(
                    &overdue_sql,
                    rusqlite::params_from_iter(overdue_vals),
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;

            let mut final_parts = parts;
            let mut final_vals = vals;
            if let Some(ref st) = filter.status {
                if !st.is_empty() {
                    final_vals.push(rusqlite::types::Value::Text(st.clone()));
                    final_parts.push(format!("t.status = ?{}", final_vals.len()));
                }
            }
            let final_where = final_parts.join(" AND ");

            let count_sql = format!("SELECT COUNT(*) FROM employee_tasks t WHERE {final_where}");
            let total: i64 = conn
                .query_row(
                    &count_sql,
                    rusqlite::params_from_iter(final_vals.iter().cloned()),
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;

            final_vals.push(rusqlite::types::Value::Integer(page_size as i64));
            let lim_idx = final_vals.len();
            final_vals.push(rusqlite::types::Value::Integer(((page - 1) * page_size) as i64));
            let off_idx = final_vals.len();
            let list_sql = format!(
                "{TASK_SELECT} WHERE {final_where} ORDER BY t.deadline ASC, t.id ASC LIMIT ?{lim_idx} OFFSET ?{off_idx}"
            );
            let mut lstmt = conn.prepare(&list_sql).map_err(map_sqlite_err)?;
            let rows = lstmt
                .query_map(rusqlite::params_from_iter(final_vals), row_to_wf_task)
                .map_err(map_sqlite_err)?;
            let mut tasks = Vec::new();
            for r in rows {
                tasks.push(r.map_err(map_sqlite_err)?);
            }

            Ok(WorkforceList {
                tasks,
                total,
                page,
                page_size,
                counts,
                overdue,
            })
        })
    }

    fn validate_assignee(&self, actor_id: &str, company_id: &str, assignee_id: &str) -> AppResult<()> {
        self.require_managed_company(actor_id, company_id)?;
        let emp = self
            .employees(actor_id)?
            .into_iter()
            .find(|e| e.id == assignee_id);
        match emp {
            Some(e) if e.active && e.company_ids.iter().any(|c| c == company_id) => Ok(()),
            _ => Err(AppError::forbidden(
                "Employee is inactive or does not have access to this company.",
            )),
        }
    }

    /// Creates a new workforce task (draft or immediately assigned).
    pub fn create_task(
        &self,
        actor_id: &str,
        input: &WorkforceTaskInput,
        draft: bool,
        source: &str,
        conversation_id: Option<&str>,
        idempotency_key: Option<&str>,
    ) -> AppResult<WorkforceTask> {
        self.validate_assignee(actor_id, &input.company_id, &input.assignee_user_id)?;
        if let Some(key) = idempotency_key {
            let existing: Option<String> = self.db.with_conn(|conn| {
                conn.query_row(
                    "SELECT id FROM employee_tasks WHERE idempotency_key = ?1",
                    [key],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)
            })?;
            if let Some(old_id) = existing {
                return self.find_task(actor_id, &old_id);
            }
        }
        let id = new_id();
        let now = now_iso();
        let status = if draft { "draft" } else { "assigned" };
        let event_kind = if draft { "draft" } else { "assign" };
        self.db.transaction(|conn| {
            conn.execute(
                "INSERT INTO employee_tasks
                   (id, company_id, manager_id, assignee_user_id, title, brief, kind, priority,
                    planned_week, planned_date, deadline, status, source, source_conversation_id,
                    idempotency_key, version, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, 1, ?16, ?16)",
                params![
                    id,
                    input.company_id,
                    actor_id,
                    input.assignee_user_id,
                    input.title,
                    input.brief,
                    input.kind,
                    input.priority,
                    input.planned_week,
                    input.planned_date,
                    input.deadline,
                    status,
                    source,
                    conversation_id,
                    idempotency_key,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO employee_task_events (id, task_id, actor_id, kind, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, '', ?5)",
                params![new_id(), id, actor_id, event_kind, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_task(actor_id, &id)
    }

    /// Loads task detail including submitted reports and lifecycle events.
    pub fn detail(&self, actor_id: &str, id: &str) -> AppResult<WorkforceDetail> {
        let task = self.find_task(actor_id, id)?;
        let (reports, events) = self.db.with_conn(|conn| {
            let mut rstmt = conn
                .prepare(
                    "SELECT r.id, r.author_id, u.name, r.kind, r.content, r.links_json, r.created_at
                       FROM employee_task_reports r
                       JOIN users u ON u.id = r.author_id
                      WHERE r.task_id = ?1 ORDER BY r.created_at ASC, r.id ASC",
                )
                .map_err(map_sqlite_err)?;
            let reports = rstmt
                .query_map([id], |r| {
                    let links_json: String = r.get(5)?;
                    let links: Vec<String> = serde_json::from_str(&links_json).unwrap_or_default();
                    Ok(WorkforceReportView {
                        id: r.get(0)?,
                        author_id: r.get(1)?,
                        author_name: r.get(2)?,
                        kind: r.get(3)?,
                        content: r.get(4)?,
                        links,
                        created_at: r.get(6)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;

            let mut estmt = conn
                .prepare(
                    "SELECT e.id, u.name, e.kind, e.note, e.created_at
                       FROM employee_task_events e
                       JOIN users u ON u.id = e.actor_id
                      WHERE e.task_id = ?1 ORDER BY e.created_at ASC, e.id ASC",
                )
                .map_err(map_sqlite_err)?;
            let events = estmt
                .query_map([id], |r| {
                    Ok(WorkforceEventView {
                        id: r.get(0)?,
                        actor_name: r.get(1)?,
                        kind: r.get(2)?,
                        note: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                })
                .map_err(map_sqlite_err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(map_sqlite_err)?;

            Ok((reports, events))
        })?;
        Ok(WorkforceDetail {
            task,
            reports,
            events,
        })
    }

    /// Updates a task using optimistic concurrency (`version`).
    pub fn update_task(
        &self,
        actor_id: &str,
        id: &str,
        version: i64,
        input: &WorkforceTaskInput,
    ) -> AppResult<WorkforceTask> {
        self.require_manager(actor_id)?;
        let old = self.find_task(actor_id, id)?;
        if input.company_id != old.company_id {
            return Err(AppError::conflict("Cannot change company of an existing task."));
        }
        if matches!(old.status.as_str(), "done" | "cancelled" | "review") {
            return Err(AppError::conflict(
                "Task must be reopened or returned for changes before editing.",
            ));
        }
        self.validate_assignee(actor_id, &input.company_id, &input.assignee_user_id)?;
        let next_status = if input.assignee_user_id != old.assignee_user_id && old.status != "draft"
        {
            "assigned"
        } else {
            old.status.as_str()
        };
        let now = now_iso();
        self.db.transaction(|conn| {
            let changed = conn
                .execute(
                    "UPDATE employee_tasks
                        SET assignee_user_id = ?1, title = ?2, brief = ?3, kind = ?4, priority = ?5,
                            planned_week = ?6, planned_date = ?7, deadline = ?8, status = ?9,
                            version = version + 1, updated_at = ?10
                      WHERE id = ?11 AND version = ?12",
                    params![
                        input.assignee_user_id,
                        input.title,
                        input.brief,
                        input.kind,
                        input.priority,
                        input.planned_week,
                        input.planned_date,
                        input.deadline,
                        next_status,
                        now,
                        id,
                        version
                    ],
                )
                .map_err(map_sqlite_err)?;
            if changed != 1 {
                return Err(AppError::conflict(
                    "Task has been modified concurrently. Reload before saving.",
                ));
            }
            conn.execute(
                "INSERT INTO employee_task_events (id, task_id, actor_id, kind, note, created_at)
                 VALUES (?1, ?2, ?3, 'edit', '', ?4)",
                params![new_id(), id, actor_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_task(actor_id, id)
    }

    /// Executes a state transition (`assign`, `start`, `approve`, `request_changes`, `reopen`, `cancel`).
    pub fn perform_action(
        &self,
        actor_id: &str,
        id: &str,
        version: i64,
        action: &str,
        note: &str,
    ) -> AppResult<WorkforceTask> {
        let user = self.require_actor(actor_id)?;
        let task = self.find_task(actor_id, id)?;
        let employee_only = action == "start";
        if (employee_only && user.account_type != "employee")
            || (!employee_only && user.account_type != "user")
        {
            return Err(AppError::forbidden("Action not permitted for this account type."));
        }
        let next_status = match action {
            "assign" => {
                if task.status != "draft" {
                    return Err(AppError::conflict("Only draft tasks can be assigned."));
                }
                self.validate_assignee(actor_id, &task.company_id, &task.assignee_user_id)?;
                "assigned"
            }
            "start" => {
                if task.status != "assigned" {
                    return Err(AppError::conflict("Task is not in assigned state."));
                }
                "in_progress"
            }
            "approve" => {
                if task.status != "review" {
                    return Err(AppError::conflict("Only tasks in review can be approved."));
                }
                "done"
            }
            "request_changes" => {
                if task.status != "review" || note.trim().is_empty() {
                    return Err(AppError::conflict(
                        "Requesting changes requires a reason and review state.",
                    ));
                }
                "in_progress"
            }
            "reopen" => {
                if task.status != "done" || note.trim().is_empty() {
                    return Err(AppError::conflict(
                        "Reopening a completed task requires a reason.",
                    ));
                }
                "in_progress"
            }
            "cancel" => {
                if task.status == "cancelled" {
                    return Err(AppError::conflict("Task is already cancelled."));
                }
                "cancelled"
            }
            other => return Err(AppError::validation(format!("Unknown action '{other}'."))),
        };
        let now = now_iso();
        let completed_at = if next_status == "done" {
            Some(now.clone())
        } else {
            None
        };

        self.db.transaction(|conn| {
            let changed = conn
                .execute(
                    "UPDATE employee_tasks
                        SET status = ?1, completed_at = ?2, version = version + 1, updated_at = ?3
                      WHERE id = ?4 AND version = ?5",
                    params![next_status, completed_at, now, id, version],
                )
                .map_err(map_sqlite_err)?;
            if changed != 1 {
                return Err(AppError::conflict("Task version conflict."));
            }
            conn.execute(
                "INSERT INTO employee_task_events (id, task_id, actor_id, kind, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![new_id(), id, actor_id, action, note, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_task(actor_id, id)
    }

    /// Submits an employee progress, blocker, or completion report on an assigned task.
    pub fn add_report(
        &self,
        actor_id: &str,
        id: &str,
        version: i64,
        kind: &str,
        content: &str,
        links: &[String],
    ) -> AppResult<WorkforceDetail> {
        let user = self.require_actor(actor_id)?;
        let task = self.find_task(actor_id, id)?;
        if user.account_type != "employee" {
            return Err(AppError::forbidden("Only employees can submit task reports."));
        }
        if task.status != "assigned" && task.status != "in_progress" {
            return Err(AppError::conflict(
                "Task must be assigned or in progress to submit a report.",
            ));
        }
        let next_status = if kind == "submit" {
            "review"
        } else {
            "in_progress"
        };
        let links_json = serde_json::to_string(links).unwrap_or_else(|_| "[]".to_string());
        let now = now_iso();
        self.db.transaction(|conn| {
            let changed = conn
                .execute(
                    "UPDATE employee_tasks SET status = ?1, version = version + 1, updated_at = ?2
                      WHERE id = ?3 AND version = ?4",
                    params![next_status, now, id, version],
                )
                .map_err(map_sqlite_err)?;
            if changed != 1 {
                return Err(AppError::conflict("Task version conflict."));
            }
            conn.execute(
                "INSERT INTO employee_task_reports (id, task_id, author_id, kind, content, links_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![new_id(), id, actor_id, kind, content, links_json, now],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "INSERT INTO employee_task_events (id, task_id, actor_id, kind, note, created_at)
                 VALUES (?1, ?2, ?3, ?4, '', ?5)",
                params![new_id(), id, actor_id, kind, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.detail(actor_id, id)
    }

    /// Lists draft employee task IDs created from a conversation with a matching idempotency prefix.
    pub fn list_draft_ids_by_prefix(
        &self,
        conversation_id: &str,
        prefix: &str,
    ) -> AppResult<Vec<String>> {
        let like_pattern = format!("{prefix}%");
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id FROM employee_tasks
                      WHERE source_conversation_id = ?1 AND idempotency_key LIKE ?2
                      ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![conversation_id, like_pattern], |r| r.get(0))
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }
}

fn row_to_wf_task(r: &rusqlite::Row<'_>) -> rusqlite::Result<WorkforceTask> {
    Ok(WorkforceTask {
        id: r.get(0)?,
        company_id: r.get(1)?,
        company_name: r.get(2)?,
        manager_id: r.get(3)?,
        assignee_user_id: r.get(4)?,
        assignee_name: r.get(5)?,
        title: r.get(6)?,
        brief: r.get(7)?,
        kind: r.get(8)?,
        priority: r.get(9)?,
        planned_week: r.get(10)?,
        planned_date: r.get(11)?,
        deadline: r.get(12)?,
        status: r.get(13)?,
        source: r.get(14)?,
        source_conversation_id: r.get(15)?,
        version: r.get(16)?,
        created_at: r.get(17)?,
        updated_at: r.get(18)?,
        completed_at: r.get(19)?,
    })
}
