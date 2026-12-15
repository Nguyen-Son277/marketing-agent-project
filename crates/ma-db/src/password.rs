//! Password hashing (`scrypt$N$r$p$<salt>$<hash>`) and opaque session token helpers.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use chrono::{Duration, SecondsFormat, Utc};
use rand::RngCore;
use subtle::ConstantTimeEq;
use uuid::Uuid;

use ma_core::{random_token, sha256_hex, AppError, AppErrorCode, AppResult};

use crate::scrypt_kdf::scrypt_derive;

const SCRYPT_N: usize = 16_384;
const SCRYPT_R: usize = 8;
const SCRYPT_P: usize = 1;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;

/// Newly minted browser session token and its database persistence fields.
#[derive(Debug, Clone)]
pub struct SessionTokenValue {
    /// Raw opaque token sent to the browser in the `ma_session` cookie.
    pub token: String,
    /// Lowercase hex SHA-256 hash stored in `auth_sessions.token_hash`.
    pub token_hash: String,
    /// Primary key for `auth_sessions.id` (`sess_<32 hex chars>`).
    pub session_id: String,
    /// ISO-8601 UTC expiration timestamp.
    pub expires_at: String,
}

/// Validates minimum password length (10 characters).
pub fn assert_password_strength(password: &str) -> AppResult<()> {
    if password.chars().count() < 10 {
        return Err(
            AppError::validation("Password must be at least 10 characters.")
                .with_key("errors.auth.weakPassword"),
        );
    }
    Ok(())
}

/// Hashes a password using self-describing `scrypt$16384$8$1$<salt_b64>$<hash_b64>` format.
pub fn hash_password(password: &str) -> AppResult<String> {
    assert_password_strength(password)?;
    let mut salt = [0u8; SALT_LEN];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    let derived = scrypt_derive(
        password.as_bytes(),
        &salt,
        SCRYPT_N,
        SCRYPT_R,
        SCRYPT_P,
        KEY_LEN,
    )?;
    Ok(format!(
        "scrypt${SCRYPT_N}${SCRYPT_R}${SCRYPT_P}${}${}",
        STANDARD.encode(salt),
        STANDARD.encode(derived)
    ))
}

/// Verifies a plaintext password against a stored `scrypt$...` hash in constant time.
pub fn verify_password(password: &str, stored: &str) -> bool {
    let parts: Vec<&str> = stored.split('$').collect();
    if parts.len() != 6 || parts[0] != "scrypt" {
        return false;
    }
    let (Ok(n), Ok(r), Ok(p)) = (
        parts[1].parse::<usize>(),
        parts[2].parse::<usize>(),
        parts[3].parse::<usize>(),
    ) else {
        return false;
    };
    let (Ok(salt), Ok(expected)) = (STANDARD.decode(parts[4]), STANDARD.decode(parts[5])) else {
        return false;
    };
    if expected.is_empty() {
        return false;
    }
    let Ok(actual) = scrypt_derive(password.as_bytes(), &salt, n, r, p, expected.len()) else {
        return false;
    };
    actual.len() == expected.len() && bool::from(actual.ct_eq(&expected))
}

/// Creates a fresh opaque session token valid for `ttl_days` days.
pub fn create_session_token(ttl_days: u32) -> SessionTokenValue {
    let token = random_token(32);
    let token_hash = sha256_hex(&token);
    let session_id = format!("sess_{}", Uuid::new_v4().simple());
    let expires = Utc::now() + Duration::days(i64::from(ttl_days));
    SessionTokenValue {
        token,
        token_hash,
        session_id,
        expires_at: expires.to_rfc3339_opts(SecondsFormat::Millis, true),
    }
}

/// Computes the database lookup hash for an incoming `ma_session` cookie token.
pub fn hash_token(token: &str) -> String {
    sha256_hex(token)
}

/// Constructs the canonical 401 invalid credentials error.
pub fn invalid_credentials() -> AppError {
    AppError::new(AppErrorCode::Unauthorized, "Incorrect email or password.")
        .with_key("errors.auth.invalidCredentials")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifies_nodejs_golden_password_hash() {
        let node_hash = "scrypt$16384$8$1$qrvM3e7/ABEiM0RVZneImQ==$zpUK+snuSNI513wo9+5P9gdsK4NF3KTW5zS7kwy3E6Y=";
        assert!(verify_password("my-strong-password", node_hash));
        assert!(!verify_password("wrong-password-123", node_hash));
    }

    #[test]
    fn hash_and_verify_roundtrip() {
        let hashed = hash_password("correct-horse-battery").expect("hash password");
        assert!(hashed.starts_with("scrypt$16384$8$1$"));
        assert!(verify_password("correct-horse-battery", &hashed));
        assert!(!verify_password("incorrect-password", &hashed));
    }
}
