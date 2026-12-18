//! Conversations, messages, specialist tasks, task DAG dependencies, artifacts, and agent messages.

use std::collections::BTreeMap;

use rusqlite::{params, OptionalExtension};
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::{
    AgentMessageRecord, ArtifactRecord, ConversationRecord, MessageRecord, TaskEventRecord,
    TaskRecord,
};

/// Input for appending a message to a conversation.
#[derive(Debug, Clone)]
pub struct AddMessageInput {
    pub conversation_id: String,
    pub company_id: String,
    pub role: String,
    pub author_kind: String,
    pub author_agent: Option<String>,
    pub content_md: String,
    pub meta: Option<Value>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
}

/// Input for creating a specialist task.
#[derive(Debug, Clone)]
pub struct CreateTaskInput {
    pub company_id: String,
    pub conversation_id: Option<String>,
    pub parent_task_id: Option<String>,
    pub title: String,
    pub brief_md: String,
    pub assignee_agent_def_id: Option<String>,
    pub status: Option<String>,
    pub priority: i64,
    pub deadline: Option<String>,
    pub deliverable_spec: Option<String>,
}

/// Partial update patch for a task.
#[derive(Debug, Clone, Default)]
pub struct UpdateTaskPatch {
    pub status: Option<String>,
    pub result_md: Option<Option<String>>,
    pub assignee_agent_def_id: Option<Option<String>>,
    pub increment_revision: bool,
}

/// Repository managing `conversations`, `messages`, `tasks`, `task_deps`, `task_events`,
/// `artifacts`, and `agent_messages`.
#[derive(Clone)]
pub struct WorkRepo {
    db: Database,
}

impl WorkRepo {
    /// Creates a new `WorkRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /* ------------------------------------------------------- conversations */

