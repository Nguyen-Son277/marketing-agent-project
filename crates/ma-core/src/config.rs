//! Process configuration loaded from `.env` and environment variables.
//!
//! Configuration validation fails fast at boot so missing secrets (`APP_SECRET`)
//! or malformed numeric limits never surface silently during runtime requests.

use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{AppError, AppErrorCode, AppResult};

/// Embedding backend strategy selected via `EMBEDDING_PROVIDER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddingProviderKind {
    /// Local embedding model when available, falling back to deterministic hash embeddings.
    Local,
    /// OpenAI-compatible remote `/embeddings` endpoint.
    Remote,
    /// Deterministic 256-dimension FNV-1a bag-of-words embeddings for offline use and tests.
    Hash,
}

impl EmbeddingProviderKind {
    /// Parses a provider name from configuration, defaulting to `Local`.
    pub fn parse(raw: &str) -> AppResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "" | "local" => Ok(Self::Local),
            "remote" => Ok(Self::Remote),
            "hash" => Ok(Self::Hash),
            other => Err(AppError::new(
                AppErrorCode::NeedsConfiguration,
                format!(
                    "Invalid EMBEDDING_PROVIDER '{other}'. Expected one of: local, remote, hash."
                ),
            )),
        }
    }
}

/// Optional programmatic overrides applied on top of environment configuration,
/// primarily used by integration tests and CLI subcommands.
#[derive(Debug, Clone, Default)]
pub struct ConfigOverrides {
    /// Override for `HOST`.
    pub host: Option<String>,
    /// Override for `PORT`.
    pub port: Option<u16>,
    /// Override for `APP_SECRET`.
    pub app_secret: Option<String>,
    /// Override for `ADMIN_EMAIL`.
    pub admin_email: Option<String>,
    /// Override for `DATABASE_PATH`.
    pub database_path: Option<String>,
    /// Override for `COMPANIES_ROOT`.
    pub companies_root: Option<PathBuf>,
    /// Override for `KB_ROOT`.
    pub kb_root: Option<PathBuf>,
    /// Override for `WEB_DIST` (`Some(None)` explicitly disables static SPA serving).
    pub web_dist: Option<Option<PathBuf>>,
    /// Override for `NODE_ENV == "production"`.
    pub is_production: Option<bool>,
    /// Override for `EMBEDDING_PROVIDER`.
    pub embedding_provider: Option<EmbeddingProviderKind>,
}

/// Validated runtime configuration shared across the HTTP server and workers.
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Whether the server is running in production mode (`NODE_ENV=production`).
    pub is_production: bool,
    /// Network interface to bind (default `127.0.0.1`).
    pub host: String,
    /// TCP port to listen on (default `3000`; `0` lets the OS pick an ephemeral port).
    pub port: u16,
    /// Master secret (minimum 16 characters) used to derive the `SecretBox` key.
    pub app_secret: String,
    /// Optional email automatically promoted to system admin on first valid password login.
    pub admin_email: Option<String>,
    /// SQLite database file path or `:memory:`.
    pub database_path: String,
    /// Root directory for agent-generated workspace files and social browser assets.
    pub companies_root: PathBuf,
    /// Root directory for company Markdown knowledge bases (`<kb_root>/<slug>/kb`) and uploads.
    pub kb_root: PathBuf,
    /// Built SPA distribution directory when present on disk.
    pub web_dist: Option<PathBuf>,
    /// Session cookie lifetime in days (1..=365, default 30).
    pub session_ttl_days: u32,
    /// Default JSON request body limit in bytes (1024..=50_000_000, default 2_000_000).
    pub max_body_bytes: usize,
    /// Configured embedding provider strategy.
    pub embedding_provider: EmbeddingProviderKind,
    /// Configured embedding model name.
    pub embedding_model: String,
    /// Remote OpenAI-compatible embedding base URL when `embedding_provider == Remote`.
    pub embedding_base_url: Option<String>,
    /// Optional API key for the remote embedding provider.
    pub embedding_api_key: Option<String>,
    /// Vector dimensionality for hash embeddings or dimension overrides (default 256).
    pub embedding_dim: usize,
    /// Publicly reachable application origin used for OAuth callbacks and email links.
    pub public_base_url: Option<String>,
    /// Explicit OAuth callback base URL overriding `public_base_url` when set.
    pub oauth_callback_base_url: Option<String>,
    /// Optional directory where unparseable Leader Markdown plans are dumped for debugging.
    pub diagnostics_dir: Option<PathBuf>,
    /// Comma-separated list of allowed origins for `apps/browser-worker`.
    pub browser_worker_allowed_origins: Vec<String>,
    /// Exact private origins permitted for LLM requests only.
    pub llm_allowed_private_origins: Vec<String>,
    /// Optional Chrome/Chromium binary path for WordPress Lighthouse audits.
    pub wordpress_chrome_path: Option<String>,
}

