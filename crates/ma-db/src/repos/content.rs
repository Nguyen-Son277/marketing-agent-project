//! Company-scoped Google Sheets connections and last successful snapshots.
use super::Repos;
use crate::database::map_sqlite_err;
use ma_core::{AppError, AppResult};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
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
}
