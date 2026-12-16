//! Google Search Console (GSC) project property bindings and cached analytics snapshots.
//!
//! Every query is strictly scoped to `company_id` to guarantee tenant isolation.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};

/// A Google Search Console property bound to a company project/website.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscPropertyRecord {
    pub id: String,
    pub company_id: String,
    pub site_url: String,
    pub label: String,
    pub permission_level: String,
    pub wordpress_site_id: Option<String>,
    pub content_website: Option<String>,
    pub is_default: bool,
    pub last_synced_at: Option<String>,
    pub last_sync_error: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Cached two-period Search Analytics + opportunity snapshot for a bound GSC property.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GscSnapshotRecord {
    pub id: String,
    pub company_id: String,
    pub property_id: String,
    pub range_days: i64,
    pub start_date: String,
    pub end_date: String,
    pub prev_start_date: String,
    pub prev_end_date: String,
    pub payload: Value,
    pub synced_at: String,
}

/// Input payload for creating or updating a GSC property binding.
#[derive(Debug, Clone)]
pub struct UpsertGscPropertyInput {
    pub company_id: String,
    pub site_url: String,
    pub label: String,
    pub permission_level: String,
    pub wordpress_site_id: Option<String>,
    pub content_website: Option<String>,
    pub is_default: bool,
}

/// Partial update patch for an existing GSC property binding.
#[derive(Debug, Clone, Default)]
pub struct UpdateGscPropertyPatch {
    pub label: Option<String>,
    pub permission_level: Option<String>,
    pub wordpress_site_id: Option<Option<String>>,
    pub content_website: Option<Option<String>>,
    pub is_default: Option<bool>,
}

/// Input for storing a freshly synced GSC analytics snapshot.
#[derive(Debug, Clone)]
pub struct SaveGscSnapshotInput {
    pub company_id: String,
    pub property_id: String,
    pub range_days: i64,
    pub start_date: String,
    pub end_date: String,
    pub prev_start_date: String,
    pub prev_end_date: String,
    pub payload: Value,
}

/// Repository managing `gsc_properties` and `gsc_snapshots`.
#[derive(Clone)]
pub struct GscRepo {
    db: Database,
}