/// Loads key-value pairs from a `.env` file into the process environment
/// without overwriting variables that are already set.
pub fn load_dot_env(path: impl AsRef<Path>) {
    let Ok(content) = fs::read_to_string(path.as_ref()) else {
        return;
    };
    for (key, value) in parse_dot_env(&content) {
        if env::var_os(&key).is_none() {
            // Safety: invoked once during single-threaded startup before spawning tasks.
            env::set_var(key, value);
        }
    }
}

/// Parses `.env` content supporting `#` comments and optional surrounding quotes.
pub fn parse_dot_env(content: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((raw_key, raw_value)) = line.split_once('=') else {
            continue;
        };
        let key = raw_key.trim().trim_start_matches("export ").trim();
        if key.is_empty() {
            continue;
        }
        let mut value = raw_value.trim().to_string();
        if (value.starts_with('"') && value.ends_with('"') && value.len() >= 2)
            || (value.starts_with('\'') && value.ends_with('\'') && value.len() >= 2)
        {
            value = value[1..value.len() - 1].to_string();
        }
        map.insert(key.to_string(), value);
    }
    map
}

impl ServerConfig {
    /// Loads and validates `ServerConfig` from the current environment and optional overrides.
    pub fn load(overrides: ConfigOverrides) -> AppResult<Self> {
        let env_str = |key: &str| -> Option<String> {
            env::var(key)
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        };

        let is_production = overrides.is_production.unwrap_or_else(|| {
            env_str("NODE_ENV")
                .map(|v| v == "production")
                .unwrap_or(false)
        });

        let host = overrides
            .host
            .or_else(|| env_str("HOST"))
            .unwrap_or_else(|| "127.0.0.1".to_string());

        let port = match overrides.port {
            Some(p) => p,
            None => match env_str("PORT") {
                Some(raw) => raw.parse::<u16>().map_err(|_| {
                    AppError::new(
                        AppErrorCode::NeedsConfiguration,
                        format!("Invalid PORT value '{raw}'. Must be between 0 and 65535."),
                    )
                })?,
                None => 3000,
            },
        };

        let app_secret = overrides
            .app_secret
            .or_else(|| env_str("APP_SECRET"))
            .unwrap_or_default();
        if app_secret.trim().len() < 16 {
            return Err(AppError::new(
                AppErrorCode::NeedsConfiguration,
                "APP_SECRET must be at least 16 characters long. Copy .env.example to .env and set APP_SECRET.",
            ));
        }

        let admin_email = overrides
            .admin_email
            .or_else(|| env_str("ADMIN_EMAIL"))
            .map(|e| e.to_ascii_lowercase());
        if let Some(ref email) = admin_email {
            if !email.contains('@') || email.starts_with('@') || email.ends_with('@') {
                return Err(AppError::new(
                    AppErrorCode::NeedsConfiguration,
                    format!("Invalid ADMIN_EMAIL '{email}'."),
                ));
            }
        }

        let database_path = overrides
            .database_path
            .or_else(|| env_str("DATABASE_PATH"))
            .unwrap_or_else(|| "data/marketing.db".to_string());

        let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let resolve_dir = |raw: String| -> PathBuf {
            let p = PathBuf::from(raw);
            if p.is_absolute() {
                p
            } else {
                cwd.join(p)
            }
        };

        let companies_root = overrides.companies_root.unwrap_or_else(|| {
            resolve_dir(
                env_str("COMPANIES_ROOT").unwrap_or_else(|| "data/company-files".to_string()),
            )
        });

        let kb_root = overrides.kb_root.unwrap_or_else(|| {
            resolve_dir(env_str("KB_ROOT").unwrap_or_else(|| "data/companies".to_string()))
        });

        let web_dist = match overrides.web_dist {
            Some(explicit) => explicit,
            None => {
                let candidate = env_str("WEB_DIST")
                    .map(resolve_dir)
                    .unwrap_or_else(|| cwd.join("apps/web/dist"));
                if candidate.is_dir() {
                    Some(candidate)
                } else {
                    None
                }
            }
        };

        let session_ttl_days = match env_str("SESSION_TTL_DAYS") {
            Some(raw) => {
                let parsed = raw.parse::<u32>().map_err(|_| {
                    AppError::new(
                        AppErrorCode::NeedsConfiguration,
                        format!("Invalid SESSION_TTL_DAYS '{raw}'."),
                    )
                })?;
                if !(1..=365).contains(&parsed) {
                    return Err(AppError::new(
                        AppErrorCode::NeedsConfiguration,
                        "SESSION_TTL_DAYS must be between 1 and 365.",
                    ));
                }
                parsed
            }
            None => 30,
        };

        let max_body_bytes = match env_str("MAX_BODY_BYTES") {
            Some(raw) => {
                let parsed = raw.parse::<usize>().map_err(|_| {
                    AppError::new(
                        AppErrorCode::NeedsConfiguration,
                        format!("Invalid MAX_BODY_BYTES '{raw}'."),
                    )
                })?;
                if !(1_024..=50_000_000).contains(&parsed) {
                    return Err(AppError::new(
                        AppErrorCode::NeedsConfiguration,
                        "MAX_BODY_BYTES must be between 1024 and 50000000.",
                    ));
                }
                parsed
            }
            None => 2_000_000,
        };

        let embedding_provider = match overrides.embedding_provider {
            Some(kind) => kind,
            None => EmbeddingProviderKind::parse(
                env_str("EMBEDDING_PROVIDER").as_deref().unwrap_or("local"),
            )?,
        };

        let embedding_model = env_str("EMBEDDING_MODEL").unwrap_or_else(|| {
            match embedding_provider {
                EmbeddingProviderKind::Remote => "text-embedding-3-small".to_string(),
                _ => "Xenova/multilingual-e5-small".to_string(),
            }
        });

        let embedding_dim = env_str("EMBEDDING_DIM")
            .and_then(|v| v.parse::<usize>().ok())
            .filter(|v| *v >= 16 && *v <= 4096)
            .unwrap_or(256);

        let browser_worker_allowed_origins = env_str("BROWSER_WORKER_ALLOWED_ORIGINS")
            .unwrap_or_else(|| "http://127.0.0.1:4090".to_string())
            .split(',')
            .map(|s| s.trim().trim_end_matches('/').to_string())
            .filter(|s| !s.is_empty())
            .collect();

        Ok(Self {
            is_production,
            host,
            port,
            app_secret,
            admin_email,
            database_path,
            companies_root,
            kb_root,
            web_dist,
            session_ttl_days,
            max_body_bytes,
            embedding_provider,
            embedding_model,
            embedding_base_url: env_str("EMBEDDING_BASE_URL"),
            embedding_api_key: env_str("EMBEDDING_API_KEY"),
            embedding_dim,
            public_base_url: env_str("PUBLIC_BASE_URL").map(|s| s.trim_end_matches('/').to_string()),
            oauth_callback_base_url: env_str("OAUTH_CALLBACK_BASE_URL")
                .map(|s| s.trim_end_matches('/').to_string()),
            diagnostics_dir: env_str("DIAGNOSTICS_DIR").map(resolve_dir),
            browser_worker_allowed_origins,
            llm_allowed_private_origins: env_str("LLM_ALLOWED_PRIVATE_ORIGINS")
                .unwrap_or_default()
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(String::from)
                .collect(),
            wordpress_chrome_path: env_str("WORDPRESS_CHROME_PATH"),
        })
    }
}
