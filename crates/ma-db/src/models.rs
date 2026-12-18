//! Database record models serialized with `camelCase` JSON keys matching
//! the frontend `@marketing-agent/shared` TypeScript contracts.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Full database user row including the scrypt password hash.
#[derive(Debug, Clone)]
pub struct UserRecord {
    pub id: String,
    pub email: String,
    pub password_hash: String,
    pub name: String,
    pub is_admin: bool,
    pub approval_status: String,
    pub account_type: String,
    pub must_change_password: bool,
    pub approved_at: Option<String>,
    pub approved_by: Option<String>,
    pub created_at: String,
}

/// Sanitized user representation exposed to HTTP clients (never contains password hash).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicUser {
    pub id: String,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    pub approval_status: String,
    pub account_type: String,
    pub must_change_password: bool,
}

impl From<&UserRecord> for PublicUser {
    fn from(u: &UserRecord) -> Self {
        Self {
            id: u.id.clone(),
            email: u.email.clone(),
            name: u.name.clone(),
            is_admin: u.is_admin,
            approval_status: u.approval_status.clone(),
            account_type: u.account_type.clone(),
            must_change_password: u.must_change_password,
        }
    }
}

/// User row returned by system-admin approval listing endpoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AdminUserView {
    pub id: String,
    pub email: String,
    pub name: String,
    pub is_admin: bool,
    pub approval_status: String,
    pub account_type: String,
    pub must_change_password: bool,
    pub created_at: String,
    pub approved_at: Option<String>,
}

/// Company workspace entity.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyRecord {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub created_at: String,
}

/// Company summary paired with the caller's role in that company.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanySummary {
    pub id: String,
    pub name: String,
    pub slug: String,
    pub role: String,
}

/// Membership binding a user to a company with a role (`owner|admin|member|viewer`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MembershipRecord {
    pub id: String,
    pub company_id: String,
    pub user_id: String,
    pub role: String,
    pub created_at: String,
}

/// Member detail row returned by `GET /api/companies/:companyId/members`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompanyMemberView {
    pub id: String,
    pub user_id: String,
    pub email: String,
    pub name: String,
    pub role: String,
    pub created_at: String,
}

/// Configured LLM provider endpoint (`openai_compatible` or `anthropic`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProviderRecord {
    pub id: String,
    pub company_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub base_url: String,
    pub key_usage_mode: String,
    pub extra_json: Option<String>,
    pub enabled: bool,
    pub created_at: String,
}

/// Encrypted API key metadata belonging to a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmProviderKeyRecord {
    pub id: String,
    pub provider_id: String,
    pub label: String,
    pub hint: Option<String>,
    pub priority: i64,
    pub enabled: bool,
    pub created_at: String,
}

/// Decrypted provider API key returned strictly to backend LLM adapters in memory.
#[derive(Debug, Clone)]
pub struct ResolvedProviderKey {
    pub id: String,
    pub label: String,
    pub api_key: String,
    pub block_id: Option<String>,
}

/// Registered LLM model attached to a provider.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LlmModelRecord {
    pub id: String,
    pub provider_id: String,
    pub model_id: String,
    pub label: String,
    pub context_window: i64,
    pub max_output: i64,
    pub supports_tools: bool,
    pub supports_vision: bool,
    pub cost_in_per_mtok: f64,
    pub cost_out_per_mtok: f64,
    pub enabled: bool,
}

/// Tier-based model routing rule for an agent definition within a company.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelRouteRecord {
    pub id: String,
    pub company_id: String,
    pub agent_def_id: String,
    pub tier: String,
    pub model_fk: String,
    pub reasoning_effort: Option<String>,
    pub max_tokens: Option<i64>,
    pub priority: i64,
}

/// Ordered fallback model assignment for a company agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFallbackRecord {
    pub id: String,
    pub company_id: String,
    pub agent_def_id: String,
    pub position: i64,
    pub model_fk: String,
}

/// Global agent role definition seeded across the deployment.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentDefRecord {
    pub id: String,
    pub role: String,
    pub name: String,
    pub description: String,
    pub system_prompt: String,
    pub default_skills_json: String,
    pub default_tools_json: String,
    pub is_leader: bool,
    pub created_at: String,
}

/// Per-company configuration preset for an agent role.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentPresetRecord {
    pub id: String,
    pub company_id: String,
    pub agent_def_id: String,
    pub display_name: Option<String>,
    pub enabled: bool,
    pub model_fk: Option<String>,
    pub tier: String,
    pub reasoning_effort: Option<String>,
    pub max_tokens: Option<i64>,
    pub context_budget_tokens: i64,
    pub system_prompt_override: Option<String>,
    pub require_approval: bool,
}

