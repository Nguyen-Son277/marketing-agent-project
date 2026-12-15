//! SQLite persistence layer, AES-256-GCM secret storage, scrypt password hashing,
//! float32 vector operations, and multi-tenant repositories.

pub mod crypto;
pub mod database;
pub mod migrations;
pub mod models;
pub mod password;
pub mod repos;
pub mod scrypt_kdf;
pub mod vector;

pub use crypto::{key_hint, safe_equal, EncryptedSecret, SecretBox};
pub use database::{map_sqlite_err, Database};
pub use models::*;
pub use password::{
    assert_password_strength, create_session_token, hash_password, hash_token, invalid_credentials,
    verify_password, SessionTokenValue,
};
pub use repos::Repos;
pub use vector::{cosine_similarity, decode_vector, encode_vector, mean_vector, normalize_vector};
