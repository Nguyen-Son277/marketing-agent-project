//! Inbound Model Context Protocol (MCP) Streamable HTTP JSON-RPC 2.0 engine,
//! 23 real company-scoped tools across 5 permission scopes, 5 resources, 4 guided
//! prompts, and downloadable MCP Skill (`SKILL.md` + `.zip`) bundle generator.

use std::collections::HashMap;
use std::io::{Cursor, Write};

use serde_json::{json, Value};

use ma_core::{is_kb_category, truncate_str, AppError, AppResult, KB_CATEGORY_CODES};
use ma_db::repos::knowledge::UpsertDocumentInput;
use ma_db::repos::mcp::VerifiedMcpPrincipal;
use ma_db::repos::work::{CreateTaskInput, UpdateTaskPatch};
use ma_kb::{chunk_markdown, embed_chunks, hybrid_retrieve};
use ma_llm::read_company_limits;
use ma_orchestrator::{ClarificationAnswer, SendMessageInput};
use ma_tools::ToolContext;

use crate::services::view_mappers::{
    artifact_view, conversation_view, message_view, task_view, team_member_view,
};
use crate::state::AppState;

/// Canonical MCP Skill template embedded from `skills/marketing-agent-mcp/SKILL.md`.
pub const RAW_SKILL_MD: &str = include_str!("../../../../skills/marketing-agent-mcp/SKILL.md");

/// Canonical MCP tool/resource/prompt reference embedded from `skills/marketing-agent-mcp/references/tools-reference.md`.
pub const RAW_TOOLS_REFERENCE_MD: &str =
    include_str!("../../../../skills/marketing-agent-mcp/references/tools-reference.md");

/// Supported MCP protocol versions (newest first).
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-03-26", "2024-11-05"];

/// Metadata for a single exposed inbound MCP tool.
#[derive(Debug, Clone)]
pub struct InboundToolSpec {
    pub name: &'static str,
    pub scope: &'static str,
    pub group: &'static str,
    pub description: &'static str,
    pub read_only: bool,
    pub destructive: bool,
    pub idempotent: bool,
    pub input_schema: Value,
}

/// Result of handling an inbound JSON-RPC 2.0 frame.
pub enum McpRpcOutcome {
    /// JSON-RPC notification (no `id`) -> HTTP `202 Accepted` with empty body.
    AcceptedNotification,
    /// Standard JSON-RPC response envelope -> HTTP `200 OK` with JSON body.
    JsonResponse(Value),
}

/// Renders the company-customized `SKILL.md` with real endpoint URL and enabled specialist roles.
pub fn render_company_skill_md(
    company_name: &str,
    company_id: &str,
    endpoint_url: &str,
    enabled_roles: &[String],
) -> String {
    let roles_str = if enabled_roles.is_empty() {
        "marketing-leader, market-research, content-writer, seo-technical, web-technical, social-media, paid-media, email-crm, design-video, analytics, community-care".to_string()
    } else {
        enabled_roles.join(", ")
    };
    RAW_SKILL_MD
        .replace("{{COMPANY_NAME}}", company_name)
        .replace("{{COMPANY_ID}}", company_id)
        .replace("{{ENDPOINT_URL}}", endpoint_url)
        .replace("{{ENABLED_ROLES}}", &roles_str)
}

/// Packages `marketing-agent-mcp/SKILL.md` and `references/tools-reference.md` into a `.zip` archive.
pub fn build_skill_zip(skill_md: &str) -> AppResult<Vec<u8>> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file("marketing-agent-mcp/SKILL.md", opts)
            .map_err(|e| AppError::internal(format!("Failed writing SKILL.md to zip: {e}")))?;
        zip.write_all(skill_md.as_bytes())
            .map_err(|e| AppError::internal(format!("Failed writing SKILL.md bytes: {e}")))?;

        zip.start_file("marketing-agent-mcp/references/tools-reference.md", opts)
            .map_err(|e| {
                AppError::internal(format!("Failed writing tools-reference.md to zip: {e}"))
            })?;
        zip.write_all(RAW_TOOLS_REFERENCE_MD.as_bytes())
            .map_err(|e| AppError::internal(format!("Failed writing reference bytes: {e}")))?;

        zip.finish()
            .map_err(|e| AppError::internal(format!("Failed finalizing skill zip: {e}")))?;
    }
    Ok(cursor.into_inner())
}

/// Generates ready-to-copy MCP configuration snippets for popular external AI agents.
pub fn build_client_configs(
    company_slug: &str,
    endpoint_url: &str,
    token_placeholder: &str,
) -> Vec<Value> {
    let server_key = format!("marketing-agent-{company_slug}");
    let bearer = format!("Bearer {token_placeholder}");

    let claude_code_cmd = format!(
        "claude mcp add --transport http {server_key} \"{endpoint_url}\" \\\n  --header \"Authorization: {bearer}\""
    );
    let antigravity_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &server_key: {
                "serverUrl": endpoint_url,
                "headers": {
                    "Authorization": bearer
                }
            }
        }
    }))
    .unwrap_or_default();
    let codex_toml = format!(
        "[mcp_servers.\"{server_key}\"]\nurl = \"{endpoint_url}\"\nhttp_headers = {{ Authorization = \"{bearer}\" }}"
    );
    let claude_desktop_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &server_key: {
                "url": endpoint_url,
                "headers": {
                    "Authorization": bearer
                }
            }
        }
    }))
    .unwrap_or_default();
    let hermes_json = serde_json::to_string_pretty(&json!({
        "mcpServers": {
            &server_key: {
                "transport": "streamable_http",
                "url": endpoint_url,
                "headers": {
                    "Authorization": bearer
                }
            }
        }
    }))
    .unwrap_or_default();

    vec![
        json!({
            "id": "claude-code",
            "label": "Claude Code",
            "format": "bash",
            "config": claude_code_cmd,
            "skillPath": "~/.claude/skills/marketing-agent-mcp/SKILL.md",
        }),
        json!({
            "id": "antigravity",
            "label": "Antigravity",
            "format": "json",
            "config": antigravity_json,
            "skillPath": "~/.gemini/config/skills/marketing-agent-mcp/SKILL.md",
        }),
        json!({
            "id": "codex",
            "label": "OpenAI Codex",
            "format": "toml",
            "config": codex_toml,
            "skillPath": "~/.codex/skills/marketing-agent-mcp/SKILL.md",
        }),
        json!({
            "id": "claude-desktop",
            "label": "Claude Desktop",
            "format": "json",
            "config": claude_desktop_json,
            "skillPath": "SKILL.md (Project / Custom Instructions)",
        }),
        json!({
            "id": "hermes",
            "label": "Hermes / Generic HTTP MCP",
            "format": "json",
            "config": hermes_json,
            "skillPath": "skills/marketing-agent-mcp/SKILL.md",
        }),
    ]
}

