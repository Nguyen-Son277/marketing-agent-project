//! Company-scoped Google Sheets connections and last successful snapshots.
use super::Repos;
use crate::database::map_sqlite_err;
use ma_core::{new_id, now_iso, AppError, AppResult};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// Configuration and update time of a connected editorial tracker.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub website: String,
    pub sheet_id: String,
    pub tab: String,
    pub kind: String,
    pub mapping: BTreeMap<String, String>,
    pub updated: String,
    /// Enables stricter E-E-A-T and legal review checks for YMYL websites.
    pub ymyl: bool,
}

fn source(row: &rusqlite::Row<'_>) -> rusqlite::Result<Source> {
    Ok(Source {
        id: row.get(0)?,
        website: row.get(1)?,
        sheet_id: row.get(2)?,
        tab: row.get(3)?,
        kind: row.get(4)?,
        mapping: serde_json::from_str(&row.get::<_, String>(5)?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(5, rusqlite::types::Type::Text, Box::new(e))
        })?,
        updated: row.get(6)?,
        ymyl: row.get::<_, i64>(7)? != 0,
    })
}
/// Single cell edit inside an `update_cells` sheet proposal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SheetCellChange {
    pub row_number: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub post_id: Option<String>,
    pub column: String,
    pub col_index: usize,
    pub a1_cell: String,
    pub before_value: String,
    pub after_value: String,
}

/// Single appended row inside an `append_row` sheet proposal.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SheetAppendRow {
    pub values_by_column: BTreeMap<String, String>,
    pub ordered_values: Vec<String>,
}

/// Persisted AI-proposed edit targeting a connected Google Sheet content source.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SheetProposalRecord {
    pub id: String,
    pub company_id: String,
    pub source_id: String,
    pub conversation_id: Option<String>,
    pub task_id: Option<String>,
    pub proposed_by_role: String,
    pub proposed_by_user_id: Option<String>,
    pub operation: String,
    pub tab_name: String,
    pub summary: String,
    pub reason: String,
    pub changes_json: String,
    pub status: String,
    pub approved_by: Option<String>,
    pub approved_at: Option<String>,
    pub applied_at: Option<String>,
    pub rejected_by: Option<String>,
    pub rejected_at: Option<String>,
    pub rejection_note: Option<String>,
    pub error_message: Option<String>,
    pub result_json: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Input required to persist a new pending Google Sheet edit proposal.
#[derive(Debug, Clone)]
pub struct CreateSheetProposalInput {
    pub company_id: String,
    pub source_id: String,
    pub conversation_id: Option<String>,
    pub task_id: Option<String>,
    pub proposed_by_role: String,
    pub proposed_by_user_id: Option<String>,
    pub operation: String,
    pub tab_name: String,
    pub summary: String,
    pub reason: String,
    pub changes_json: String,
}

fn proposal_missing() -> AppError {
    AppError::not_found("Sheet edit proposal not found.")
}

fn row_to_proposal(row: &rusqlite::Row<'_>) -> rusqlite::Result<SheetProposalRecord> {
    Ok(SheetProposalRecord {
        id: row.get(0)?,
        company_id: row.get(1)?,
        source_id: row.get(2)?,
        conversation_id: row.get(3)?,
        task_id: row.get(4)?,
        proposed_by_role: row.get(5)?,
        proposed_by_user_id: row.get(6)?,
        operation: row.get(7)?,
        tab_name: row.get(8)?,
        summary: row.get(9)?,
        reason: row.get(10)?,
        changes_json: row.get(11)?,
        status: row.get(12)?,
        approved_by: row.get(13)?,
        approved_at: row.get(14)?,
        applied_at: row.get(15)?,
        rejected_by: row.get(16)?,
        rejected_at: row.get(17)?,
        rejection_note: row.get(18)?,
        error_message: row.get(19)?,
        result_json: row.get(20)?,
        created_at: row.get(21)?,
        updated_at: row.get(22)?,
    })
}

