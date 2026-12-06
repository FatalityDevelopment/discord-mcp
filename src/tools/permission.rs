//! Channel permission overwrites for roles and members.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::fmt::Write as _;

use super::channel::{ChannelArgs, guild_channel};
use crate::args::{given, required};
use crate::discord::{into_array, n, s};
use crate::error::{Result, invalid, not_found};
use crate::model::{channel_type, parse_permissions, permission_bits, permission_names};
use crate::server::DiscordMcp;

/// Overwrite target types.
const ROLE: i64 = 0;
const MEMBER: i64 = 1;

/// Arguments for the upsert tools. `targetId` is the role or user ID.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpsertRoleArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Role ID
    #[serde(deserialize_with = "crate::args::string")]
    role_id: String,
    #[serde(flatten)]
    perms: PermissionArgs,
}

/// Arguments for `upsert_member_channel_permissions`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct UpsertMemberArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// User ID
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    #[serde(flatten)]
    perms: PermissionArgs,
}

/// Allow/deny permissions, as raw bitfields or names.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PermissionArgs {
    /// Allow permissions raw bitfield
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    allow_raw: Option<String>,
    /// Deny permissions raw bitfield
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    deny_raw: Option<String>,
    /// Allow permissions as CSV of names (e.g. VIEW_CHANNEL,SEND_MESSAGES; JDA names like MESSAGE_SEND also work)
    #[serde(default)]
    allow_permissions: Option<String>,
    /// Deny permissions as CSV of names (e.g. SEND_MESSAGES,MANAGE_MESSAGES)
    #[serde(default)]
    deny_permissions: Option<String>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments for `delete_channel_permission_overwrite`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteOverwriteArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Target type: 'role' or 'member'
    target_type: String,
    /// Target role or user ID
    #[serde(deserialize_with = "crate::args::string")]
    target_id: String,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

fn overwrites(channel: &Value) -> Vec<Value> {
    channel
        .get("permission_overwrites")
        .cloned()
        .map(into_array)
        .unwrap_or_default()
}

impl DiscordMcp {
    /// Fetches a channel that can hold permission overwrites.
    async fn overwrite_channel(
        &self,
        guild_id: Option<&String>,
        channel: &str,
    ) -> Result<(String, Value)> {
        let guild = self.discord.guild_id(guild_id)?;
        let id = required(channel, "channelId")?;
        let c = guild_channel(&self.discord, &guild, id).await?;
        if channel_type::is_thread(n(&c, "type")) {
            return Err(invalid(
                "Channel type does not support permission overwrites (threads are not supported)",
            ));
        }
        Ok((guild, c))
    }

    async fn upsert_overwrite(
        &self,
        guild_id: Option<&String>,
        channel: &str,
        target: &str,
        kind: i64,
        p: &PermissionArgs,
    ) -> Result<String> {
        let (_, c) = self.overwrite_channel(guild_id, channel).await?;
        let target = required(target, if kind == ROLE { "roleId" } else { "userId" })?;
        let allow = parse_permissions(
            given(p.allow_raw.as_ref()),
            given(p.allow_permissions.as_ref()),
        )?;
        let deny = parse_permissions(
            given(p.deny_raw.as_ref()),
            given(p.deny_permissions.as_ref()),
        )?;
        if allow & deny != 0 {
            return Err(invalid(format!(
                "The same permission cannot be both allowed and denied: {}",
                permission_names(allow & deny)
            )));
        }
        self.discord
            .put(
                &format!("/channels/{}/permissions/{target}", s(&c, "id")),
                Some(
                    &json!({ "type": kind, "allow": allow.to_string(), "deny": deny.to_string() }),
                ),
                p.reason.as_deref(),
            )
            .await?;
        Ok(format!(
            "Set permission overwrite for {} {target} on channel {}:\n- Allow: {}\n- Deny: {}",
            if kind == ROLE { "role" } else { "member" },
            s(&c, "name"),
            permission_names(allow),
            permission_names(deny),
        ))
    }
}