/// Complete catalog of the 23 inbound MCP tools exposed to external agents.
pub fn inbound_tool_catalog() -> Vec<InboundToolSpec> {
    vec![
        /* --------------------------------------------------- Knowledge Base */
        InboundToolSpec {
            name: "kb_list",
            scope: "kb:read",
            group: "knowledge",
            description: "List Knowledge Base documents in this company, optionally filtered by category (00-cong-ty..90-ket-qua) or search query.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "category": { "type": "string", "description": "Optional category code: 00-cong-ty, 10-brand, 20-thi-truong, 30-kenh, 40-du-lieu, or 90-ket-qua." },
                    "query": { "type": "string", "description": "Optional substring filter on title/path/content." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 }
                }
            }),
        },
        InboundToolSpec {
            name: "kb_search",
            scope: "kb:read",
            group: "knowledge",
            description: "Run hybrid FTS5 + semantic vector search across all Knowledge Base documents in this company.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Search query." },
                    "topK": { "type": "integer", "minimum": 1, "maximum": 20, "default": 6 }
                },
                "required": ["query"]
            }),
        },
        InboundToolSpec {
            name: "kb_read",
            scope: "kb:read",
            group: "knowledge",
            description: "Read the full Markdown content and metadata of a Knowledge Base document by `path` or `id`.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Document path (e.g. 10-brand/brand-voice.md)." },
                    "id": { "type": "string", "description": "Document ID (alternative to path)." }
                }
            }),
        },
        InboundToolSpec {
            name: "kb_upsert",
            scope: "kb:write",
            group: "knowledge",
            description: "Create or update a Markdown document in any valid Knowledge Base category (00-cong-ty..90-ket-qua) and automatically re-chunk and re-embed it.",
            read_only: false,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Relative document path (e.g. 10-brand/brand-voice.md)." },
                    "title": { "type": "string", "description": "Human-readable document title." },
                    "category": { "type": "string", "enum": KB_CATEGORY_CODES, "description": "Knowledge Base category code." },
                    "content": { "type": "string", "description": "Full Markdown content." },
                    "tags": { "type": "array", "items": { "type": "string" }, "description": "Optional keyword tags." }
                },
                "required": ["path", "title", "category", "content"]
            }),
        },
        InboundToolSpec {
            name: "kb_delete",
            scope: "kb:write",
            group: "knowledge",
            description: "Delete a Knowledge Base document by `id` or `path`.",
            read_only: false,
            destructive: true,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "Document ID." },
                    "path": { "type": "string", "description": "Document path (alternative to id)." }
                }
            }),
        },
        /* -------------------------------------------- Leader & Orchestration */
        InboundToolSpec {
            name: "conversation_list",
            scope: "leader:chat",
            group: "leader",
            description: "List recent Leader conversations in this company with their current phase, brief status, and task counts.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "default": 20 }
                }
            }),
        },
        InboundToolSpec {
            name: "conversation_create",
            scope: "leader:chat",
            group: "leader",
            description: "Create a new conversation with the Marketing Leader to start a marketing brief and campaign plan.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Optional conversation title." },
                    "language": { "type": "string", "enum": ["vi", "en"], "default": "vi" }
                }
            }),
        },
        InboundToolSpec {
            name: "conversation_get",
            scope: "leader:chat",
            group: "leader",
            description: "Fetch full conversation state including brief fields, chat message history, planned tasks, and cost totals.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" }
                },
                "required": ["conversationId"]
            }),
        },
        InboundToolSpec {
            name: "leader_send_message",
            scope: "leader:chat",
            group: "leader",
            description: "Send a campaign request or answer BriefGate clarification questions to the Marketing Leader. Returns Leader reply, briefComplete, missingFields, and any clarification cards.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" },
                    "content": { "type": "string", "description": "Message text to the Leader (include objective, KPI, scope, timeline, budget, constraints when known)." },
                    "mode": {
                        "type": "string",
                        "enum": ["campaign", "brainstorm"],
                        "description": "Optional conversation mode: 'campaign' (default BriefGate workflow) or 'brainstorm' (free consultation without BriefGate)."
                    },
                    "answers": {
                        "type": "array",
                        "description": "Optional structured clarification answers.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "field": { "type": "string" },
                                "optionIds": { "type": "array", "items": { "type": "string" } },
                                "custom": { "type": "string" }
                            },
                            "required": ["field"]
                        }
                    }
                },
                "required": ["conversationId", "content"]
            }),
        },
        InboundToolSpec {
            name: "leader_plan",
            scope: "leader:chat",
            group: "leader",
            description: "Ask the Marketing Leader to generate and validate a specialist DAG task plan once the 6-field brief is complete.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" }
                },
                "required": ["conversationId"]
            }),
        },
        InboundToolSpec {
            name: "leader_run_plan",
            scope: "leader:chat",
            group: "leader",
            description: "Execute all planned DAG tasks for a conversation plus ReviewGate. Defaults to `wait: false` (background execution returning immediately so MCP clients never time out; track with `workflow_status`).",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" },
                    "wait": { "type": "boolean", "default": false, "description": "Set true only for very small plans if you want to block until finished." }
                },
                "required": ["conversationId"]
            }),
        },
        InboundToolSpec {
            name: "leader_generate_report",
            scope: "leader:chat",
            group: "leader",
            description: "Compile and persist the 7-section final Markdown campaign report for a conversation.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" },
                    "title": { "type": "string", "description": "Optional custom report title." }
                },
                "required": ["conversationId"]
            }),
        },
        /* ------------------------------------------ Team & Direct Delegation */
        InboundToolSpec {
            name: "team_list_agents",
            scope: "tasks:read",
            group: "tasks",
            description: "List all 11 company AI agents with their roles, enabled state, configured LLM model, skills, and KB permissions.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        InboundToolSpec {
            name: "office_dispatch_task",
            scope: "tasks:manage",
            group: "tasks",
            description: "Dispatch a standalone task directly to any enabled specialist agent (runs synchronous budget/model preflight, creates the task, and starts background execution immediately).",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "assigneeRole": { "type": "string", "description": "Canonical role (e.g. market-research, seo-technical, content-writer, web-technical, social-media, paid-media, email-crm, design-video, analytics, community-care, marketing-leader)." },
                    "title": { "type": "string", "description": "Concise task title." },
                    "briefMd": { "type": "string", "description": "Detailed task instructions and expected deliverable." },
                    "priority": { "type": "integer", "minimum": 1, "maximum": 4, "default": 3, "description": "1 = urgent, 2 = high, 3 = medium, 4 = low." },
                    "deadline": { "type": "string", "description": "Optional ISO-8601 deadline." }
                },
                "required": ["assigneeRole", "title", "briefMd"]
            }),
        },
        /* ----------------------------------- Monitoring, Review & Unblocking */
        InboundToolSpec {
            name: "dashboard_summary",
            scope: "tasks:read",
            group: "tasks",
            description: "Return company setup readiness, live active agent runs, task counts by status, blocked/review tasks needing attention, and today's cost vs limits.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        InboundToolSpec {
            name: "workflow_status",
            scope: "tasks:read",
            group: "tasks",
            description: "Return the live workflow DAG snapshot (tasks, dependency edges, activeRuns with live tools/model state, status counts, and cost/token usage) for a conversation.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "conversationId": { "type": "string" }
                },
                "required": ["conversationId"]
            }),
        },
        InboundToolSpec {
            name: "task_list",
            scope: "tasks:read",
            group: "tasks",
            description: "List tasks in this company with optional filters by status, conversationId, or assigneeRole.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "status": { "type": "string", "enum": ["draft", "assigned", "in_progress", "blocked", "review", "done", "failed", "cancelled"] },
                    "conversationId": { "type": "string" },
                    "assigneeRole": { "type": "string" },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 200, "default": 50 }
                }
            }),
        },
        InboundToolSpec {
            name: "task_get",
            scope: "tasks:read",
            group: "tasks",
            description: "Inspect full details of a task: briefMd, resultMd, deliverable artifacts, inter-agent Q&A messages, timeline events, and upstream/downstream dependencies.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" }
                },
                "required": ["taskId"]
            }),
        },
        InboundToolSpec {
            name: "task_review",
            scope: "tasks:manage",
            group: "tasks",
            description: "Submit a review decision (`approve`, `request_changes`, or `cancel`) with an optional feedback note. Set `autoRerun: true` with `request_changes` to immediately re-run the task.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" },
                    "decision": { "type": "string", "enum": ["approve", "request_changes", "cancel"] },
                    "note": { "type": "string", "description": "Optional feedback or revision instructions." },
                    "autoRerun": { "type": "boolean", "default": false }
                },
                "required": ["taskId", "decision"]
            }),
        },
        InboundToolSpec {
            name: "task_respond",
            scope: "tasks:manage",
            group: "tasks",
            description: "Answer a blocked task that is awaiting clarification, queue it to resume immediately, and optionally auto-resume blocked downstream dependent tasks (`resumeDownstream: true` default).",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" },
                    "answer": { "type": "string", "description": "Missing information, decision, or figures requested by the blocked agent." },
                    "resumeDownstream": { "type": "boolean", "default": true }
                },
                "required": ["taskId", "answer"]
            }),
        },
        InboundToolSpec {
            name: "task_run",
            scope: "tasks:manage",
            group: "tasks",
            description: "Queue execution or re-run for an `assigned`, `blocked`, `failed`, or `draft` task after running preflight validation.",
            read_only: false,
            destructive: false,
            idempotent: false,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "taskId": { "type": "string" }
                },
                "required": ["taskId"]
            }),
        },
        /* ---------------------------------------- Editorial SEO & WordPress */
        InboundToolSpec {
            name: "content_tracker_read",
            scope: "kb:read",
            group: "channels",
            description: "Inspect connected Google Sheets editorial trackers (list sources, browse tabs, inspect a Post ID, or run 7-step SEO SOP and backlink audits).",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["list", "tabs", "entry", "audit"] },
                    "sourceId": { "type": "string" },
                    "website": { "type": "string" },
                    "tab": { "type": "string" },
                    "postId": { "type": "string" },
                    "query": { "type": "string" },
                    "offset": { "type": "integer" },
                    "limit": { "type": "integer" }
                }
            }),
        },
        InboundToolSpec {
            name: "wordpress_sites",
            scope: "kb:read",
            group: "channels",
            description: "List WordPress sites connected to this company and their verified REST/Bridge/Browser capabilities.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        InboundToolSpec {
            name: "gsc_list_properties",
            scope: "tasks:read",
            group: "channels",
            description: "List Google Search Console properties bound to projects/websites in this company and their connection status.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({ "type": "object", "properties": {} }),
        },
        InboundToolSpec {
            name: "gsc_query",
            scope: "tasks:read",
            group: "channels",
            description: "Query Google Search Console performance metrics (queries, pages, daily trends, or query+page pairs) for a bound project property.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "siteUrl": { "type": "string", "description": "Optional bound propertyId or siteUrl; defaults to default property." },
                    "startDate": { "type": "string", "description": "YYYY-MM-DD start date." },
                    "endDate": { "type": "string", "description": "YYYY-MM-DD end date." },
                    "dimensions": { "type": "array", "items": { "type": "string", "enum": ["query", "page", "date", "device", "country"] } },
                    "rowLimit": { "type": "integer", "minimum": 1, "maximum": 500, "default": 50 },
                    "urlFilter": { "type": "string" },
                    "queryFilter": { "type": "string" }
                }
            }),
        },
        InboundToolSpec {
            name: "gsc_opportunities",
            scope: "tasks:read",
            group: "channels",
            description: "Get prioritized Google Search Console SEO content opportunities (striking_distance, low_ctr, content_decay, content_gap, cannibalization) to decide what pages to update or what new articles to write.",
            read_only: true,
            destructive: false,
            idempotent: true,
            input_schema: json!({
                "type": "object",
                "properties": {
                    "propertyId": { "type": "string", "description": "Optional bound propertyId or siteUrl; defaults to default property." },
                    "rangeDays": { "type": "integer", "enum": [7, 28, 90], "default": 28 },
                    "kind": { "type": "string", "enum": ["striking_distance", "low_ctr", "content_decay", "content_gap", "cannibalization"] },
                    "forceSync": { "type": "boolean", "default": false }
                }
            }),
        },
    ]
}