const PROPOSAL_COLUMNS: &str = "id, company_id, source_id, conversation_id, task_id,
    proposed_by_role, proposed_by_user_id, operation, tab_name, summary, reason,
    changes_json, status, approved_by, approved_at, applied_at, rejected_by,
    rejected_at, rejection_note, error_message, result_json, created_at, updated_at";

fn missing() -> AppError {
    AppError::not_found("Content source not found")
}
impl Repos {
    /// List metadata without loading unrelated sites' cached workbooks.
    pub fn content_sources(&self, company: &str) -> AppResult<Vec<Source>> {
        self.db.with_conn(|db| {
            let mut query = db
                .prepare(
                    "SELECT id, website, sheet_id, tab, kind, mapping, updated, ymyl
                 FROM content_sources WHERE company_id=? ORDER BY website, rowid",
                )
                .map_err(map_sqlite_err)?;
            let rows = query.query_map([company], source).map_err(map_sqlite_err)?;
            rows.collect::<Result<_, _>>().map_err(map_sqlite_err)
        })
    }
    /// Retrieve a source with its last good data for display or refresh.
    pub fn content_source(&self, company: &str, id: &str) -> AppResult<(Source, String)> {
        self.db.with_conn(|db| {
            db.query_row(
                "SELECT id, website, sheet_id, tab, kind, mapping, updated, ymyl, snapshot
                 FROM content_sources WHERE company_id=? AND id=?",
                [company, id],
                |row| Ok((source(row)?, row.get(8)?)),
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(missing)
        })
    }
    /// Save a validated connection and snapshot together, rejecting duplicate tabs.
    pub fn add_content_source(&self, company: &str, s: &Source, snapshot: &str) -> AppResult<()> {
        self.db.with_conn(|db| {
            let mapping = serde_json::to_string(&s.mapping)
                .map_err(|_| AppError::internal("Invalid mapping"))?;
            let ymyl = i64::from(s.ymyl);
            let n = db
                .execute(
                    "INSERT INTO content_sources
                 (id, company_id, website, sheet_id, tab, kind, mapping, snapshot, updated, ymyl)
                 VALUES (?,?,?,?,?,?,?,?,?,?)
                 ON CONFLICT(company_id, website, sheet_id, tab) DO NOTHING",
                    params![
                        s.id, company, s.website, s.sheet_id, s.tab, s.kind, mapping, snapshot,
                        s.updated, ymyl
                    ],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(AppError::conflict("Duplicate sheet tab"));
            }
            Ok(())
        })
    }
    /// Update the YMYL / legal review compliance toggle for a company-scoped source.
    pub fn update_content_source_ymyl(
        &self,
        company: &str,
        id: &str,
        ymyl: bool,
    ) -> AppResult<Source> {
        self.db.with_conn(|db| {
            let flag = i64::from(ymyl);
            let n = db
                .execute(
                    "UPDATE content_sources SET ymyl=? WHERE company_id=? AND id=?",
                    params![flag, company, id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(missing());
            }
            db.query_row(
                "SELECT id, website, sheet_id, tab, kind, mapping, updated, ymyl
                 FROM content_sources WHERE company_id=? AND id=?",
                [company, id],
                source,
            )
            .optional()
            .map_err(map_sqlite_err)?
            .ok_or_else(missing)
        })
    }
    /// Replace the cache only if another refresh has not already completed.
    pub fn refresh_content_source(
        &self,
        company: &str,
        s: &Source,
        updated: &str,
        snapshot: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|db| {
            let n = db
                .execute(
                    "UPDATE content_sources SET snapshot=?, updated=?
                 WHERE company_id=? AND id=? AND updated=?",
                    params![snapshot, updated, company, s.id, s.updated],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(AppError::conflict("Source changed"));
            }
            Ok(())
        })
    }
    /// Unconditionally replaces the cached snapshot after an authoritative server write.
    pub fn overwrite_content_source_snapshot(
        &self,
        company: &str,
        source_id: &str,
        updated: &str,
        snapshot: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|db| {
            let n = db
                .execute(
                    "UPDATE content_sources SET snapshot=?, updated=?
                  WHERE company_id=? AND id=?",
                    params![snapshot, updated, company, source_id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(missing());
            }
            Ok(())
        })
    }
    /// Forget a connection locally. Google Sheets remains untouched.
    pub fn remove_content_source(&self, company: &str, id: &str) -> AppResult<()> {
        self.db.with_conn(|db| {
            let n = db
                .execute(
                    "DELETE FROM content_sources WHERE company_id=? AND id=?",
                    [company, id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(missing());
            }
            Ok(())
        })
    }

    /* ------------------------------------------- content_sheet_proposals */

    /// Creates a new `pending` Google Sheet edit proposal strictly scoped to `input.company_id`.
    pub fn create_sheet_proposal(
        &self,
        input: CreateSheetProposalInput,
    ) -> AppResult<SheetProposalRecord> {
        if !matches!(input.operation.as_str(), "update_cells" | "append_row") {
            return Err(AppError::validation(format!(
                "Unsupported sheet proposal operation '{}'.",
                input.operation
            )));
        }
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM content_sources WHERE company_id = ?1 AND id = ?2)",
                    params![input.company_id, input.source_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if !exists {
                return Err(missing());
            }
            conn.execute(
                "INSERT INTO content_sheet_proposals
                   (id, company_id, source_id, conversation_id, task_id, proposed_by_role,
                    proposed_by_user_id, operation, tab_name, summary, reason, changes_json,
                    status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 'pending', ?13, ?13)",
                params![
                    id,
                    input.company_id,
                    input.source_id,
                    input.conversation_id,
                    input.task_id,
                    input.proposed_by_role,
                    input.proposed_by_user_id,
                    input.operation,
                    input.tab_name,
                    input.summary,
                    input.reason,
                    input.changes_json,
                    now,
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![input.company_id, id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Finds a single sheet edit proposal by `(company_id, proposal_id)`.
    pub fn find_sheet_proposal(
        &self,
        company_id: &str,
        proposal_id: &str,
    ) -> AppResult<Option<SheetProposalRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists sheet edit proposals for `company_id` with optional filters.
    pub fn list_sheet_proposals(
        &self,
        company_id: &str,
        source_id: Option<&str>,
        conversation_id: Option<&str>,
        status: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<SheetProposalRecord>> {
        let cap = limit.clamp(1, 200) as i64;
        self.db.with_conn(|conn| {
            let mut sql = format!(
                "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals WHERE company_id = ?1"
            );
            let mut bind: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(company_id.to_string())];
            if let Some(sid) = source_id.filter(|s| !s.trim().is_empty()) {
                sql.push_str(&format!(" AND source_id = ?{}", bind.len() + 1));
                bind.push(rusqlite::types::Value::Text(sid.trim().to_string()));
            }
            if let Some(cid) = conversation_id.filter(|s| !s.trim().is_empty()) {
                sql.push_str(&format!(" AND conversation_id = ?{}", bind.len() + 1));
                bind.push(rusqlite::types::Value::Text(cid.trim().to_string()));
            }
            if let Some(st) = status.filter(|s| !s.trim().is_empty()) {
                sql.push_str(&format!(" AND status = ?{}", bind.len() + 1));
                bind.push(rusqlite::types::Value::Text(st.trim().to_string()));
            }
            sql.push_str(&format!(
                " ORDER BY created_at DESC, rowid DESC LIMIT ?{}",
                bind.len() + 1
            ));
            bind.push(rusqlite::types::Value::Integer(cap));

            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(bind.iter()), row_to_proposal)
                .map_err(map_sqlite_err)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(map_sqlite_err)
        })
    }

    /// Atomically transitions a `pending` or `failed` proposal to `applying` to prevent double writes.
    pub fn claim_sheet_proposal_for_apply(
        &self,
        company_id: &str,
        proposal_id: &str,
        user_id: &str,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let existing: Option<String> = conn
                .query_row(
                    "SELECT status FROM content_sheet_proposals WHERE company_id = ?1 AND id = ?2",
                    params![company_id, proposal_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(status) = existing else {
                return Err(proposal_missing());
            };
            if !matches!(status.as_str(), "pending" | "failed") {
                return Err(AppError::conflict(format!(
                    "Proposal cannot be approved from status '{status}'."
                )));
            }
            let updated = conn
                .execute(
                    "UPDATE content_sheet_proposals
                        SET status = 'applying',
                            approved_by = ?1,
                            approved_at = ?2,
                            error_message = NULL,
                            updated_at = ?2
                      WHERE company_id = ?3 AND id = ?4 AND status IN ('pending', 'failed')",
                    params![user_id, now, company_id, proposal_id],
                )
                .map_err(map_sqlite_err)?;
            if updated == 0 {
                return Err(AppError::conflict(
                    "Proposal is already being processed by another request.",
                ));
            }
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Restores an `applying` proposal back to `pending` (e.g. on preflight conflict or missing OAuth).
    pub fn reset_sheet_proposal_to_pending(
        &self,
        company_id: &str,
        proposal_id: &str,
        error_message: Option<&str>,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE content_sheet_proposals
                        SET status = 'pending',
                            approved_by = NULL,
                            approved_at = NULL,
                            error_message = ?1,
                            updated_at = ?2
                      WHERE company_id = ?3 AND id = ?4 AND status = 'applying'",
                    params![error_message, now, company_id, proposal_id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(proposal_missing());
            }
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Marks an `applying` proposal as `applied` with API result metadata.
    pub fn mark_sheet_proposal_applied(
        &self,
        company_id: &str,
        proposal_id: &str,
        result: &Value,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        let res_str = serde_json::to_string(result).unwrap_or_else(|_| "{}".to_string());
        self.db.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE content_sheet_proposals
                        SET status = 'applied',
                            applied_at = ?1,
                            error_message = NULL,
                            result_json = ?2,
                            updated_at = ?1
                      WHERE company_id = ?3 AND id = ?4",
                    params![now, res_str, company_id, proposal_id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(proposal_missing());
            }
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Marks a proposal as `failed` with a safe error summary so it can be inspected or retried.
    pub fn mark_sheet_proposal_failed(
        &self,
        company_id: &str,
        proposal_id: &str,
        error_message: &str,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE content_sheet_proposals
                        SET status = 'failed',
                            error_message = ?1,
                            updated_at = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![error_message, now, company_id, proposal_id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(proposal_missing());
            }
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Rejects a `pending` or `failed` proposal with an optional manager note.
    pub fn reject_sheet_proposal(
        &self,
        company_id: &str,
        proposal_id: &str,
        user_id: &str,
        note: Option<&str>,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let existing: Option<String> = conn
                .query_row(
                    "SELECT status FROM content_sheet_proposals WHERE company_id = ?1 AND id = ?2",
                    params![company_id, proposal_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(status) = existing else {
                return Err(proposal_missing());
            };
            if !matches!(status.as_str(), "pending" | "failed") {
                return Err(AppError::conflict(format!(
                    "Proposal cannot be rejected from status '{status}'."
                )));
            }
            conn.execute(
                "UPDATE content_sheet_proposals
                    SET status = 'rejected',
                        rejected_by = ?1,
                        rejected_at = ?2,
                        rejection_note = ?3,
                        updated_at = ?2
                  WHERE company_id = ?4 AND id = ?5",
                params![user_id, now, note, company_id, proposal_id],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Marks an `applied` `update_cells` proposal as `rolled_back` after restoring `beforeValue`s.
    pub fn mark_sheet_proposal_rolled_back(
        &self,
        company_id: &str,
        proposal_id: &str,
        result: &Value,
    ) -> AppResult<SheetProposalRecord> {
        let now = now_iso();
        let res_str = serde_json::to_string(result).unwrap_or_else(|_| "{}".to_string());
        self.db.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE content_sheet_proposals
                        SET status = 'rolled_back',
                            result_json = ?1,
                            error_message = NULL,
                            updated_at = ?2
                      WHERE company_id = ?3 AND id = ?4 AND status = 'applied'",
                    params![res_str, now, company_id, proposal_id],
                )
                .map_err(map_sqlite_err)?;
            if n == 0 {
                return Err(AppError::conflict(
                    "Only applied proposals can be rolled back.",
                ));
            }
            conn.query_row(
                &format!(
                    "SELECT {PROPOSAL_COLUMNS} FROM content_sheet_proposals
                      WHERE company_id = ?1 AND id = ?2"
                ),
                params![company_id, proposal_id],
                row_to_proposal,
            )
            .map_err(map_sqlite_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sheet_proposals_lifecycle_and_tenant_isolation() {
        let repos = Repos::open(":memory:", "test-secret-0123456789").unwrap();
        let co_a = repos.auth.create_company_standalone("Alpha").unwrap();
        let co_b = repos.auth.create_company_standalone("Beta").unwrap();
        let user = repos
            .auth
            .create_user(crate::repos::auth::CreateUserInput {
                email: "owner@alpha.test".to_string(),
                password: "password1234".to_string(),
                name: "Owner".to_string(),
                is_admin: false,
                approval_status: "approved".to_string(),
                account_type: "user".to_string(),
                must_change_password: false,
            })
            .unwrap();

        let src = Source {
            id: "src-1".into(),
            website: "alpha.vn".into(),
            sheet_id: "sheet-abc".into(),
            tab: "Blog".into(),
            kind: "post".into(),
            mapping: [("title".into(), "Title".into())].into(),
            updated: now_iso(),
            ymyl: false,
        };
        repos
            .add_content_source(
                &co_a.id,
                &src,
                r#"[{"name":"Blog","gid":"0","headers":["Title"],"rows":[]}]"#,
            )
            .unwrap();

        let p = repos
            .create_sheet_proposal(CreateSheetProposalInput {
                company_id: co_a.id.clone(),
                source_id: src.id.clone(),
                conversation_id: None,
                task_id: None,
                proposed_by_role: "marketing-leader".into(),
                proposed_by_user_id: Some(user.id.clone()),
                operation: "update_cells".into(),
                tab_name: "Blog".into(),
                summary: "Update status".into(),
                reason: "Requested by owner".into(),
                changes_json: "[]".into(),
            })
            .unwrap();
        assert_eq!(p.status, "pending");

        // Cross-tenant isolation: company B cannot see or claim company A's proposal.
        assert!(repos
            .find_sheet_proposal(&co_b.id, &p.id)
            .unwrap()
            .is_none());
        assert!(repos
            .claim_sheet_proposal_for_apply(&co_b.id, &p.id, &user.id)
            .is_err());

        // Atomic claim transitions pending -> applying and blocks a second concurrent claim.
        let claimed = repos
            .claim_sheet_proposal_for_apply(&co_a.id, &p.id, &user.id)
            .unwrap();
        assert_eq!(claimed.status, "applying");
        assert!(repos
            .claim_sheet_proposal_for_apply(&co_a.id, &p.id, &user.id)
            .is_err());

        let applied = repos
            .mark_sheet_proposal_applied(&co_a.id, &p.id, &json!({ "updatedCells": 1 }))
            .unwrap();
        assert_eq!(applied.status, "applied");

        let rolled = repos
            .mark_sheet_proposal_rolled_back(&co_a.id, &p.id, &json!({ "restoredCells": 1 }))
            .unwrap();
        assert_eq!(rolled.status, "rolled_back");
    }
}