#[tool_router(router = permission_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(
        description = "Returns all permission overwrites for a channel with role/member breakdown and allow/deny details"
    )]
    async fn list_channel_permission_overwrites(
        &self,
        Parameters(a): Parameters<ChannelArgs>,
    ) -> Result<String> {
        let (guild, c) = self
            .overwrite_channel(a.guild_id.as_ref(), &a.channel_id)
            .await?;
        let list = overwrites(&c);
        if list.is_empty() {
            return Ok(format!(
                "Channel {} has no permission overwrites",
                s(&c, "name")
            ));
        }
        let roles = into_array(self.discord.get(&format!("/guilds/{guild}/roles")).await?);
        let mut out = format!(
            "**{} permission overwrites on channel {}:**",
            list.len(),
            s(&c, "name")
        );
        for o in &list {
            let id = s(o, "id");
            let who = if n(o, "type") == ROLE {
                let name = roles
                    .iter()
                    .find(|r| s(r, "id") == id)
                    .map_or("Unknown Role", |r| s(r, "name"));
                format!("Role **{name}** (ID: {id})")
            } else {
                let name = match self.discord.get(&format!("/users/{id}")).await {
                    Ok(u) => s(&u, "username").to_owned(),
                    Err(_) => "Unknown Member".to_owned(),
                };
                format!("Member **{name}** (ID: {id})")
            };
            let _ = write!(
                out,
                "\n- {who}\n  Allow: {}\n  Deny: {}",
                permission_names(permission_bits(o, "allow")),
                permission_names(permission_bits(o, "deny")),
            );
        }
        Ok(out)
    }

    #[tool(description = "Creates or updates permission overwrite for a role on a channel")]
    async fn upsert_role_channel_permissions(
        &self,
        Parameters(a): Parameters<UpsertRoleArgs>,
    ) -> Result<String> {
        self.upsert_overwrite(
            a.guild_id.as_ref(),
            &a.channel_id,
            &a.role_id,
            ROLE,
            &a.perms,
        )
        .await
    }

    #[tool(description = "Creates or updates permission overwrite for a member on a channel")]
    async fn upsert_member_channel_permissions(
        &self,
        Parameters(a): Parameters<UpsertMemberArgs>,
    ) -> Result<String> {
        self.upsert_overwrite(
            a.guild_id.as_ref(),
            &a.channel_id,
            &a.user_id,
            MEMBER,
            &a.perms,
        )
        .await
    }

    #[tool(description = "Deletes a permission overwrite for a role or member from a channel")]
    async fn delete_channel_permission_overwrite(
        &self,
        Parameters(a): Parameters<DeleteOverwriteArgs>,
    ) -> Result<String> {
        let (_, c) = self
            .overwrite_channel(a.guild_id.as_ref(), &a.channel_id)
            .await?;
        let target = required(&a.target_id, "targetId")?;
        let kind = match a.target_type.trim().to_ascii_lowercase().as_str() {
            "role" => ROLE,
            "member" => MEMBER,
            _ => return Err(invalid("targetType must be 'role' or 'member'")),
        };
        let existing = overwrites(&c)
            .into_iter()
            .find(|o| s(o, "id") == target)
            .ok_or_else(|| {
                not_found(format!(
                    "No permission overwrite found for target ID: {target}"
                ))
            })?;
        if n(&existing, "type") != kind {
            return Err(invalid(if kind == ROLE {
                "Target ID refers to a member overwrite, not a role overwrite"
            } else {
                "Target ID refers to a role overwrite, not a member overwrite"
            }));
        }
        self.discord
            .delete(
                &format!("/channels/{}/permissions/{target}", s(&c, "id")),
                a.reason.as_deref(),
            )
            .await?;
        Ok(format!(
            "Successfully deleted permission overwrite for {} (ID: {target}) from channel {}",
            a.target_type.trim().to_ascii_lowercase(),
            s(&c, "name")
        ))
    }
}
