//! Shared application state injected into every Axum route handler and background worker.

use std::sync::Arc;

use reqwest::Client;

use ma_core::{AppResult, ServerConfig};
use ma_db::Repos;
use ma_kb::EmbeddingProvider;
use ma_orchestrator::{ConversationOrchestrator, EventBus};
use ma_tools::{BrowserWorkerClient, ToolRegistry};

/// Immutable, cheaply cloneable application state shared across all HTTP handlers and workers.
#[derive(Clone)]
pub struct AppState {
    pub config: Arc<ServerConfig>,
    pub repos: Repos,
    pub embeddings: EmbeddingProvider,
    pub tools: ToolRegistry,
    pub events: EventBus,
    pub orchestrator: ConversationOrchestrator,
    pub llm_client: ma_llm::outbound::LlmClient,
    pub(crate) auth_rate_limiter: Arc<AuthRateLimiter>,
    pub client: Client,
    /// Optional Google Sheets API base URL override used exclusively by offline tests.
    pub sheets_api_base: Option<String>,
}

impl AppState {
    /// Initializes SQLite, runs migrations, seeds the built-in agent/skill catalog,
    /// ensures persistent company/KB directories exist, additively syncs default agent
    /// skills/tools for existing companies, wires services, and returns [`AppState`].
    pub fn build(config: ServerConfig) -> AppResult<Self> {
        for (label, dir) in [
            ("COMPANIES_ROOT", &config.companies_root),
            ("KB_ROOT", &config.kb_root),
        ] {
            std::fs::create_dir_all(dir).map_err(|e| {
                ma_core::AppError::internal(format!(
                    "Failed to create {label} directory '{}': {e}",
                    dir.display()
                ))
            })?;
        }

        let repos = Repos::open(&config.database_path, &config.app_secret)?;
        ma_seed::seed_catalog(&repos)?;
        let synced = ma_seed::sync_all_companies_defaults(&repos)?;
        let total_tools_added: usize = synced.iter().map(|s| s.tools_added).sum();
        let total_skills_added: usize = synced.iter().map(|s| s.skills_added).sum();
        let total_presets_added: usize = synced.iter().map(|s| s.presets_created).sum();
        if total_tools_added > 0 || total_skills_added > 0 || total_presets_added > 0 {
            tracing::info!(
                companies = synced.len(),
                presets_created = total_presets_added,
                skills_added = total_skills_added,
                tools_added = total_tools_added,
                "Synchronized built-in agent defaults for existing companies on startup"
            );
        }

        let timeout = std::time::Duration::from_secs(90);
        let client = ma_tools::ssrf::build_public_http_client(timeout)?;
        let llm_client =
            ma_tools::ssrf::build_llm_http_client(timeout, &config.llm_allowed_private_origins)?;

        let embeddings = EmbeddingProvider::from_config(&config, client.clone());
        let browser_worker = BrowserWorkerClient::new(
            ma_tools::ssrf::build_worker_http_client(timeout)?,
            config.browser_worker_allowed_origins.clone(),
        );
        let tools = ToolRegistry::new(
            repos.clone(),
            embeddings.clone(),
            client.clone(),
            config.companies_root.clone(),
            browser_worker,
        );
        let events = EventBus::new();
        let orchestrator = ConversationOrchestrator::new(
            repos.clone(),
            tools.clone(),
            llm_client.clone(),
            events.clone(),
        );

        Ok(Self {
            config: Arc::new(config),
            repos,
            embeddings,
            tools,
            events,
            orchestrator,
            auth_rate_limiter: Arc::default(),
            llm_client,
            client,
            sheets_api_base: None,
        })
    }
}

use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

#[derive(Default)]
pub(crate) struct AuthRateLimiter(parking_lot::Mutex<HashMap<String, VecDeque<Instant>>>);
impl AuthRateLimiter {
    pub(crate) fn allow(&self, key: String, limit: usize) -> bool {
        let mut buckets = self.0.lock();
        let now = Instant::now();
        let window = Duration::from_secs(900);
        if buckets.len() >= 32768 && !buckets.contains_key(&key) {
            buckets.retain(|_, q| {
                q.back()
                    .is_some_and(|last| now.duration_since(*last) < window)
            });
            if buckets.len() >= 32768 {
                return false;
            }
        }
        let bucket = buckets.entry(key).or_default();
        while bucket
            .front()
            .is_some_and(|t| now.duration_since(*t) >= window)
        {
            bucket.pop_front();
        }
        if bucket.len() >= limit {
            return false;
        }
        bucket.push_back(now);
        true
    }
}
