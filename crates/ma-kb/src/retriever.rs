//! Hybrid lexical (FTS5 BM25) + vector (cosine) retriever fused via Reciprocal Rank Fusion (RRF).

use std::collections::HashMap;

use ma_core::AppResult;
use ma_db::repos::knowledge::SearchCandidate;
use ma_db::{KbHit, Repos};

use crate::chunker::heading_anchor_url;
use crate::embeddings::EmbeddingProvider;

const RRF_K: f64 = 60.0;

/// Maximum relative RRF score multiplier bonus granted to the most recently updated candidate
/// document (`1.0 + RECENCY_BOOST` for newest, `1.0` for oldest among candidates).
pub const RECENCY_BOOST: f64 = 0.25;

/// Retrieves top-k knowledge chunks for `company_id` pre-filtered by `allowed_categories`
/// (excluding superseded documents), combining FTS5 lexical hits and float32 vector hits via
/// Reciprocal Rank Fusion with a bounded recency boost favoring newer document content.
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
                updated_at: cand.updated_at,
                is_newest: false,
                lexical_rank,
                vector_rank,
            }
        })
        .collect();

    apply_recency_boost(&mut hits);
    hits.truncate(limit);
    mark_newest_hits(&mut hits);
    Ok(hits)
}

/// Applies rank-normalized recency boost across candidate hits and sorts by boosted score
/// descending, breaking ties in favor of the more recently updated document.
pub fn apply_recency_boost(hits: &mut [KbHit]) {
    if hits.is_empty() {
        return;
    }

    let mut timestamps: Vec<String> = hits
        .iter()
        .map(|h| h.updated_at.clone())
        .filter(|ts| !ts.is_empty())
        .collect();
    timestamps.sort();
    timestamps.dedup();

    if timestamps.len() >= 2 {
        let denom = (timestamps.len() - 1) as f64;
        let rank_by_ts: HashMap<&str, f64> = timestamps
            .iter()
            .enumerate()
            .map(|(i, ts)| (ts.as_str(), i as f64 / denom))
            .collect();
        for hit in hits.iter_mut() {
            let freshness = rank_by_ts
                .get(hit.updated_at.as_str())
                .copied()
                .unwrap_or(0.0);
            hit.score *= 1.0 + RECENCY_BOOST * freshness;
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.updated_at.cmp(&a.updated_at))
            .then_with(|| a.chunk_id.cmp(&b.chunk_id))
    });
    mark_newest_hits(hits);
}

fn mark_newest_hits(hits: &mut [KbHit]) {
    let newest_ts = hits
        .iter()
        .map(|h| h.updated_at.as_str())
        .filter(|ts| !ts.is_empty())
        .max()
        .map(str::to_string);
    for hit in hits.iter_mut() {
        hit.is_newest = newest_ts
            .as_deref()
            .map(|newest| !newest.is_empty() && hit.updated_at == newest)
            .unwrap_or(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_hit(id: &str, doc_id: &str, score: f64, updated_at: &str) -> KbHit {
        KbHit {
            chunk_id: id.to_string(),
            document_id: doc_id.to_string(),
            path: format!("00-cong-ty/{doc_id}.md"),
            title: doc_id.to_string(),
            category: "00-cong-ty".to_string(),
            section_id: None,
            heading_path: None,
            heading_url: None,
            text: "sample".to_string(),
            score,
            updated_at: updated_at.to_string(),
            is_newest: false,
            lexical_rank: Some(1),
            vector_rank: None,
        }
    }

    #[test]
    fn newer_document_wins_when_relevance_is_similar() {
        let mut hits = vec![
            make_hit("c-old", "doc-old", 0.0164, "2025-05-01T00:00:00.000Z"),
            make_hit("c-new", "doc-new", 0.0158, "2026-12-01T00:00:00.000Z"),
        ];
        apply_recency_boost(&mut hits);
        assert_eq!(hits[0].document_id, "doc-new");
        assert!(hits[0].is_newest);
        assert!(!hits[1].is_newest);
    }

    #[test]
    fn strong_dual_signal_older_hit_still_beats_weak_single_signal_newer_hit() {
        // Dual match (lexical #1 + vector #1 ≈ 0.0328) vs single weak match (≈ 0.014).
        let mut hits = vec![
            make_hit("c-old-strong", "doc-old", 0.0328, "2025-05-01T00:00:00.000Z"),
            make_hit("c-new-weak", "doc-new", 0.0140, "2026-12-01T00:00:00.000Z"),
        ];
        apply_recency_boost(&mut hits);
        assert_eq!(hits[0].document_id, "doc-old");
        assert!(!hits[0].is_newest);
        assert!(hits[1].is_newest);
    }

    #[test]
    fn equal_scores_break_ties_toward_newer_content() {
        let mut hits = vec![
            make_hit("c-1", "doc-a", 0.016, "2026-01-01T00:00:00.000Z"),
            make_hit("c-2", "doc-b", 0.016, "2026-06-01T00:00:00.000Z"),
        ];
        apply_recency_boost(&mut hits);
        assert_eq!(hits[0].document_id, "doc-b");
        assert!(hits[0].is_newest);
    }
}
