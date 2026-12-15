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
}

impl AppState {
    /// Initializes SQLite, runs migrations, seeds the built-in agent/skill catalog,
    /// wires embedding, tool, and orchestration services, and returns [`AppState`].
    pub fn build(config: ServerConfig) -> AppResult<Self> {
        let repos = Repos::open(&config.database_path, &config.app_secret)?;
        ma_seed::seed_catalog(&repos)?;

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
