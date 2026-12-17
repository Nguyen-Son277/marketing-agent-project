//! Chat attachment BLOB storage and conversation linkage repository.

use chrono::{Duration, Utc};
use rusqlite::{params, OptionalExtension};

use ma_core::{new_id, now_iso, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::{ChatAttachmentRecord, ChatAttachmentView};

/// Maximum number of attachments per chat message turn.
pub const CHAT_ATTACHMENT_MAX_FILES: usize = 5;
/// Maximum size per attachment (10 MiB).
pub const CHAT_ATTACHMENT_MAX_BYTES: usize = 10 * 1024 * 1024;
/// Maximum combined attachment size per turn (20 MiB).
pub const CHAT_ATTACHMENT_TOTAL_BYTES: usize = 20 * 1024 * 1024;

/// Repository managing `chat_attachments`.
#[derive(Clone)]
pub struct ChatAttachmentsRepo {
    db: Database,
}

impl ChatAttachmentsRepo {
    /// Creates a new `ChatAttachmentsRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Inserts a pending attachment for a conversation and purges stale unattached blobs older than 24h.
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        &self,
        company_id: &str,
        conversation_id: &str,
        user_id: &str,
        filename: &str,
        mime_type: &str,
        bytes: &[u8],
        extracted_text: Option<&str>,
    ) -> AppResult<ChatAttachmentView> {
        if bytes.is_empty() || bytes.len() > CHAT_ATTACHMENT_MAX_BYTES {
            return Err(AppError::validation(
                "Attachment size must be between 1 byte and 10 MiB.",
            ));
        }
        let cutoff = (Utc::now() - Duration::hours(24)).to_rfc3339();
        let id = new_id();
        let now = now_iso();
        let size_bytes = bytes.len() as i64;

        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM chat_attachments
                  WHERE company_id = ?1 AND message_id IS NULL AND created_at < ?2",
                params![company_id, cutoff],
            )
            .map_err(map_sqlite_err)?;

            let pending_count: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM chat_attachments
                      WHERE company_id = ?1 AND conversation_id = ?2 AND message_id IS NULL",
                    params![company_id, conversation_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            if pending_count as usize >= CHAT_ATTACHMENT_MAX_FILES {
                return Err(AppError::validation(
                    "Maximum 5 pending attachments per conversation turn.",
                ));
            }

            conn.execute(
                "INSERT INTO chat_attachments
                   (id, company_id, conversation_id, user_id, message_id, filename, mime_type,
                    size_bytes, bytes, extracted_text, created_at)
                 VALUES (?1, ?2, ?3, ?4, NULL, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    id,
                    company_id,
                    conversation_id,
                    user_id,
                    filename,
                    mime_type,
                    size_bytes,
                    bytes,
                    extracted_text,
                    now
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;

        Ok(ChatAttachmentView {
            kind: if mime_type.starts_with("image/") {
                "image".to_string()
            } else {
                "document".to_string()
            },
            url: format!("/api/conversations/{conversation_id}/attachments/{id}"),
            id,
            filename: filename.to_string(),
            mime_type: mime_type.to_string(),
            size_bytes,
            created_at: now,
        })
    }

    /// Loads an attachment with its raw bytes scoped to `(company_id, conversation_id, id)`.
    pub fn find(
        &self,
        company_id: &str,
        conversation_id: &str,
        id: &str,
    ) -> AppResult<Option<ChatAttachmentRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, conversation_id, user_id, message_id, filename,
                        mime_type, size_bytes, bytes, extracted_text, created_at
                   FROM chat_attachments
                  WHERE company_id = ?1 AND conversation_id = ?2 AND id = ?3",
                params![company_id, conversation_id, id],
                row_to_attachment,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Loads a batch of pending attachments and links them to `message_id` atomically.
    pub fn bind_to_message(
        &self,
        company_id: &str,
        conversation_id: &str,
        message_id: &str,
        attachment_ids: &[String],
    ) -> AppResult<Vec<ChatAttachmentRecord>> {
        if attachment_ids.is_empty() {
            return Ok(Vec::new());
        }
        if attachment_ids.len() > CHAT_ATTACHMENT_MAX_FILES {
            return Err(AppError::validation(
                "Too many attachments for a single turn.",
            ));
        }
        self.db.transaction(|conn| {
            let mut records = Vec::with_capacity(attachment_ids.len());
            let mut total_bytes: usize = 0;
            for aid in attachment_ids {
                let rec = conn
                    .query_row(
                        "SELECT id, company_id, conversation_id, user_id, message_id, filename,
                                mime_type, size_bytes, bytes, extracted_text, created_at
                           FROM chat_attachments
                          WHERE company_id = ?1 AND conversation_id = ?2 AND id = ?3",
                        params![company_id, conversation_id, aid],
                        row_to_attachment,
                    )
                    .optional()
                    .map_err(map_sqlite_err)?
                    .ok_or_else(|| AppError::not_found("Attachment not found."))?;
                total_bytes += rec.size_bytes as usize;
                if total_bytes > CHAT_ATTACHMENT_TOTAL_BYTES {
                    return Err(AppError::validation(
                        "Combined attachment size exceeds 20 MiB.",
                    ));
                }
                conn.execute(
                    "UPDATE chat_attachments SET message_id = ?1 WHERE id = ?2",
                    params![message_id, aid],
                )
                .map_err(map_sqlite_err)?;
                records.push(rec);
            }
            Ok(records)
        })
    }

    /// Lists attachment views attached to a message.
    pub fn list_for_message(
        &self,
        company_id: &str,
        conversation_id: &str,
        message_id: &str,
    ) -> AppResult<Vec<ChatAttachmentView>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, filename, mime_type, size_bytes, created_at
                       FROM chat_attachments
                      WHERE company_id = ?1 AND conversation_id = ?2 AND message_id = ?3
                      ORDER BY created_at ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, conversation_id, message_id], |r| {
                    let id: String = r.get(0)?;
                    let filename: String = r.get(1)?;
                    let mime_type: String = r.get(2)?;
                    let size_bytes: i64 = r.get(3)?;
                    let created_at: String = r.get(4)?;
                    Ok(ChatAttachmentView {
                        kind: if mime_type.starts_with("image/") {
                            "image".to_string()
                        } else {
                            "document".to_string()
                        },
                        url: format!("/api/conversations/{conversation_id}/attachments/{id}"),
                        id,
                        filename,
                        mime_type,
                        size_bytes,
                        created_at,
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

    /// Deletes a pending (unattached) attachment.
    pub fn delete_pending(
        &self,
        company_id: &str,
        conversation_id: &str,
        id: &str,
    ) -> AppResult<()> {
        self.db.with_conn(|conn| {
            let changed = conn
                .execute(
                    "DELETE FROM chat_attachments
                      WHERE company_id = ?1 AND conversation_id = ?2 AND id = ?3 AND message_id IS NULL",
                    params![company_id, conversation_id, id],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Pending attachment not found."));
            }
            Ok(())
        })
    }
}

fn row_to_attachment(r: &rusqlite::Row<'_>) -> rusqlite::Result<ChatAttachmentRecord> {
    Ok(ChatAttachmentRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        conversation_id: r.get(2)?,
        user_id: r.get(3)?,
        message_id: r.get(4)?,
        filename: r.get(5)?,
        mime_type: r.get(6)?,
        size_bytes: r.get(7)?,
        bytes: r.get(8)?,
        extracted_text: r.get(9)?,
        created_at: r.get(10)?,
    })
}
