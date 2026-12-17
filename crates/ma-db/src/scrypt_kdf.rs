//! Pure-Rust RFC 7914 `scrypt` key derivation function using PBKDF2-HMAC-SHA256
//! and Salsa20/8 core.
//!
//! Implemented directly on top of `hmac` + `sha2` to guarantee bit-for-bit
//! compatibility with Node.js `crypto.scryptSync` (`N=16384, r=8, p=1`) for both
//! `SecretBox` key derivation and stored `scrypt$N$r$p$<salt>$<hash>` passwords.

use hmac::{Hmac, Mac};
use sha2::Sha256;

use ma_core::{AppError, AppResult};

type HmacSha256 = Hmac<Sha256>;

/// Derives `dk_len` bytes using RFC 7914 `scrypt(password, salt, n, r, p, dk_len)`.
///
/// Validates that `n` is a power of two greater than 1 and that `r > 0`, `p > 0`.
pub fn scrypt_derive(
    password: &[u8],
    salt: &[u8],
    n: usize,
    r: usize,
    p: usize,
    dk_len: usize,
) -> AppResult<Vec<u8>> {
    if n <= 1 || !n.is_power_of_two() || r == 0 || p == 0 || dk_len == 0 {
        return Err(AppError::validation("Invalid scrypt cost parameters."));
    }
    // Guard against excessive memory allocation from malformed stored hashes.
    if n > (1 << 20) || r > 64 || p > 64 {
        return Err(AppError::validation(
            "scrypt parameters exceed safety bounds.",
        ));
    }

    let block_len = 128 * r;
    let total_b_len = block_len
        .checked_mul(p)
        .ok_or_else(|| AppError::internal("scrypt buffer size overflow"))?;

    let mut b = pbkdf2_hmac_sha256(password, salt, 1, total_b_len);

    let mut v = vec![0u32; 32 * r * n];
    let mut xy = vec![0u32; 64 * r];

    for chunk in b.chunks_exact_mut(block_len) {
        ro_mix(chunk, r, n, &mut v, &mut xy);
    }

    Ok(pbkdf2_hmac_sha256(password, &b, 1, dk_len))
}

/// Computes PBKDF2-HMAC-SHA256 as specified in RFC 2898 / RFC 8018.
fn pbkdf2_hmac_sha256(password: &[u8], salt: &[u8], iterations: u32, dk_len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(dk_len);
    let blocks = dk_len.div_ceil(32);

    for block_idx in 1..=(blocks as u32) {
        let mut mac =
            HmacSha256::new_from_slice(password).expect("HMAC-SHA256 accepts any key size");
        mac.update(salt);
        mac.update(&block_idx.to_be_bytes());
        let mut u = mac.finalize().into_bytes();
        let mut t = u;

        for _ in 1..iterations {
            let mut next_mac =
                HmacSha256::new_from_slice(password).expect("HMAC-SHA256 accepts any key size");
            next_mac.update(&u);
            u = next_mac.finalize().into_bytes();
            for (dst, src) in t.iter_mut().zip(u.iter()) {
                *dst ^= *src;
            }
        }

        let remaining = dk_len - out.len();
        out.extend_from_slice(&t[..remaining.min(32)]);
    }

    out
}

/// RFC 7914 Section 5 `scryptROMix`.
fn ro_mix(b: &mut [u8], r: usize, n: usize, v: &mut [u32], xy: &mut [u32]) {
    let words_per_block = 32 * r;
    let (x, y) = xy.split_at_mut(words_per_block);

    for (dst, chunk) in x.iter_mut().zip(b.chunks_exact(4)) {
        *dst = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
    }

    for i in 0..n {
        let offset = i * words_per_block;
        v[offset..offset + words_per_block].copy_from_slice(x);
        block_mix(x, y, r);
        x.copy_from_slice(y);
    }

    let mask = (n - 1) as u64;
    for _ in 0..n {
        let last_block_start = (2 * r - 1) * 16;
        let lo = x[last_block_start] as u64;
        let hi = x[last_block_start + 1] as u64;
        let j = (((hi << 32) | lo) & mask) as usize;

        let offset = j * words_per_block;
        let vj = &v[offset..offset + words_per_block];
        for (xi, vi) in x.iter_mut().zip(vj.iter()) {
            *xi ^= *vi;
        }
        block_mix(x, y, r);
        x.copy_from_slice(y);
    }

    for (chunk, word) in b.chunks_exact_mut(4).zip(x.iter()) {
        chunk.copy_from_slice(&word.to_le_bytes());
    }
}