/// Processes a single JSON-RPC 2.0 MCP message authenticated for `principal`.
pub async fn handle_json_rpc(
    state: &AppState,
    principal: &VerifiedMcpPrincipal,
    endpoint_url: &str,
    req: Value,
) -> McpRpcOutcome {
    let has_id = req.get("id").map(|v| !v.is_null()).unwrap_or(false);
    let id = req.get("id").cloned().unwrap_or(Value::Null);
    let method = req.get("method").and_then(Value::as_str).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // JSON-RPC 2.0 notifications (e.g. `notifications/initialized`, `notifications/cancelled`)
    // carry no `id` and expect HTTP 202 Accepted per MCP Streamable HTTP spec.
    if !has_id || method.starts_with("notifications/") {
        return McpRpcOutcome::AcceptedNotification;
    }

    let company_id = principal.company_id.as_str();

    match method {
        "initialize" => {
            let requested = params
                .get("protocolVersion")
                .and_then(Value::as_str)
                .unwrap_or("2025-03-26");
            let negotiated = if SUPPORTED_PROTOCOL_VERSIONS.contains(&requested) {
                requested
            } else {
                SUPPORTED_PROTOCOL_VERSIONS[0]
            };
            let company_name = state
                .repos
                .auth
                .find_company_by_id(company_id)
                .ok()
                .flatten()
                .map(|c| c.name)
                .unwrap_or_else(|| company_id.to_string());
            McpRpcOutcome::JsonResponse(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "protocolVersion": negotiated,
                    "capabilities": {
                        "tools": { "listChanged": false },
                        "resources": { "subscribe": false, "listChanged": false },
                        "prompts": { "listChanged": false }
                    },
                    "serverInfo": {
                        "name": "marketing-agent",
                        "version": "0.2.0"
                    },
                    "instructions": format!(
                        "Connected to Marketing Agent workspace '{company_name}'. Read resource `marketing://skill` for full operating workflows covering Knowledge Base docs, Marketing Leader campaigns, specialist delegation, and task monitoring/unblocking."
                    )
                }
            }))
        }
        "ping" => McpRpcOutcome::JsonResponse(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "tools/list" => {
            let tools: Vec<Value> = inbound_tool_catalog()
                .into_iter()
                .filter(|t| principal.has_scope(t.scope))
                .map(|t| {
                    json!({
                        "name": t.name,
                        "description": t.description,
                        "inputSchema": t.input_schema,
                        "annotations": {
                            "readOnlyHint": t.read_only,
                            "destructiveHint": t.destructive,
                            "idempotentHint": t.idempotent
                        }
                    })
                })
                .collect();
            McpRpcOutcome::JsonResponse(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            }))
        }
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let res = execute_inbound_tool(state, principal, tool_name, &args).await;
            match res {
                Ok(val) => {
                    let text =
                        serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
                    McpRpcOutcome::JsonResponse(json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "content": [{ "type": "text", "text": text }],
                            "structuredContent": val,
                            "isError": false
                        }
                    }))
                }
                Err(err) => McpRpcOutcome::JsonResponse(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "content": [{ "type": "text", "text": format!("[ERROR] {err}") }],
                        "isError": true
                    }
                })),
            }
        }
        "resources/list" => {
            let mut resources = vec![json!({
                "uri": "marketing://skill",
                "name": "Marketing Agent MCP Skill (SKILL.md)",
                "description": "Operating workflows and best practices for controlling this Marketing Agent workspace.",
                "mimeType": "text/markdown"
            })];
            if principal.has_scope("tasks:read") {
                resources.push(json!({
                    "uri": "marketing://status",
                    "name": "Workspace Dashboard & Live Status",
                    "description": "Company setup readiness, active agent runs, task counts, and daily budget.",
                    "mimeType": "application/json"
                }));
                resources.push(json!({
                    "uri": "marketing://team",
                    "name": "AI Marketing Team (11 Agents)",
                    "description": "Canonical roles, enabled status, models, skills, and KB permissions.",
                    "mimeType": "application/json"
                }));
                resources.push(json!({
                    "uri": "marketing://tasks",
                    "name": "Company Tasks",
                    "description": "Recent specialist tasks and lifecycle status counts.",
                    "mimeType": "application/json"
                }));
            }
            McpRpcOutcome::JsonResponse(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "resources": resources }
            }))
        }
        "resources/templates/list" => {
            let mut templates = Vec::new();
            if principal.has_scope("kb:read") {
                templates.push(json!({
                    "uriTemplate": "marketing://kb/{path}",
                    "name": "Knowledge Base Document",
                    "description": "Read a company Knowledge Base Markdown document by relative path (e.g. marketing://kb/10-brand/brand-voice.md).",
                    "mimeType": "text/markdown"
                }));
            }
            McpRpcOutcome::JsonResponse(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "resourceTemplates": templates }
            }))
        }
        "resources/read" => {
            let uri = params.get("uri").and_then(Value::as_str).unwrap_or("");
            match read_inbound_resource(state, principal, endpoint_url, uri) {
                Ok((mime, text)) => McpRpcOutcome::JsonResponse(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "contents": [{
                            "uri": uri,
                            "mimeType": mime,
                            "text": text
                        }]
                    }
                })),
                Err(err) => McpRpcOutcome::JsonResponse(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32002, "message": err.to_string() }
                })),
            }
        }
        "prompts/list" => McpRpcOutcome::JsonResponse(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "prompts": [
                    {
                        "name": "marketing_brief",
                        "description": "Draft a structured 6-field campaign brief and launch it through the Marketing Leader.",
                        "arguments": [
                            { "name": "goal", "description": "Primary campaign objective", "required": false },
                            { "name": "channel", "description": "Target channels (SEO, Ads, Social, Email, WordPress)", "required": false },
                            { "name": "budget", "description": "Available budget", "required": false }
                        ]
                    },
                    {
                        "name": "delegate_specialist_task",
                        "description": "Select the best enabled specialist role and dispatch a focused direct task.",
                        "arguments": [
                            { "name": "role", "description": "Preferred specialist role (optional)", "required": false },
                            { "name": "objective", "description": "Deliverable to produce", "required": true }
                        ]
                    },
                    {
                        "name": "kb_sync_document",
                        "description": "Safely inspect and update a company Knowledge Base document under the right category (00-cong-ty..90-ket-qua).",
                        "arguments": [
                            { "name": "topic", "description": "Topic or document title to sync", "required": true },
                            { "name": "category", "description": "Category code (00-cong-ty..90-ket-qua)", "required": false }
                        ]
                    },
                    {
                        "name": "monitor_and_unblock_work",
                        "description": "Inspect workspace status, review blocked/review tasks, read agent Q&A, and unblock paused work.",
                        "arguments": [
                            { "name": "conversationId", "description": "Optional conversation ID to focus on", "required": false }
                        ]
                    }
                ]
            }
        })),
        "prompts/get" => {
            let name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match render_prompt(name, &args) {
                Ok((description, text)) => McpRpcOutcome::JsonResponse(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "result": {
                        "description": description,
                        "messages": [{
                            "role": "user",
                            "content": { "type": "text", "text": text }
                        }]
                    }
                })),
                Err(err) => McpRpcOutcome::JsonResponse(json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32602, "message": err.to_string() }
                })),
            }
        }
        _ => McpRpcOutcome::JsonResponse(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Unsupported MCP method '{method}'.") }
        })),
    }
}

