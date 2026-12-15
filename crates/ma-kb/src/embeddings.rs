//! Pluggable embedding providers (`remote` OpenAI-compatible HTTP and deterministic `hash`).

use std::time::Duration;

use reqwest::Client;
use serde_json::{json, Value};
use tracing::warn;

use ma_core::{AppError, AppResult, EmbeddingProviderKind, ServerConfig};
use ma_db::normalize_vector;

/// Runtime embedding provider producing fixed-dimension L2-normalized float32 vectors.
#[derive(Clone)]
pub enum EmbeddingProvider {
    /// Deterministic FNV-1a bag-of-words hashing (zero external dependencies; works offline).
    Hash { dim: usize, model_name: String },
    /// Remote OpenAI-compatible `POST {base_url}/embeddings` service.
    Remote {
        client: Client,
        base_url: String,
        api_key: Option<String>,
        model: String,
    },
}

impl EmbeddingProvider {
    /// Constructs an `EmbeddingProvider` from `ServerConfig`.
    ///
    /// When `EMBEDDING_PROVIDER=local` is requested in the pure-Rust binary without
    /// a bundled ONNX runtime, explicitly logs a fallback notice and uses `hash-bow-<dim>`.
    pub fn from_config(config: &ServerConfig, client: Client) -> Self {
        match config.embedding_provider {
            EmbeddingProviderKind::Remote => {
                if let Some(ref base_url) = config.embedding_base_url {
                    return Self::Remote {
                        client,
                        base_url: base_url.trim_end_matches('/').to_string(),
                        api_key: config.embedding_api_key.clone(),
                        model: config.embedding_model.clone(),
                    };
                }
                warn!(
                    "[kb] EMBEDDING_PROVIDER=remote without EMBEDDING_BASE_URL; falling back to deterministic hash embeddings"
                );
                Self::hash(config.embedding_dim)
            }
            EmbeddingProviderKind::Local => {
                warn!(
                    "[kb] Local ONNX embedding runtime not configured; falling back to hash-bow-{} embeddings (set EMBEDDING_PROVIDER=remote for neural embeddings)",
                    config.embedding_dim
                );
                Self::hash(config.embedding_dim)
            }
            EmbeddingProviderKind::Hash => Self::hash(config.embedding_dim),
        }
    }

    /// Creates a deterministic FNV-1a bag-of-words embedding provider of dimension `dim`.
    pub fn hash(dim: usize) -> Self {
        let dim = dim.clamp(16, 4096);
        Self::Hash {
            dim,
            model_name: format!("hash-bow-{dim}"),
        }
    }

    /// Returns the canonical model identifier persisted in `kb_embeddings.model`.
    pub fn model_name(&self) -> &str {
        match self {
            Self::Hash { model_name, .. } => model_name,
            Self::Remote { model, .. } => model,
        }
    }

    /// Embeds a batch of strings into L2-normalized float32 vectors.
    pub async fn embed_batch(&self, texts: &[String]) -> AppResult<Vec<Vec<f32>>> {
        if texts.is_empty() {
            return Ok(Vec::new());
        }
        match self {
            Self::Hash { dim, .. } => Ok(texts.iter().map(|t| hash_embed(t, *dim)).collect()),
            Self::Remote {
                client,
                base_url,
                api_key,
                model,
            } => {
                let mut all_vecs = Vec::with_capacity(texts.len());
                for batch in texts.chunks(32) {
                    let url = format!("{base_url}/embeddings");
                    let mut req = client
                        .post(&url)
                        .timeout(Duration::from_secs(30))
                        .json(&json!({ "model": model, "input": batch }));
                    if let Some(ref key) = api_key {
                        if !key.trim().is_empty() {
                            req = req.bearer_auth(key);
                        }
                    }
                    let resp = req.send().await.map_err(|e| {
                        AppError::provider_error(format!("Embedding request failed: {e}"))
                    })?;
                    let status = resp.status().as_u16();
                    let body = resp.text().await.unwrap_or_default();
                    if !(200..300).contains(&status) {
                        return Err(AppError::provider_error(format!(
                            "Embedding provider returned HTTP {status}: {body}"
                        )));
                    }
                    let parsed: Value = serde_json::from_str(&body).map_err(|e| {
                        AppError::provider_error(format!("Invalid embedding JSON: {e}"))
                    })?;
                    let data = parsed
                        .get("data")
                        .and_then(Value::as_array)
                        .ok_or_else(|| {
                            AppError::provider_error("Embedding response missing 'data' array.")
                        })?;
                    for item in data {
                        let raw_vec: Vec<f32> = item
                            .get("embedding")
                            .and_then(Value::as_array)
                            .map(|arr| {
                                arr.iter()
                                    .filter_map(|v| v.as_f64().map(|f| f as f32))
                                    .collect()
                            })
                            .unwrap_or_default();
                        all_vecs.push(normalize_vector(&raw_vec));
                    }
                }
                Ok(all_vecs)
            }
        }
    }
}

/// Deterministic FNV-1a Unicode bag-of-words projection followed by L2 normalization.
pub fn hash_embed(text: &str, dim: usize) -> Vec<f32> {
    let mut vec = vec![0.0f32; dim];
    for token in text
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
    {
        let mut h: u32 = 2_166_136_261;
        for b in token.as_bytes() {
            h ^= u32::from(*b);
            h = h.wrapping_mul(16_777_619);
        }
        let bucket = (h as usize) % dim;
        let sign = if (h & 0x8000_0000) == 0 { 1.0 } else { -1.0 };
        vec[bucket] += sign;
    }
    normalize_vector(&vec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ma_db::cosine_similarity;

    #[test]
    fn hash_embeddings_score_similar_text_higher() {
        let a = hash_embed("marketing SEO keyword research strategy", 256);
        let b = hash_embed("SEO keyword research marketing plan", 256);
        let c = hash_embed("quantum superconductor physics equations", 256);
        let sim_ab = cosine_similarity(&a, &b, 1.0);
        let sim_ac = cosine_similarity(&a, &c, 1.0);
        assert!(sim_ab > sim_ac);
    }
}
