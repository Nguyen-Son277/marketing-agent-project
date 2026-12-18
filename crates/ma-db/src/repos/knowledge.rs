//! Knowledge base document, section, chunk, FTS5 lexical search, float32 vector search,
//! and classification job repository.
//!
//! All searches enforce `company_id` isolation and pre-filter by allowed `kb_acl`
//! categories BEFORE scoring so unauthorized chunks can never enter top-k results.

use std::collections::{HashMap, HashSet};

use rusqlite::{params, OptionalExtension};

use ma_core::{new_id, now_iso, sha256_hex, AppError, AppResult};

use crate::database::{map_sqlite_err, Database};
use crate::models::{
    ClassificationJobRecord, KbChunkRecord, KbDigestRecord, KbDocumentRecord, KbIndexJobRecord,
    KbSectionRecord,
};
use crate::vector::{cosine_similarity, decode_vector, encode_vector};

/// Input for creating or updating a knowledge document.
#[derive(Debug, Clone)]
pub struct UpsertDocumentInput {
    pub company_id: String,
    pub path: String,
    pub title: String,
    pub category: String,
    pub tags: Vec<String>,
    pub content: String,
    pub source: String,
    pub created_by: Option<String>,
    pub original_name: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub storage_key: Option<String>,
    pub original_checksum: Option<String>,
    pub image_product: Option<String>,
    pub image_brand: Option<String>,
    pub image_description: Option<String>,
    pub image_analysis_status: Option<String>,
}

/// Chunk input persisted alongside a document.
#[derive(Debug, Clone)]
pub struct ChunkInput {
    pub ordinal: i64,
    pub text: String,
    pub heading_path: Option<String>,
    pub tokens: i64,
    pub section_id: Option<String>,
    pub category: Option<String>,
}

/// Single candidate returned by either FTS5 lexical search or float32 vector search.
#[derive(Debug, Clone)]
pub struct SearchCandidate {
    pub chunk_id: String,
    pub document_id: String,
    pub path: String,
    pub title: String,
    pub category: String,
    pub section_id: Option<String>,
    pub heading_path: Option<String>,
    pub text: String,
    pub score: f64,
    /// Last time the parent document's content changed (ISO-8601), used for recency ranking.
    pub updated_at: String,
}

/// Knowledge base aggregate counts for a company.
#[derive(Debug, Clone, Default)]
pub struct KbStats {
    pub documents: i64,
    pub chunks: i64,
    pub embedded: i64,
}

/// Per-document chunk, embedding, and token aggregates used by the Knowledge Profile view.
#[derive(Debug, Clone, Default)]
pub struct DocumentChunkStats {
    pub chunk_count: i64,
    pub embedded_count: i64,
    pub total_tokens: i64,
}

/// Input for inline content and metadata remediation on an existing knowledge document.
#[derive(Debug, Clone)]
pub struct UpdateDocumentContentInput {
    pub company_id: String,
    pub doc_id: String,
    pub title: Option<String>,
    pub category: Option<String>,
    pub tags: Option<Vec<String>>,
    pub content: String,
    /// When true, removes offset-based `kb_sections` that no longer align with edited text.
    pub clear_sections: bool,
    /// When true, marks any existing classification job `'ready'` so edited text is searchable immediately.
    pub mark_classification_ready: bool,
}

/// Repository managing `kb_documents`, `kb_sections`, `kb_chunks`, `kb_chunks_fts`,
/// `kb_embeddings`, `kb_index_jobs`, and `kb_classification_jobs`.
#[derive(Clone)]
pub struct KnowledgeRepo {
    db: Database,
}

