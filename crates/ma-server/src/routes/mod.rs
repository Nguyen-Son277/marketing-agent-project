//! Aggregates all active HTTP/SSE API route groups (excluding the deleted daily-reports module).

pub mod admin;
pub mod auth;
pub mod campaign;
pub mod chat;
pub mod content;
pub mod costs_dashboard;
pub mod email_inbox;
pub mod gsc;
pub mod health_static;
pub mod ideas;
pub mod knowledge;
pub mod mcp;
pub mod notifications;
pub mod oauth;
pub mod office;
pub mod settings;
pub mod skills;
pub mod social_browser;
pub mod tasks;
pub mod team_tools;
pub mod wordpress;

use axum::Router;

use crate::state::AppState;

/// Combines all active route groups into a single Axum [`Router`].
pub fn build_api_routes() -> Router<AppState> {
    Router::new()
        .merge(health_static::routes())
        .merge(auth::routes())
        .merge(admin::routes())
        .merge(office::routes())
        .merge(social_browser::routes())
        .merge(wordpress::routes())
        .merge(notifications::routes())
        .merge(campaign::routes())
        .merge(content::routes())
        .merge(team_tools::routes())
        .merge(skills::routes())
        .merge(knowledge::routes())
        .merge(chat::routes())
        .merge(tasks::routes())
        .merge(settings::routes())
        .merge(oauth::routes())
        .merge(costs_dashboard::routes())
        .merge(email_inbox::routes())
        .merge(gsc::routes())
        .merge(ideas::routes())
        .merge(mcp::routes())
        .fallback(health_static::spa_or_api_not_found)
}
