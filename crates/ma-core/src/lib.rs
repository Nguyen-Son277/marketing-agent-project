//! Core domain vocabulary, configuration loading, cryptographic utilities,
//! localized error envelopes, and time helpers shared across all backend crates.
//!
//! This crate sits at the bottom of the dependency graph and must remain free
//! of HTTP server, database, and external provider concerns.

pub mod config;
pub mod crypto_util;
pub mod domain;
pub mod error;
pub mod i18n;
pub mod time;

pub use config::{load_dot_env, ConfigOverrides, EmbeddingProviderKind, ServerConfig};
pub use crypto_util::{new_id, prefixed_id, random_token, sha256_base64url, sha256_hex};
pub use domain::{
    is_kb_category, slugify, truncate_str, AGENT_ROLES, COMPANY_ROLES, KB_CATEGORIES,
    KB_CATEGORY_CODES, LEADER_ROLE, MODEL_TIERS, PROVIDER_KINDS, SEO_SKILL_NAMES, SKILL_NAMES,
    TASK_STATUSES,
};
pub use error::{AppError, AppErrorCode, AppResult};
pub use i18n::{resolve_locale, translate_key, Locale};
pub use time::{add_work_days, now_iso, vietnam_date, workforce_week};
