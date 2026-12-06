//! Server (guild) information.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};

use super::GuildArgs;
use crate::discord::{into_array, n, s};
use crate::error::Result;
use crate::model::{channel_type, snowflake_time};
use crate::server::DiscordMcp;

#[tool_router(router = server_info_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Get detailed discord server information")]
    async fn get_server_info(&self, Parameters(args): Parameters<GuildArgs>) -> Result<String> {
        let guild_id = self.discord.guild_id(args.guild_id.as_ref())?;
        let guild = self
            .discord
            .get(&format!("/guilds/{guild_id}?with_counts=true"))
            .await?;
        let channels = into_array(
            self.discord
                .get(&format!("/guilds/{guild_id}/channels"))
                .await?,
        );
        let count = |kind| channels.iter().filter(|c| n(c, "type") == kind).count();
        let owner_id = s(&guild, "owner_id");
        let owner = self.discord.get(&format!("/users/{owner_id}")).await?;
        let tier = match n(&guild, "premium_tier") {
            0 => "NONE".to_owned(),
            t => format!("TIER_{t}"),
        };
        Ok(format!(
            "Server Name: {}\nServer ID: {}\nOwner: {} (ID: {owner_id})\nCreated On: {}\nMembers: {}\n\
             Channels:\n - Text: {}\n - Voice: {}\n - Categories: {}\nBoosts:\n - Count: {}\n - Tier: {tier}",
            s(&guild, "name"),
            s(&guild, "id"),
            s(&owner, "username"),
            snowflake_time(&guild_id),
            n(&guild, "approximate_member_count"),
            count(channel_type::TEXT),
            count(channel_type::VOICE),
            count(channel_type::CATEGORY),
            n(&guild, "premium_subscription_count"),
        ))
    }
}