/// RFC 7914 Section 4 `scryptBlockMix`.
fn block_mix(b: &[u32], out: &mut [u32], r: usize) {
    let mut x = [0u32; 16];
    let last_offset = (2 * r - 1) * 16;
    x.copy_from_slice(&b[last_offset..last_offset + 16]);

    for i in 0..(2 * r) {
        let block = &b[i * 16..(i + 1) * 16];
        for k in 0..16 {
            x[k] ^= block[k];
        }
        salsa20_8_core(&mut x);
        let dest_index = if i % 2 == 0 {
            (i / 2) * 16
        } else {
            (r + i / 2) * 16
        };
        out[dest_index..dest_index + 16].copy_from_slice(&x);
    }
}

/// RFC 7914 Section 3 `Salsa20/8 Core`.
#[inline]
fn salsa20_8_core(b: &mut [u32; 16]) {
    let mut x = *b;
    for _ in 0..4 {
        // Column round
        x[4] ^= x[0].wrapping_add(x[12]).rotate_left(7);
        x[8] ^= x[4].wrapping_add(x[0]).rotate_left(9);
        x[12] ^= x[8].wrapping_add(x[4]).rotate_left(13);
        x[0] ^= x[12].wrapping_add(x[8]).rotate_left(18);

        x[9] ^= x[5].wrapping_add(x[1]).rotate_left(7);
        x[13] ^= x[9].wrapping_add(x[5]).rotate_left(9);
        x[1] ^= x[13].wrapping_add(x[9]).rotate_left(13);
        x[5] ^= x[1].wrapping_add(x[13]).rotate_left(18);

        x[14] ^= x[10].wrapping_add(x[6]).rotate_left(7);
        x[2] ^= x[14].wrapping_add(x[10]).rotate_left(9);
        x[6] ^= x[2].wrapping_add(x[14]).rotate_left(13);
        x[10] ^= x[6].wrapping_add(x[2]).rotate_left(18);

        x[3] ^= x[15].wrapping_add(x[11]).rotate_left(7);
        x[7] ^= x[3].wrapping_add(x[15]).rotate_left(9);
        x[11] ^= x[7].wrapping_add(x[3]).rotate_left(13);
        x[15] ^= x[11].wrapping_add(x[7]).rotate_left(18);

        // Row round
        x[1] ^= x[0].wrapping_add(x[3]).rotate_left(7);
        x[2] ^= x[1].wrapping_add(x[0]).rotate_left(9);
        x[3] ^= x[2].wrapping_add(x[1]).rotate_left(13);
        x[0] ^= x[3].wrapping_add(x[2]).rotate_left(18);

        x[6] ^= x[5].wrapping_add(x[4]).rotate_left(7);
        x[7] ^= x[6].wrapping_add(x[5]).rotate_left(9);
        x[4] ^= x[7].wrapping_add(x[6]).rotate_left(13);
        x[5] ^= x[4].wrapping_add(x[7]).rotate_left(18);

        x[11] ^= x[10].wrapping_add(x[9]).rotate_left(7);
        x[8] ^= x[11].wrapping_add(x[10]).rotate_left(9);
        x[9] ^= x[8].wrapping_add(x[11]).rotate_left(13);
        x[10] ^= x[9].wrapping_add(x[8]).rotate_left(18);

        x[12] ^= x[15].wrapping_add(x[14]).rotate_left(7);
        x[13] ^= x[12].wrapping_add(x[15]).rotate_left(9);
        x[14] ^= x[13].wrapping_add(x[12]).rotate_left(13);
        x[15] ^= x[14].wrapping_add(x[13]).rotate_left(18);
    }

    for i in 0..16 {
        b[i] = b[i].wrapping_add(x[i]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_rfc7914_test_vector_1() {
        let dk = scrypt_derive(b"", b"", 16, 1, 1, 64).expect("scrypt derive");
        let hex: String = dk.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "77d6576238657b203b19ca42c18a0497f16b4844e3074ae8dfdffa3fede21442fcd0069ded0948f8326a753a0fc81f17e8d3e0fb2e0d3628cf35e20c38d18906"
        );
    }

    #[test]
    fn matches_nodejs_secret_box_key_derivation() {
        let key = scrypt_derive(
            b"super-secret-app-key-1234",
            b"marketing-agent.secret.v1",
            16_384,
            8,
            1,
            32,
        )
        .expect("scrypt derive");
        let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex,
            "a38587e78b958720a2de7dd1dc58977aa8d1afb29e3f2b3047b51451f1130936"
        );
    }
}
