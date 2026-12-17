//! Aggregated repository container wired once at startup and shared across services and handlers.

pub mod accounting;
pub mod auth;
pub mod campaign;
pub mod chat_attachments;
pub mod content;
pub mod email_inbox;
pub mod gsc;
pub mod ideas;
pub mod knowledge;
pub mod llm;
pub mod mcp;
pub mod notifications;
pub mod oauth;
pub mod social_browser;
pub mod team;
pub mod wordpress;
pub mod work;

use ma_core::AppResult;

use crate::crypto::SecretBox;
use crate::database::Database;

/// Central container holding the SQLite connection handle, `SecretBox`, and all 14 repositories.
#[derive(Clone)]
pub struct Repos {
    pub db: Database,
    pub secrets: SecretBox,
    pub auth: auth::AuthRepo,
    pub team: team::TeamRepo,
    pub llm: llm::LlmRepo,
    pub knowledge: knowledge::KnowledgeRepo,
    pub work: work::WorkRepo,
    pub accounting: accounting::AccountingRepo,
    pub notifications: notifications::NotificationsRepo,
    pub chat_attachments: chat_attachments::ChatAttachmentsRepo,
    pub social_browser: social_browser::SocialBrowserRepo,
    pub campaign: campaign::CampaignRepo,
    pub oauth: oauth::OAuthRepo,
    pub mcp: mcp::McpRepo,
    pub wordpress: wordpress::WordpressRepo,
    pub gsc: gsc::GscRepo,
    pub email_inbox: email_inbox::EmailInboxRepo,
    pub ideas: ideas::IdeasRepo,
}

impl Repos {
    /// Opens SQLite at `database_path`, applies migrations, initializes `SecretBox`,
    /// and constructs all repositories.
    pub fn open(database_path: &str, app_secret: &str) -> AppResult<Self> {
        let secrets = SecretBox::new(app_secret)?;
        let db = Database::open(database_path)?;
        let auth_repo = auth::AuthRepo::new(db.clone());
        Ok(Self {
            auth: auth_repo,
            team: team::TeamRepo::new(db.clone()),
            llm: llm::LlmRepo::new(db.clone(), secrets.clone()),
            knowledge: knowledge::KnowledgeRepo::new(db.clone()),
            work: work::WorkRepo::new(db.clone()),
            accounting: accounting::AccountingRepo::new(db.clone(), secrets.clone()),
            notifications: notifications::NotificationsRepo::new(db.clone()),
            chat_attachments: chat_attachments::ChatAttachmentsRepo::new(db.clone()),
            social_browser: social_browser::SocialBrowserRepo::new(db.clone(), secrets.clone()),
            campaign: campaign::CampaignRepo::new(db.clone()),
            oauth: oauth::OAuthRepo::new(db.clone(), secrets.clone()),
            mcp: mcp::McpRepo::new(db.clone(), secrets.clone()),
            wordpress: wordpress::WordpressRepo::new(db.clone(), secrets.clone()),
            gsc: gsc::GscRepo::new(db.clone()),
            email_inbox: email_inbox::EmailInboxRepo::new(db.clone()),
            ideas: ideas::IdeasRepo::new(db.clone()),
            db,
            secrets,
        })
    }
}