fn require_scope(principal: &VerifiedMcpPrincipal, scope: &str, tool_name: &str) -> AppResult<()> {
    if principal.has_scope(scope) {
        Ok(())
    } else {
        Err(AppError::forbidden(format!(
            "MCP token lacks required scope '{scope}' to call '{tool_name}'."
        )))
    }
}

fn req_str(args: &Value, key: &str) -> AppResult<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| AppError::validation(format!("Missing required string parameter '{key}'.")))
}

async fn execute_inbound_tool(
    state: &AppState,
    principal: &VerifiedMcpPrincipal,
    tool_name: &str,
    args: &Value,
) -> AppResult<Value> {
    let cid = principal.company_id.as_str();
    let actor = principal.actor_user_id.as_str();

    let Some(spec) = inbound_tool_catalog()
        .into_iter()
        .find(|t| t.name == tool_name)
    else {
        return Err(AppError::validation(format!(
            "Unknown MCP tool '{tool_name}'. Call `tools/list` to inspect available tools."
        )));
    };
    require_scope(principal, spec.scope, tool_name)?;

    if !spec.read_only {
        let _ = state.repos.accounting.write_audit(
            Some(cid),
            Some(actor),
            "mcp.tool.call",
            principal.token_id.as_deref(),
            Some(json!({
                "tool": tool_name,
                "tokenName": principal.token_name,
            })),
        );
    }

    match tool_name {
        /* --------------------------------------------------- Knowledge Base */
        "kb_list" => {
            let category = args.get("category").and_then(Value::as_str);
            let query = args.get("query").and_then(Value::as_str);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .clamp(1, 200) as usize;
            let docs = state.repos.knowledge.list_documents(cid, category, query)?;
            let items: Vec<Value> = docs
                .into_iter()
                .take(limit)
                .map(|d| {
                    json!({
                        "id": d.id,
                        "path": d.path,
                        "title": d.title,
                        "category": d.category,
                        "version": d.version,
                        "source": d.source,
                        "updatedAt": d.updated_at,
                        "contentUpdatedAt": d.content_updated_at,
                        "supersededBy": d.superseded_by,
                        "supersededAt": d.superseded_at,
                    })
                })
                .collect();
            Ok(json!({ "count": items.len(), "documents": items }))
        }
        "kb_search" => {
            let query = req_str(args, "query")?;
            let top_k = args
                .get("topK")
                .and_then(Value::as_u64)
                .unwrap_or(6)
                .clamp(1, 20) as usize;
            let all_cats: Vec<String> =
                KB_CATEGORY_CODES.iter().map(|c| (*c).to_string()).collect();
            let hits = hybrid_retrieve(
                &state.repos,
                &state.embeddings,
                cid,
                &all_cats,
                &query,
                top_k,
            )
            .await?;
            Ok(json!({ "query": query, "count": hits.len(), "hits": hits }))
        }
        "kb_read" => {
            let doc = if let Some(id) = args
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                state.repos.knowledge.find_document_by_id(cid, id.trim())?
            } else {
                let path = req_str(args, "path")?;
                state.repos.knowledge.find_document(cid, &path)?
            }
            .ok_or_else(|| AppError::not_found("Knowledge Base document not found."))?;
            let superseded_by_path = doc
                .superseded_by
                .as_deref()
                .and_then(|id| state.repos.knowledge.find_document_by_id(cid, id).ok().flatten())
                .map(|rep| rep.path);
            Ok(json!({
                "id": doc.id,
                "path": doc.path,
                "title": doc.title,
                "category": doc.category,
                "version": doc.version,
                "source": doc.source,
                "updatedAt": doc.updated_at,
                "contentUpdatedAt": doc.content_updated_at,
                "supersededBy": doc.superseded_by,
                "supersededByPath": superseded_by_path,
                "supersededAt": doc.superseded_at,
                "content": doc.content.unwrap_or_default(),
            }))
        }
        "kb_upsert" => {
            let path = req_str(args, "path")?;
            if path.contains("..") || path.starts_with('/') {
                return Err(AppError::validation(
                    "Document path must be a safe relative path.",
                ));
            }
            let title = req_str(args, "title")?;
            let category = req_str(args, "category")?;
            if !is_kb_category(&category) {
                return Err(AppError::validation(format!(
                    "Invalid category '{category}'. Expected one of: {}",
                    KB_CATEGORY_CODES.join(", ")
                )));
            }
            let content = req_str(args, "content")?;
            let tags: Vec<String> = args
                .get("tags")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                        .filter(|s| !s.is_empty())
                        .collect()
                })
                .unwrap_or_default();

            let chunks = chunk_markdown(&content, None, Some(&category));
            let (doc, stored) = state.repos.knowledge.upsert_document_and_chunks(
                UpsertDocumentInput {
                    company_id: cid.to_string(),
                    path,
                    title,
                    category,
                    tags,
                    content,
                    source: format!(
                        "mcp:{}",
                        principal.token_name.as_deref().unwrap_or("external")
                    ),
                    created_by: Some(actor.to_string()),
                    original_name: None,
                    mime_type: Some("text/markdown".to_string()),
                    size_bytes: None,
                    storage_key: None,
                    original_checksum: None,
                    image_product: None,
                    image_brand: None,
                    image_description: None,
                    image_analysis_status: None,
                },
                &chunks,
            )?;
            let embedded = embed_chunks(&state.repos, &state.embeddings, cid, &stored)
                .await
                .unwrap_or(0);
            Ok(json!({
                "id": doc.id,
                "path": doc.path,
                "title": doc.title,
                "category": doc.category,
                "version": doc.version,
                "chunks": stored.len(),
                "embedded": embedded,
            }))
        }
        "kb_delete" => {
            let doc = if let Some(id) = args
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                state.repos.knowledge.find_document_by_id(cid, id.trim())?
            } else {
                let path = req_str(args, "path")?;
                state.repos.knowledge.find_document(cid, &path)?
            }
            .ok_or_else(|| AppError::not_found("Knowledge Base document not found."))?;
            let _ = state.repos.knowledge.delete_document(cid, &doc.id)?;
            Ok(json!({ "deleted": true, "id": doc.id, "path": doc.path }))
        }

        /* -------------------------------------------- Leader & Orchestration */
        "conversation_list" => {
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(20)
                .clamp(1, 100) as usize;
            let convs = state.repos.work.list_conversations(cid, limit)?;
            let mut views = Vec::with_capacity(convs.len());
            for c in &convs {
                views.push(conversation_view(&state.repos, c)?);
            }
            Ok(json!({ "count": views.len(), "conversations": views }))
        }
        "conversation_create" => {
            let title = args
                .get("title")
                .and_then(Value::as_str)
                .map(str::trim)
                .unwrap_or("");
            let lang = args
                .get("language")
                .and_then(Value::as_str)
                .filter(|l| matches!(*l, "vi" | "en"))
                .unwrap_or("vi");
            let conv = state
                .repos
                .work
                .create_conversation(cid, actor, title, lang)?;
            let view = conversation_view(&state.repos, &conv)?;
            Ok(json!({ "conversation": view }))
        }
        "conversation_get" => {
            let conv_id = req_str(args, "conversationId")?;
            let conv = state
                .repos
                .work
                .find_conversation(cid, &conv_id)?
                .ok_or_else(|| AppError::not_found("Conversation not found."))?;
            let messages: Vec<Value> = state
                .repos
                .work
                .list_messages(cid, &conv.id)?
                .iter()
                .map(message_view)
                .collect();
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            let tasks_raw = state
                .repos
                .work
                .list_tasks(cid, None, Some(&conv.id), 200)?;
            let mut tasks = Vec::with_capacity(tasks_raw.len());
            for t in &tasks_raw {
                tasks.push(task_view(&state.repos, t, &defs_by_id, &presets_by_def)?);
            }
            let (tokens_in, tokens_out, cost_usd, runs) =
                state.repos.accounting.conversation_usage(cid, &conv.id)?;
            Ok(json!({
                "conversation": conversation_view(&state.repos, &conv)?,
                "messages": messages,
                "tasks": tasks,
                "usage": { "tokensIn": tokens_in, "tokensOut": tokens_out, "costUsd": cost_usd, "runs": runs },
            }))
        }
        "leader_send_message" => {
            let conv_id = req_str(args, "conversationId")?;
            let content = req_str(args, "content")?;
            let answers: Vec<ClarificationAnswer> = args
                .get("answers")
                .and_then(|v| serde_json::from_value(v.clone()).ok())
                .unwrap_or_default();
            let mode = match args.get("mode") {
                None | Some(Value::Null) => "campaign",
                Some(Value::String(s)) if s == "campaign" => "campaign",
                Some(Value::String(s)) if s == "brainstorm" => "brainstorm",
                Some(other) => {
                    return Err(AppError::validation(format!(
                        "Unsupported chat mode {other}. Expected 'campaign' or 'brainstorm'."
                    )));
                }
            };
            let res = state
                .orchestrator
                .send_message(SendMessageInput {
                    company_id: cid.to_string(),
                    conversation_id: conv_id,
                    user_id: actor.to_string(),
                    content,
                    mode: mode.to_string(),
                    attachment_ids: Vec::new(),
                    answers,
                })
                .await?;
            Ok(serde_json::to_value(res).unwrap_or(Value::Null))
        }
        "leader_plan" => {
            let conv_id = req_str(args, "conversationId")?;
            let plan = state.orchestrator.plan(cid, &conv_id).await?;
            Ok(serde_json::to_value(plan).unwrap_or(Value::Null))
        }
        "leader_run_plan" => {
            let conv_id = req_str(args, "conversationId")?;
            let wait = args.get("wait").and_then(Value::as_bool).unwrap_or(false);
            let _conv = state
                .repos
                .work
                .find_conversation(cid, &conv_id)?
                .ok_or_else(|| AppError::not_found("Conversation not found."))?;
            let tasks = state
                .repos
                .work
                .list_tasks(cid, None, Some(&conv_id), 200)?;
            if tasks.is_empty() {
                return Err(AppError::conflict(
                    "No planned tasks found for this conversation. Call `leader_plan` first.",
                ));
            }
            if wait {
                let res = state
                    .orchestrator
                    .run_plan(cid, &conv_id, Some(actor))
                    .await?;
                Ok(serde_json::to_value(res).unwrap_or(Value::Null))
            } else {
                let task_ids: Vec<String> = tasks.iter().map(|t| t.id.clone()).collect();
                let orch = state.orchestrator.clone();
                let cid_bg = cid.to_string();
                let conv_bg = conv_id.clone();
                let actor_bg = actor.to_string();
                tokio::spawn(async move {
                    if let Err(err) = orch.run_plan(&cid_bg, &conv_bg, Some(&actor_bg)).await {
                        tracing::warn!(company_id = %cid_bg, conversation_id = %conv_bg, error = %err, "Background MCP plan execution failed");
                    }
                });
                Ok(json!({
                    "queued": true,
                    "conversationId": conv_id,
                    "taskCount": task_ids.len(),
                    "taskIds": task_ids,
                    "nextStep": "Poll `workflow_status` with this conversationId or `task_get` for individual tasks."
                }))
            }
        }
        "leader_generate_report" => {
            let conv_id = req_str(args, "conversationId")?;
            let title = args.get("title").and_then(Value::as_str);
            let report = state
                .orchestrator
                .generate_report(cid, &conv_id, title, None, None)?;
            Ok(serde_json::to_value(report).unwrap_or(Value::Null))
        }

        /* ------------------------------------------ Team & Direct Delegation */
        "team_list_agents" => {
            let defs = state.repos.team.list_agent_defs()?;
            let presets = state.repos.team.list_presets(cid)?;
            let preset_by_def: HashMap<String, ma_db::AgentPresetRecord> = presets
                .into_iter()
                .map(|p| (p.agent_def_id.clone(), p))
                .collect();
            let mut agents = Vec::with_capacity(defs.len());
            for def in &defs {
                if let Some(preset) = preset_by_def.get(&def.id) {
                    agents.push(team_member_view(&state.repos, cid, def, preset)?);
                }
            }
            Ok(json!({ "count": agents.len(), "agents": agents }))
        }
        "office_dispatch_task" => {
            let assignee_role = req_str(args, "assigneeRole")?;
            let title = req_str(args, "title")?;
            let brief_md = req_str(args, "briefMd")?;
            let priority = args
                .get("priority")
                .and_then(Value::as_i64)
                .unwrap_or(3)
                .clamp(1, 4);
            let deadline = args
                .get("deadline")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string);

            let def = state
                .repos
                .team
                .find_agent_def_by_role(&assignee_role)?
                .ok_or_else(|| {
                    AppError::not_found(format!("Agent role '{assignee_role}' not found."))
                })?;

            state
                .orchestrator
                .preflight_agent_dispatch(cid, &assignee_role)?;

            let task = state.repos.work.create_task(CreateTaskInput {
                company_id: cid.to_string(),
                conversation_id: None,
                parent_task_id: None,
                title: title.clone(),
                brief_md,
                assignee_agent_def_id: Some(def.id.clone()),
                status: Some("assigned".to_string()),
                priority,
                deadline,
                deliverable_spec: None,
            })?;
            let _ = state.repos.work.add_task_event(
                &task.id,
                cid,
                "dispatched",
                Some(json!({ "source": "mcp", "assigneeRole": assignee_role, "userId": actor })),
            );
            state.events.emit(
                "task.updated",
                cid,
                json!({
                    "taskId": task.id,
                    "title": task.title,
                    "assigneeRole": assignee_role,
                    "status": "assigned",
                }),
            );

            let orch = state.orchestrator.clone();
            let repos = state.repos.clone();
            let events = state.events.clone();
            let cid_bg = cid.to_string();
            let tid_bg = task.id.clone();
            let actor_bg = actor.to_string();
            let title_bg = task.title.clone();
            let role_bg = assignee_role.clone();
            tokio::spawn(async move {
                if let Err(err) = orch.dispatch_task(&cid_bg, &tid_bg, Some(&actor_bg)).await {
                    let msg = err.to_string();
                    let _ = repos.work.update_task(
                        &tid_bg,
                        &cid_bg,
                        UpdateTaskPatch {
                            status: Some("failed".to_string()),
                            result_md: Some(Some(format!("Error: {msg}"))),
                            ..Default::default()
                        },
                    );
                    events.emit(
                        "task.updated",
                        &cid_bg,
                        json!({
                            "taskId": tid_bg,
                            "title": title_bg,
                            "assigneeRole": role_bg,
                            "status": "failed",
                            "reason": msg,
                        }),
                    );
                }
            });

            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            let task_json = task_view(&state.repos, &task, &defs_by_id, &presets_by_def)?;
            Ok(json!({
                "queued": true,
                "task": task_json,
                "nextStep": "Call `task_get` with this task.id to inspect status, deliverables, and agent Q&A."
            }))
        }

        /* ----------------------------------- Monitoring, Review & Unblocking */
        "dashboard_summary" => build_dashboard_summary(state, cid),
        "workflow_status" => {
            let conv_id = req_str(args, "conversationId")?;
            let snap = state.orchestrator.workflow_snapshot(cid, &conv_id)?;
            Ok(serde_json::to_value(snap).unwrap_or(Value::Null))
        }
        "task_list" => {
            let status = args.get("status").and_then(Value::as_str);
            let conv_id = args.get("conversationId").and_then(Value::as_str);
            let role_filter = args.get("assigneeRole").and_then(Value::as_str);
            let limit = args
                .get("limit")
                .and_then(Value::as_u64)
                .unwrap_or(50)
                .clamp(1, 200) as usize;
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            let raw = state.repos.work.list_tasks(cid, status, conv_id, limit)?;
            let mut tasks = Vec::new();
            for t in &raw {
                if let Some(rf) = role_filter {
                    let role = t
                        .assignee_agent_def_id
                        .as_deref()
                        .and_then(|id| defs_by_id.get(id))
                        .map(|d| d.role.as_str());
                    if role != Some(rf) {
                        continue;
                    }
                }
                tasks.push(task_view(&state.repos, t, &defs_by_id, &presets_by_def)?);
            }
            let counts = state.repos.work.count_tasks_by_status(cid)?;
            Ok(json!({ "count": tasks.len(), "counts": counts, "tasks": tasks }))
        }
        "task_get" => {
            let task_id = req_str(args, "taskId")?;
            let task = state
                .repos
                .work
                .find_task(cid, &task_id)?
                .ok_or_else(|| AppError::not_found("Task not found."))?;
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            let task_json = task_view(&state.repos, &task, &defs_by_id, &presets_by_def)?;
            let artifacts: Vec<Value> = state
                .repos
                .work
                .list_artifacts(cid, Some(&task.id), 100)?
                .iter()
                .map(artifact_view)
                .collect();
            let messages: Vec<Value> = state
                .repos
                .work
                .list_agent_messages_for_task(cid, &task.id)?
                .into_iter()
                .map(|m| {
                    json!({
                        "id": m.id,
                        "fromAgent": m.from_agent,
                        "toAgent": m.to_agent,
                        "kind": m.kind,
                        "contentMd": m.content_md,
                        "createdAt": m.created_at,
                    })
                })
                .collect();
            let events: Vec<Value> = state
                .repos
                .work
                .list_task_events(cid, &task.id)?
                .into_iter()
                .map(|ev| {
                    let payload: Value = ev
                        .payload_json
                        .as_deref()
                        .and_then(|s| serde_json::from_str(s).ok())
                        .unwrap_or(Value::Null);
                    json!({
                        "id": ev.id,
                        "kind": ev.kind,
                        "payload": payload,
                        "createdAt": ev.created_at,
                    })
                })
                .collect();
            Ok(json!({
                "task": task_json,
                "artifacts": artifacts,
                "messages": messages,
                "events": events,
            }))
        }
        "task_review" => {
            let task_id = req_str(args, "taskId")?;
            let decision = req_str(args, "decision")?;
            let note = args.get("note").and_then(Value::as_str);
            let auto_rerun = args
                .get("autoRerun")
                .and_then(Value::as_bool)
                .unwrap_or(false);

            let _task = state
                .repos
                .work
                .find_task(cid, &task_id)?
                .ok_or_else(|| AppError::not_found("Task not found."))?;
            let (next_status, increment_revision) = match decision.as_str() {
                "approve" => ("done", false),
                "request_changes" => ("assigned", true),
                "cancel" => ("cancelled", false),
                _ => {
                    return Err(AppError::validation(
                        "decision must be 'approve', 'request_changes', or 'cancel'.",
                    ))
                }
            };
            let updated = state.repos.work.update_task(
                &task_id,
                cid,
                UpdateTaskPatch {
                    status: Some(next_status.to_string()),
                    increment_revision,
                    ..Default::default()
                },
            )?;
            let _ = state.repos.work.add_task_event(
                &task_id,
                cid,
                "reviewed",
                Some(
                    json!({ "decision": decision, "note": note, "userId": actor, "source": "mcp" }),
                ),
            );
            state.events.emit(
                "task.updated",
                cid,
                json!({
                    "conversationId": updated.conversation_id,
                    "taskId": updated.id,
                    "title": updated.title,
                    "status": updated.status,
                }),
            );
            let mut rerun_queued = false;
            if decision == "request_changes" && auto_rerun {
                let role = resolve_task_role(state, &updated);
                state.orchestrator.preflight_agent_dispatch(cid, &role)?;
                let orch = state.orchestrator.clone();
                let cid_bg = cid.to_string();
                let tid_bg = updated.id.clone();
                let actor_bg = actor.to_string();
                tokio::spawn(async move {
                    let _ = orch.dispatch_task(&cid_bg, &tid_bg, Some(&actor_bg)).await;
                });
                rerun_queued = true;
            }
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            Ok(json!({
                "decision": decision,
                "rerunQueued": rerun_queued,
                "task": task_view(&state.repos, &updated, &defs_by_id, &presets_by_def)?,
            }))
        }
        "task_respond" => {
            let task_id = req_str(args, "taskId")?;
            let answer = req_str(args, "answer")?;
            if answer.chars().count() > 8_000 {
                return Err(AppError::validation(
                    "Answer cannot exceed 8,000 characters.",
                ));
            }
            let resume_downstream = args
                .get("resumeDownstream")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            let task = state
                .repos
                .work
                .find_task(cid, &task_id)?
                .ok_or_else(|| AppError::not_found("Task not found."))?;
            if matches!(task.status.as_str(), "in_progress" | "done" | "cancelled") {
                return Err(AppError::conflict(format!(
                    "Task cannot accept clarification while in '{}' status.",
                    task.status
                )));
            }
            let role = resolve_task_role(state, &task);
            state.orchestrator.preflight_agent_dispatch(cid, &role)?;
            let downstream_count = if resume_downstream {
                state.orchestrator.count_resumable_dependents(cid, &task_id)
            } else {
                0
            };
            let _ = state.repos.work.add_task_event(
                &task_id,
                cid,
                "user_clarification",
                Some(json!({
                    "answer": answer,
                    "userId": actor,
                    "source": "mcp",
                    "resumeDownstream": resume_downstream,
                })),
            );
            let _ = state.repos.work.add_agent_message(
                cid,
                "user",
                &role,
                Some(&task_id),
                "reply",
                &answer,
            );
            let updated = state.repos.work.update_task(
                &task_id,
                cid,
                UpdateTaskPatch {
                    status: Some("assigned".to_string()),
                    ..Default::default()
                },
            )?;
            state.events.emit(
                "task.updated",
                cid,
                json!({
                    "conversationId": updated.conversation_id,
                    "taskId": updated.id,
                    "title": updated.title,
                    "assigneeRole": role,
                    "status": updated.status,
                }),
            );
            let orch = state.orchestrator.clone();
            let cid_bg = cid.to_string();
            let tid_bg = updated.id.clone();
            let actor_bg = actor.to_string();
            tokio::spawn(async move {
                let _ = orch
                    .dispatch_task_and_resume_dependents(
                        &cid_bg,
                        &tid_bg,
                        Some(&actor_bg),
                        resume_downstream,
                    )
                    .await;
            });
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            Ok(json!({
                "queued": true,
                "downstreamCount": downstream_count,
                "task": task_view(&state.repos, &updated, &defs_by_id, &presets_by_def)?,
            }))
        }
        "task_run" => {
            let task_id = req_str(args, "taskId")?;
            let task = state
                .repos
                .work
                .find_task(cid, &task_id)?
                .ok_or_else(|| AppError::not_found("Task not found."))?;
            if matches!(task.status.as_str(), "in_progress" | "done" | "cancelled") {
                return Err(AppError::conflict(format!(
                    "Task cannot be run while in '{}' status.",
                    task.status
                )));
            }
            let role = resolve_task_role(state, &task);
            state.orchestrator.preflight_agent_dispatch(cid, &role)?;
            let updated = if task.status != "assigned" {
                state.repos.work.update_task(
                    &task_id,
                    cid,
                    UpdateTaskPatch {
                        status: Some("assigned".to_string()),
                        ..Default::default()
                    },
                )?
            } else {
                task
            };
            let orch = state.orchestrator.clone();
            let cid_bg = cid.to_string();
            let tid_bg = updated.id.clone();
            let actor_bg = actor.to_string();
            tokio::spawn(async move {
                let _ = orch.dispatch_task(&cid_bg, &tid_bg, Some(&actor_bg)).await;
            });
            let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
            Ok(json!({
                "queued": true,
                "task": task_view(&state.repos, &updated, &defs_by_id, &presets_by_def)?,
            }))
        }

        /* ---------------------------------------- Editorial SEO & WordPress */
        "content_tracker_read" => {
            let mut agent = state.repos.team.resolve_agent(cid, "marketing-leader")?;
            agent.tool_names = vec!["content_tracker_read".to_string()];
            let ctx = ToolContext {
                company_id: cid.to_string(),
                actor_user_id: Some(actor.to_string()),
                agent,
                task_id: None,
                conversation_id: None,
            };
            let out = state
                .tools
                .execute("content_tracker_read", args, &ctx)
                .await;
            if out.is_error {
                return Err(AppError::tool_error(out.content));
            }
            Ok(out.data.unwrap_or_else(|| json!({ "text": out.content })))
        }
        "wordpress_sites" => {
            let sites = state.repos.wordpress.list_sites(cid)?;
            Ok(json!({ "count": sites.len(), "sites": sites }))
        }
        "gsc_list_properties" => {
            let connection = ma_tools::gsc::inspect_connection(&state.repos, cid)?;
            let properties = state.repos.gsc.list_properties(cid)?;
            Ok(json!({
                "connection": connection,
                "count": properties.len(),
                "properties": properties,
            }))
        }
        "gsc_query" => {
            let out =
                ma_tools::gsc::execute_gsc_query(&state.client, &state.repos, cid, args).await?;
            if out.is_error {
                return Err(AppError::tool_error(out.content));
            }
            Ok(out.data.unwrap_or_else(|| json!({ "text": out.content })))
        }
        "gsc_opportunities" => {
            let out =
                ma_tools::gsc::execute_gsc_opportunities(&state.client, &state.repos, cid, args)
                    .await?;
            if out.is_error {
                return Err(AppError::tool_error(out.content));
            }
            Ok(out.data.unwrap_or_else(|| json!({ "text": out.content })))
        }
        _ => Err(AppError::validation(format!(
            "Unknown MCP tool '{tool_name}'."
        ))),
    }
}

