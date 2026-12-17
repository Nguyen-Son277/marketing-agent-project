//! `marketing-agent` CLI entrypoint supporting `serve`, `seed`, `grant-admin`, and `kb-index`.

use std::net::SocketAddr;
use std::time::Duration;

use tokio::net::TcpListener;
use tracing::{error, info, warn};

use ma_core::{load_dot_env, ConfigOverrides, ServerConfig};
use ma_db::Repos;
use ma_kb::{index_company_directory, spawn_classification_worker, EmbeddingProvider};
use ma_server::build_router;
use ma_server::state::AppState;
use ma_tools::{spawn_campaign_worker, spawn_imap_poll_worker, spawn_wordpress_worker};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    load_dot_env(std::path::Path::new(".env"));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let command = args.first().map(String::as_str).unwrap_or("serve");

    match command {
        "serve" => run_serve().await,
        "seed" => run_seed(&args[1..]),
        "grant-admin" => run_grant_admin(&args[1..]),
        "kb-index" => run_kb_index(&args[1..]).await,
        "--help" | "-h" | "help" => {
            print_usage();
            Ok(())
        }
        other => {
            eprintln!("Unknown command '{other}'.");
            print_usage();
            std::process::exit(2);
        }
    }
}

fn print_usage() {
    println!(
        "marketing-agent (Rust backend)\n\n\
         USAGE:\n  \
           marketing-agent [COMMAND]\n\n\
         COMMANDS:\n  \
           serve                                              Start HTTP/SSE API server and background workers (default)\n  \
           seed [--company <name>] [--email <e>] [--password <p>] [--name <n>] [--demo] [--sync-companies]\n  \
                                                              Seed built-in agents/skills (and optional company/demo workspace or additive sync)\n  \
           grant-admin <email>                                Promote an existing user to approved system administrator\n  \
           kb-index [--company <slug>] [--root <dir>] [--all] [--force]\n  \
                                                              Index company knowledge base directories\n"
    );
}

async fn run_serve() -> anyhow::Result<()> {
    let config = ServerConfig::load(ConfigOverrides::default())?;
    if config.is_production && config.public_base_url.is_none() {
        warn!(
            "PUBLIC_BASE_URL is not set in production; OAuth/GSC callbacks, MCP setup URLs, and campaign unsubscribe links require an HTTPS PUBLIC_BASE_URL"
        );
    }
    if config.is_production && config.web_dist.is_none() {
        warn!(
            "WEB_DIST directory was not found; API routes will still run, but browser requests will receive 404"
        );
    }
    let bind_addr: SocketAddr = format!("{}:{}", config.host, config.port).parse()?;
    let state = AppState::build(config)?;
    let shutdown_repos = state.repos.clone();

    // Recover any background jobs interrupted by a previous unclean shutdown.
    let _ = state.repos.social_browser.recover_on_boot();
    let _ = state.repos.wordpress.recover_on_boot();

    // Background hourly expired-session cleanup, knowledge classification, WordPress, and CampaignLoop workers.
    let (shutdown_tx, shutdown_rx) = tokio::sync::watch::channel(false);
    let session_repos = state.repos.clone();
    let mut session_shutdown = shutdown_rx.clone();
    let session_handle = tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tokio::select! {
                _ = interval.tick() => {
                    if let Ok(purged) = session_repos.auth.purge_expired_sessions() {
                        if purged > 0 {
                            info!(purged, "Purged expired authentication sessions");
                        }
                    }
                }
                _ = session_shutdown.changed() => {
                    if *session_shutdown.borrow() {
                        break;
                    }
                }
            }
        }
    });

    let cls_handle = spawn_classification_worker(
        state.repos.clone(),
        state.embeddings.clone(),
        state.llm_client.clone(),
        shutdown_rx.clone(),
    );
    let wp_handle = spawn_wordpress_worker(
        state.repos.clone(),
        state.client.clone(),
        shutdown_rx.clone(),
    );
    let camp_handle = spawn_campaign_worker(
        state.repos.clone(),
        state.client.clone(),
        state.config.public_base_url.clone(),
        shutdown_rx.clone(),
    );
    let imap_handle = spawn_imap_poll_worker(state.repos.clone(), shutdown_rx);

    let app = build_router(state);
    let listener = TcpListener::bind(bind_addr).await?;
    info!(%bind_addr, "Marketing Agent Rust API server listening");

    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(async move {
        shutdown_signal().await;
        info!("Shutdown signal received; draining HTTP requests and background workers");
        let _ = shutdown_tx.send(true);
    })
    .await?;

    if tokio::time::timeout(Duration::from_secs(10), async {
        let _ = tokio::join!(
            cls_handle,
            wp_handle,
            camp_handle,
            imap_handle,
            session_handle
        );
    })
    .await
    .is_err()
    {
        warn!("Timed out waiting for background workers to exit during shutdown");
    }

    if let Err(err) = shutdown_repos.db.checkpoint_truncate() {
        warn!(?err, "SQLite WAL checkpoint failed during shutdown");
    } else {
        info!("SQLite WAL checkpoint completed cleanly");
    }

    info!("Marketing Agent server shut down cleanly");
    Ok(())
}

