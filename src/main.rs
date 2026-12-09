//! Entry point: reads the configuration, checks the bot token, and serves
//! MCP over stdio or streamable HTTP.

use std::process::ExitCode;

use axum::{Json, Router, routing::get};
use discord_mcp::{Config, Discord, DiscordMcp, Error, Transport};
use rmcp::ServiceExt;
use rmcp::transport::stdio;
use rmcp::transport::streamable_http_server::{
    StreamableHttpServerConfig, StreamableHttpService, session::local::LocalSessionManager,
};
use serde_json::json;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::EnvFilter;

#[tokio::main]
async fn main() -> ExitCode {
    // stdout carries MCP traffic in stdio mode, so logs always go to stderr.
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .init();

    let config = match Config::from_env() {
        Ok(config) => config,
        Err(e) => {
            tracing::error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    match run(config).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            tracing::error!("{e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(config: Config) -> Result<(), Box<dyn std::error::Error>> {
    let discord = Discord::new(config.token.clone(), config.default_guild_id.clone())?
        .with_upload_dir(config.upload_dir.clone());
    check_token(&discord).await?;
    let server = DiscordMcp::new(discord);
    tracing::info!(tools = server.tools().len(), "Discord MCP server ready");
    match config.transport {
        Transport::Stdio => serve_stdio(server).await,
        Transport::Http => serve_http(server, &config).await,
    }
}

/// Fails early, with an actionable message, when Discord rejects the token.
async fn check_token(discord: &Discord) -> Result<(), Box<dyn std::error::Error>> {
    match discord.get("/users/@me").await {
        Ok(me) => {
            tracing::info!(
                bot = me
                    .get("username")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("?"),
                "connected to Discord"
            );
            Ok(())
        }
        Err(Error::Api { status: 401, .. }) => {
            Err("Could not connect to Discord: DISCORD_TOKEN was rejected \
             (missing, malformed, or reset/revoked). Create a fresh token in the Discord Developer \
             Portal (Bot -> Reset Token) and set it without surrounding quotes."
                .into())
        }
        Err(e) => Err(format!("Could not connect to Discord: {e}").into()),
    }
}

async fn serve_stdio(server: DiscordMcp) -> Result<(), Box<dyn std::error::Error>> {
    tracing::warn!("MCP transport: stdio. Each client session starts a separate server process.");
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

async fn serve_http(server: DiscordMcp, config: &Config) -> Result<(), Box<dyn std::error::Error>> {
    let shutdown = CancellationToken::new();
    let mut http_config =
        StreamableHttpServerConfig::default().with_cancellation_token(shutdown.child_token());
    if config.allowed_hosts.iter().any(|h| h == "*") {
        http_config = http_config.disable_allowed_hosts();
    } else if !config.allowed_hosts.is_empty() {
        let mut hosts = http_config.allowed_hosts.clone();
        hosts.extend(config.allowed_hosts.iter().cloned());
        http_config = http_config.with_allowed_hosts(hosts);
    }
    let service: StreamableHttpService<DiscordMcp, LocalSessionManager> =
        StreamableHttpService::new(
            move || Ok(server.clone()),
            LocalSessionManager::default().into(),
            http_config,
        );

    let health = || async { Json(json!({ "status": "UP" })) };
    let app = Router::new()
        .nest_service("/mcp", service)
        .route("/health", get(health))
        // Same path as the Java server's Spring Actuator, for existing health checks.
        .route("/actuator/health", get(health));

    let addr = format!("{}:{}", config.host, config.port);
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!("MCP transport: HTTP streamable endpoint available at http://{addr}/mcp");
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            let _ = tokio::signal::ctrl_c().await;
            shutdown.cancel();
        })
        .await?;
    Ok(())
}