fn read_inbound_resource(
    state: &AppState,
    principal: &VerifiedMcpPrincipal,
    endpoint_url: &str,
    uri: &str,
) -> AppResult<(&'static str, String)> {
    let cid = principal.company_id.as_str();
    if uri == "marketing://skill" {
        let company_name = state
            .repos
            .auth
            .find_company_by_id(cid)?
            .map(|c| c.name)
            .unwrap_or_else(|| cid.to_string());
        let roles = state.orchestrator.available_roles(cid).unwrap_or_default();
        return Ok((
            "text/markdown",
            render_company_skill_md(&company_name, cid, endpoint_url, &roles),
        ));
    }
    if uri == "marketing://status" {
        require_scope(
            principal,
            "tasks:read",
            "resources/read(marketing://status)",
        )?;
        let summary = build_dashboard_summary(state, cid)?;
        return Ok((
            "application/json",
            serde_json::to_string_pretty(&summary).unwrap_or_default(),
        ));
    }
    if uri == "marketing://team" {
        require_scope(principal, "tasks:read", "resources/read(marketing://team)")?;
        let defs = state.repos.team.list_agent_defs()?;
        let presets = state.repos.team.list_presets(cid)?;
        let preset_by_def: HashMap<String, ma_db::AgentPresetRecord> = presets
            .into_iter()
            .map(|p| (p.agent_def_id.clone(), p))
            .collect();
        let mut agents = Vec::new();
        for def in &defs {
            if let Some(p) = preset_by_def.get(&def.id) {
                agents.push(team_member_view(&state.repos, cid, def, p)?);
            }
        }
        return Ok((
            "application/json",
            serde_json::to_string_pretty(&json!({ "agents": agents })).unwrap_or_default(),
        ));
    }
    if uri == "marketing://tasks" {
        require_scope(principal, "tasks:read", "resources/read(marketing://tasks)")?;
        let (defs_by_id, presets_by_def) = load_team_maps(state, cid)?;
        let raw = state.repos.work.list_tasks(cid, None, None, 50)?;
        let mut tasks = Vec::with_capacity(raw.len());
        for t in &raw {
            tasks.push(task_view(&state.repos, t, &defs_by_id, &presets_by_def)?);
        }
        let counts = state.repos.work.count_tasks_by_status(cid)?;
        return Ok((
            "application/json",
            serde_json::to_string_pretty(&json!({ "counts": counts, "tasks": tasks }))
                .unwrap_or_default(),
        ));
    }
    if let Some(kb_path) = uri.strip_prefix("marketing://kb/") {
        require_scope(principal, "kb:read", "resources/read(marketing://kb)")?;
        let clean = kb_path.trim_start_matches('/');
        let doc = state
            .repos
            .knowledge
            .find_document(cid, clean)?
            .ok_or_else(|| {
                AppError::not_found(format!("Knowledge document '{clean}' not found."))
            })?;
        return Ok(("text/markdown", doc.content.unwrap_or_default()));
    }
    Err(AppError::not_found(format!(
        "Unknown MCP resource URI '{uri}'."
    )))
}