    /// Creates a new conversation in the `'intake'` phase.
    pub fn create_conversation(
        &self,
        company_id: &str,
        user_id: &str,
        title: &str,
        language: &str,
    ) -> AppResult<ConversationRecord> {
        let id = new_id();
        let now = now_iso();
        let lang = if language == "en" { "en" } else { "vi" };
        let clean_title = if title.trim().is_empty() {
            if lang == "en" {
                "New conversation"
            } else {
                "Cuộc trao đổi mới"
            }
        } else {
            title.trim()
        };
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO conversations (id, company_id, user_id, title, phase, brief_json, language, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'intake', NULL, ?5, ?6, ?6)",
                params![id, company_id, user_id, clean_title, lang, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_conversation(company_id, &id)?
            .ok_or_else(|| AppError::internal("Created conversation not found."))
    }

    /// Resolves the owning `company_id` for a conversation ID (used by membership middleware).
    pub fn conversation_company_id(&self, conversation_id: &str) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT company_id FROM conversations WHERE id = ?1",
                [conversation_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds a conversation scoped to `company_id`.
    pub fn find_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<Option<ConversationRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, user_id, title, phase, brief_json, language, created_at, updated_at
                   FROM conversations WHERE company_id = ?1 AND id = ?2",
                params![company_id, conversation_id],
                row_to_conversation,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists conversations for a company ordered by most recently updated.
    pub fn list_conversations(
        &self,
        company_id: &str,
        limit: usize,
    ) -> AppResult<Vec<ConversationRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, user_id, title, phase, brief_json, language, created_at, updated_at
                       FROM conversations WHERE company_id = ?1
                      ORDER BY updated_at DESC, id DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], row_to_conversation)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Updates conversation title, phase, brief JSON, or language.
    pub fn update_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
        title: Option<&str>,
        phase: Option<&str>,
        brief_json: Option<Option<&str>>,
        language: Option<&str>,
    ) -> AppResult<ConversationRecord> {
        let cur = self
            .find_conversation(company_id, conversation_id)?
            .ok_or_else(|| AppError::not_found("Conversation not found."))?;
        let next_title = title.map(str::to_string).unwrap_or(cur.title);
        let next_phase = phase.map(str::to_string).unwrap_or(cur.phase);
        let next_brief = match brief_json {
            Some(opt) => opt.map(str::to_string),
            None => cur.brief_json,
        };
        let next_lang = language.map(str::to_string).unwrap_or(cur.language);
        let now = now_iso();

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE conversations
                    SET title = ?1, phase = ?2, brief_json = ?3, language = ?4, updated_at = ?5
                  WHERE company_id = ?6 AND id = ?7",
                params![
                    next_title,
                    next_phase,
                    next_brief,
                    next_lang,
                    now,
                    company_id,
                    conversation_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_conversation(company_id, conversation_id)?
            .ok_or_else(|| AppError::not_found("Conversation not found."))
    }

    /// Deletes a conversation, optionally detaching tasks instead of cascading deletion.
    pub fn delete_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
        delete_tasks: bool,
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            if !delete_tasks {
                conn.execute(
                    "UPDATE tasks SET conversation_id = NULL WHERE company_id = ?1 AND conversation_id = ?2",
                    params![company_id, conversation_id],
                )
                .map_err(map_sqlite_err)?;
            }
            let changed = conn
                .execute(
                    "DELETE FROM conversations WHERE company_id = ?1 AND id = ?2",
                    params![company_id, conversation_id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Conversation not found."));
            }
            Ok(())
        })
    }

    /// Removes unstarted planned tasks (`draft` or `assigned` with no recorded output)
    /// belonging to `(company_id, conversation_id)` so re-planning replaces them cleanly
    /// without duplicating rows or touching tasks that already ran.
    pub fn delete_unstarted_tasks_for_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<usize> {
        self.db.with_conn(|conn| {
            let deleted = conn
                .execute(
                    "DELETE FROM tasks
                      WHERE company_id = ?1
                        AND conversation_id = ?2
                        AND status IN ('draft', 'assigned')
                        AND (result_md IS NULL OR TRIM(result_md) = '')",
                    params![company_id, conversation_id],
                )
                .map_err(map_sqlite_err)?;
            Ok(deleted)
        })
    }

    /* ------------------------------------------------------------ messages */

    /// Appends a message to a conversation and bumps `conversations.updated_at`.
    pub fn add_message(&self, input: AddMessageInput) -> AppResult<MessageRecord> {
        let id = new_id();
        let now = now_iso();
        let meta_json = input.meta.map(|v| v.to_string());
        self.db.transaction(|conn| {
            conn.execute(
                "INSERT INTO messages
                   (id, conversation_id, company_id, role, author_kind, author_agent,
                    content_md, meta_json, tokens_in, tokens_out, cost_usd, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
                params![
                    id,
                    input.conversation_id,
                    input.company_id,
                    input.role,
                    input.author_kind,
                    input.author_agent,
                    input.content_md,
                    meta_json,
                    input.tokens_in,
                    input.tokens_out,
                    input.cost_usd,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "UPDATE conversations SET updated_at = ?1 WHERE id = ?2 AND company_id = ?3",
                params![now, input.conversation_id, input.company_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        Ok(MessageRecord {
            id,
            conversation_id: input.conversation_id,
            company_id: input.company_id,
            role: input.role,
            author_kind: input.author_kind,
            author_agent: input.author_agent,
            content_md: input.content_md,
            meta_json,
            tokens_in: input.tokens_in,
            tokens_out: input.tokens_out,
            cost_usd: input.cost_usd,
            created_at: now,
        })
    }

    /// Lists all messages of a conversation in chronological order.
    pub fn list_messages(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<Vec<MessageRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, conversation_id, company_id, role, author_kind, author_agent,
                            content_md, meta_json, tokens_in, tokens_out, cost_usd, created_at
                       FROM messages
                      WHERE company_id = ?1 AND conversation_id = ?2
                      ORDER BY created_at ASC, rowid ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, conversation_id], |r| {
                    Ok(MessageRecord {
                        id: r.get(0)?,
                        conversation_id: r.get(1)?,
                        company_id: r.get(2)?,
                        role: r.get(3)?,
                        author_kind: r.get(4)?,
                        author_agent: r.get(5)?,
                        content_md: r.get(6)?,
                        meta_json: r.get(7)?,
                        tokens_in: r.get(8)?,
                        tokens_out: r.get(9)?,
                        cost_usd: r.get(10)?,
                        created_at: r.get(11)?,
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

    /* --------------------------------------------------------------- tasks */

    /// Resolves the owning `company_id` for a task ID.
    pub fn task_company_id(&self, task_id: &str) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT company_id FROM tasks WHERE id = ?1",
                [task_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Creates a specialist task row.
    pub fn create_task(&self, input: CreateTaskInput) -> AppResult<TaskRecord> {
        let id = new_id();
        let now = now_iso();
        let status = input.status.unwrap_or_else(|| "draft".to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO tasks
                   (id, company_id, conversation_id, parent_task_id, title, brief_md,
                    assignee_agent_def_id, status, priority, deadline, result_md,
                    deliverable_spec, revision_count, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, ?11, 0, ?12, ?12)",
                params![
                    id,
                    input.company_id,
                    input.conversation_id,
                    input.parent_task_id,
                    input.title,
                    input.brief_md,
                    input.assignee_agent_def_id,
                    status,
                    input.priority,
                    input.deadline,
                    input.deliverable_spec,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_task(&input.company_id, &id)?
            .ok_or_else(|| AppError::internal("Created task not found."))
    }

    /// Adds a DAG dependency edge (`task_id` depends on `depends_on_task_id`).
    pub fn add_task_dep(&self, task_id: &str, depends_on_task_id: &str) -> AppResult<()> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT OR IGNORE INTO task_deps (task_id, depends_on_task_id) VALUES (?1, ?2)",
                params![task_id, depends_on_task_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Lists dependency IDs (`dependsOn`) and reverse dependents (`blocks`) scoped to `company_id`.
    pub fn list_task_edges_scoped(
        &self,
        company_id: &str,
        task_id: &str,
    ) -> AppResult<(Vec<String>, Vec<String>)> {
        self.db.with_conn(|conn| {
            let mut dep_stmt = conn
                .prepare(
                    "SELECT d.depends_on_task_id
                       FROM task_deps d
                       JOIN tasks t ON t.id = d.task_id
                       JOIN tasks src ON src.id = d.depends_on_task_id
                      WHERE d.task_id = ?1 AND t.company_id = ?2 AND src.company_id = ?2",
                )
                .map_err(map_sqlite_err)?;
            let deps: Vec<String> = dep_stmt
                .query_map(params![task_id, company_id], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;

            let mut blk_stmt = conn
                .prepare(
                    "SELECT d.task_id
                       FROM task_deps d
                       JOIN tasks src ON src.id = d.depends_on_task_id
                       JOIN tasks dst ON dst.id = d.task_id
                      WHERE d.depends_on_task_id = ?1 AND src.company_id = ?2 AND dst.company_id = ?2",
                )
                .map_err(map_sqlite_err)?;
            let blocks: Vec<String> = blk_stmt
                .query_map(params![task_id, company_id], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;

            Ok((deps, blocks))
        })
    }

    /// Lists dependency IDs for a task (`dependsOn`) and reverse dependents (`blocks`).
    pub fn task_edges(&self, task_id: &str) -> AppResult<(Vec<String>, Vec<String>)> {
        self.db.with_conn(|conn| {
            let mut dep_stmt = conn
                .prepare("SELECT depends_on_task_id FROM task_deps WHERE task_id = ?1")
                .map_err(map_sqlite_err)?;
            let deps: Vec<String> = dep_stmt
                .query_map([task_id], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;

            let mut blk_stmt = conn
                .prepare("SELECT task_id FROM task_deps WHERE depends_on_task_id = ?1")
                .map_err(map_sqlite_err)?;
            let blocks: Vec<String> = blk_stmt
                .query_map([task_id], |r| r.get(0))
                .map_err(map_sqlite_err)?
                .collect::<Result<_, _>>()
                .map_err(map_sqlite_err)?;

            Ok((deps, blocks))
        })
    }

    /// Finds a task scoped to `company_id`.
    pub fn find_task(&self, company_id: &str, task_id: &str) -> AppResult<Option<TaskRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, conversation_id, parent_task_id, title, brief_md,
                        assignee_agent_def_id, status, priority, deadline, result_md,
                        deliverable_spec, revision_count, created_at, updated_at
                   FROM tasks WHERE company_id = ?1 AND id = ?2",
                params![company_id, task_id],
                row_to_task,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists tasks for a company with optional status, conversation, and limit filters.
    pub fn list_tasks(
        &self,
        company_id: &str,
        status: Option<&str>,
        conversation_id: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<TaskRecord>> {
        self.db.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, company_id, conversation_id, parent_task_id, title, brief_md,
                        assignee_agent_def_id, status, priority, deadline, result_md,
                        deliverable_spec, revision_count, created_at, updated_at
                   FROM tasks WHERE company_id = ?1",
            );
            let mut vals: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(company_id.to_string())];
            if let Some(st) = status.filter(|s| !s.is_empty()) {
                vals.push(rusqlite::types::Value::Text(st.to_string()));
                sql.push_str(&format!(" AND status = ?{}", vals.len()));
            }
            if let Some(cid) = conversation_id.filter(|s| !s.is_empty()) {
                vals.push(rusqlite::types::Value::Text(cid.to_string()));
                sql.push_str(&format!(" AND conversation_id = ?{}", vals.len()));
            }
            vals.push(rusqlite::types::Value::Integer(limit.clamp(1, 500) as i64));
            sql.push_str(&format!(
                " ORDER BY created_at ASC, id ASC LIMIT ?{}",
                vals.len()
            ));

            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(vals), row_to_task)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Counts tasks grouped by status for a company.
    pub fn count_tasks_by_status(&self, company_id: &str) -> AppResult<BTreeMap<String, i64>> {
        let mut map = BTreeMap::new();
        for status in [
            "draft",
            "assigned",
            "in_progress",
            "blocked",
            "review",
            "done",
            "failed",
            "cancelled",
        ] {
            map.insert(status.to_string(), 0);
        }
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT status, COUNT(*) FROM tasks WHERE company_id = ?1 GROUP BY status")
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(map_sqlite_err)?;
            for r in rows {
                let (st, count) = r.map_err(map_sqlite_err)?;
                map.insert(st, count);
            }
            Ok(map)
        })
    }

    /// Applies partial updates to a task row.
    pub fn update_task(
        &self,
        task_id: &str,
        company_id: &str,
        patch: UpdateTaskPatch,
    ) -> AppResult<TaskRecord> {
        let cur = self
            .find_task(company_id, task_id)?
            .ok_or_else(|| AppError::not_found("Task not found."))?;
        let status = patch.status.unwrap_or(cur.status);
        let result_md = patch.result_md.unwrap_or(cur.result_md);
        let assignee = patch
            .assignee_agent_def_id
            .unwrap_or(cur.assignee_agent_def_id);
        let revision = if patch.increment_revision {
            cur.revision_count + 1
        } else {
            cur.revision_count
        };
        let now = now_iso();

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE tasks
                    SET status = ?1, result_md = ?2, assignee_agent_def_id = ?3,
                        revision_count = ?4, updated_at = ?5
                  WHERE id = ?6 AND company_id = ?7",
                params![status, result_md, assignee, revision, now, task_id, company_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_task(company_id, task_id)?
            .ok_or_else(|| AppError::not_found("Task not found."))
    }

    /// Appends a lifecycle event to `task_events`.
    pub fn add_task_event(
        &self,
        task_id: &str,
        company_id: &str,
        kind: &str,
        payload: Option<Value>,
    ) -> AppResult<TaskEventRecord> {
        let id = new_id();
        let now = now_iso();
        let payload_json = payload.map(|v| v.to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO task_events (id, task_id, company_id, kind, payload_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![id, task_id, company_id, kind, payload_json, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(TaskEventRecord {
                id,
                task_id: task_id.to_string(),
                company_id: company_id.to_string(),
                kind: kind.to_string(),
                payload_json,
                created_at: now,
            })
        })
    }

    /// Lists lifecycle events for a task.
    pub fn list_task_events(
        &self,
        company_id: &str,
        task_id: &str,
    ) -> AppResult<Vec<TaskEventRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, task_id, company_id, kind, payload_json, created_at
                       FROM task_events WHERE company_id = ?1 AND task_id = ?2
                      ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, task_id], |r| {
                    Ok(TaskEventRecord {
                        id: r.get(0)?,
                        task_id: r.get(1)?,
                        company_id: r.get(2)?,
                        kind: r.get(3)?,
                        payload_json: r.get(4)?,
                        created_at: r.get(5)?,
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

    /* ----------------------------------------------------------- artifacts */

    /// Resolves the owning `company_id` for an artifact ID.
    pub fn artifact_company_id(&self, artifact_id: &str) -> AppResult<Option<String>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT company_id FROM artifacts WHERE id = ?1",
                [artifact_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Persists a deliverable artifact row.
    #[allow(clippy::too_many_arguments)]
    pub fn add_artifact(
        &self,
        company_id: &str,
        task_id: Option<&str>,
        name: &str,
        kind: &str,
        content: Option<&str>,
        path: Option<&str>,
        meta: Option<Value>,
    ) -> AppResult<ArtifactRecord> {
        let id = new_id();
        let now = now_iso();
        let meta_json = meta.map(|v| v.to_string());
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO artifacts (id, company_id, task_id, name, kind, content, path, meta_json, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![id, company_id, task_id, name, kind, content, path, meta_json, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(ArtifactRecord {
                id,
                company_id: company_id.to_string(),
                task_id: task_id.map(str::to_string),
                name: name.to_string(),
                kind: kind.to_string(),
                content: content.map(str::to_string),
                path: path.map(str::to_string),
                meta_json,
                created_at: now,
            })
        })
    }

    /// Finds an artifact scoped to `company_id`.
    pub fn find_artifact(
        &self,
        company_id: &str,
        artifact_id: &str,
    ) -> AppResult<Option<ArtifactRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, task_id, name, kind, content, path, meta_json, created_at
                   FROM artifacts WHERE company_id = ?1 AND id = ?2",
                params![company_id, artifact_id],
                row_to_artifact,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists artifacts for a company, optionally filtered by `task_id`.
    pub fn list_artifacts(
        &self,
        company_id: &str,
        task_id: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<ArtifactRecord>> {
        self.db.with_conn(|conn| {
            if let Some(tid) = task_id {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, company_id, task_id, name, kind, content, path, meta_json, created_at
                           FROM artifacts WHERE company_id = ?1 AND task_id = ?2
                          ORDER BY created_at DESC LIMIT ?3",
                    )
                    .map_err(map_sqlite_err)?;
                let rows = stmt
                    .query_map(params![company_id, tid, limit as i64], row_to_artifact)
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            } else {
                let mut stmt = conn
                    .prepare(
                        "SELECT id, company_id, task_id, name, kind, content, path, meta_json, created_at
                           FROM artifacts WHERE company_id = ?1
                          ORDER BY created_at DESC LIMIT ?2",
                    )
                    .map_err(map_sqlite_err)?;
                let rows = stmt
                    .query_map(params![company_id, limit as i64], row_to_artifact)
                    .map_err(map_sqlite_err)?;
                let mut out = Vec::new();
                for r in rows {
                    out.push(r.map_err(map_sqlite_err)?);
                }
                Ok(out)
            }
        })
    }

    /* ------------------------------------------------------ agent messages */

    /// Records an inter-agent handoff, request, reply, or blocker message.
    pub fn add_agent_message(
        &self,
        company_id: &str,
        from_agent: &str,
        to_agent: &str,
        task_id: Option<&str>,
        kind: &str,
        content_md: &str,
    ) -> AppResult<AgentMessageRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO agent_messages (id, company_id, from_agent, to_agent, task_id, kind, content_md, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, company_id, from_agent, to_agent, task_id, kind, content_md, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(AgentMessageRecord {
                id,
                company_id: company_id.to_string(),
                from_agent: from_agent.to_string(),
                to_agent: to_agent.to_string(),
                task_id: task_id.map(str::to_string),
                kind: kind.to_string(),
                content_md: content_md.to_string(),
                created_at: now,
            })
        })
    }

    /// Counts peer inquiry rounds between two roles on a given task scoped to `company_id`.
    pub fn count_peer_rounds(
        &self,
        company_id: &str,
        task_id: &str,
        from_agent: &str,
        to_agent: &str,
    ) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM agent_messages
                      WHERE company_id = ?1 AND task_id = ?2 AND kind = 'request'
                        AND ((from_agent = ?3 AND to_agent = ?4) OR (from_agent = ?4 AND to_agent = ?3))",
                    params![company_id, task_id, from_agent, to_agent],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(n)
        })
    }

    /// Counts all peer inquiry requests recorded on a given task scoped to `company_id`.
    pub fn count_task_inquiries(&self, company_id: &str, task_id: &str) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            let n: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM agent_messages
                      WHERE company_id = ?1 AND task_id = ?2 AND kind = 'request'",
                    params![company_id, task_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(n)
        })
    }

    /// Lists agent messages associated with a task.
    pub fn list_agent_messages_for_task(
        &self,
        company_id: &str,
        task_id: &str,
    ) -> AppResult<Vec<AgentMessageRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, from_agent, to_agent, task_id, kind, content_md, created_at
                       FROM agent_messages
                      WHERE company_id = ?1 AND task_id = ?2
                      ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, task_id], |r| {
                    Ok(AgentMessageRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        from_agent: r.get(2)?,
                        to_agent: r.get(3)?,
                        task_id: r.get(4)?,
                        kind: r.get(5)?,
                        content_md: r.get(6)?,
                        created_at: r.get(7)?,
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

    /// Lists all `(task_id, depends_on_task_id)` dependency edges for tasks in a conversation.
    pub fn list_task_deps_for_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<Vec<(String, String)>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT d.task_id, d.depends_on_task_id
                       FROM task_deps d
                       JOIN tasks t ON t.id = d.task_id
                      WHERE t.company_id = ?1 AND t.conversation_id = ?2
                      ORDER BY d.task_id ASC, d.depends_on_task_id ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, conversation_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Counts artifacts per `task_id` for tasks belonging to `conversation_id`.
    pub fn count_artifacts_for_conversation(
        &self,
        company_id: &str,
        conversation_id: &str,
    ) -> AppResult<BTreeMap<String, i64>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT a.task_id, COUNT(*)
                       FROM artifacts a
                       JOIN tasks t ON t.id = a.task_id
                      WHERE a.company_id = ?1 AND t.conversation_id = ?2 AND a.task_id IS NOT NULL
                      GROUP BY a.task_id",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, conversation_id], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
                })
                .map_err(map_sqlite_err)?;
            let mut out = BTreeMap::new();
            for r in rows {
                let (tid, cnt) = r.map_err(map_sqlite_err)?;
                out.insert(tid, cnt);
            }
            Ok(out)
        })
    }

    /// Lists recent agent messages for a company (descending), optionally filtered by agent role/ID refs.
    pub fn list_recent_agent_messages(
        &self,
        company_id: &str,
        agent_refs: Option<&[&str]>,
        limit: usize,
    ) -> AppResult<Vec<AgentMessageRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, from_agent, to_agent, task_id, kind, content_md, created_at
                       FROM agent_messages
                      WHERE company_id = ?1
                      ORDER BY created_at DESC, id DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let fetch_limit = if agent_refs.is_some() {
                (limit * 10).clamp(50, 1000) as i64
            } else {
                limit.clamp(1, 500) as i64
            };
            let rows = stmt
                .query_map(params![company_id, fetch_limit], |r| {
                    Ok(AgentMessageRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        from_agent: r.get(2)?,
                        to_agent: r.get(3)?,
                        task_id: r.get(4)?,
                        kind: r.get(5)?,
                        content_md: r.get(6)?,
                        created_at: r.get(7)?,
                    })
                })
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                let rec = r.map_err(map_sqlite_err)?;
                if let Some(refs) = agent_refs {
                    if !refs.contains(&rec.from_agent.as_str())
                        && !refs.contains(&rec.to_agent.as_str())
                    {
                        continue;
                    }
                }
                out.push(rec);
                if out.len() >= limit {
                    break;
                }
            }
            Ok(out)
        })
    }
}

fn row_to_conversation(r: &rusqlite::Row<'_>) -> rusqlite::Result<ConversationRecord> {
    Ok(ConversationRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        user_id: r.get(2)?,
        title: r.get(3)?,
        phase: r.get(4)?,
        brief_json: r.get(5)?,
        language: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn row_to_task(r: &rusqlite::Row<'_>) -> rusqlite::Result<TaskRecord> {
    Ok(TaskRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        conversation_id: r.get(2)?,
        parent_task_id: r.get(3)?,
        title: r.get(4)?,
        brief_md: r.get(5)?,
        assignee_agent_def_id: r.get(6)?,
        status: r.get(7)?,
        priority: r.get(8)?,
        deadline: r.get(9)?,
        result_md: r.get(10)?,
        deliverable_spec: r.get(11)?,
        revision_count: r.get(12)?,
        created_at: r.get(13)?,
        updated_at: r.get(14)?,
    })
}

fn row_to_artifact(r: &rusqlite::Row<'_>) -> rusqlite::Result<ArtifactRecord> {
    Ok(ArtifactRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        task_id: r.get(2)?,
        name: r.get(3)?,
        kind: r.get(4)?,
        content: r.get(5)?,
        path: r.get(6)?,
        meta_json: r.get(7)?,
        created_at: r.get(8)?,
    })
}
