//! LLM provider adapters, model routing, API key rotation, and cost metering.

pub mod adapters;
pub mod cost;
pub mod router;
pub mod types;

pub use adapters::{complete_chat, is_retryable_provider_error, probe_provider_models};
pub use cost::{
    compute_cost_usd, read_company_limits, write_company_limits, CostMeter, OrchestratorLimits,
};
pub use router::{resolve_model_chain, ModelCandidate, RouteRequirements};
pub use types::{
    LlmChatRequest, LlmChatResponse, LlmImage, LlmMessage, LlmToolCall, LlmToolDefinition,
    LlmUsage, RemoteModelEntry,
};

pub mod outbound;