fn render_prompt(name: &str, args: &Value) -> AppResult<(&'static str, String)> {
    match name {
        "marketing_brief" => {
            let goal = args
                .get("goal")
                .and_then(Value::as_str)
                .unwrap_or("(specify campaign goal)");
            let channel = args
                .get("channel")
                .and_then(Value::as_str)
                .unwrap_or("(specify channels)");
            let budget = args
                .get("budget")
                .and_then(Value::as_str)
                .unwrap_or("(specify budget)");
            Ok((
                "Launch a campaign through the Marketing Leader using the 6-field BriefGate.",
                format!(
                    "First inspect `kb_search` for company context, then call `conversation_create` and `leader_send_message` with a structured 6-field brief:\n\
                     - Objective: {goal}\n\
                     - KPI: measurable target\n\
                     - Scope/Channels: {channel}\n\
                     - Timeline: target dates\n\
                     - Budget: {budget}\n\
                     - Constraints: brand/legal/policy constraints\n\n\
                     Once `briefComplete` is true, call `leader_plan`, then `leader_run_plan` (wait: false), and monitor via `workflow_status`."
                ),
            ))
        }
        "delegate_specialist_task" => {
            let role = args
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or("choose from team_list_agents");
            let objective = args
                .get("objective")
                .and_then(Value::as_str)
                .unwrap_or("(describe deliverable)");
            Ok((
                "Delegate a single focused task directly to a specialist agent.",
                format!(
                    "1. Call `team_list_agents` to verify role `{role}` is enabled and has a model.\n\
                     2. Call `office_dispatch_task` for objective: {objective}.\n\
                     3. Poll `task_get` to inspect deliverables, artifacts, and any inter-agent Q&A or blockers."
                ),
            ))
        }
        "kb_sync_document" => {
            let topic = args
                .get("topic")
                .and_then(Value::as_str)
                .unwrap_or("(document topic)");
            let category = args
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("00-cong-ty");
            Ok((
                "Safely update or add a company Knowledge Base document.",
                format!(
                    "1. Call `kb_list` and `kb_search` for \"{topic}\" to check existing docs.\n\
                     2. If an existing doc matches, call `kb_read` before editing.\n\
                     3. Call `kb_upsert` under category `{category}` with clean structured Markdown."
                ),
            ))
        }
        "monitor_and_unblock_work" => {
            let conv_note = args
                .get("conversationId")
                .and_then(Value::as_str)
                .map(|c| format!("Focus on conversation `{c}` using `workflow_status`."))
                .unwrap_or_else(|| {
                    "Inspect all recent work via `dashboard_summary` and `task_list`.".to_string()
                });
            Ok((
                "Monitor workspace progress, review deliverables, and unblock paused tasks.",
                format!(
                    "{conv_note}\n\
                     For any `blocked` task, call `task_get` to read the questions in `resultMd` and `messages`, ask the user if needed, and call `task_respond` (`resumeDownstream: true`)."
                ),
            ))
        }
        _ => Err(AppError::validation(format!("Unknown prompt '{name}'."))),
    }
}