impl KnowledgeRepo {
    /// Creates a new `KnowledgeRepo`.
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    /// Upserts a document keyed by `(company_id, path)` and replaces all its chunks and FTS5 entries.
    pub fn upsert_document_and_chunks(
        &self,
        input: UpsertDocumentInput,
        chunks: &[ChunkInput],
    ) -> AppResult<(KbDocumentRecord, Vec<KbChunkRecord>)> {
        let checksum = sha256_hex(&input.content);
        let tags_json = serde_json::to_string(&input.tags).unwrap_or_else(|_| "[]".to_string());
        let now = now_iso();

        let doc_id = self.db.transaction(|conn| {
            // `content_updated_at` only moves when the content checksum actually changes, so
            // metadata-only edits (title, tags, category) never make a document look newer.
            let existing: Option<(String, i64)> = conn
                .query_row(
                    "SELECT id, version FROM kb_documents WHERE company_id = ?1 AND path = ?2",
                    params![input.company_id, input.path],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()
                .map_err(map_sqlite_err)?;

            let doc_id = if let Some((id, version)) = existing {
                conn.execute(
                    "UPDATE kb_documents
                        SET title = ?1, category = ?2, tags_json = ?3, checksum = ?4,
                            content = ?5, version = ?6, source = ?7, updated_at = ?8,
                            original_name = COALESCE(?9, original_name),
                            mime_type = COALESCE(?10, mime_type),
                            size_bytes = COALESCE(?11, size_bytes),
                            storage_key = COALESCE(?12, storage_key),
                            original_checksum = COALESCE(?13, original_checksum),
                            image_product = COALESCE(?14, image_product),
                            image_brand = COALESCE(?15, image_brand),
                            image_description = COALESCE(?16, image_description),
                            image_analysis_status = COALESCE(?17, image_analysis_status),
                            content_updated_at = CASE
                              WHEN checksum <> ?4 OR content_updated_at IS NULL THEN ?8
                              ELSE content_updated_at
                            END
                      WHERE id = ?18",
                    params![
                        input.title,
                        input.category,
                        tags_json,
                        checksum,
                        input.content,
                        version + 1,
                        input.source,
                        now,
                        input.original_name,
                        input.mime_type,
                        input.size_bytes,
                        input.storage_key,
                        input.original_checksum,
                        input.image_product,
                        input.image_brand,
                        input.image_description,
                        input.image_analysis_status,
                        id
                    ],
                )
                .map_err(map_sqlite_err)?;
                id
            } else {
                let id = new_id();
                conn.execute(
                    "INSERT INTO kb_documents
                       (id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        version, source, created_by, created_at, updated_at, content_updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, 1, ?18, ?19, ?20, ?20, ?20)",
                    params![
                        id,
                        input.company_id,
                        input.path,
                        input.title,
                        input.category,
                        tags_json,
                        checksum,
                        input.content,
                        input.original_name,
                        input.mime_type,
                        input.size_bytes,
                        input.storage_key,
                        input.original_checksum,
                        input.image_product,
                        input.image_brand,
                        input.image_description,
                        input.image_analysis_status.as_deref().unwrap_or("none"),
                        input.source,
                        input.created_by,
                        now
                    ],
                )
                .map_err(map_sqlite_err)?;
                id
            };

            // Delete FTS5 virtual table entries BEFORE deleting kb_chunks to avoid orphan rows.
            conn.execute(
                "DELETE FROM kb_chunks_fts WHERE chunk_id IN (SELECT id FROM kb_chunks WHERE document_id = ?1)",
                [doc_id.as_str()],
            )
            .map_err(map_sqlite_err)?;
            conn.execute("DELETE FROM kb_chunks WHERE document_id = ?1", [doc_id.as_str()])
                .map_err(map_sqlite_err)?;

            for chunk in chunks {
                let chunk_id = new_id();
                conn.execute(
                    "INSERT INTO kb_chunks (id, document_id, company_id, ordinal, text, heading_path, tokens, section_id, category)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        chunk_id,
                        doc_id,
                        input.company_id,
                        chunk.ordinal,
                        chunk.text,
                        chunk.heading_path,
                        chunk.tokens,
                        chunk.section_id,
                        chunk.category
                    ],
                )
                .map_err(map_sqlite_err)?;
                conn.execute(
                    "INSERT INTO kb_chunks_fts (text, chunk_id, company_id) VALUES (?1, ?2, ?3)",
                    params![chunk.text, chunk_id, input.company_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(doc_id)
        })?;

        let doc = self
            .find_document_by_id(&input.company_id, &doc_id)?
            .ok_or_else(|| AppError::internal("Upserted document not found."))?;
        let stored_chunks = self.list_chunks_for_document(&doc_id)?;
        Ok((doc, stored_chunks))
    }

    /// Replaces chunks and FTS5 rows for an existing document without changing document metadata.
    pub fn replace_chunks(
        &self,
        company_id: &str,
        document_id: &str,
        chunks: &[ChunkInput],
    ) -> AppResult<Vec<KbChunkRecord>> {
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM kb_chunks_fts WHERE chunk_id IN (SELECT id FROM kb_chunks WHERE document_id = ?1)",
                [document_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute("DELETE FROM kb_chunks WHERE document_id = ?1", [document_id])
                .map_err(map_sqlite_err)?;
            for chunk in chunks {
                let chunk_id = new_id();
                conn.execute(
                    "INSERT INTO kb_chunks (id, document_id, company_id, ordinal, text, heading_path, tokens, section_id, category)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        chunk_id,
                        document_id,
                        company_id,
                        chunk.ordinal,
                        chunk.text,
                        chunk.heading_path,
                        chunk.tokens,
                        chunk.section_id,
                        chunk.category
                    ],
                )
                .map_err(map_sqlite_err)?;
                conn.execute(
                    "INSERT INTO kb_chunks_fts (text, chunk_id, company_id) VALUES (?1, ?2, ?3)",
                    params![chunk.text, chunk_id, company_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;
        self.list_chunks_for_document(document_id)
    }

    /// Stores a float32 embedding vector for a chunk.
    pub fn upsert_embedding(
        &self,
        company_id: &str,
        chunk_id: &str,
        model: &str,
        vector: &[f32],
    ) -> AppResult<()> {
        let (blob, norm) = encode_vector(vector);
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO kb_embeddings (chunk_id, company_id, dim, norm, vec, model, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (chunk_id) DO UPDATE SET
                   dim = excluded.dim,
                   norm = excluded.norm,
                   vec = excluded.vec,
                   model = excluded.model,
                   created_at = excluded.created_at",
                params![chunk_id, company_id, vector.len() as i64, norm, blob, model, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Finds a document by `(company_id, path)`.
    pub fn find_document(
        &self,
        company_id: &str,
        path: &str,
    ) -> AppResult<Option<KbDocumentRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        image_analysis_error, mtime, version, source, created_by, created_at, updated_at,
                        content_updated_at, superseded_by, superseded_at
                   FROM kb_documents WHERE company_id = ?1 AND path = ?2",
                params![company_id, path],
                row_to_document,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds a document by `(company_id, id)`.
    pub fn find_document_by_id(
        &self,
        company_id: &str,
        doc_id: &str,
    ) -> AppResult<Option<KbDocumentRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        image_analysis_error, mtime, version, source, created_by, created_at, updated_at,
                        content_updated_at, superseded_by, superseded_at
                   FROM kb_documents WHERE company_id = ?1 AND id = ?2",
                params![company_id, doc_id],
                row_to_document,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Finds an uploaded document by original file SHA-256 checksum to detect duplicates.
    pub fn find_document_by_original_checksum(
        &self,
        company_id: &str,
        checksum: &str,
    ) -> AppResult<Option<KbDocumentRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        image_analysis_error, mtime, version, source, created_by, created_at, updated_at,
                        content_updated_at, superseded_by, superseded_at
                   FROM kb_documents WHERE company_id = ?1 AND original_checksum = ?2 LIMIT 1",
                params![company_id, checksum],
                row_to_document,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Lists documents for `company_id` with optional category and substring search filters.
    pub fn list_documents(
        &self,
        company_id: &str,
        category: Option<&str>,
        query: Option<&str>,
    ) -> AppResult<Vec<KbDocumentRecord>> {
        self.db.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        image_analysis_error, mtime, version, source, created_by, created_at, updated_at,
                        content_updated_at, superseded_by, superseded_at
                   FROM kb_documents WHERE company_id = ?1",
            );
            let mut vals: Vec<String> = vec![company_id.to_string()];
            if let Some(cat) = category.filter(|c| !c.is_empty() && *c != "all") {
                vals.push(cat.to_string());
                sql.push_str(&format!(" AND category = ?{}", vals.len()));
            }
            if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                let pat = format!("%{}%", q.to_ascii_lowercase());
                vals.push(pat);
                let idx = vals.len();
                sql.push_str(&format!(
                    " AND (lower(title) LIKE ?{idx} OR lower(path) LIKE ?{idx} OR lower(tags_json) LIKE ?{idx} OR lower(COALESCE(image_product,'')) LIKE ?{idx} OR lower(COALESCE(image_brand,'')) LIKE ?{idx})"
                ));
            }
            sql.push_str(" ORDER BY updated_at DESC, id DESC");

            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(vals.iter()), row_to_document)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Lists product image documents for `company_id` matching an optional query string.
    pub fn list_product_images(
        &self,
        company_id: &str,
        query: Option<&str>,
        limit: usize,
    ) -> AppResult<Vec<KbDocumentRecord>> {
        self.db.with_conn(|conn| {
            let mut sql = String::from(
                "SELECT id, company_id, path, title, category, tags_json, checksum, content,
                        original_name, mime_type, size_bytes, storage_key, original_checksum,
                        image_product, image_brand, image_description, image_analysis_status,
                        image_analysis_error, mtime, version, source, created_by, created_at, updated_at,
                        content_updated_at, superseded_by, superseded_at
                   FROM kb_documents
                  WHERE company_id = ?1 AND mime_type LIKE 'image/%'",
            );
            let mut vals: Vec<rusqlite::types::Value> =
                vec![rusqlite::types::Value::Text(company_id.to_string())];
            if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                vals.push(rusqlite::types::Value::Text(format!(
                    "%{}%",
                    q.to_ascii_lowercase()
                )));
                let idx = vals.len();
                sql.push_str(&format!(
                    " AND (lower(title) LIKE ?{idx} OR lower(COALESCE(image_product,'')) LIKE ?{idx} OR lower(COALESCE(image_brand,'')) LIKE ?{idx} OR lower(COALESCE(image_description,'')) LIKE ?{idx} OR lower(tags_json) LIKE ?{idx})"
                ));
            }
            vals.push(rusqlite::types::Value::Integer(limit.clamp(1, 200) as i64));
            sql.push_str(&format!(" ORDER BY updated_at DESC LIMIT ?{}", vals.len()));

            let mut stmt = conn.prepare(&sql).map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(rusqlite::params_from_iter(vals), row_to_document)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Updates image metadata or vision analysis results for a product image document.
    #[allow(clippy::too_many_arguments)]
    pub fn update_image_metadata(
        &self,
        company_id: &str,
        doc_id: &str,
        product: Option<Option<String>>,
        brand: Option<Option<String>>,
        description: Option<Option<String>>,
        tags: Option<Vec<String>>,
        analysis_status: Option<String>,
        analysis_error: Option<Option<String>>,
    ) -> AppResult<KbDocumentRecord> {
        let current = self
            .find_document_by_id(company_id, doc_id)?
            .ok_or_else(|| AppError::not_found("Knowledge document not found."))?;
        let next_product = product.unwrap_or(current.image_product);
        let next_brand = brand.unwrap_or(current.image_brand);
        let next_desc = description.unwrap_or(current.image_description);
        let next_tags = match tags {
            Some(t) => serde_json::to_string(&t).unwrap_or_else(|_| "[]".to_string()),
            None => current.tags_json,
        };
        let next_status = analysis_status.unwrap_or(current.image_analysis_status);
        let next_error = analysis_error.unwrap_or(current.image_analysis_error);
        let now = now_iso();

        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE kb_documents
                    SET image_product = ?1, image_brand = ?2, image_description = ?3,
                        tags_json = ?4, image_analysis_status = ?5, image_analysis_error = ?6,
                        updated_at = ?7
                  WHERE company_id = ?8 AND id = ?9",
                params![
                    next_product,
                    next_brand,
                    next_desc,
                    next_tags,
                    next_status,
                    next_error,
                    now,
                    company_id,
                    doc_id
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_document_by_id(company_id, doc_id)?
            .ok_or_else(|| AppError::not_found("Knowledge document not found."))
    }

    /// Deletes a knowledge document after removing its FTS5 virtual table entries.
    pub fn delete_document(&self, company_id: &str, doc_id: &str) -> AppResult<Option<String>> {
        let existing = self.find_document_by_id(company_id, doc_id)?;
        let Some(doc) = existing else {
            return Err(AppError::not_found("Knowledge document not found."));
        };
        self.db.transaction(|conn| {
            // Auto-restore any documents that were superseded by this document before deleting it.
            conn.execute(
                "UPDATE kb_documents
                    SET superseded_by = NULL, superseded_at = NULL
                  WHERE company_id = ?1 AND superseded_by = ?2",
                params![company_id, doc_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM kb_chunks_fts WHERE chunk_id IN (SELECT id FROM kb_chunks WHERE document_id = ?1)",
                [doc_id],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM kb_documents WHERE company_id = ?1 AND id = ?2",
                params![company_id, doc_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        Ok(doc.storage_key)
    }

    /// Lists all chunks for a document ordered by ordinal.
    pub fn list_chunks_for_document(&self, document_id: &str) -> AppResult<Vec<KbChunkRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, document_id, company_id, ordinal, text, heading_path, tokens, section_id, category
                       FROM kb_chunks WHERE document_id = ?1 ORDER BY ordinal ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([document_id], |r| {
                    Ok(KbChunkRecord {
                        id: r.get(0)?,
                        document_id: r.get(1)?,
                        company_id: r.get(2)?,
                        ordinal: r.get(3)?,
                        text: r.get(4)?,
                        heading_path: r.get(5)?,
                        tokens: r.get(6)?,
                        section_id: r.get(7)?,
                        category: r.get(8)?,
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

    /// Returns whether all chunks of `document_id` currently have stored embeddings.
    pub fn is_document_indexed(&self, document_id: &str) -> AppResult<bool> {
        self.db.with_conn(|conn| {
            let (total, embedded): (i64, i64) = conn
                .query_row(
                    "SELECT COUNT(c.id), COUNT(e.chunk_id)
                       FROM kb_chunks c
                       LEFT JOIN kb_embeddings e ON e.chunk_id = c.id
                      WHERE c.document_id = ?1",
                    [document_id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(map_sqlite_err)?;
            Ok(total > 0 && total == embedded)
        })
    }

    /// Returns document, chunk, and fully-embedded-document counts for a company.
    pub fn stats(&self, company_id: &str) -> AppResult<KbStats> {
        self.db.with_conn(|conn| {
            let documents: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_documents WHERE company_id = ?1",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            let chunks: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_chunks WHERE company_id = ?1",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            let embedded: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_documents d
                      WHERE d.company_id = ?1
                        AND EXISTS (SELECT 1 FROM kb_chunks c WHERE c.document_id = d.id)
                        AND NOT EXISTS (
                          SELECT 1 FROM kb_chunks c
                           LEFT JOIN kb_embeddings e ON e.chunk_id = c.id
                          WHERE c.document_id = d.id AND e.chunk_id IS NULL
                        )",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok(KbStats {
                documents,
                chunks,
                embedded,
            })
        })
    }

    /// Executes FTS5 `bm25` lexical search pre-filtered by `company_id` and `allowed_categories`.
    pub fn lexical_search(
        &self,
        company_id: &str,
        allowed_categories: &[String],
        query: &str,
        limit: usize,
    ) -> AppResult<Vec<SearchCandidate>> {
        if allowed_categories.is_empty() {
            return Ok(Vec::new());
        }
        let sanitized = sanitize_fts_query(query);
        if sanitized.is_empty() {
            return Ok(Vec::new());
        }
        let allowed_set: HashSet<&str> = allowed_categories.iter().map(String::as_str).collect();

        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.document_id, d.path, d.title,
                            COALESCE(c.category, d.category) AS eff_cat,
                            c.section_id, c.heading_path, c.text,
                            bm25(kb_chunks_fts) AS rank_score,
                            COALESCE(d.content_updated_at, d.updated_at) AS fresh_at
                       FROM kb_chunks_fts
                       JOIN kb_chunks c ON c.id = kb_chunks_fts.chunk_id
                       JOIN kb_documents d ON d.id = c.document_id
                       LEFT JOIN kb_classification_jobs j ON j.document_id = d.id
                      WHERE kb_chunks_fts MATCH ?1
                        AND kb_chunks_fts.company_id = ?2
                        AND d.superseded_by IS NULL
                        AND (j.status IS NULL OR j.status = 'ready')
                      ORDER BY rank_score ASC
                      LIMIT ?3",
                )
                .map_err(map_sqlite_err)?;

            let fetch_limit = (limit * 4).max(40) as i64;
            let rows = stmt
                .query_map(params![sanitized, company_id, fetch_limit], |r| {
                    Ok(SearchCandidate {
                        chunk_id: r.get(0)?,
                        document_id: r.get(1)?,
                        path: r.get(2)?,
                        title: r.get(3)?,
                        category: r.get(4)?,
                        section_id: r.get(5)?,
                        heading_path: r.get(6)?,
                        text: r.get(7)?,
                        score: -r.get::<_, f64>(8)?,
                        updated_at: r.get(9)?,
                    })
                })
                .map_err(map_sqlite_err)?;

            let mut out = Vec::new();
            for r in rows {
                let cand = r.map_err(map_sqlite_err)?;
                if allowed_set.contains(cand.category.as_str()) {
                    out.push(cand);
                    if out.len() >= limit {
                        break;
                    }
                }
            }
            Ok(out)
        })
    }

    /// Executes full-scan float32 cosine vector search pre-filtered by `company_id`,
    /// `allowed_categories`, and embedding `model_name`.
    pub fn vector_search(
        &self,
        company_id: &str,
        allowed_categories: &[String],
        model_name: &str,
        query_vec: &[f32],
        limit: usize,
    ) -> AppResult<Vec<SearchCandidate>> {
        if allowed_categories.is_empty() || query_vec.is_empty() {
            return Ok(Vec::new());
        }
        let allowed_set: HashSet<&str> = allowed_categories.iter().map(String::as_str).collect();

        let mut scored: Vec<SearchCandidate> = self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.id, c.document_id, d.path, d.title,
                            COALESCE(c.category, d.category) AS eff_cat,
                            c.section_id, c.heading_path, c.text,
                            e.dim, e.norm, e.vec,
                            COALESCE(d.content_updated_at, d.updated_at) AS fresh_at
                       FROM kb_embeddings e
                       JOIN kb_chunks c ON c.id = e.chunk_id
                       JOIN kb_documents d ON d.id = c.document_id
                       LEFT JOIN kb_classification_jobs j ON j.document_id = d.id
                      WHERE e.company_id = ?1
                        AND e.model = ?2
                        AND d.superseded_by IS NULL
                        AND (j.status IS NULL OR j.status = 'ready')",
                )
                .map_err(map_sqlite_err)?;

            let rows = stmt
                .query_map(params![company_id, model_name], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, Option<String>>(5)?,
                        r.get::<_, Option<String>>(6)?,
                        r.get::<_, String>(7)?,
                        r.get::<_, i64>(8)?,
                        r.get::<_, f64>(9)?,
                        r.get::<_, Vec<u8>>(10)?,
                        r.get::<_, String>(11)?,
                    ))
                })
                .map_err(map_sqlite_err)?;

            let mut out = Vec::new();
            for row in rows {
                let (
                    chunk_id,
                    document_id,
                    path,
                    title,
                    category,
                    section_id,
                    heading_path,
                    text,
                    dim,
                    norm,
                    blob,
                    fresh_at,
                ) = row.map_err(map_sqlite_err)?;
                if !allowed_set.contains(category.as_str()) {
                    continue;
                }
                if dim as usize != query_vec.len() {
                    continue;
                }
                let stored = decode_vector(&blob, dim as usize);
                let sim = cosine_similarity(query_vec, &stored, norm);
                if sim > 0.0 {
                    out.push(SearchCandidate {
                        chunk_id,
                        document_id,
                        path,
                        title,
                        category,
                        section_id,
                        heading_path,
                        text,
                        score: sim,
                        updated_at: fresh_at,
                    });
                }
            }
            Ok(out)
        })?;

        scored.sort_by(|a, b| {
            b.score
                .partial_cmp(&a.score)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        scored.truncate(limit);
        Ok(scored)
    }

    /* ----------------------------------------- sections & classification */

    /// Lists classified sections for a document ordered by ordinal.
    pub fn list_sections(
        &self,
        company_id: &str,
        document_id: &str,
    ) -> AppResult<Vec<KbSectionRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, document_id, ordinal, start_offset, end_offset,
                            title, category, tags_json, confidence, assignment_source
                       FROM kb_sections
                      WHERE company_id = ?1 AND document_id = ?2
                      ORDER BY ordinal ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, document_id], |r| {
                    Ok(KbSectionRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        document_id: r.get(2)?,
                        ordinal: r.get(3)?,
                        start_offset: r.get(4)?,
                        end_offset: r.get(5)?,
                        title: r.get(6)?,
                        category: r.get(7)?,
                        tags_json: r.get(8)?,
                        confidence: r.get(9)?,
                        assignment_source: r.get(10)?,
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

    /// Replaces sections for a document inside a transaction.
    pub fn replace_sections(
        &self,
        company_id: &str,
        document_id: &str,
        sections: &[KbSectionRecord],
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            conn.execute(
                "DELETE FROM kb_sections WHERE company_id = ?1 AND document_id = ?2",
                params![company_id, document_id],
            )
            .map_err(map_sqlite_err)?;
            for sec in sections {
                conn.execute(
                    "INSERT INTO kb_sections
                       (id, company_id, document_id, ordinal, start_offset, end_offset,
                        title, category, tags_json, confidence, assignment_source)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                    params![
                        sec.id,
                        company_id,
                        document_id,
                        sec.ordinal,
                        sec.start_offset,
                        sec.end_offset,
                        sec.title,
                        sec.category,
                        sec.tags_json,
                        sec.confidence,
                        sec.assignment_source
                    ],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })
    }

    /// Updates a single section's manually overridden category and propagates to its chunks.
    pub fn update_section_category(
        &self,
        company_id: &str,
        document_id: &str,
        section_id: &str,
        category: &str,
        tags: Option<&[String]>,
    ) -> AppResult<()> {
        self.db.transaction(|conn| {
            let changed = if let Some(tag_list) = tags {
                let tags_json =
                    serde_json::to_string(tag_list).unwrap_or_else(|_| "[]".to_string());
                conn.execute(
                    "UPDATE kb_sections
                        SET category = ?1, tags_json = ?2, assignment_source = 'manual'
                      WHERE company_id = ?3 AND document_id = ?4 AND id = ?5",
                    params![category, tags_json, company_id, document_id, section_id],
                )
                .map_err(map_sqlite_err)?
            } else {
                conn.execute(
                    "UPDATE kb_sections
                        SET category = ?1, assignment_source = 'manual'
                      WHERE company_id = ?2 AND document_id = ?3 AND id = ?4",
                    params![category, company_id, document_id, section_id],
                )
                .map_err(map_sqlite_err)?
            };
            if changed == 0 {
                return Err(AppError::not_found("Knowledge section not found."));
            }
            conn.execute(
                "UPDATE kb_chunks SET category = ?1 WHERE company_id = ?2 AND section_id = ?3",
                params![category, company_id, section_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Enqueues or resets a background auto-classification job for a document.
    pub fn enqueue_classification_job(
        &self,
        company_id: &str,
        document_id: &str,
    ) -> AppResult<ClassificationJobRecord> {
        let now = now_iso();
        let id = new_id();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO kb_classification_jobs
                   (id, company_id, document_id, status, error, attempts, next_attempt_at, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 'pending', NULL, 0, NULL, ?4, ?4)
                 ON CONFLICT (company_id, document_id) DO UPDATE SET
                   status = 'pending', error = NULL, next_attempt_at = NULL, updated_at = excluded.updated_at",
                params![id, company_id, document_id, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.find_classification_job(company_id, document_id)?
            .ok_or_else(|| AppError::internal("Classification job not found."))
    }

    /// Finds the classification job for a document.
    pub fn find_classification_job(
        &self,
        company_id: &str,
        document_id: &str,
    ) -> AppResult<Option<ClassificationJobRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, company_id, document_id, status, error, attempts, next_attempt_at, created_at, updated_at
                   FROM kb_classification_jobs
                  WHERE company_id = ?1 AND document_id = ?2",
                params![company_id, document_id],
                row_to_classification_job,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Counts documents with failed background classification jobs for `company_id`.
    pub fn count_failed_classification_jobs(&self, company_id: &str) -> AppResult<i64> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT COUNT(*) FROM kb_classification_jobs WHERE company_id = ?1 AND status = 'failed'",
                [company_id],
                |r| r.get(0),
            )
            .map_err(map_sqlite_err)
        })
    }

    /// Recovers interrupted `'running'` classification jobs back to `'pending'` on startup.
    pub fn recover_running_classification_jobs(&self) -> AppResult<usize> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            let n = conn
                .execute(
                    "UPDATE kb_classification_jobs SET status = 'pending', updated_at = ?1 WHERE status = 'running'",
                    [now],
                )
                .map_err(map_sqlite_err)?;
            Ok(n)
        })
    }

    /// Claims the oldest due `'pending'` classification job atomically.
    pub fn claim_next_classification_job(&self) -> AppResult<Option<ClassificationJobRecord>> {
        let now = now_iso();
        self.db.transaction(|conn| {
            let candidate: Option<ClassificationJobRecord> = conn
                .query_row(
                    "SELECT id, company_id, document_id, status, error, attempts, next_attempt_at, created_at, updated_at
                       FROM kb_classification_jobs
                      WHERE status = 'pending' AND (next_attempt_at IS NULL OR next_attempt_at <= ?1)
                      ORDER BY created_at ASC LIMIT 1",
                    [now.as_str()],
                    row_to_classification_job,
                )
                .optional()
                .map_err(map_sqlite_err)?;
            let Some(mut job) = candidate else {
                return Ok(None);
            };
            conn.execute(
                "UPDATE kb_classification_jobs SET status = 'running', attempts = attempts + 1, updated_at = ?1 WHERE id = ?2",
                params![now, job.id],
            )
            .map_err(map_sqlite_err)?;
            job.status = "running".to_string();
            job.attempts += 1;
            job.updated_at = now;
            Ok(Some(job))
        })
    }

    /// Updates status/error/retry schedule on a classification job.
    pub fn finish_classification_job(
        &self,
        job_id: &str,
        status: &str,
        error: Option<&str>,
        next_attempt_at: Option<&str>,
    ) -> AppResult<()> {
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE kb_classification_jobs
                    SET status = ?1, error = ?2, next_attempt_at = ?3, updated_at = ?4
                  WHERE id = ?5",
                params![status, error, next_attempt_at, now, job_id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
    }

    /// Requeues all failed classification jobs for a company.
    pub fn retry_failed_classification_jobs(&self, company_id: &str) -> AppResult<(i64, i64, i64)> {
        let now = now_iso();
        self.db.transaction(|conn| {
            conn.execute(
                "UPDATE kb_classification_jobs
                    SET status = 'pending', error = NULL, attempts = 0, next_attempt_at = NULL, updated_at = ?1
                  WHERE company_id = ?2 AND status = 'failed'",
                params![now, company_id],
            )
            .map_err(map_sqlite_err)?;
            let queued: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_classification_jobs WHERE company_id = ?1 AND status = 'pending'",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            let processing: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_classification_jobs WHERE company_id = ?1 AND status = 'running'",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            let failed: i64 = conn
                .query_row(
                    "SELECT COUNT(*) FROM kb_classification_jobs WHERE company_id = ?1 AND status = 'failed'",
                    [company_id],
                    |r| r.get(0),
                )
                .map_err(map_sqlite_err)?;
            Ok((queued, processing, failed))
        })
    }

    /// Records a knowledge indexing job log entry.
    pub fn record_index_job(
        &self,
        company_id: &str,
        document_id: Option<&str>,
        status: &str,
        chunks: i64,
        error: Option<&str>,
    ) -> AppResult<KbIndexJobRecord> {
        let id = new_id();
        let now = now_iso();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO kb_index_jobs (id, company_id, document_id, status, chunks, error, started_at, finished_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
                params![id, company_id, document_id, status, chunks, error, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(KbIndexJobRecord {
                id,
                company_id: company_id.to_string(),
                document_id: document_id.map(str::to_string),
                status: status.to_string(),
                chunks,
                error: error.map(str::to_string),
                started_at: now.clone(),
                finished_at: Some(now),
            })
        })
    }

    /// Lists recent knowledge index jobs for a company.
    pub fn list_index_jobs(
        &self,
        company_id: &str,
        limit: usize,
    ) -> AppResult<Vec<KbIndexJobRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, document_id, status, chunks, error, started_at, finished_at
                       FROM kb_index_jobs WHERE company_id = ?1 ORDER BY started_at DESC LIMIT ?2",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map(params![company_id, limit as i64], |r| {
                    Ok(KbIndexJobRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        document_id: r.get(2)?,
                        status: r.get(3)?,
                        chunks: r.get(4)?,
                        error: r.get(5)?,
                        started_at: r.get(6)?,
                        finished_at: r.get(7)?,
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

    /* -------------------------------------- knowledge profile & digests */

    /// Lists all classified sections across every document of `company_id` in one query.
    pub fn list_all_sections_for_company(
        &self,
        company_id: &str,
    ) -> AppResult<Vec<KbSectionRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, document_id, ordinal, start_offset, end_offset,
                            title, category, tags_json, confidence, assignment_source
                       FROM kb_sections
                      WHERE company_id = ?1
                      ORDER BY document_id ASC, ordinal ASC",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok(KbSectionRecord {
                        id: r.get(0)?,
                        company_id: r.get(1)?,
                        document_id: r.get(2)?,
                        ordinal: r.get(3)?,
                        start_offset: r.get(4)?,
                        end_offset: r.get(5)?,
                        title: r.get(6)?,
                        category: r.get(7)?,
                        tags_json: r.get(8)?,
                        confidence: r.get(9)?,
                        assignment_source: r.get(10)?,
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

    /// Lists all classification jobs for `company_id` in one query.
    pub fn list_classification_jobs_for_company(
        &self,
        company_id: &str,
    ) -> AppResult<Vec<ClassificationJobRecord>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT id, company_id, document_id, status, error, attempts, next_attempt_at, created_at, updated_at
                       FROM kb_classification_jobs
                      WHERE company_id = ?1",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], row_to_classification_job)
                .map_err(map_sqlite_err)?;
            let mut out = Vec::new();
            for r in rows {
                out.push(r.map_err(map_sqlite_err)?);
            }
            Ok(out)
        })
    }

    /// Aggregates chunk count, embedded chunk count, and total token count per document for `company_id`.
    pub fn list_chunk_stats_by_document(
        &self,
        company_id: &str,
    ) -> AppResult<HashMap<String, DocumentChunkStats>> {
        self.db.with_conn(|conn| {
            let mut stmt = conn
                .prepare(
                    "SELECT c.document_id,
                            COUNT(c.id) AS chunk_count,
                            COUNT(e.chunk_id) AS embedded_count,
                            COALESCE(SUM(c.tokens), 0) AS total_tokens
                       FROM kb_chunks c
                       LEFT JOIN kb_embeddings e ON e.chunk_id = c.id
                      WHERE c.company_id = ?1
                      GROUP BY c.document_id",
                )
                .map_err(map_sqlite_err)?;
            let rows = stmt
                .query_map([company_id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        DocumentChunkStats {
                            chunk_count: r.get(1)?,
                            embedded_count: r.get(2)?,
                            total_tokens: r.get(3)?,
                        },
                    ))
                })
                .map_err(map_sqlite_err)?;
            let mut out = HashMap::new();
            for r in rows {
                let (doc_id, stats) = r.map_err(map_sqlite_err)?;
                out.insert(doc_id, stats);
            }
            Ok(out)
        })
    }

    /// Updates an existing document's text content and optional metadata in place while preserving
    /// uploaded binary storage metadata, atomically replacing chunks and FTS5 rows.
    pub fn update_document_content(
        &self,
        input: UpdateDocumentContentInput,
        chunks: &[ChunkInput],
    ) -> AppResult<(KbDocumentRecord, Vec<KbChunkRecord>)> {
        let existing = self
            .find_document_by_id(&input.company_id, &input.doc_id)?
            .ok_or_else(|| AppError::not_found("Knowledge document not found."))?;

        let next_title = input
            .title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or(existing.title);
        let next_category = input.category.unwrap_or(existing.category);
        let next_tags_json = match input.tags {
            Some(tags) => serde_json::to_string(&tags).unwrap_or_else(|_| "[]".to_string()),
            None => existing.tags_json,
        };
        let next_checksum = sha256_hex(&input.content);
        let next_version = existing.version + 1;
        let now = now_iso();
        let next_content_updated_at = if next_checksum != existing.checksum {
            now.clone()
        } else {
            existing.content_updated_at.clone()
        };

        self.db.transaction(|conn| {
            let changed = conn
                .execute(
                    "UPDATE kb_documents
                        SET title = ?1, category = ?2, tags_json = ?3, checksum = ?4,
                            content = ?5, version = ?6, updated_at = ?7, content_updated_at = ?10
                      WHERE company_id = ?8 AND id = ?9",
                    params![
                        next_title,
                        next_category,
                        next_tags_json,
                        next_checksum,
                        input.content,
                        next_version,
                        now,
                        input.company_id,
                        input.doc_id,
                        next_content_updated_at
                    ],
                )
                .map_err(map_sqlite_err)?;
            if changed == 0 {
                return Err(AppError::not_found("Knowledge document not found."));
            }

            if input.clear_sections {
                conn.execute(
                    "DELETE FROM kb_sections WHERE company_id = ?1 AND document_id = ?2",
                    params![input.company_id, input.doc_id],
                )
                .map_err(map_sqlite_err)?;
            }

            if input.mark_classification_ready {
                conn.execute(
                    "UPDATE kb_classification_jobs
                        SET status = 'ready', error = NULL, next_attempt_at = NULL, updated_at = ?1
                      WHERE company_id = ?2 AND document_id = ?3",
                    params![now, input.company_id, input.doc_id],
                )
                .map_err(map_sqlite_err)?;
            }

            // Delete FTS5 virtual table entries BEFORE deleting kb_chunks to avoid orphan rows.
            conn.execute(
                "DELETE FROM kb_chunks_fts WHERE chunk_id IN (SELECT id FROM kb_chunks WHERE document_id = ?1)",
                [input.doc_id.as_str()],
            )
            .map_err(map_sqlite_err)?;
            conn.execute(
                "DELETE FROM kb_chunks WHERE document_id = ?1",
                [input.doc_id.as_str()],
            )
            .map_err(map_sqlite_err)?;

            for chunk in chunks {
                let chunk_id = new_id();
                conn.execute(
                    "INSERT INTO kb_chunks (id, document_id, company_id, ordinal, text, heading_path, tokens, section_id, category)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        chunk_id,
                        input.doc_id,
                        input.company_id,
                        chunk.ordinal,
                        chunk.text,
                        chunk.heading_path,
                        chunk.tokens,
                        chunk.section_id,
                        chunk.category
                    ],
                )
                .map_err(map_sqlite_err)?;
                conn.execute(
                    "INSERT INTO kb_chunks_fts (text, chunk_id, company_id) VALUES (?1, ?2, ?3)",
                    params![chunk.text, chunk_id, input.company_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;

        let updated = self
            .find_document_by_id(&input.company_id, &input.doc_id)?
            .ok_or_else(|| AppError::not_found("Knowledge document not found."))?;
        let stored_chunks = self.list_chunks_for_document(&input.doc_id)?;
        Ok((updated, stored_chunks))
    }

    /// Fetches the cached AI-synthesized project knowledge digest for `company_id`, if present.
    pub fn get_digest(&self, company_id: &str) -> AppResult<Option<KbDigestRecord>> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT company_id, locale, source_fingerprint, document_count, summary_md,
                        categories_json, conflicts_json, gaps_json, model_id,
                        tokens_in, tokens_out, cost_usd, generated_by, generated_at
                   FROM kb_digests
                  WHERE company_id = ?1",
                [company_id],
                row_to_digest,
            )
            .optional()
            .map_err(map_sqlite_err)
        })
    }

    /// Inserts or replaces the cached AI-synthesized project knowledge digest for `company_id`.
    pub fn upsert_digest(&self, record: &KbDigestRecord) -> AppResult<KbDigestRecord> {
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO kb_digests
                   (company_id, locale, source_fingerprint, document_count, summary_md,
                    categories_json, conflicts_json, gaps_json, model_id,
                    tokens_in, tokens_out, cost_usd, generated_by, generated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
                 ON CONFLICT (company_id) DO UPDATE SET
                   locale = excluded.locale,
                   source_fingerprint = excluded.source_fingerprint,
                   document_count = excluded.document_count,
                   summary_md = excluded.summary_md,
                   categories_json = excluded.categories_json,
                   conflicts_json = excluded.conflicts_json,
                   gaps_json = excluded.gaps_json,
                   model_id = excluded.model_id,
                   tokens_in = excluded.tokens_in,
                   tokens_out = excluded.tokens_out,
                   cost_usd = excluded.cost_usd,
                   generated_by = excluded.generated_by,
                   generated_at = excluded.generated_at",
                params![
                    record.company_id,
                    record.locale,
                    record.source_fingerprint,
                    record.document_count,
                    record.summary_md,
                    record.categories_json,
                    record.conflicts_json,
                    record.gaps_json,
                    record.model_id,
                    record.tokens_in,
                    record.tokens_out,
                    record.cost_usd,
                    record.generated_by,
                    record.generated_at
                ],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })?;
        self.get_digest(&record.company_id)?
            .ok_or_else(|| AppError::internal("Upserted knowledge digest not found."))
    }

    /* -------------------------------------- freshness & supersession */

    /// Marks `old_ids` as superseded by `new_id` inside one transaction, flattening any
    /// existing chains so documents previously superseded by an `old_id` point directly at `new_id`.
    pub fn supersede_documents(
        &self,
        company_id: &str,
        new_id: &str,
        old_ids: &[String],
    ) -> AppResult<Vec<KbDocumentRecord>> {
        let mut unique_old_ids: Vec<String> = Vec::new();
        let mut seen = HashSet::new();
        for id in old_ids {
            let trimmed = id.trim();
            if trimmed.is_empty() {
                continue;
            }
            if trimmed == new_id {
                return Err(AppError::validation(
                    "A document cannot supersede itself.",
                ));
            }
            if seen.insert(trimmed.to_string()) {
                unique_old_ids.push(trimmed.to_string());
            }
        }
        if unique_old_ids.is_empty() {
            return Ok(Vec::new());
        }

        let replacement = self
            .find_document_by_id(company_id, new_id)?
            .ok_or_else(|| AppError::not_found("Replacement knowledge document not found."))?;
        if replacement.superseded_by.is_some() {
            return Err(AppError::validation(
                "A superseded document cannot supersede other documents. Restore it first.",
            ));
        }
        let replacement_is_image = replacement
            .mime_type
            .as_deref()
            .map(|m| m.starts_with("image/"))
            .unwrap_or(false);

        for old_id in &unique_old_ids {
            let old_doc = self
                .find_document_by_id(company_id, old_id)?
                .ok_or_else(|| AppError::not_found("Target knowledge document not found."))?;
            let old_is_image = old_doc
                .mime_type
                .as_deref()
                .map(|m| m.starts_with("image/"))
                .unwrap_or(false);
            if old_is_image != replacement_is_image {
                return Err(AppError::validation(
                    "Cannot supersede a product image with a text document or vice versa.",
                ));
            }
        }

        let now = now_iso();
        self.db.transaction(|conn| {
            for old_id in &unique_old_ids {
                conn.execute(
                    "UPDATE kb_documents
                        SET superseded_by = ?1, superseded_at = ?2
                      WHERE company_id = ?3 AND id = ?4",
                    params![new_id, now, company_id, old_id],
                )
                .map_err(map_sqlite_err)?;
                // Flatten chains so previously superseded docs point straight to the active replacement.
                conn.execute(
                    "UPDATE kb_documents
                        SET superseded_by = ?1
                      WHERE company_id = ?2 AND superseded_by = ?3 AND id <> ?1",
                    params![new_id, company_id, old_id],
                )
                .map_err(map_sqlite_err)?;
            }
            Ok(())
        })?;

        let mut updated = Vec::with_capacity(unique_old_ids.len());
        for old_id in &unique_old_ids {
            if let Some(doc) = self.find_document_by_id(company_id, old_id)? {
                updated.push(doc);
            }
        }
        Ok(updated)
    }

    /// Restores a superseded document back to active status so AI retrieval includes it again.
    pub fn restore_document(&self, company_id: &str, doc_id: &str) -> AppResult<KbDocumentRecord> {
        let changed = self.db.with_conn(|conn| {
            conn.execute(
                "UPDATE kb_documents
                    SET superseded_by = NULL, superseded_at = NULL
                  WHERE company_id = ?1 AND id = ?2",
                params![company_id, doc_id],
            )
            .map_err(map_sqlite_err)
        })?;
        if changed == 0 {
            return Err(AppError::not_found("Knowledge document not found."));
        }
        self.find_document_by_id(company_id, doc_id)?
            .ok_or_else(|| AppError::not_found("Knowledge document not found."))
    }

    /// Finds active non-image documents in `company_id` sharing the same original filename,
    /// file stem, or title (case-insensitive) to suggest superseding an older version on upload.
    pub fn find_similar_active_documents(
        &self,
        company_id: &str,
        exclude_id: &str,
        original_name: Option<&str>,
        title: &str,
    ) -> AppResult<Vec<KbDocumentRecord>> {
        let orig_lower = original_name
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);
        let orig_stem_lower = orig_lower.as_deref().map(|name| {
            name.rsplit_once('.')
                .map(|(stem, _)| stem.to_string())
                .unwrap_or_else(|| name.to_string())
        });
        let title_lower = title.trim().to_lowercase();
        if orig_lower.is_none() && title_lower.is_empty() {
            return Ok(Vec::new());
        }

        let docs = self.list_documents(company_id, None, None)?;
        let mut matched: Vec<KbDocumentRecord> = docs
            .into_iter()
            .filter(|d| {
                if d.id == exclude_id || d.superseded_by.is_some() {
                    return false;
                }
                if d.mime_type
                    .as_deref()
                    .map(|m| m.starts_with("image/"))
                    .unwrap_or(false)
                {
                    return false;
                }
                let d_title = d.title.trim().to_lowercase();
                let d_orig = d
                    .original_name
                    .as_deref()
                    .map(|s| s.trim().to_lowercase());
                let d_stem = d_orig.as_deref().map(|name| {
                    name.rsplit_once('.')
                        .map(|(stem, _)| stem.to_string())
                        .unwrap_or_else(|| name.to_string())
                });

                let same_orig = orig_lower.is_some() && d_orig == orig_lower;
                let same_stem = orig_stem_lower
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|stem| d_stem.as_deref() == Some(stem) || d_title == stem)
                    .unwrap_or(false);
                let same_title = !title_lower.is_empty()
                    && (d_title == title_lower || d_stem.as_deref() == Some(title_lower.as_str()));

                same_orig || same_stem || same_title
            })
            .collect();

        matched.sort_by(|a, b| {
            b.content_updated_at
                .cmp(&a.content_updated_at)
                .then_with(|| b.id.cmp(&a.id))
        });
        matched.truncate(5);
        Ok(matched)
    }
}

/// Converts user search text into a safe FTS5 `OR`-joined quoted term query to prevent syntax errors.
fn sanitize_fts_query(raw: &str) -> String {
    let terms: Vec<String> = raw
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .map(str::trim)
        .filter(|t| t.chars().count() >= 2)
        .take(12)
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect();
    terms.join(" OR ")
}

fn row_to_document(r: &rusqlite::Row<'_>) -> rusqlite::Result<KbDocumentRecord> {
    Ok(KbDocumentRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        path: r.get(2)?,
        title: r.get(3)?,
        category: r.get(4)?,
        tags_json: r.get(5)?,
        checksum: r.get(6)?,
        content: r.get(7)?,
        original_name: r.get(8)?,
        mime_type: r.get(9)?,
        size_bytes: r.get(10)?,
        storage_key: r.get(11)?,
        original_checksum: r.get(12)?,
        image_product: r.get(13)?,
        image_brand: r.get(14)?,
        image_description: r.get(15)?,
        image_analysis_status: r.get(16)?,
        image_analysis_error: r.get(17)?,
        mtime: r.get(18)?,
        version: r.get(19)?,
        source: r.get(20)?,
        created_by: r.get(21)?,
        created_at: r.get(22)?,
        updated_at: r.get(23)?,
        content_updated_at: r
            .get::<_, Option<String>>(24)?
            .unwrap_or_else(|| r.get::<_, String>(23).unwrap_or_default()),
        superseded_by: r.get(25)?,
        superseded_at: r.get(26)?,
    })
}

fn row_to_classification_job(r: &rusqlite::Row<'_>) -> rusqlite::Result<ClassificationJobRecord> {
    Ok(ClassificationJobRecord {
        id: r.get(0)?,
        company_id: r.get(1)?,
        document_id: r.get(2)?,
        status: r.get(3)?,
        error: r.get(4)?,
        attempts: r.get(5)?,
        next_attempt_at: r.get(6)?,
        created_at: r.get(7)?,
        updated_at: r.get(8)?,
    })
}

fn row_to_digest(r: &rusqlite::Row<'_>) -> rusqlite::Result<KbDigestRecord> {
    Ok(KbDigestRecord {
        company_id: r.get(0)?,
        locale: r.get(1)?,
        source_fingerprint: r.get(2)?,
        document_count: r.get(3)?,
        summary_md: r.get(4)?,
        categories_json: r.get(5)?,
        conflicts_json: r.get(6)?,
        gaps_json: r.get(7)?,
        model_id: r.get(8)?,
        tokens_in: r.get(9)?,
        tokens_out: r.get(10)?,
        cost_usd: r.get(11)?,
        generated_by: r.get(12)?,
        generated_at: r.get(13)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_db() -> Database {
        Database::open(":memory:").expect("open in-memory db")
    }

    fn seed_company(db: &Database, id: &str, slug: &str) {
        let now = now_iso();
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO companies (id, name, slug, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, format!("Company {slug}"), slug, now],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
        .expect("seed company");
    }

    #[test]
    fn update_document_content_preserves_upload_metadata_and_refreshes_fts() {
        let db = test_db();
        seed_company(&db, "co-a", "co-a");
        seed_company(&db, "co-b", "co-b");
        let repo = KnowledgeRepo::new(db);

        let initial_chunks = vec![ChunkInput {
            ordinal: 0,
            text: "Old pricing is 500k VND".to_string(),
            heading_path: Some("Pricing".to_string()),
            tokens: 6,
            section_id: None,
            category: Some("00-cong-ty".to_string()),
        }];
        let (doc, _) = repo
            .upsert_document_and_chunks(
                UpsertDocumentInput {
                    company_id: "co-a".to_string(),
                    path: "00-cong-ty/uploads/deck.md".to_string(),
                    title: "Sales Deck".to_string(),
                    category: "00-cong-ty".to_string(),
                    tags: vec!["pricing".to_string()],
                    content: "Old pricing is 500k VND".to_string(),
                    source: "upload".to_string(),
                    created_by: None,
                    original_name: Some("sales-deck.pdf".to_string()),
                    mime_type: Some("application/pdf".to_string()),
                    size_bytes: Some(12_345),
                    storage_key: Some("abc_sales-deck-pdf".to_string()),
                    original_checksum: Some("deadbeef".to_string()),
                    image_product: None,
                    image_brand: None,
                    image_description: None,
                    image_analysis_status: Some("none".to_string()),
                },
                &initial_chunks,
            )
            .expect("insert upload doc");

        let job = repo
            .enqueue_classification_job("co-a", &doc.id)
            .expect("enqueue job");
        repo.finish_classification_job(&job.id, "failed", Some("timeout"), None)
            .expect("mark failed");

        // Cross-company update must return NotFound (anti-enumeration).
        let cross_err = repo
            .update_document_content(
                UpdateDocumentContentInput {
                    company_id: "co-b".to_string(),
                    doc_id: doc.id.clone(),
                    title: None,
                    category: None,
                    tags: None,
                    content: "Hijacked".to_string(),
                    clear_sections: true,
                    mark_classification_ready: true,
                },
                &[],
            )
            .expect_err("cross-tenant update must fail");
        assert_eq!(cross_err.code.http_status(), 404);

        let updated_chunks = vec![ChunkInput {
            ordinal: 0,
            text: "Updated enterprise pricing is 990k VND".to_string(),
            heading_path: Some("Pricing".to_string()),
            tokens: 8,
            section_id: None,
            category: Some("10-brand".to_string()),
        }];
        let (updated, stored_chunks) = repo
            .update_document_content(
                UpdateDocumentContentInput {
                    company_id: "co-a".to_string(),
                    doc_id: doc.id.clone(),
                    title: Some("Sales Deck Revised".to_string()),
                    category: Some("10-brand".to_string()),
                    tags: Some(vec!["pricing".to_string(), "verified".to_string()]),
                    content: "Updated enterprise pricing is 990k VND".to_string(),
                    clear_sections: true,
                    mark_classification_ready: true,
                },
                &updated_chunks,
            )
            .expect("update upload doc content");

        assert_eq!(updated.version, 2);
        assert_eq!(updated.title, "Sales Deck Revised");
        assert_eq!(updated.category, "10-brand");
        assert_eq!(updated.original_name.as_deref(), Some("sales-deck.pdf"));
        assert_eq!(updated.storage_key.as_deref(), Some("abc_sales-deck-pdf"));
        assert_eq!(updated.source, "upload");
        assert_eq!(stored_chunks.len(), 1);

        // Classification job should now be ready so lexical search sees the updated text immediately.
        let job_after = repo
            .find_classification_job("co-a", &doc.id)
            .expect("find job")
            .expect("job exists");
        assert_eq!(job_after.status, "ready");
        assert!(job_after.error.is_none());

        let hits = repo
            .lexical_search("co-a", &["10-brand".to_string()], "990k", 5)
            .expect("lexical search");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].document_id, doc.id);

        let old_hits = repo
            .lexical_search(
                "co-a",
                &["00-cong-ty".to_string(), "10-brand".to_string()],
                "500k",
                5,
            )
            .expect("lexical search old");
        assert!(old_hits.is_empty());
    }

    #[test]
    fn digest_upsert_and_tenant_isolation() {
        let db = test_db();
        seed_company(&db, "co-a", "co-a");
        seed_company(&db, "co-b", "co-b");
        let repo = KnowledgeRepo::new(db);

        assert!(repo.get_digest("co-a").expect("get none").is_none());

        let saved = repo
            .upsert_digest(&KbDigestRecord {
                company_id: "co-a".to_string(),
                locale: "vi".to_string(),
                source_fingerprint: "fp-1".to_string(),
                document_count: 3,
                summary_md: "Summary v1".to_string(),
                categories_json: "[]".to_string(),
                conflicts_json: "[]".to_string(),
                gaps_json: "[]".to_string(),
                model_id: Some("gpt-4o-mini".to_string()),
                tokens_in: 1200,
                tokens_out: 400,
                cost_usd: 0.002,
                generated_by: None,
                generated_at: now_iso(),
            })
            .expect("upsert digest v1");
        assert_eq!(saved.source_fingerprint, "fp-1");
        assert!(repo.get_digest("co-b").expect("tenant b isolated").is_none());

        let updated = repo
            .upsert_digest(&KbDigestRecord {
                source_fingerprint: "fp-2".to_string(),
                summary_md: "Summary v2".to_string(),
                ..saved
            })
            .expect("upsert digest v2");
        assert_eq!(updated.source_fingerprint, "fp-2");
        assert_eq!(updated.summary_md, "Summary v2");
    }

    #[test]
    fn content_updated_at_ignores_metadata_only_edits_and_supersede_lifecycle_works() {
        let db = test_db();
        seed_company(&db, "co-a", "co-a");
        seed_company(&db, "co-b", "co-b");
        let repo = KnowledgeRepo::new(db.clone());

        let make_doc = |company: &str, path: &str, title: &str, orig: Option<&str>, content: &str| {
            let chunks = vec![ChunkInput {
                ordinal: 0,
                text: content.to_string(),
                heading_path: None,
                tokens: 10,
                section_id: None,
                category: Some("00-cong-ty".to_string()),
            }];
            let (doc, stored) = repo
                .upsert_document_and_chunks(
                    UpsertDocumentInput {
                        company_id: company.to_string(),
                        path: path.to_string(),
                        title: title.to_string(),
                        category: "00-cong-ty".to_string(),
                        tags: vec!["pricing".to_string()],
                        content: content.to_string(),
                        source: if orig.is_some() {
                            "upload".to_string()
                        } else {
                            "manual".to_string()
                        },
                        created_by: None,
                        original_name: orig.map(str::to_string),
                        mime_type: Some("text/markdown".to_string()),
                        size_bytes: None,
                        storage_key: None,
                        original_checksum: None,
                        image_product: None,
                        image_brand: None,
                        image_description: None,
                        image_analysis_status: Some("none".to_string()),
                    },
                    &chunks,
                )
                .expect("upsert doc");
            repo.upsert_embedding(company, &stored[0].id, "hash", &[1.0, 0.0, 0.0, 0.0])
                .expect("embed");
            doc
        };

        let d1 = make_doc(
            "co-a",
            "00-cong-ty/bang-gia-v1.md",
            "Bang gia",
            Some("bang-gia.pdf"),
            "Gia goi tieu chuan 490000 vnd",
        );
        // Pin an older timestamp to verify metadata-only edits preserve it.
        let old_ts = "2025-01-10T00:00:00.000Z";
        db.with_conn(|conn| {
            conn.execute(
                "UPDATE kb_documents SET content_updated_at = ?1, updated_at = ?1 WHERE id = ?2",
                params![old_ts, d1.id],
            )
            .map_err(map_sqlite_err)?;
            Ok(())
        })
        .expect("backdate d1");

        // Metadata-only edit (same content checksum) must NOT bump content_updated_at.
        let (d1_meta, _) = repo
            .update_document_content(
                UpdateDocumentContentInput {
                    company_id: "co-a".to_string(),
                    doc_id: d1.id.clone(),
                    title: Some("Bang gia 2025".to_string()),
                    category: None,
                    tags: Some(vec!["pricing".to_string(), "legacy".to_string()]),
                    content: "Gia goi tieu chuan 490000 vnd".to_string(),
                    clear_sections: false,
                    mark_classification_ready: false,
                },
                &[ChunkInput {
                    ordinal: 0,
                    text: "Gia goi tieu chuan 490000 vnd".to_string(),
                    heading_path: None,
                    tokens: 10,
                    section_id: None,
                    category: Some("00-cong-ty".to_string()),
                }],
            )
            .expect("metadata edit");
        assert_eq!(d1_meta.content_updated_at, old_ts);
        assert_ne!(d1_meta.updated_at, old_ts);

        // Actual content change MUST bump content_updated_at.
        let (d1_edited, d1_chunks) = repo
            .update_document_content(
                UpdateDocumentContentInput {
                    company_id: "co-a".to_string(),
                    doc_id: d1.id.clone(),
                    title: None,
                    category: None,
                    tags: None,
                    content: "Gia goi tieu chuan 495000 vnd".to_string(),
                    clear_sections: false,
                    mark_classification_ready: false,
                },
                &[ChunkInput {
                    ordinal: 0,
                    text: "Gia goi tieu chuan 495000 vnd".to_string(),
                    heading_path: None,
                    tokens: 10,
                    section_id: None,
                    category: Some("00-cong-ty".to_string()),
                }],
            )
            .expect("content edit");
        repo.upsert_embedding("co-a", &d1_chunks[0].id, "hash", &[1.0, 0.0, 0.0, 0.0])
            .expect("re-embed d1");
        assert_ne!(d1_edited.content_updated_at, old_ts);

        let d2 = make_doc(
            "co-a",
            "00-cong-ty/bang-gia-v2.md",
            "Bang gia",
            Some("bang-gia.pdf"),
            "Gia goi tieu chuan 590000 vnd",
        );
        let d3 = make_doc(
            "co-a",
            "00-cong-ty/bang-gia-v3.md",
            "Bang gia 2027",
            Some("bang-gia.pdf"),
            "Gia goi tieu chuan 690000 vnd",
        );
        let d_other = make_doc(
            "co-b",
            "00-cong-ty/bang-gia.md",
            "Bang gia",
            Some("bang-gia.pdf"),
            "Other company pricing",
        );

        // Similar active docs should find d1 and d2 when uploading d3, never d3 or co-b docs.
        let similar = repo
            .find_similar_active_documents("co-a", &d3.id, Some("bang-gia.pdf"), "Bang gia 2027")
            .expect("similar");
        let sim_ids: HashSet<&str> = similar.iter().map(|d| d.id.as_str()).collect();
        assert!(sim_ids.contains(d1.id.as_str()));
        assert!(sim_ids.contains(d2.id.as_str()));
        assert!(!sim_ids.contains(d3.id.as_str()));
        assert!(!sim_ids.contains(d_other.id.as_str()));

        // Self-supersede rejected with 400; cross-tenant rejected with 404.
        let self_err = repo
            .supersede_documents("co-a", &d2.id, std::slice::from_ref(&d2.id))
            .expect_err("self supersede must fail");
        assert_eq!(self_err.code.http_status(), 400);
        let cross_err = repo
            .supersede_documents("co-a", &d2.id, std::slice::from_ref(&d_other.id))
            .expect_err("cross tenant supersede must fail");
        assert_eq!(cross_err.code.http_status(), 404);

        // Supersede d1 -> d2, then d2 -> d3: chain flattens so both d1 and d2 point to d3!
        repo.supersede_documents("co-a", &d2.id, std::slice::from_ref(&d1.id))
            .expect("d2 supersedes d1");
        repo.supersede_documents("co-a", &d3.id, std::slice::from_ref(&d2.id))
            .expect("d3 supersedes d2");

        let d1_after = repo.find_document_by_id("co-a", &d1.id).unwrap().unwrap();
        let d2_after = repo.find_document_by_id("co-a", &d2.id).unwrap().unwrap();
        assert_eq!(d1_after.superseded_by.as_deref(), Some(d3.id.as_str()));
        assert_eq!(d2_after.superseded_by.as_deref(), Some(d3.id.as_str()));

        // Both lexical_search and vector_search must exclude superseded d1 and d2!
        let cats = vec!["00-cong-ty".to_string()];
        let lex = repo
            .lexical_search("co-a", &cats, "tieu chuan", 10)
            .expect("lexical");
        assert_eq!(lex.len(), 1);
        assert_eq!(lex[0].document_id, d3.id);

        let vec_hits = repo
            .vector_search("co-a", &cats, "hash", &[1.0, 0.0, 0.0, 0.0], 10)
            .expect("vector");
        assert_eq!(vec_hits.len(), 1);
        assert_eq!(vec_hits[0].document_id, d3.id);

        // Deleting d3 automatically restores d1 and d2 back to active status.
        repo.delete_document("co-a", &d3.id).expect("delete d3");
        let d1_restored = repo.find_document_by_id("co-a", &d1.id).unwrap().unwrap();
        let d2_restored = repo.find_document_by_id("co-a", &d2.id).unwrap().unwrap();
        assert!(d1_restored.superseded_by.is_none());
        assert!(d1_restored.superseded_at.is_none());
        assert!(d2_restored.superseded_by.is_none());
        assert!(d2_restored.superseded_at.is_none());

        // Explicit restore also works after re-superseding.
        repo.supersede_documents("co-a", &d2.id, std::slice::from_ref(&d1.id))
            .expect("re-supersede");
        let restored = repo.restore_document("co-a", &d1.id).expect("restore");
        assert!(restored.superseded_by.is_none());
    }
}
