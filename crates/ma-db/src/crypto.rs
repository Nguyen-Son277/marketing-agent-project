//! AES-256-GCM secret storage (`SecretBox`) compatible with legacy Node.js ciphertexts.
//!
//! Derives a 32-byte key from `APP_SECRET` using `scrypt(N=16384, r=8, p=1)` with the
//! fixed salt `"marketing-agent.secret.v1"`. Plaintexts are encrypted with a random 96-bit
//! IV and stored as standard Base64 (`enc` = `ciphertext || 16-byte-tag`, `iv` = 12-byte IV).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use rand::RngCore;
use serde::de::DeserializeOwned;
use serde::Serialize;
use subtle::ConstantTimeEq;

use ma_core::{AppError, AppErrorCode, AppResult};

use crate::scrypt_kdf::scrypt_derive;

const IV_BYTES: usize = 12;
const TAG_BYTES: usize = 16;
const KDF_SALT: &[u8] = b"marketing-agent.secret.v1";

/// Encrypted payload pair stored in SQLite `*_enc` / `*_iv` columns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncryptedSecret {
    /// Standard Base64 encoding of `ciphertext || auth_tag`.
    pub enc: String,
    /// Standard Base64 encoding of the 12-byte GCM initialization vector.
    pub iv: String,
}

/// Authenticated symmetric cipher wrapping provider API keys and integration credentials.
#[derive(Clone)]
pub struct SecretBox {
    key: [u8; 32],
}

impl SecretBox {
    /// Constructs a `SecretBox` from `APP_SECRET` (minimum 16 characters).
    pub fn new(app_secret: &str) -> AppResult<Self> {
        if app_secret.len() < 16 {
            return Err(AppError::new(
                AppErrorCode::NeedsConfiguration,
                "APP_SECRET must be at least 16 characters long to encrypt stored secrets.",
            ));
        }
        let derived = scrypt_derive(app_secret.as_bytes(), KDF_SALT, 16_384, 8, 1, 32)?;
        let mut key = [0u8; 32];
        key.copy_from_slice(&derived);
        Ok(Self { key })
    }

    /// Encrypts UTF-8 plaintext with a fresh random 96-bit IV.
    pub fn encrypt(&self, plaintext: &str) -> AppResult<EncryptedSecret> {
        let mut iv = [0u8; IV_BYTES];
        rand::rngs::OsRng.fill_bytes(&mut iv);
        let cipher = Aes256Gcm::new_from_slice(&self.key)
            .map_err(|e| AppError::internal(format!("Cipher init error: {e}")))?;
        let payload = cipher
            .encrypt(Nonce::from_slice(&iv), plaintext.as_bytes())
            .map_err(|e| AppError::internal(format!("Encryption failed: {e}")))?;
        Ok(EncryptedSecret {
            enc: STANDARD.encode(payload),
            iv: STANDARD.encode(iv),
        })
    }

    /// Decrypts a Base64 `enc` + `iv` pair back into UTF-8 plaintext.
    ///
    /// Returns HTTP `424 needs_configuration` when `APP_SECRET` no longer matches.
    pub fn decrypt(&self, enc: &str, iv: &str) -> AppResult<String> {
        let payload = STANDARD.decode(enc).map_err(|_| self.decrypt_error())?;
        if payload.len() <= TAG_BYTES {
            return Err(self.decrypt_error());
        }
        let iv_bytes = STANDARD.decode(iv).map_err(|_| self.decrypt_error())?;
        if iv_bytes.len() != IV_BYTES {
            return Err(self.decrypt_error());
        }
        let cipher = Aes256Gcm::new_from_slice(&self.key).map_err(|_| self.decrypt_error())?;
        let plaintext = cipher
            .decrypt(Nonce::from_slice(&iv_bytes), payload.as_ref())
            .map_err(|_| self.decrypt_error())?;
        String::from_utf8(plaintext).map_err(|_| self.decrypt_error())
    }

    /// Serializes a value to JSON and encrypts it.
    pub fn encrypt_json<T: Serialize>(&self, value: &T) -> AppResult<EncryptedSecret> {
        let raw = serde_json::to_string(value)
            .map_err(|e| AppError::internal(format!("Failed to serialize secret JSON: {e}")))?;
        self.encrypt(&raw)
    }

    /// Decrypts and deserializes an optional JSON secret pair.
    pub fn decrypt_json<T: DeserializeOwned>(
        &self,
        enc: Option<&str>,
        iv: Option<&str>,
    ) -> AppResult<Option<T>> {
        let (Some(enc), Some(iv)) = (enc, iv) else {
            return Ok(None);
        };
        if enc.is_empty() || iv.is_empty() {
            return Ok(None);
        }
        let raw = self.decrypt(enc, iv)?;
        let parsed = serde_json::from_str::<T>(&raw)
            .map_err(|e| AppError::internal(format!("Stored secret is not valid JSON: {e}")))?;
        Ok(Some(parsed))
    }

    fn decrypt_error(&self) -> AppError {
        AppError::new(
            AppErrorCode::NeedsConfiguration,
            "Unable to decrypt stored secret. APP_SECRET may have changed — re-enter credentials in Settings.",
        )
    }
}

/// Returns a non-reversible hint (`abcd…wxyz`) for displaying masked API keys in UI responses.
pub fn key_hint(plaintext: &str) -> String {
    let trimmed = plaintext.trim();
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}…{suffix}")
}

/// Constant-time comparison for bearer tokens, hashes, and secrets.
pub fn safe_equal(a: &str, b: &str) -> bool {
    let ba = a.as_bytes();
    let bb = b.as_bytes();
    if ba.len() != bb.len() {
        return false;
    }
    bool::from(ba.ct_eq(bb))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decrypts_nodejs_golden_ciphertext_and_roundtrips() {
        let secret_box = SecretBox::new("super-secret-app-key-1234").expect("init secret box");
        let plaintext = secret_box
            .decrypt(
                "wF1YW6OGYtDr3BQ9p2O1fOx5k1hCjZdulKTDKcGKe5j+YPc=",
                "AQIDBAUGBwgJCgsM",
            )
            .expect("decrypt Node.js golden payload");
        assert_eq!(plaintext, "sk-live-secret-9999");

        let encrypted = secret_box.encrypt("hello-rust-secret").expect("encrypt");
        let decrypted = secret_box
            .decrypt(&encrypted.enc, &encrypted.iv)
            .expect("decrypt");
        assert_eq!(decrypted, "hello-rust-secret");
    }

    #[test]
    fn key_hint_masks_short_and_long_keys() {
        assert_eq!(key_hint("short"), "••••");
        assert_eq!(key_hint("sk-1234567890abcd"), "sk-1…abcd");
    }
}
