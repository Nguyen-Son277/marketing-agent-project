//! Rust Axum HTTP/SSE API server library for Marketing Agent.
//!
//! Exposes [`AppState`] and [`build_router`] so both the `marketing-agent` CLI
//! binary and in-process HTTP integration tests exercise the exact same router,
//! middleware, and SQLite repositories.

pub mod http;
pub mod routes;
pub mod services;
pub mod state;

use axum::middleware;
use axum::Router;

use crate::http::account_access_middleware;
use crate::state::AppState;

/// Builds the complete Axum application router wired with global account-access middleware.
pub fn build_router(state: AppState) -> Router {
    routes::build_api_routes()
        .layer(middleware::from_fn_with_state(
            state.clone(),
            account_access_middleware,
        ))
        .layer(axum::extract::DefaultBodyLimit::max(
            state.config.max_body_bytes,
        ))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            http::middleware::security_headers_middleware,
        ))
        .with_state(state)
}