/// Parse a `--flag value` CLI argument pair.
fn parse_flag_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

fn run_seed(args: &[String]) -> anyhow::Result<()> {
    let config = ServerConfig::load(ConfigOverrides::default())?;
    let repos = Repos::open(&config.database_path, &config.app_secret)?;
    let catalog = ma_seed::seed_catalog(&repos)?;
    info!(
        agent_defs = catalog.agent_defs,
        skills = catalog.skills,
        "Seeded built-in agent definitions and skills catalog"
    );
    let with_demo = args.iter().any(|a| a == "--demo");
    let sync_companies = args.iter().any(|a| a == "--sync-companies");
    let company_name = parse_flag_value(args, "--company");
    let owner_email = parse_flag_value(args, "--email");
    let owner_password = parse_flag_value(args, "--password");
    let owner_name = parse_flag_value(args, "--name");

    if sync_companies {
        let synced = ma_seed::sync_all_companies_defaults(&repos)?;
        for item in &synced {
            info!(
                company_id = %item.company_id,
                company = %item.company_name,
                presets_created = item.presets_created,
                skills_added = item.skills_added,
                tools_added = item.tools_added,
                acl_entries_added = item.acl_entries_added,
                "Synced default agent skills and tools for existing company"
            );
        }
    }

    if with_demo || company_name.is_some() {
        let company = ma_seed::seed_company(
            &repos,
            ma_seed::SeedCompanyOptions {
                company_name: company_name.unwrap_or_else(|| "Demo Company".to_string()),
                owner_email,
                owner_password,
                owner_name,
                with_demo_knowledge: with_demo,
                kb_root: Some(config.kb_root.clone()),
            },
        )?;
        info!(
            company_id = %company.company.id,
            slug = %company.company.slug,
            presets = company.presets,
            documents = company.documents,
            "Seeded company workspace"
        );
    }
    Ok(())
}

fn run_grant_admin(args: &[String]) -> anyhow::Result<()> {
    let Some(email) = args.first() else {
        anyhow::bail!("Usage: marketing-agent grant-admin <email>");
    };
    let config = ServerConfig::load(ConfigOverrides::default())?;
    let repos = Repos::open(&config.database_path, &config.app_secret)?;
    let user = repos.auth.grant_system_admin(email)?;
    info!(user_id = %user.id, email = %user.email, "Granted system admin privileges");
    Ok(())
}

async fn run_kb_index(args: &[String]) -> anyhow::Result<()> {
    let config = ServerConfig::load(ConfigOverrides::default())?;
    let repos = Repos::open(&config.database_path, &config.app_secret)?;
    let client = reqwest::Client::new();
    let embeddings = EmbeddingProvider::from_config(&config, client);

    let force = args.iter().any(|a| a == "--force");
    let index_all = args.iter().any(|a| a == "--all");
    let company_slug = parse_flag_value(args, "--company");
    let explicit_root = parse_flag_value(args, "--root").map(std::path::PathBuf::from);

    if let Some(slug) = company_slug {
        let Some(company) = repos.auth.find_company_by_slug(&slug)? else {
            anyhow::bail!("Company with slug '{slug}' not found.");
        };
        let kb_dir = explicit_root.unwrap_or_else(|| config.kb_root.join(&company.slug).join("kb"));
        let report =
            index_company_directory(&repos, &embeddings, &company.id, &kb_dir, force).await?;
        info!(
            slug = %company.slug,
            indexed = report.indexed,
            skipped = report.skipped,
            chunks = report.chunks,
            "Indexed company knowledge directory"
        );
    } else if index_all {
        if let Ok(entries) = std::fs::read_dir(&config.kb_root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let Some(slug) = path.file_name().and_then(|s| s.to_str()) else {
                    continue;
                };
                let kb_dir = path.join("kb");
                if !kb_dir.is_dir() {
                    continue;
                }
                let Some(company) = repos.auth.find_company_by_slug(slug)? else {
                    warn!(slug, "Skipping directory without matching company record");
                    continue;
                };
                let report =
                    index_company_directory(&repos, &embeddings, &company.id, &kb_dir, force)
                        .await?;
                info!(
                    slug = %company.slug,
                    indexed = report.indexed,
                    skipped = report.skipped,
                    chunks = report.chunks,
                    "Indexed company knowledge directory"
                );
            }
        }
    } else {
        warn!("Pass --company <slug> or --all to index company knowledge base directories.");
    }
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            error!(?err, "Failed to install Ctrl+C signal handler");
        }
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut sig) => {
                sig.recv().await;
            }
            Err(err) => {
                error!(?err, "Failed to install SIGTERM signal handler");
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}
