//! Little-endian float32 vector serialization and cosine similarity math.
//!
//! Embeddings are stored in `kb_embeddings.vec` as raw little-endian `f32` bytes
//! alongside their precomputed L2 `norm` so full-scan cosine scoring requires only
//! one pass per row.

/// Packs an `f32` slice into a little-endian byte buffer and computes its L2 norm.
pub fn encode_vector(vector: &[f32]) -> (Vec<u8>, f64) {
    let mut blob = Vec::with_capacity(vector.len() * 4);
    let mut sum_squares: f64 = 0.0;
    for &value in vector {
        let v = f64::from(value);
        sum_squares += v * v;
        blob.extend_from_slice(&value.to_le_bytes());
    }
    (blob, sum_squares.sqrt())
}

/// Unpacks a little-endian float32 SQLite BLOB up to `expected_dim` elements.
pub fn decode_vector(blob: &[u8], expected_dim: usize) -> Vec<f32> {
    let available = blob.len() / 4;
    let dim = if expected_dim > 0 {
        expected_dim.min(available)
    } else {
        available
    };
    let mut out = Vec::with_capacity(dim);
    for chunk in blob.chunks_exact(4).take(dim) {
        out.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    out
}

/// Computes cosine similarity between a query vector and a stored vector with a precomputed norm.
pub fn cosine_similarity(query: &[f32], stored: &[f32], stored_norm: f64) -> f64 {
    let n = query.len().min(stored.len());
    if n == 0 || stored_norm == 0.0 {
        return 0.0;
    }
    let mut dot: f64 = 0.0;
    let mut query_squares: f64 = 0.0;
    for i in 0..n {
        let q = f64::from(query[i]);
        let s = f64::from(stored[i]);
        dot += q * s;
        query_squares += q * q;
    }
    let denom = query_squares.sqrt() * stored_norm;
    if denom == 0.0 {
        0.0
    } else {
        dot / denom
    }
}

/// Returns an L2-normalized copy of the input vector.
pub fn normalize_vector(vector: &[f32]) -> Vec<f32> {
    let norm = vector
        .iter()
        .map(|&v| f64::from(v) * f64::from(v))
        .sum::<f64>()
        .sqrt();
    if norm == 0.0 {
        return vector.to_vec();
    }
    vector
        .iter()
        .map(|&v| (f64::from(v) / norm) as f32)
        .collect()
}

/// Computes the element-wise arithmetic mean of a slice of vectors.
pub fn mean_vector(vectors: &[Vec<f32>]) -> Vec<f32> {
    if vectors.is_empty() {
        return Vec::new();
    }
    let dim = vectors[0].len();
    let mut out = vec![0.0f64; dim];
    for vec in vectors {
        for (dst, &val) in out.iter_mut().zip(vec.iter()) {
            *dst += f64::from(val);
        }
    }
    let count = vectors.len() as f64;
    out.into_iter().map(|sum| (sum / count) as f32).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_decode_and_cosine_work() {
        let vec = vec![3.0f32, 4.0f32];
        let (blob, norm) = encode_vector(&vec);
        assert!((norm - 5.0).abs() < 1e-6);
        let decoded = decode_vector(&blob, 2);
        assert_eq!(decoded, vec);
        let sim = cosine_similarity(&[3.0, 4.0], &decoded, norm);
        assert!((sim - 1.0).abs() < 1e-6);
    }
}
