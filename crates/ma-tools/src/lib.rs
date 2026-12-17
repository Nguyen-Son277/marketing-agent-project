//! Built-in agent tool registry, SSRF guard, SMTP TLS client, social browser client,
//! WordPress worker, CampaignLoop policy & worker, and outbound MCP client.

pub mod campaign;
pub mod content_tracker;
pub mod gsc;
pub mod imap;
pub mod mcp;
pub mod registry;
pub mod smtp;
pub mod social_browser;
pub mod ssrf;
pub mod wordpress;

pub use campaign::{
    content_safety_errors, decode_unsubscribe_token, encode_unsubscribe_token,
    evaluate_automation_policy, is_within_quiet_hours, parse_contacts_csv, spawn_campaign_worker,
    PolicyEvaluation,
};
pub use imap::{
    parse_raw_email, persist_fetched_batch, spawn_imap_poll_worker, sync_company_imap,
    verify_imap_connection, CompanyImapSyncSummary, ImapConfig, ImapVerifyResult,
};
pub use mcp::{probe_mcp_server, send_json_rpc};
pub use registry::{ToolCatalogItem, ToolContext, ToolOutput, ToolRegistry};
pub use smtp::{send_smtp_email, verify_smtp_connection, EmailPayload, SmtpConfig};
pub use social_browser::BrowserWorkerClient;
pub use ssrf::{assert_browser_worker_origin, assert_public_url, is_private_ip};
pub use wordpress::{
    list_wordpress_resources, probe_wordpress_site, read_wordpress_resource_with_origins,
    redact_secret, run_wordpress_audit_with_options, spawn_wordpress_worker,
};
