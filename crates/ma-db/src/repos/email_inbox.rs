//! Multi-tenant repository for IMAP cursor state and synced customer inbound emails.
//!
//! Every query enforces strict `company_id` tenant scoping so email data from one
//! workspace can never be read, mutated, or enumerated by another workspace.

use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};

/// Validated `inbound_emails.status` values.
pub const VALID_INBOUND_EMAIL_STATUSES: &[&str] = &["new", "reviewed", "replied", "archived"];
/// Validated `inbound_emails.sentiment` values.
pub const VALID_INBOUND_EMAIL_SENTIMENTS: &[&str] = &["positive", "neutral", "negative", "urgent"];
/// Validated `inbound_emails.intent` values.
pub const VALID_INBOUND_EMAIL_INTENTS: &[&str] = &[
    "interested",
    "question",
    "pricing",
    "complaint",
    "unsubscribe",
    "out_of_office",
    "other",
];
/// Validated `inbound_emails.priority` values.
pub const VALID_INBOUND_EMAIL_PRIORITIES: &[&str] = &["high", "medium", "low"];

/// Attachment metadata persisted alongside an inbound email (no raw binary blobs).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InboundAttachmentMeta {
    pub filename: String,
    pub mime_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<i64>,
}

/// Sync cursor tracking IMAP UID progression for one `(company_id, integration_id, folder)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailImapCursorRecord {
    pub id: String,
    pub company_id: String,
    pub integration_id: String,
    pub folder: String,
    pub uid_validity: i64,
    pub last_uid: i64,
    pub last_synced_at: Option<String>,
    pub last_error: Option<String>,
    pub total_synced: i64,
    pub updated_at: String,
}

/// Stored customer inbound email with optional AI reply analysis and reply state.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboundEmailRecord {
    pub id: String,
    pub company_id: String,
    pub integration_id: String,
    pub folder: String,
    pub uid_validity: i64,
    pub imap_uid: i64,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub thread_key: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub to_emails: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub body_text: String,
    pub attachments: Vec<InboundAttachmentMeta>,
    pub received_at: String,
    pub synced_at: String,
    pub is_read: bool,
    pub is_auto_reply: bool,
    pub status: String,
    pub matched_contact_id: Option<String>,
    pub sentiment: Option<String>,
    pub intent: Option<String>,
    pub priority: Option<String>,
    pub analysis_summary: Option<String>,
    pub suggested_reply: Option<String>,
    pub analysis_json: Option<Value>,
    pub analyzed_at: Option<String>,
    pub analyzed_by: Option<String>,
    pub replied_at: Option<String>,
    pub replied_by_user_id: Option<String>,
    pub last_reply_body: Option<String>,
}

/// Matched CampaignLoop contact details for a customer email sender.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchedContactInfo {
    pub id: String,
    pub name: Option<String>,
    pub email: String,
    pub consent_status: String,
}

/// Aggregated inbox counters for the status bar and dashboard.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EmailInboxCounts {
    pub total: i64,
    pub unread: i64,
    pub new_count: i64,
    pub high_priority: i64,
    pub analyzed: i64,
    pub replied: i64,
}

/// Input for idempotently inserting a newly fetched IMAP message.
#[derive(Debug, Clone)]
pub struct InsertInboundEmailInput {
    pub company_id: String,
    pub integration_id: String,
    pub folder: String,
    pub uid_validity: i64,
    pub imap_uid: i64,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub thread_key: String,
    pub from_name: Option<String>,
    pub from_email: String,
    pub to_emails: Vec<String>,
    pub subject: String,
    pub snippet: String,
    pub body_text: String,
    pub attachments: Vec<InboundAttachmentMeta>,
    pub received_at: String,
    pub is_auto_reply: bool,
}