/// Reference file attached to a versioned company skill.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillReference {
    pub path: String,
    pub content: String,
}

/// Built-in or company-customized skill definition.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentSkillRecord {
    pub id: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub body_md: String,
    pub origin: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub references: Option<Vec<SkillReference>>,
}

/// Fully resolved agent configuration ready for prompt assembly and execution.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedAgent {
    pub company_id: String,
    pub agent_def: AgentDefRecord,
    pub preset: AgentPresetRecord,
    pub role: String,
    pub display_name: String,
    pub model: Option<LlmModelRecord>,
    pub provider: Option<LlmProviderRecord>,
    pub skills: Vec<AgentSkillRecord>,
    pub tool_names: Vec<String>,
    pub knowledge_read: Vec<String>,
    pub knowledge_write: Vec<String>,
}

/// Knowledge base category read/write grant for an agent definition within a company.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbAclRecord {
    pub company_id: String,
    pub category: String,
    pub agent_def_id: String,
    pub can_read: bool,
    pub can_write: bool,
}

/// Knowledge base document record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbDocumentRecord {
    pub id: String,
    pub company_id: String,
    pub path: String,
    pub title: String,
    pub category: String,
    pub tags_json: String,
    pub checksum: String,
    pub content: Option<String>,
    pub original_name: Option<String>,
    pub mime_type: Option<String>,
    pub size_bytes: Option<i64>,
    pub storage_key: Option<String>,
    pub original_checksum: Option<String>,
    pub image_product: Option<String>,
    pub image_brand: Option<String>,
    pub image_description: Option<String>,
    pub image_analysis_status: String,
    pub image_analysis_error: Option<String>,
    pub mtime: Option<String>,
    pub version: i64,
    pub source: String,
    pub created_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Last time the document's content (not metadata) changed; drives "newest knowledge" ranking.
    pub content_updated_at: String,
    /// Replacement document id when this document has been superseded by a newer version.
    pub superseded_by: Option<String>,
    /// Timestamp when the document was marked superseded.
    pub superseded_at: Option<String>,
}

/// Auto-classified section belonging to an uploaded knowledge document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbSectionRecord {
    pub id: String,
    pub company_id: String,
    pub document_id: String,
    pub ordinal: i64,
    pub start_offset: i64,
    pub end_offset: i64,
    pub title: String,
    pub category: String,
    pub tags_json: String,
    pub confidence: f64,
    pub assignment_source: String,
}

/// Background LLM classification job for an uploaded knowledge document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassificationJobRecord {
    pub id: String,
    pub company_id: String,
    pub document_id: String,
    pub status: String,
    pub error: Option<String>,
    pub attempts: i64,
    pub next_attempt_at: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Cached AI-synthesized project knowledge digest for a company.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbDigestRecord {
    pub company_id: String,
    pub locale: String,
    pub source_fingerprint: String,
    pub document_count: i64,
    pub summary_md: String,
    pub categories_json: String,
    pub conflicts_json: String,
    pub gaps_json: String,
    pub model_id: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
    pub generated_by: Option<String>,
    pub generated_at: String,
}

/// Chunked text segment indexed in FTS5 and optionally embedded in `kb_embeddings`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbChunkRecord {
    pub id: String,
    pub document_id: String,
    pub company_id: String,
    pub ordinal: i64,
    pub text: String,
    pub heading_path: Option<String>,
    pub tokens: i64,
    pub section_id: Option<String>,
    pub category: Option<String>,
}

/// Single retrieval result returned by hybrid lexical + vector RRF search.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbHit {
    pub chunk_id: String,
    pub document_id: String,
    pub path: String,
    pub title: String,
    pub category: String,
    pub section_id: Option<String>,
    pub heading_path: Option<String>,
    pub heading_url: Option<String>,
    pub text: String,
    pub score: f64,
    /// Last content update of the parent document (ISO-8601).
    #[serde(default)]
    pub updated_at: String,
    /// True when the hit belongs to the most recently updated document among the results.
    #[serde(default)]
    pub is_newest: bool,
    pub lexical_rank: Option<usize>,
    pub vector_rank: Option<usize>,
}

/// Indexer execution log entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KbIndexJobRecord {
    pub id: String,
    pub company_id: String,
    pub document_id: Option<String>,
    pub status: String,
    pub chunks: i64,
    pub error: Option<String>,
    pub started_at: String,
    pub finished_at: Option<String>,
}

