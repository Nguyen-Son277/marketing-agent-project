//! Disk Markdown directory indexer and document chunk embedding pipeline.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use ma_core::{sha256_hex, AppResult};
use ma_db::repos::knowledge::UpsertDocumentInput;
use ma_db::{KbChunkRecord, Repos};

use crate::chunker::chunk_markdown;
use crate::embeddings::EmbeddingProvider;
use crate::frontmatter::{infer_category_from_path, parse_frontmatter};

/// Summary produced by indexing a company's Markdown knowledge directory.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexSummary {
    pub indexed: usize,
    pub skipped: usize,
    pub chunks: usize,
    pub errors: Vec<String>,
}

/// Computes embeddings for a slice of chunks and persists them in `kb_embeddings`.
pub async fn embed_chunks(
    repos: &Repos,
    embeddings: &EmbeddingProvider,
    company_id: &str,
    chunks: &[KbChunkRecord],
) -> AppResult<usize> {
    if chunks.is_empty() {
        return Ok(0);
    }
    let texts: Vec<String> = chunks.iter().map(|c| c.text.clone()).collect();
    let vectors = embeddings.embed_batch(&texts).await?;
    for (chunk, vec) in chunks.iter().zip(vectors.iter()) {
        repos
            .knowledge
            .upsert_embedding(company_id, &chunk.id, embeddings.model_name(), vec)?;
    }
    Ok(vectors.len())
}

/// Walks `<kb_dir>` recursively for non-hidden `.md` files, skips unchanged checksums
/// unless `force` is true, chunks each file, and stores FTS5 + vector embeddings.
pub async fn index_company_directory(
    repos: &Repos,
    embeddings: &EmbeddingProvider,
    company_id: &str,
    kb_dir: &Path,
    force: bool,
) -> AppResult<IndexSummary> {
    let mut summary = IndexSummary::default();
    if !kb_dir.is_dir() {
        return Ok(summary);
    }

    let mut files = Vec::new();
    collect_markdown_files(kb_dir, kb_dir, &mut files);
    files.sort();

    for (rel_path, full_path) in files {
        let raw = match fs::read_to_string(&full_path) {
            Ok(content) => content,
            Err(err) => {
                summary.errors.push(format!("{rel_path}: {err}"));
                continue;
            }
        };
        let parsed = parse_frontmatter(&raw);
        let category = parsed
            .category
            .unwrap_or_else(|| infer_category_from_path(&rel_path));
        let title = parsed.title.unwrap_or_else(|| {
            rel_path
                .rsplit('/')
                .next()
                .unwrap_or(&rel_path)
                .trim_end_matches(".md")
                .to_string()
        });
        let checksum = sha256_hex(&parsed.body);

        if !force {
            if let Some(existing) = repos.knowledge.find_document(company_id, &rel_path)? {
                if existing.checksum == checksum
                    && repos.knowledge.is_document_indexed(&existing.id)?
                {
                    summary.skipped += 1;
                    continue;
                }
            }
        }

        let chunk_inputs = chunk_markdown(&parsed.body, None, Some(&category));
        match repos.knowledge.upsert_document_and_chunks(
            UpsertDocumentInput {
                company_id: company_id.to_string(),
                path: rel_path.clone(),
                title,
                category: category.clone(),
                tags: parsed.tags,
                content: parsed.body,
                source: "disk".to_string(),
                created_by: None,
                original_name: None,
                mime_type: Some("text/markdown".to_string()),
                size_bytes: Some(raw.len() as i64),
                storage_key: None,
                original_checksum: None,
                image_product: None,
                image_brand: None,
                image_description: None,
                image_analysis_status: None,
            },
            &chunk_inputs,
        ) {
            Ok((doc, stored_chunks)) => {
                let count = stored_chunks.len();
                if let Err(err) = embed_chunks(repos, embeddings, company_id, &stored_chunks).await
                {
                    let msg = err.to_string();
                    let _ = repos.knowledge.record_index_job(
                        company_id,
                        Some(&doc.id),
                        "failed",
                        count as i64,
                        Some(&msg),
                    );
                    summary.errors.push(format!("{rel_path}: {msg}"));
                } else {
                    let _ = repos.knowledge.record_index_job(
                        company_id,
                        Some(&doc.id),
                        "indexed",
                        count as i64,
                        None,
                    );
                    summary.indexed += 1;
                    summary.chunks += count;
                }
            }
            Err(err) => {
                summary.errors.push(format!("{rel_path}: {err}"));
            }
        }
    }

    Ok(summary)
}

fn collect_markdown_files(root: &Path, dir: &Path, out: &mut Vec<(String, std::path::PathBuf)>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_markdown_files(root, &path, out);
        } else if name.ends_with(".md") {
            if let Ok(rel) = path.strip_prefix(root) {
                let rel_str = rel.to_string_lossy().replace('\\', "/");
                out.push((rel_str, path));
            }
        }
    }
}
