//! Hybrid lexical (FTS5 BM25) + vector (cosine) retriever fused via Reciprocal Rank Fusion (RRF).

use std::collections::HashMap;

use ma_core::AppResult;
use ma_db::repos::knowledge::SearchCandidate;
use ma_db::{KbHit, Repos};

use crate::chunker::heading_anchor_url;
use crate::embeddings::EmbeddingProvider;

const RRF_K: f64 = 60.0;

/// Retrieves top-k knowledge chunks for `company_id` pre-filtered by `allowed_categories`,
/// combining FTS5 lexical hits and float32 vector hits via Reciprocal Rank Fusion.
pub async fn hybrid_retrieve(
    repos: &Repos,
    embeddings: &EmbeddingProvider,
    company_id: &str,
    allowed_categories: &[String],
    query: &str,
    top_k: usize,
) -> AppResult<Vec<KbHit>> {
    let limit = top_k.clamp(1, 30);
    if allowed_categories.is_empty() || query.trim().is_empty() {
        return Ok(Vec::new());
    }

    let candidate_limit = (limit * 3).max(15);
    let lexical =
        repos
            .knowledge
            .lexical_search(company_id, allowed_categories, query, candidate_limit)?;

    let query_vecs = embeddings.embed_batch(&[query.to_string()]).await.ok();
    let vector = match query_vecs.and_then(|mut v| v.pop()) {
        Some(qvec) => repos.knowledge.vector_search(
            company_id,
            allowed_categories,
            embeddings.model_name(),
            &qvec,
            candidate_limit,
        )?,
        None => Vec::new(),
    };

    let mut fused: HashMap<String, (SearchCandidate, f64, Option<usize>, Option<usize>)> =
        HashMap::new();

    for (idx, cand) in lexical.into_iter().enumerate() {
        let rank = idx + 1;
        let rrf = 1.0 / (RRF_K + rank as f64);
        fused.insert(cand.chunk_id.clone(), (cand, rrf, Some(rank), None));
    }

    for (idx, cand) in vector.into_iter().enumerate() {
        let rank = idx + 1;
        let rrf = 1.0 / (RRF_K + rank as f64);
        fused
            .entry(cand.chunk_id.clone())
            .and_modify(|entry| {
                entry.1 += rrf;
                entry.3 = Some(rank);
            })
            .or_insert((cand, rrf, None, Some(rank)));
    }

    let mut hits: Vec<KbHit> = fused
        .into_values()
        .map(|(cand, score, lexical_rank, vector_rank)| {
            let heading_url = heading_anchor_url(&cand.path, cand.heading_path.as_deref());
            KbHit {
                chunk_id: cand.chunk_id,
                document_id: cand.document_id,
                path: cand.path,
                title: cand.title,
                category: cand.category,
                section_id: cand.section_id,
                heading_path: cand.heading_path,
                heading_url,
                text: cand.text,
                score,
                lexical_rank,
                vector_rank,
            }
        })
        .collect();

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    hits.truncate(limit);
    Ok(hits)
}
