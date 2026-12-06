//! Invite links.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use std::fmt::Write as _;

use super::GuildArgs;
use super::channel::{Body, guild_channel};
use crate::args::{in_range, required};
use crate::discord::{b, encode, into_array, n, s, str_field};
use crate::error::Result;
use crate::model::invite_code;
use crate::server::DiscordMcp;

/// Longest invite lifetime Discord allows (7 days).
const MAX_AGE: i64 = 604_800;

fn invite_line(i: &Value) -> String {
    let inviter = i.get("inviter").map_or("unknown", |u| s(u, "username"));
    let channel = i.get("channel").unwrap_or(&Value::Null);
    let max_age = n(i, "max_age");
    let max_uses = n(i, "max_uses");
    format!(
        "- https://discord.gg/{} | Channel: #{} (ID: {}) | Inviter: {inviter} | Uses: {}/{} | Expires: {} | Temporary: {}",
        s(i, "code"),
        s(channel, "name"),
        s(channel, "id"),
        n(i, "uses"),
        if max_uses == 0 {
            "unlimited".to_owned()
        } else {
            max_uses.to_string()
        },
        if max_age == 0 {
            "never".to_owned()
        } else {
            str_field(i, "expires_at").map_or_else(|| format!("after {max_age}s"), str::to_owned)
        },
        b(i, "temporary"),
    )
}

/// Arguments for `create_invite`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateInviteArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the channel the invite directs to
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Duration in seconds before expiry (0 = never, default 86400 = 24h, max 604800)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    max_age: Option<i64>,
    /// Max number of uses (0 = unlimited, default 0, max 100)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    max_uses: Option<i64>,
    /// Whether members get temporary membership (kicked when disconnected unless role assigned)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    temporary: Option<bool>,
    /// Force creation of a new unique invite code
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    unique: Option<bool>,
}

/// Arguments for `delete_invite`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InviteCodeArgs {
    /// Invite code or full URL (e.g. 'ABCde' or 'https://discord.gg/ABCde')
    invite_code: String,
}

/// Arguments for `get_invite_details`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct InviteDetailsArgs {
    /// Invite code or full URL (e.g. 'ABCde' or 'https://discord.gg/ABCde')
    invite_code: String,
    /// Whether to include approximate member counts (default true)
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    with_counts: Option<bool>,
}

#[tool_router(router = invite_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Create a new invite link for a specific channel")]
    async fn create_invite(&self, Parameters(a): Parameters<CreateInviteArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let channel = required(&a.channel_id, "channelId")?;
        guild_channel(&self.discord, &guild, channel).await?;
        let body = Body::default()
            .set(
                "max_age",
                in_range(a.max_age, "maxAge", 0, MAX_AGE)?.unwrap_or(86_400),
            )
            .set(
                "max_uses",
                in_range(a.max_uses, "maxUses", 0, 100)?.unwrap_or(0),
            )
            .opt("temporary", a.temporary)
            .opt("unique", a.unique)
            .value();
        let invite = self
            .discord
            .post(&format!("/channels/{channel}/invites"), &body, None)
            .await?;
        Ok(format!("Created invite:\n{}", invite_line(&invite)))
    }

    #[tool(description = "List all active invites on the server with their statistics")]
    async fn list_invites(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let invites = into_array(
            self.discord
                .get(&format!("/guilds/{guild}/invites"))
                .await?,
        );
        if invites.is_empty() {
            return Ok("No active invites".to_owned());
        }
        Ok(format!(
            "**{} active invites:**\n{}",
            invites.len(),
            invites
                .iter()
                .map(invite_line)
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }

    #[tool(description = "Delete (revoke) an invite so the link stops working")]
    async fn delete_invite(&self, Parameters(a): Parameters<InviteCodeArgs>) -> Result<String> {
        let code = invite_code(&a.invite_code)?;
        self.discord
            .delete(&format!("/invites/{}", encode(&code)), None)
            .await?;
        Ok(format!("Deleted invite {code}"))
    }

    #[tool(description = "Get details about a specific invite (works for any public invite)")]
    async fn get_invite_details(
        &self,
        Parameters(a): Parameters<InviteDetailsArgs>,
    ) -> Result<String> {
        let code = invite_code(&a.invite_code)?;
        let with_counts = a.with_counts.unwrap_or(true);
        let i = self
            .discord
            .get(&format!(
                "/invites/{}?with_counts={with_counts}&with_expiration=true",
                encode(&code)
            ))
            .await?;
        let guild = i.get("guild").unwrap_or(&Value::Null);
        let channel = i.get("channel").unwrap_or(&Value::Null);
        let mut out = format!(
            "**Invite {code}:**\n- Server: {} (ID: {})\n- Channel: #{} (ID: {})\n- Inviter: {}\n- Expires: {}",
            s(guild, "name"),
            s(guild, "id"),
            s(channel, "name"),
            s(channel, "id"),
            i.get("inviter").map_or("unknown", |u| s(u, "username")),
            str_field(&i, "expires_at").unwrap_or("never"),
        );
        if with_counts {
            let _ = write!(
                out,
                "\n- Members: ~{} ({} online)",
                n(&i, "approximate_member_count"),
                n(&i, "approximate_presence_count")
            );
        }
        Ok(out)
    }
}