/// Conversation thread between a user and the Marketing Leader.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConversationRecord {
    pub id: String,
    pub company_id: String,
    pub user_id: String,
    pub title: String,
    pub phase: String,
    pub brief_json: Option<String>,
    pub language: String,
    pub created_at: String,
    pub updated_at: String,
}

/// Individual chat message inside a conversation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageRecord {
    pub id: String,
    pub conversation_id: String,
    pub company_id: String,
    pub role: String,
    pub author_kind: String,
    pub author_agent: Option<String>,
    pub content_md: String,
    pub meta_json: Option<String>,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
    pub created_at: String,
}

/// Delegated specialist task in the workflow DAG.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub company_id: String,
    pub conversation_id: Option<String>,
    pub parent_task_id: Option<String>,
    pub title: String,
    pub brief_md: String,
    pub assignee_agent_def_id: Option<String>,
    pub status: String,
    pub priority: i64,
    pub deadline: Option<String>,
    pub result_md: Option<String>,
    pub deliverable_spec: Option<String>,
    pub revision_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

/// Task lifecycle event audit entry.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskEventRecord {
    pub id: String,
    pub task_id: String,
    pub company_id: String,
    pub kind: String,
    pub payload_json: Option<String>,
    pub created_at: String,
}

/// Deliverable artifact produced by an agent or final report generator.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactRecord {
    pub id: String,
    pub company_id: String,
    pub task_id: Option<String>,
    pub name: String,
    pub kind: String,
    pub content: Option<String>,
    pub path: Option<String>,
    pub meta_json: Option<String>,
    pub created_at: String,
}

/// Inter-agent handoff, peer inquiry, reply, or blocker record.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentMessageRecord {
    pub id: String,
    pub company_id: String,
    pub from_agent: String,
    pub to_agent: String,
    pub task_id: Option<String>,
    pub kind: String,
    pub content_md: String,
    pub created_at: String,
}

/// Recorded LLM execution run for cost and latency accounting.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunRecord {
    pub id: String,
    pub company_id: String,
    pub task_id: Option<String>,
    pub conversation_id: Option<String>,
    pub agent_def_id: String,
    pub provider_id: Option<String>,
    pub model_id: Option<String>,
    pub status: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
    pub latency_ms: i64,
    pub steps: i64,
    pub error: Option<String>,
    pub created_at: String,
}

/// Daily aggregated token and cost metrics per company, agent, and model.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageDailyRow {
    pub day: String,
    pub agent_def_id: String,
    pub model_id: String,
    pub tokens_in: i64,
    pub tokens_out: i64,
    pub cost_usd: f64,
    pub runs: i64,
}

/// Configured third-party integration (Firecrawl, Google, Meta, LinkedIn, SMTP).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationRecord {
    pub id: String,
    pub company_id: String,
    pub kind: String,
    pub name: String,
    #[serde(skip_serializing)]
    pub config_enc: Option<String>,
    #[serde(skip_serializing)]
    pub config_iv: Option<String>,
    pub status: String,
    pub last_check_at: Option<String>,
    pub created_at: String,
}

/// Audit log row tracking sensitive administrative and configuration actions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogRecord {
    pub id: String,
    pub company_id: Option<String>,
    pub user_id: Option<String>,
    pub action: String,
    pub target: Option<String>,
    pub payload_json: Option<String>,
    pub created_at: String,
}

/// In-app notification row delivered to a company member.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub severity: String,
    pub created_at: String,
    pub read_at: Option<String>,
    pub title: String,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<String>,
}

/// Per-user notification subscription flags for a company.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationPreferences {
    pub agent: bool,
    pub action_required: bool,
    pub budget: bool,
}

/// File or image attachment uploaded into a chat conversation.
#[derive(Debug, Clone)]
pub struct ChatAttachmentRecord {
    pub id: String,
    pub company_id: String,
    pub conversation_id: String,
    pub user_id: String,
    pub message_id: Option<String>,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub bytes: Vec<u8>,
    pub extracted_text: Option<String>,
    pub created_at: String,
}

/// Sanitized metadata for a chat attachment sent over JSON.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatAttachmentView {
    pub id: String,
    pub filename: String,
    pub mime_type: String,
    pub size_bytes: i64,
    pub kind: String,
    pub url: String,
    pub created_at: String,
}

/// Generic JSON record wrapper used by secondary domain repositories.
pub type JsonObject = serde_json::Map<String, Value>;