fn load_team_maps(
    state: &AppState,
    company_id: &str,
) -> AppResult<(
    HashMap<String, ma_db::AgentDefRecord>,
    HashMap<String, ma_db::AgentPresetRecord>,
)> {
    let defs_by_id = state
        .repos
        .team
        .list_agent_defs()?
        .into_iter()
        .map(|d| (d.id.clone(), d))
        .collect();
    let presets_by_def = state
        .repos
        .team
        .list_presets(company_id)?
        .into_iter()
        .map(|p| (p.agent_def_id.clone(), p))
        .collect();
    Ok((defs_by_id, presets_by_def))
}

fn resolve_task_role(state: &AppState, task: &ma_db::TaskRecord) -> String {
    task.assignee_agent_def_id
        .as_deref()
        .and_then(|id| state.repos.team.find_agent_def_by_id(id).ok().flatten())
        .map(|d| d.role)
        .unwrap_or_else(|| "marketing-leader".to_string())
}

fn build_dashboard_summary(state: &AppState, company_id: &str) -> AppResult<Value> {
    let company = state.repos.auth.find_company_by_id(company_id)?;
    let task_counts = state.repos.work.count_tasks_by_status(company_id)?;
    let kb_stats = state.repos.knowledge.stats(company_id)?;
    let limits = read_company_limits(&state.repos, company_id)?;
    let used_today = state.repos.accounting.daily_cost_usd(company_id)?;
    let active_runs = state.events.company_activity(company_id);

    let providers = state.repos.llm.list_providers(company_id, false)?;
    let models = state.repos.llm.list_models_for_company(company_id, true)?;
    let has_provider = providers.iter().any(|p| p.enabled);
    let has_model = !models.is_empty();
    let leader_has_model = state
        .repos
        .team
        .resolve_agent(company_id, "marketing-leader")
        .ok()
        .map(|a| a.preset.model_fk.is_some())
        .unwrap_or(false)
        || has_model;

    let blocked_tasks: Vec<Value> = state
        .repos
        .work
        .list_tasks(company_id, Some("blocked"), None, 20)?
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "status": t.status,
                "reasonPreview": truncate_str(t.result_md.as_deref().unwrap_or(""), 240),
                "updatedAt": t.updated_at,
            })
        })
        .collect();
    let review_tasks: Vec<Value> = state
        .repos
        .work
        .list_tasks(company_id, Some("review"), None, 20)?
        .into_iter()
        .map(|t| {
            json!({
                "id": t.id,
                "title": t.title,
                "status": t.status,
                "updatedAt": t.updated_at,
            })
        })
        .collect();

    Ok(json!({
        "company": company.map(|c| json!({ "id": c.id, "name": c.name, "slug": c.slug })),
        "setupReadiness": {
            "hasProvider": has_provider,
            "hasModel": has_model,
            "leaderHasModel": leader_has_model,
            "hasKnowledgeDocs": kb_stats.documents > 0,
            "ready": has_provider && has_model,
        },
        "knowledge": {
            "documents": kb_stats.documents,
            "chunks": kb_stats.chunks,
            "categories": KB_CATEGORY_CODES,
        },
        "tasks": {
            "counts": task_counts,
            "blocked": blocked_tasks,
            "awaitingReview": review_tasks,
        },
        "activeRuns": active_runs,
        "budget": {
            "usedTodayUsd": used_today,
            "dailyCostUsd": limits.daily_cost_usd,
            "taskCostUsd": limits.task_cost_usd,
        }
    }))
}
