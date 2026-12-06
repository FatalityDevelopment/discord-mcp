//! Moderation: kick, ban, timeout and nicknames.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use time::{Duration, OffsetDateTime};

use crate::args::{given, in_range, required};
use crate::discord::{s, str_field};
use crate::error::{Result, invalid};
use crate::model::format_timestamp;
use crate::server::DiscordMcp;

/// Longest window of messages a ban can delete (7 days).
const MAX_BAN_DELETE_SECONDS: i64 = 604_800;
/// Longest timeout Discord allows (28 days).
const MAX_TIMEOUT_SECONDS: i64 = 2_419_200;

/// Arguments: guild, user and audit reason.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MemberActionArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Reason (visible in audit log)
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `ban_member`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BanArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user to ban
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Duration in seconds for which to delete the user's messages (max 604800 = 7 days). 0 = no deletion.
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    delete_message_seconds: Option<i64>,
    /// Reason for the ban (visible in audit log)
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `timeout_member`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TimeoutArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the member to timeout
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Duration of the timeout in seconds (max 2419200 = 28 days)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    duration_seconds: Option<i64>,
    /// Reason for the timeout (visible in audit log)
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `set_nickname`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NicknameArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// New nickname. Empty or null to reset to original username.
    #[serde(default)]
    nick: Option<String>,
    /// Reason for the nickname change (visible in audit log)
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `get_bans`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BansArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Maximum number of results to return (default 50)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    limit: Option<i64>,
}

#[tool_router(router = moderation_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Kicks a member from the server. The user can rejoin with a new invite.")]
    async fn kick_member(&self, Parameters(a): Parameters<MemberActionArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        self.discord
            .delete(
                &format!("/guilds/{guild}/members/{user}"),
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!("Kicked user {user} from the server"))
    }

    #[tool(
        description = "Bans a user from the server, preventing them from rejoining. Optionally deletes their recent messages."
    )]
    async fn ban_member(&self, Parameters(a): Parameters<BanArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let seconds = in_range(
            a.delete_message_seconds,
            "deleteMessageSeconds",
            0,
            MAX_BAN_DELETE_SECONDS,
        )?
        .unwrap_or(0);
        self.discord
            .put(
                &format!("/guilds/{guild}/bans/{user}"),
                Some(&json!({ "delete_message_seconds": seconds })),
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!(
            "Banned user {user} (deleted messages from the last {seconds} seconds)"
        ))
    }

    #[tool(description = "Removes a ban from a user, allowing them to rejoin the server.")]
    async fn unban_member(&self, Parameters(a): Parameters<MemberActionArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        self.discord
            .delete(&format!("/guilds/{guild}/bans/{user}"), a.reason.as_deref())
            .await?;
        Ok(format!("Unbanned user {user}"))
    }

    #[tool(
        description = "Disables communication for a member for a specified duration (Timeout/Mute). Max 28 days."
    )]
    async fn timeout_member(&self, Parameters(a): Parameters<TimeoutArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let seconds = in_range(
            a.duration_seconds,
            "durationSeconds",
            1,
            MAX_TIMEOUT_SECONDS,
        )?
        .ok_or_else(|| invalid("durationSeconds is required"))?;
        let until = format_timestamp(OffsetDateTime::now_utc() + Duration::seconds(seconds));
        self.discord
            .patch(
                &format!("/guilds/{guild}/members/{user}"),
                &json!({ "communication_disabled_until": until }),
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!("Timed out user {user} until {until}"))
    }

    #[tool(description = "Removes a timeout (unmute) from a member before it expires.")]
    async fn remove_timeout(&self, Parameters(a): Parameters<MemberActionArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        self.discord
            .patch(
                &format!("/guilds/{guild}/members/{user}"),
                &json!({ "communication_disabled_until": Value::Null }),
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!("Removed timeout from user {user}"))
    }

    #[tool(
        description = "Changes a member's nickname on the server. Pass empty or null nick to reset to original username."
    )]
    async fn set_nickname(&self, Parameters(a): Parameters<NicknameArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let nick = given(a.nick.as_ref());
        if nick.is_some_and(|n| n.chars().count() > 32) {
            return Err(invalid("nick must be at most 32 characters"));
        }
        self.discord
            .patch(
                &format!("/guilds/{guild}/members/{user}"),
                &json!({ "nick": nick }),
                a.reason.as_deref(),
            )
            .await?;
        Ok(match nick {
            Some(n) => format!("Set nickname of user {user} to {n}"),
            None => format!("Reset nickname of user {user}"),
        })
    }

    #[tool(description = "Returns a list of banned users on the server with ban reasons.")]
    async fn get_bans(&self, Parameters(a): Parameters<BansArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let limit =
            usize::try_from(in_range(a.limit, "limit", 1, 10_000)?.unwrap_or(50)).unwrap_or(50);
        let bans = self
            .discord
            .get_all_after(&format!("/guilds/{guild}/bans"), limit.min(1000), limit)
            .await?;
        if bans.is_empty() {
            return Ok("No banned users".to_owned());
        }
        let lines: Vec<String> = bans
            .iter()
            .map(|ban| {
                let u = ban.get("user").unwrap_or(&Value::Null);
                format!(
                    "- {} (ID: {}) | Reason: {}",
                    s(u, "username"),
                    s(u, "id"),
                    str_field(ban, "reason").unwrap_or("none")
                )
            })
            .collect();
        Ok(format!(
            "**{} banned users:**\n{}",
            bans.len(),
            lines.join("\n")
        ))
    }
}
