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
    pub client: Client,
}

impl AppState {
    /// Initializes SQLite, runs migrations, seeds the built-in agent/skill catalog,
    /// wires embedding, tool, and orchestration services, and returns [`AppState`].
    pub fn build(config: ServerConfig) -> AppResult<Self> {
        let repos = Repos::open(&config.database_path, &config.app_secret)?;
        ma_seed::seed_catalog(&repos)?;

        let client = Client::builder()
            .timeout(std::time::Duration::from_secs(90))
            .build()
            .unwrap_or_else(|_| Client::new());

        let embeddings = EmbeddingProvider::from_config(&config, client.clone());
        let browser_worker =
            BrowserWorkerClient::new(client.clone(), config.browser_worker_allowed_origins.clone());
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
            client.clone(),
            events.clone(),
        );

        Ok(Self {
            config: Arc::new(config),
            repos,
            embeddings,
            tools,
            events,
            orchestrator,
            client,
        })
    }
}
