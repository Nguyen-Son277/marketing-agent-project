//! Cryptographic hashing, identifier generation, and random token helpers.
//!
//! All encodings match the legacy Node.js backend so existing SQLite rows
//! (session hashes, OAuth PKCE verifiers, document checksums) remain valid.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::RngCore;
use sha2::{Digest, Sha256};
use uuid::Uuid;

/// Computes a lowercase hexadecimal SHA-256 digest (64 characters).
pub fn sha256_hex(input: impl AsRef<[u8]>) -> String {
    let digest = Sha256::digest(input.as_ref());
    hex::encode(digest)
}

/// Computes a SHA-256 digest encoded as unpadded base64url (used for OAuth2 PKCE S256).
pub fn sha256_base64url(input: impl AsRef<[u8]>) -> String {
    let digest = Sha256::digest(input.as_ref());
    URL_SAFE_NO_PAD.encode(digest)
}

/// Generates a random UUID v4 string (`xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx`).
pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Generates a short prefixed identifier (`<prefix>_<24 hex chars>`).
pub fn prefixed_id(prefix: &str) -> String {
    let compact = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &compact[..24])
}

/// Generates a cryptographically secure random token encoded as unpadded base64url.
///
/// A 32-byte token produces a 43-character URL-safe string.
pub fn random_token(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    rand::rngs::OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_hex_matches_standard_vector() {
        assert_eq!(
            sha256_hex("hello"),
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
        );
    }

    #[test]
    fn random_token_32_bytes_has_length_43() {
        let token = random_token(32);
        assert_eq!(token.len(), 43);
        assert!(token
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
    }

    #[test]
    fn prefixed_id_formats_prefix_and_24_hex_chars() {
        let id = prefixed_id("cmp");
        assert!(id.starts_with("cmp_"));
        assert_eq!(id.len(), 28);
    }
}