/// Filtering and pagination options for listing inbound emails.
#[derive(Debug, Clone, Default)]
pub struct ListInboundEmailsFilter {
    pub status: Option<String>,
    pub sentiment: Option<String>,
    pub intent: Option<String>,
    pub unread_only: bool,
    pub hide_auto_reply: bool,
    pub query: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

/// Input for persisting AI/agent reply analysis on an inbound email.
#[derive(Debug, Clone)]
pub struct SaveEmailAnalysisInput {
    pub sentiment: String,
    pub intent: String,
    pub priority: String,
    pub summary: String,
    pub suggested_reply: Option<String>,
    pub analysis_json: Option<Value>,
    pub analyzed_by: String,
}

/// Repository managing `email_imap_cursors` and `inbound_emails`.
#[derive(Clone)]
pub struct EmailInboxRepo {
    db: Database,
}

impl EmailInboxRepo {
    /// Creates a new `EmailInboxRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Reads the sync cursor for `(company_id, integration_id, folder)`, if any.
    pub fn get_cursor(
        &self,
        company_id: &str,
        integration_id: &str,
        folder: &str,
    ) -> AppResult<Option<EmailImapCursorRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, integration_id, folder, uid_validity, last_uid,
                        last_synced_at, last_error, total_synced, updated_at
                   FROM email_imap_cursors
                  WHERE company_id = ?1 AND integration_id = ?2 AND folder = ?3",
                params![company_id, integration_id, folder],
                row_to_cursor,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all sync cursors scoped to `company_id`.
    pub fn list_cursors(&self, company_id: &str) -> AppResult<Vec<EmailImapCursorRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, integration_id, folder, uid_validity, last_uid,
                            last_synced_at, last_error, total_synced, updated_at
                       FROM email_imap_cursors
                      WHERE company_id = ?1
                      ORDER BY updated_at DESC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_cursor)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Upserts a successful IMAP sync cursor position and clears `last_error`.
    pub fn upsert_cursor_success(
        &self,
        company_id: &str,
        integration_id: &str,
        folder: &str,
        uid_validity: i64,
        last_uid: i64,
        newly_inserted: i64,
    ) -> AppResult<EmailImapCursorRecord> {
        let now = now_iso();
        let id = new_id();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO email_imap_cursors
                   (id, company_id, integration_id, folder, uid_validity, last_uid,
                    last_synced_at, last_error, total_synced, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL, ?8, ?7)
                 ON CONFLICT(company_id, integration_id, folder) DO UPDATE SET
                   uid_validity   = excluded.uid_validity,
                   last_uid       = CASE
                                      WHEN email_imap_cursors.uid_validity != excluded.uid_validity THEN excluded.last_uid
                                      WHEN excluded.last_uid > email_imap_cursors.last_uid THEN excluded.last_uid
                                      ELSE email_imap_cursors.last_uid
                                    END,
                   last_synced_at = excluded.last_synced_at,
                   last_error     = NULL,
                   total_synced   = email_imap_cursors.total_synced + excluded.total_synced,
                   updated_at     = excluded.updated_at",
                params![
                    id,
                    company_id,
                    integration_id,
                    folder,
                    uid_validity,
                    last_uid,
                    now,
                    newly_inserted.max(0),
                ],
            )
            .map_err(map_sqlite_err)?;
            conn.query_row(
                "SELECT id, company_id, integration_id, folder, uid_validity, last_uid,
                        last_synced_at, last_error, total_synced, updated_at
                   FROM email_imap_cursors
                  WHERE company_id = ?1 AND integration_id = ?2 AND folder = ?3",
                params![company_id, integration_id, folder],
                row_to_cursor,
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Records the latest sync error for `(company_id, integration_id, folder)` without overwriting cursor UIDs.
    pub fn record_cursor_error(
        &self,
        company_id: &str,
        integration_id: &str,
        folder: &str,
        error_msg: &str,
    ) -> AppResult<()> {
        let now = now_iso();
        let id = new_id();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO email_imap_cursors
                   (id, company_id, integration_id, folder, uid_validity, last_uid,
                    last_synced_at, last_error, total_synced, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 0, 0, NULL, ?5, 0, ?6)
                 ON CONFLICT(company_id, integration_id, folder) DO UPDATE SET
                   last_error = excluded.last_error,
                   updated_at = excluded.updated_at",
                params![id, company_id, integration_id, folder, error_msg, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Idempotently inserts an inbound email scoped to `company_id`.
    ///
    /// Returns `Ok(Some(record))` only when a brand-new row was inserted, or `Ok(None)` when
    /// `(company_id, integration_id, folder, uid_validity, imap_uid)` already exists.
    /// Automatically correlates `from_email` against `audience_contacts` in the same company.
    pub fn insert_inbound_email(
        &self,
        input: InsertInboundEmailInput,
    ) -> AppResult<Option<InboundEmailRecord>> {
        let now = now_iso();
        let id = new_id();
        let from_norm = input.from_email.trim().to_ascii_lowercase();
        let refs_json = serde_json::to_string(&input.references).unwrap_or_else(|_| "[]".into());
        let to_json = serde_json::to_string(&input.to_emails).unwrap_or_else(|_| "[]".into());
        let att_json = serde_json::to_string(&input.attachments).unwrap_or_else(|_| "[]".into());

        self.db.with_conn(|conn| {
            let matched_contact_id: Option<String> = conn
                .query_row(
                    "SELECT id FROM audience_contacts
                      WHERE company_id = ?1 AND lower(email) = ?2
                      ORDER BY updated_at DESC LIMIT 1",
                    params![input.company_id, from_norm],
                    |r| r.get(0),
                )
                .optional()
                .map_err(map_sqlite_err)?;

            let inserted = conn
                .execute(
                    "INSERT OR IGNORE INTO inbound_emails (
                        id, company_id, integration_id, folder, uid_validity, imap_uid,
                        message_id, in_reply_to, references_json, thread_key,
                        from_name, from_email, to_emails_json, subject, snippet, body_text,
                        attachments_json, received_at, synced_at, is_read, is_auto_reply,
                        status, matched_contact_id
                     ) VALUES (
                        ?1, ?2, ?3, ?4, ?5, ?6,
                        ?7, ?8, ?9, ?10,
                        ?11, ?12, ?13, ?14, ?15, ?16,
                        ?17, ?18, ?19, 0, ?20,
                        'new', ?21
                     )",
                    params![
                        id,
                        input.company_id,
                        input.integration_id,
                        input.folder,
                        input.uid_validity,
                        input.imap_uid,
                        input.message_id,
                        input.in_reply_to,
                        refs_json,
                        input.thread_key,
                        input.from_name,
                        from_norm,
                        to_json,
                        input.subject,
                        input.snippet,
                        input.body_text,
                        att_json,
                        input.received_at,
                        now,
                        if input.is_auto_reply { 1 } else { 0 },
                        matched_contact_id,
                    ],
                )
                .map_err(map_sqlite_err)?;

            if inserted == 0 {
                return Ok(None);
            }
            conn.query_row(
                &format!("{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND id = ?2"),
                params![input.company_id, id],
                row_to_email,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists inbound emails for `company_id` matching `filter`, returning `(items, total)`.
    pub fn list_emails(
        &self,
        company_id: &str,
        filter: &ListInboundEmailsFilter,
    ) -> AppResult<(Vec<InboundEmailRecord>, i64)> {
        let limit = if filter.limit <= 0 {
            50
        } else {
            filter.limit.clamp(1, 200)
        };
        let offset = filter.offset.max(0);
        let q_like = filter
            .query
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| format!("%{}%", s.to_lowercase()));

        let status = filter
            .status
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let sentiment = filter
            .sentiment
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let intent = filter
            .intent
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let where_clause = "WHERE company_id = ?1
            AND (?2 IS NULL OR status = ?2)
            AND (?3 IS NULL OR sentiment = ?3)
            AND (?4 IS NULL OR intent = ?4)
            AND (?5 = 0 OR is_read = 0)
            AND (?6 = 0 OR is_auto_reply = 0)
            AND (?7 IS NULL OR lower(from_email) LIKE ?7
                            OR lower(COALESCE(from_name, '')) LIKE ?7
                            OR lower(subject) LIKE ?7
                            OR lower(snippet) LIKE ?7)";

        self.db.with_conn(|conn| {
            let total: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM inbound_emails {where_clause}"),
                    params![
                        company_id,
                        status,
                        sentiment,
                        intent,
                        if filter.unread_only { 1 } else { 0 },
                        if filter.hide_auto_reply { 1 } else { 0 },
                        q_like,
                    ],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;

            let mut stmt = conn
                .prepare(&format!(
                    "{SELECT_EMAIL_SQL} {where_clause} ORDER BY received_at DESC, synced_at DESC LIMIT ?8 OFFSET ?9"
                ))
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(
                    params![
                        company_id,
                        status,
                        sentiment,
                        intent,
                        if filter.unread_only { 1 } else { 0 },
                        if filter.hide_auto_reply { 1 } else { 0 },
                        q_like,
                        limit,
                        offset,
                    ],
                    row_to_email,
                )
                .map_err(map_sqlite_err)?;
            let mut items = Vec::new();
            for r in rows {
                items.push(r.map_err(map_sqlite_err)?);
            }
            Ok((items, total))
        })
    }

    /// Finds a single inbound email strictly within `company_id`.
    pub fn find_email(
        &self,
        company_id: &str,
        email_id: &str,
    ) -> AppResult<Option<InboundEmailRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                &format!("{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND id = ?2"),
                params![company_id, email_id],
                row_to_email,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists all messages sharing `thread_key` within `company_id`, ordered chronologically.
    pub fn list_thread_emails(
        &self,
        company_id: &str,
        thread_key: &str,
        limit: i64,
    ) -> AppResult<Vec<InboundEmailRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(&format!(
                    "{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND thread_key = ?2
                     ORDER BY received_at ASC, synced_at ASC LIMIT ?3"
                ))
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(
                    params![company_id, thread_key, limit.clamp(1, 50)],
                    row_to_email,
                )
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Resolves optional CampaignLoop contact details for a `matched_contact_id` within `company_id`.
    pub fn find_matched_contact(
        &self,
        company_id: &str,
        contact_id: &str,
    ) -> AppResult<Option<MatchedContactInfo>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, name, email, consent_status
                   FROM audience_contacts
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, contact_id],
                |r| {
                    Ok(MatchedContactInfo {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        email: r.get(2)?,
                        consent_status: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Updates read state and/or triage status for an email within `company_id`.
    pub fn update_email_state(
        &self,
        company_id: &str,
        email_id: &str,
        is_read: Option<bool>,
        status: Option<&str>,
    ) -> AppResult<Option<InboundEmailRecord>> {
        if let Some(st) = status {
            if !VALID_INBOUND_EMAIL_STATUSES.contains(&st) {
                return Err(AppError::validation(format!(
                    "Invalid inbound email status '{st}'. Expected one of: {}",
                    VALID_INBOUND_EMAIL_STATUSES.join(", ")
                )));
            }
        }
        self.db.with_conn(|conn| {
            let updated = conn
                .execute(
                    "UPDATE inbound_emails
                        SET is_read = COALESCE(?3, is_read),
                            status  = COALESCE(?4, status)
                      WHERE company_id = ?1 AND id = ?2",
                    params![
                        company_id,
                        email_id,
                        is_read.map(|b| if b { 1i64 } else { 0i64 }),
                        status,
                    ],
                )
                .map_err(map_sqlite_err)?;
            if updated == 0 {
                return Ok(None);
            }
            conn.query_row(
                &format!("{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND id = ?2"),
                params![company_id, email_id],
                row_to_email,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Saves structured AI/agent analysis onto an inbound email strictly within `company_id`.
    pub fn save_analysis(
        &self,
        company_id: &str,
        email_id: &str,
        input: SaveEmailAnalysisInput,
    ) -> AppResult<Option<InboundEmailRecord>> {
        if !VALID_INBOUND_EMAIL_SENTIMENTS.contains(&input.sentiment.as_str()) {
            return Err(AppError::validation(format!(
                "Invalid sentiment '{}'. Expected one of: {}",
                input.sentiment,
                VALID_INBOUND_EMAIL_SENTIMENTS.join(", ")
            )));
        }
        if !VALID_INBOUND_EMAIL_INTENTS.contains(&input.intent.as_str()) {
            return Err(AppError::validation(format!(
                "Invalid intent '{}'. Expected one of: {}",
                input.intent,
                VALID_INBOUND_EMAIL_INTENTS.join(", ")
            )));
        }
        if !VALID_INBOUND_EMAIL_PRIORITIES.contains(&input.priority.as_str()) {
            return Err(AppError::validation(format!(
                "Invalid priority '{}'. Expected one of: {}",
                input.priority,
                VALID_INBOUND_EMAIL_PRIORITIES.join(", ")
            )));
        }
        let now = now_iso();
        let raw_json = input
            .analysis_json
            .as_ref()
            .and_then(|v| serde_json::to_string(v).ok());
        self.db.with_conn(|conn| {
            let updated = conn
                .execute(
                    "UPDATE inbound_emails
                        SET sentiment        = ?3,
                            intent           = ?4,
                            priority         = ?5,
                            analysis_summary = ?6,
                            suggested_reply  = ?7,
                            analysis_json    = ?8,
                            analyzed_at      = ?9,
                            analyzed_by      = ?10
                      WHERE company_id = ?1 AND id = ?2",
                    params![
                        company_id,
                        email_id,
                        input.sentiment,
                        input.intent,
                        input.priority,
                        input.summary,
                        input.suggested_reply,
                        raw_json,
                        now,
                        input.analyzed_by,
                    ],
                )
                .map_err(map_sqlite_err)?;
            if updated == 0 {
                return Ok(None);
            }
            conn.query_row(
                &format!("{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND id = ?2"),
                params![company_id, email_id],
                row_to_email,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Marks an inbound email as replied after an SMTP reply succeeds.
    pub fn record_reply_sent(
        &self,
        company_id: &str,
        email_id: &str,
        user_id: &str,
        reply_body: &str,
    ) -> AppResult<Option<InboundEmailRecord>> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let updated = conn
                .execute(
                    "UPDATE inbound_emails
                        SET status             = 'replied',
                            is_read            = 1,
                            replied_at         = ?3,
                            replied_by_user_id = ?4,
                            last_reply_body    = ?5
                      WHERE company_id = ?1 AND id = ?2",
                    params![company_id, email_id, now, user_id, reply_body],
                )
                .map_err(map_sqlite_err)?;
            if updated == 0 {
                return Ok(None);
            }
            conn.query_row(
                &format!("{SELECT_EMAIL_SQL} WHERE company_id = ?1 AND id = ?2"),
                params![company_id, email_id],
                row_to_email,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Returns aggregate counts for the inbox header and dashboard.
    pub fn counts_summary(&self, company_id: &str) -> AppResult<EmailInboxCounts> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT
                   COUNT(*),
                   COALESCE(SUM(CASE WHEN is_read = 0 AND is_auto_reply = 0 AND status != 'archived' THEN 1 ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN status = 'new' AND is_auto_reply = 0 THEN 1 ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN priority = 'high' AND status IN ('new', 'reviewed') THEN 1 ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN analyzed_at IS NOT NULL THEN 1 ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN status = 'replied' THEN 1 ELSE 0 END), 0)
                  FROM inbound_emails
                 WHERE company_id = ?1",
                [company_id],
                |r| {
                    Ok(EmailInboxCounts {
                        total: r.get(0)?,
                        unread: r.get(1)?,
                        new_count: r.get(2)?,
                        high_priority: r.get(3)?,
                        analyzed: r.get(4)?,
                        replied: r.get(5)?,
                    })
                },
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Lists newest non-auto-reply customer emails still in `new` status for the Dashboard Action Inbox.
    pub fn list_actionable_emails(
        &self,
        company_id: &str,
        limit: i64,
    ) -> AppResult<Vec<InboundEmailRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(&format!(
                    "{SELECT_EMAIL_SQL}
                     WHERE company_id = ?1 AND status = 'new' AND is_auto_reply = 0
                     ORDER BY CASE WHEN priority = 'high' OR sentiment = 'urgent' THEN 0 ELSE 1 END,
                              received_at DESC
                     LIMIT ?2"
                ))
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit.clamp(1, 20)], row_to_email)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }
}

const SELECT_EMAIL_SQL: &str = "SELECT
    id, company_id, integration_id, folder, uid_validity, imap_uid,
    message_id, in_reply_to, references_json, thread_key,
    from_name, from_email, to_emails_json, subject, snippet, body_text,
    attachments_json, received_at, synced_at, is_read, is_auto_reply,
    status, matched_contact_id, sentiment, intent, priority,
    analysis_summary, suggested_reply, analysis_json, analyzed_at, analyzed_by,
    replied_at, replied_by_user_id, last_reply_body
  FROM inbound_emails";

fn row_to_cursor(r: &rusqlite::Row<'_>) -> rusqlite::Result<EmailImapCursorRecord> {
    Ok(EmailImapCursorRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        integration_id: r.get(2)?,
        folder: r.get(3)?,
        uid_validity: r.get(4)?,
        last_uid: r.get(5)?,
        last_synced_at: r.get(6)?,
        last_error: r.get(7)?,
        total_synced: r.get(8)?,
        updated_at: r.get(9)?,
    })
}

fn row_to_email(r: &rusqlite::Row<'_>) -> rusqlite::Result<InboundEmailRecord> {
    let refs_raw: String = r.get(8)?;
    let to_raw: String = r.get(12)?;
    let att_raw: String = r.get(16)?;
    let analysis_raw: Option<String> = r.get(28)?;
    Ok(InboundEmailRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        integration_id: r.get(2)?,
        folder: r.get(3)?,
        uid_validity: r.get(4)?,
        imap_uid: r.get(5)?,
        message_id: r.get(6)?,
        in_reply_to: r.get(7)?,
        references: serde_json::from_str(&refs_raw).unwrap_or_default(),
        thread_key: r.get(9)?,
        from_name: r.get(10)?,
        from_email: r.get(11)?,
        to_emails: serde_json::from_str(&to_raw).unwrap_or_default(),
        subject: r.get(13)?,
        snippet: r.get(14)?,
        body_text: r.get(15)?,
        attachments: serde_json::from_str(&att_raw).unwrap_or_default(),
        received_at: r.get(17)?,
        synced_at: r.get(18)?,
        is_read: r.get::<_, i64>(19)? != 0,
        is_auto_reply: r.get::<_, i64>(20)? != 0,
        status: r.get(21)?,
        matched_contact_id: r.get(22)?,
        sentiment: r.get(23)?,
        intent: r.get(24)?,
        priority: r.get(25)?,
        analysis_summary: r.get(26)?,
        suggested_reply: r.get(27)?,
        analysis_json: analysis_raw.and_then(|s| serde_json::from_str(&s).ok()),
        analyzed_at: r.get(29)?,
        analyzed_by: r.get(30)?,
        replied_at: r.get(31)?,
        replied_by_user_id: r.get(32)?,
        last_reply_body: r.get(33)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Repos;
    use serde_json::json;

    #[test]
    fn enforces_tenant_isolation_dedup_and_contact_matching() {
        let repos = Repos::open(":memory:", "test-secret-0123456789abcdef").unwrap();
        let co_a = repos.auth.create_company_standalone("Company A").unwrap();
        let co_b = repos.auth.create_company_standalone("Company B").unwrap();
        let int_a = repos
            .accounting
            .upsert_integration(
                &co_a.id,
                "email-imap",
                "Primary IMAP",
                &json!({"host":"imap.example.com","port":993,"user":"a@example.com","password":"pw","folder":"INBOX"}),
                "configured",
            )
            .unwrap();
        let aud = repos.campaign.create_audience(&co_a.id, "Leads").unwrap();
        repos
            .campaign
            .import_contacts(
                &co_a.id,
                &aud.id,
                &[crate::repos::campaign::ContactImportInput {
                    email: "buyer@client.vn".into(),
                    name: Some("Chị Lan".into()),
                    consent_status: Some("opted_in".into()),
                    source: Some("csv".into()),
                    consent_at: None,
                    consent_version: None,
                }],
            )
            .unwrap();
        let contacts = repos
            .campaign
            .list_audience_contacts(&co_a.id, &aud.id)
            .unwrap();
        let contact = &contacts[0];

        let input = InsertInboundEmailInput {
            company_id: co_a.id.clone(),
            integration_id: int_a.id.clone(),
            folder: "INBOX".into(),
            uid_validity: 42,
            imap_uid: 101,
            message_id: Some("<m1@client.vn>".into()),
            in_reply_to: None,
            references: vec![],
            thread_key: "m1@client.vn".into(),
            from_name: Some("Chị Lan".into()),
            from_email: "BUYER@Client.vn".into(),
            to_emails: vec!["sales@example.com".into()],
            subject: "Hỏi báo giá gói doanh nghiệp".into(),
            snippet: "Bên mình muốn hỏi báo giá...".into(),
            body_text: "Bên mình muốn hỏi báo giá cho 20 nhân sự.".into(),
            attachments: vec![InboundAttachmentMeta {
                filename: "yeu-cau.pdf".into(),
                mime_type: "application/pdf".into(),
                size_bytes: Some(12000),
            }],
            received_at: "2026-12-17T08:00:00Z".into(),
            is_auto_reply: false,
        };

        let inserted = repos
            .email_inbox
            .insert_inbound_email(input.clone())
            .unwrap();
        let email = inserted.expect("first insert should create row");
        assert_eq!(email.from_email, "buyer@client.vn");
        assert_eq!(
            email.matched_contact_id.as_deref(),
            Some(contact.id.as_str())
        );
        assert_eq!(email.attachments.len(), 1);

        // Duplicate UID must be ignored idempotently.
        assert!(repos
            .email_inbox
            .insert_inbound_email(input)
            .unwrap()
            .is_none());

        // Cross-tenant reads and writes must return None.
        assert!(repos
            .email_inbox
            .find_email(&co_b.id, &email.id)
            .unwrap()
            .is_none());
        assert!(repos
            .email_inbox
            .update_email_state(&co_b.id, &email.id, Some(true), Some("reviewed"))
            .unwrap()
            .is_none());

        // Analysis & counts work within tenant A.
        let analyzed = repos
            .email_inbox
            .save_analysis(
                &co_a.id,
                &email.id,
                SaveEmailAnalysisInput {
                    sentiment: "positive".into(),
                    intent: "pricing".into(),
                    priority: "high".into(),
                    summary: "Khách hỏi báo giá cho 20 nhân sự.".into(),
                    suggested_reply: Some("Chào chị Lan, cảm ơn chị đã quan tâm...".into()),
                    analysis_json: Some(json!({"confidence": 0.95})),
                    analyzed_by: "email-crm".into(),
                },
            )
            .unwrap()
            .expect("analysis saved");
        assert_eq!(analyzed.intent.as_deref(), Some("pricing"));
        assert_eq!(analyzed.priority.as_deref(), Some("high"));

        let counts = repos.email_inbox.counts_summary(&co_a.id).unwrap();
        assert_eq!(counts.total, 1);
        assert_eq!(counts.unread, 1);
        assert_eq!(counts.new_count, 1);
        assert_eq!(counts.high_priority, 1);
        assert_eq!(counts.analyzed, 1);
    }
}
