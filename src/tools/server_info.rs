//! Server (guild) information.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::GuildArgs;
use crate::discord::{b, into_array, n, s};
use crate::error::{Result, invalid};
use crate::model::{channel_type, snowflake_time};
use crate::server::DiscordMcp;

/// Arguments for `update_onboarding`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct OnboardingArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// The new onboarding as a JSON object, in the shape get_onboarding returns (prompts, default_channel_ids,
    /// enabled, mode). Fields left out keep their current value. Edit the get_onboarding output and send it back.
    onboarding: String,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// One-line summary of an onboarding object.
fn onboarding_summary(o: &Value) -> String {
    let prompts: Vec<String> = o
        .get("prompts")
        .and_then(Value::as_array)
        .map(|ps| {
            ps.iter()
                .map(|p| {
                    let options = p
                        .get("options")
                        .and_then(Value::as_array)
                        .map_or(0, Vec::len);
                    format!("{} ({options} options)", s(p, "title"))
                })
                .collect()
        })
        .unwrap_or_default();
    format!(
        "Enabled: {} | Mode: {} | Default channels: {} | Prompts: {}",
        b(o, "enabled"),
        n(o, "mode"),
        o.get("default_channel_ids")
            .and_then(Value::as_array)
            .map_or(0, Vec::len),
        if prompts.is_empty() {
            "none".to_owned()
        } else {
            prompts.join("; ")
        }
    )
}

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

    #[tool(
        description = "Get the server's onboarding (default channels and the questions new members answer) as JSON, for reading or for editing with update_onboarding"
    )]
    async fn get_onboarding(&self, Parameters(args): Parameters<GuildArgs>) -> Result<String> {
        let guild_id = self.discord.guild_id(args.guild_id.as_ref())?;
        let o = self
            .discord
            .get(&format!("/guilds/{guild_id}/onboarding"))
            .await?;
        Ok(format!(
            "{}
{}",
            onboarding_summary(&o),
            serde_json::to_string_pretty(&o).unwrap_or_default()
        ))
    }

    #[tool(
        description = "Replace the server's onboarding (prompts, default channels, enabled, mode) with a JSON object shaped like get_onboarding's output"
    )]
    async fn update_onboarding(
        &self,
        Parameters(args): Parameters<OnboardingArgs>,
    ) -> Result<String> {
        let guild_id = self.discord.guild_id(args.guild_id.as_ref())?;
        let body: Value = serde_json::from_str(&args.onboarding)
            .map_err(|e| invalid(format!("onboarding must be a JSON object: {e}")))?;
        if !body.is_object() {
            return Err(invalid("onboarding must be a JSON object"));
        }
        let o = self
            .discord
            .put(
                &format!("/guilds/{guild_id}/onboarding"),
                Some(&body),
                args.reason.as_deref(),
            )
            .await?;
        Ok(format!("Onboarding updated. {}", onboarding_summary(&o)))
    }
}
