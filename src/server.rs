//! The MCP server: combines every tool group into one router.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::model::{Implementation, ServerCapabilities, ServerConfig, Tool};
use rmcp::{ServerHandler, tool_handler};

use crate::discord::Discord;

/// Instructions sent to clients at initialisation.
const INSTRUCTIONS: &str = "Tools for managing a Discord server through a bot: messages, \
channels, categories, threads, forums, roles, moderation, voice, scheduled events, \
permissions, invites, emojis and webhooks. IDs are Discord snowflakes passed as strings. \
When the server sets DISCORD_GUILD_ID, the guildId argument may be omitted.";

/// The Discord MCP server. Cheap to clone: the client is shared.
#[derive(Clone)]
pub struct DiscordMcp {
    pub(crate) discord: Arc<Discord>,
    tool_router: ToolRouter<Self>,
}

impl DiscordMcp {
    /// Creates the server with every tool group registered.
    pub fn new(discord: Discord) -> Self {
        let tool_router = Self::server_info_router()
            + Self::user_router()
            + Self::message_router()
            + Self::channel_router()
            + Self::category_router()
            + Self::webhook_router()
            + Self::role_router()
            + Self::moderation_router()
            + Self::voice_router()
            + Self::event_router()
            + Self::permission_router()
            + Self::invite_router()
            + Self::thread_router()
            + Self::forum_router()
            + Self::emoji_router();
        Self {
            discord: Arc::new(discord),
            tool_router,
        }
    }

    /// Definitions of every tool the server exposes.
    pub fn tools(&self) -> Vec<Tool> {
        self.tool_router.list_all()
    }
}

// `tool_handler` generates `async fn`s that only return a ready value.
#[allow(clippy::unused_async_trait_impl)]
#[tool_handler(router = self.tool_router)]
impl ServerHandler for DiscordMcp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new(
                "discord-mcp-server",
                env!("CARGO_PKG_VERSION"),
            ))
            .with_instructions(INSTRUCTIONS)
    }
}