impl GscRepo {
    /// Creates a new `GscRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Lists all bound GSC properties for `company_id` (default property first).
    pub fn list_properties(&self, company_id: &str) -> AppResult<Vec<GscPropertyRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, site_url, label, permission_level,
                            wordpress_site_id, content_website, is_default,
                            last_synced_at, last_sync_error, created_at, updated_at
                       FROM gsc_properties
                      WHERE company_id = ?1
                      ORDER BY is_default DESC, label ASC, created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_property)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Finds a GSC property by `(company_id, property_id)`.
    pub fn find_property(
        &self,
        company_id: &str,
        property_id: &str,
    ) -> AppResult<Option<GscPropertyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, site_url, label, permission_level,
                        wordpress_site_id, content_website, is_default,
                        last_synced_at, last_sync_error, created_at, updated_at
                   FROM gsc_properties
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, property_id],
                row_to_property,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds a GSC property by `(company_id, site_url)`.
    pub fn find_property_by_site_url(
        &self,
        company_id: &str,
        site_url: &str,
    ) -> AppResult<Option<GscPropertyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, site_url, label, permission_level,
                        wordpress_site_id, content_website, is_default,
                        last_synced_at, last_sync_error, created_at, updated_at
                   FROM gsc_properties
                  WHERE company_id = ?1 AND site_url = ?2",
                params![company_id, site_url.trim()],
                row_to_property,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Returns the default GSC property for `company_id`, or the first bound property if none is explicitly marked.
    pub fn find_default_property(&self, company_id: &str) -> AppResult<Option<GscPropertyRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, site_url, label, permission_level,
                        wordpress_site_id, content_website, is_default,
                        last_synced_at, last_sync_error, created_at, updated_at
                   FROM gsc_properties
                  WHERE company_id = ?1
                  ORDER BY is_default DESC, created_at ASC
                  LIMIT 1",
                [company_id],
                row_to_property,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Creates or updates a GSC property binding for `company_id`.
    ///
    /// Automatically sets `is_default = true` when the company has no other bound properties.
    pub fn upsert_property(&self, input: UpsertGscPropertyInput) -> AppResult<GscPropertyRecord> {
        let site_url = input.site_url.trim();
        if site_url.is_empty() {
            return Err(AppError::validation("GSC property siteUrl is required."));
        }
        let label = if input.label.trim().is_empty() {
            site_url.to_string()
        } else {
            input.label.trim().to_string()
        };
        let perm = if input.permission_level.trim().is_empty() {
            "siteRestrictedUser".to_string()
        } else {
            input.permission_level.trim().to_string()
        };
        let now = now_iso();
        let id = new_id();

        self.db.transaction(|conn| {
            let count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM gsc_properties WHERE company_id = ?1",
                    [input.company_id.as_str()],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            let make_default = input.is_default || count == 0;
            if make_default {
                conn.execute(
                    "UPDATE gsc_properties SET is_default = 0 WHERE company_id = ?1",
                    [input.company_id.as_str()],
                )
                .map_err(map_sqlite_err)?;
            }
            conn.execute(
                "INSERT INTO gsc_properties
                   (id, company_id, site_url, label, permission_level,
                    wordpress_site_id, content_website, is_default, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)
                 ON CONFLICT (company_id, site_url) DO UPDATE SET
                   label = excluded.label,
                   permission_level = excluded.permission_level,
                   wordpress_site_id = excluded.wordpress_site_id,
                   content_website = excluded.content_website,
                   is_default = CASE WHEN excluded.is_default = 1 THEN 1 ELSE gsc_properties.is_default END,
                   updated_at = excluded.updated_at",
                params![
                    id,
                    input.company_id,
                    site_url,
                    label,
                    perm,
                    input.wordpress_site_id,
                    input.content_website,
                    if make_default { 1 } else { 0 },
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, site_url, label, permission_level,
                        wordpress_site_id, content_website, is_default,
                        last_synced_at, last_sync_error, created_at, updated_at
                   FROM gsc_properties
                  WHERE company_id = ?1 AND site_url = ?2",
                params![input.company_id, site_url],
                row_to_property,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Updates metadata or project bindings for an existing GSC property.
    pub fn update_property(
        &self,
        company_id: &str,
        property_id: &str,
        patch: UpdateGscPropertyPatch,
    ) -> AppResult<GscPropertyRecord> {
        let cur = self
            .find_property(company_id, property_id)?
            .ok_or_else(|| AppError::not_found("GSC property not found."))?;
        let next_label = patch
            .label
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(cur.label);
        let next_perm = patch
            .permission_level
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or(cur.permission_level);
        let next_wp = patch.wordpress_site_id.unwrap_or(cur.wordpress_site_id);
        let next_content = patch.content_website.unwrap_or(cur.content_website);
        let next_default = patch.is_default.unwrap_or(cur.is_default);
        let now = now_iso();

        self.db.transaction(|conn| {
            if next_default {
                conn.execute(
                    "UPDATE gsc_properties SET is_default = 0 WHERE company_id = ?1",
                    [company_id],
                )
                .map_err(map_sqlite_err)?;
            }
            conn.execute(
                "UPDATE gsc_properties
                    SET label = ?1, permission_level = ?2, wordpress_site_id = ?3,
                        content_website = ?4, is_default = ?5, updated_at = ?6
                  WHERE company_id = ?7 AND id = ?8",
                params![
                    next_label,
                    next_perm,
                    next_wp,
                    next_content,
                    if next_default { 1 } else { 0 },
                    now,
                    company_id,
                    property_id
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, site_url, label, permission_level,
                        wordpress_site_id, content_website, is_default,
                        last_synced_at, last_sync_error, created_at, updated_at
                   FROM gsc_properties
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, property_id],
                row_to_property,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Removes a bound GSC property and its cached snapshots.
    pub fn delete_property(&self, company_id: &str, property_id: &str) -> AppResult<()> {
        self.db.transaction(|conn| {
            let was_default: Option<i64> = conn
                .query_row(
                    "SELECT is_default FROM gsc_properties WHERE company_id = ?1 AND id = ?2",
                    params![company_id, property_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(was_default) = was_default else {
                return Err(AppError::not_found("GSC property not found."));
            };
            conn.execute(
                "DELETE FROM gsc_properties WHERE company_id = ?1 AND id = ?2",
                params![company_id, property_id],
            )
            .map_err(map_sqlite_err)?;
            if was_default == 1 {
                let _ = conn.execute(
                    "UPDATE gsc_properties
                        SET is_default = 1
                      WHERE id = (
                        SELECT id FROM gsc_properties
                         WHERE company_id = ?1
                         ORDER BY created_at ASC LIMIT 1
                      )",
                    [company_id],
                );
            }
            Ok(())
        })
    }

    /// Records the last sync timestamp or sync error for a property.
    pub fn record_sync_result(
        &self,
        company_id: &str,
        property_id: &str,
        error: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            if let Some(err) = error {
                conn.execute(
                    "UPDATE gsc_properties
                        SET last_sync_error = ?1, updated_at = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![err, now, company_id, property_id],
                )
                .map_err(map_sqlite_err)?;
            } else {
                conn.execute(
                    "UPDATE gsc_properties
                        SET last_synced_at = ?1, last_sync_error = NULL, updated_at = ?1
                      WHERE company_id = ?2 AND id = ?3",
                    params![now, company_id, property_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }

    /// Persists or replaces a cached snapshot for `(property_id, range_days)`.
    pub fn save_snapshot(&self, input: SaveGscSnapshotInput) -> AppResult<GscSnapshotRecord> {
        let id = new_id();
        let now = now_iso();
        let payload_json = serde_json::to_string(&input.payload)
            .map_err(|e| AppError::internal(format!("Failed serializing GSC snapshot: {e}")))?;
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO gsc_snapshots
                   (id, company_id, property_id, range_days, start_date, end_date,
                    prev_start_date, prev_end_date, payload_json, synced_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                 ON CONFLICT (property_id, range_days) DO UPDATE SET
                   start_date = excluded.start_date,
                   end_date = excluded.end_date,
                   prev_start_date = excluded.prev_start_date,
                   prev_end_date = excluded.prev_end_date,
                   payload_json = excluded.payload_json,
                   synced_at = excluded.synced_at",
                params![
                    id,
                    input.company_id,
                    input.property_id,
                    input.range_days,
                    input.start_date,
                    input.end_date,
                    input.prev_start_date,
                    input.prev_end_date,
                    payload_json,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, property_id, range_days, start_date, end_date,
                        prev_start_date, prev_end_date, payload_json, synced_at
                   FROM gsc_snapshots
                  WHERE company_id = ?1 AND property_id = ?2 AND range_days = ?3",
                params![input.company_id, input.property_id, input.range_days],
                row_to_snapshot,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Finds the cached snapshot for `(company_id, property_id, range_days)`.
    pub fn find_snapshot(
        &self,
        company_id: &str,
        property_id: &str,
        range_days: i64,
    ) -> AppResult<Option<GscSnapshotRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, property_id, range_days, start_date, end_date,
                        prev_start_date, prev_end_date, payload_json, synced_at
                   FROM gsc_snapshots
                  WHERE company_id = ?1 AND property_id = ?2 AND range_days = ?3",
                params![company_id, property_id, range_days],
                row_to_snapshot,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }
}

fn row_to_property(r: &rusqlite::Row<'_>) -> rusqlite::Result<GscPropertyRecord> {
    Ok(GscPropertyRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        site_url: r.get(2)?,
        label: r.get(3)?,
        permission_level: r.get(4)?,
        wordpress_site_id: r.get(5)?,
        content_website: r.get(6)?,
        is_default: r.get::<_, i64>(7)? == 1,
        last_synced_at: r.get(8)?,
        last_sync_error: r.get(9)?,
        created_at: r.get(10)?,
        updated_at: r.get(11)?,
    })
}

fn row_to_snapshot(r: &rusqlite::Row<'_>) -> rusqlite::Result<GscSnapshotRecord> {
    let raw: String = r.get(8)?;
    let payload: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    Ok(GscSnapshotRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        property_id: r.get(2)?,
        range_days: r.get(3)?,
        start_date: r.get(4)?,
        end_date: r.get(5)?,
        prev_start_date: r.get(6)?,
        prev_end_date: r.get(7)?,
        payload,
        synced_at: r.get(9)?,
    })
}
