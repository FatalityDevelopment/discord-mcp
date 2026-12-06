//! Guild channels: create, edit, move, find, list, inspect and delete.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::fmt::Write as _;

use super::GuildArgs;
use crate::args::{given, in_range, required};
use crate::discord::{Discord, b, into_array, n, s, str_field};
use crate::error::{Error, Result, invalid, not_found};
use crate::model::{channel_type, snowflake_time};
use crate::server::DiscordMcp;

/// Longest slowmode Discord allows, in seconds (6 hours).
pub(super) const MAX_SLOWMODE: i64 = 21_600;

/// Fetches a channel and checks it belongs to `guild`.
pub(super) async fn guild_channel(discord: &Discord, guild: &str, channel: &str) -> Result<Value> {
    let value = discord
        .get(&format!("/channels/{channel}"))
        .await
        .map_err(|e| match e {
            Error::Api { status: 404, .. } => not_found("Channel not found by channelId"),
            other => other,
        })?;
    if s(&value, "guild_id") == guild {
        Ok(value)
    } else {
        Err(not_found("Channel not found by channelId in this server"))
    }
}

/// Lists every channel of a guild (threads excluded), sorted by position.
pub(super) async fn guild_channels(discord: &Discord, guild: &str) -> Result<Vec<Value>> {
    let mut channels = into_array(discord.get(&format!("/guilds/{guild}/channels")).await?);
    channels.sort_by_key(|c| (n(c, "position"), s(c, "id").parse::<u64>().unwrap_or(0)));
    Ok(channels)
}

/// One line describing a channel.
pub(super) fn channel_line(c: &Value) -> String {
    format!(
        "- {} channel: {} (ID: {})",
        channel_type::name(n(c, "type")),
        s(c, "name"),
        s(c, "id")
    )
}

/// Builder for PATCH/POST bodies with optional fields.
#[derive(Default)]
pub(super) struct Body(pub Map<String, Value>);

impl Body {
    /// Sets `key` when `value` is present.
    pub fn opt(mut self, key: &str, value: Option<impl Into<Value>>) -> Self {
        if let Some(v) = value {
            self.0.insert(key.to_owned(), v.into());
        }
        self
    }

    /// Sets `key` unconditionally.
    pub fn set(mut self, key: &str, value: impl Into<Value>) -> Self {
        self.0.insert(key.to_owned(), value.into());
        self
    }

    /// `parent_id` from a category argument: absent = unchanged, blank =
    /// remove from category, otherwise the category ID.
    pub fn parent(self, category: Option<&String>) -> Self {
        match category {
            None => self,
            Some(c) if c.trim().is_empty() => self.set("parent_id", Value::Null),
            Some(c) => self.set("parent_id", c.trim()),
        }
    }

    /// Fails when nothing would change.
    pub fn non_empty(self, what: &str) -> Result<Value> {
        if self.0.is_empty() {
            Err(invalid(format!("Provide at least one {what} to change")))
        } else {
            Ok(Value::Object(self.0))
        }
    }

    /// The JSON object.
    pub fn value(self) -> Value {
        Value::Object(self.0)
    }
}

/// Arguments for `create_text_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateTextArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel name
    name: String,
    /// Category ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Channel topic
    #[serde(default)]
    topic: Option<String>,
    /// Whether channel is NSFW
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    nsfw: Option<bool>,
    /// Slowmode in seconds (0-21600)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    slowmode: Option<i64>,
    /// Position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
}

/// Arguments for `edit_text_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditTextArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// New channel name
    #[serde(default)]
    name: Option<String>,
    /// New channel topic
    #[serde(default)]
    topic: Option<String>,
    /// Whether channel is NSFW
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    nsfw: Option<bool>,
    /// Slowmode in seconds (0-21600)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    slowmode: Option<i64>,
    /// Category ID (empty to remove from category)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments: guild, channel and audit reason.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeleteChannelArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

/// Arguments: guild and channel.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChannelArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    pub(super) guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    pub(super) channel_id: String,
}

/// Arguments for `find_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FindChannelArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Discord channel name
    channel_name: String,
}

/// Arguments for `move_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MoveChannelArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// Target category ID (empty to remove from category)
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// New position in channel list
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    position: Option<i64>,
    /// Reason for audit log
    #[serde(default)]
    reason: Option<String>,
}

#[tool_router(router = channel_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Delete a channel")]
    async fn delete_channel(&self, Parameters(a): Parameters<DeleteChannelArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.channel_id, "channelId")?;
        let channel = guild_channel(&self.discord, &guild, id).await?;
        self.discord
            .delete(&format!("/channels/{id}"), a.reason.as_deref())
            .await?;
        Ok(format!(
            "Deleted {} channel: {}",
            channel_type::name(n(&channel, "type")),
            s(&channel, "name")
        ))
    }

    #[tool(description = "Create a new text channel")]
    async fn create_text_channel(
        &self,
        Parameters(a): Parameters<CreateTextArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let name = required(&a.name, "name")?;
        let body = Body::default()
            .set("name", name)
            .set("type", channel_type::TEXT)
            .opt("parent_id", given(a.category_id.as_ref()))
            .opt("topic", given(a.topic.as_ref()))
            .opt("nsfw", a.nsfw)
            .opt(
                "rate_limit_per_user",
                in_range(a.slowmode, "slowmode", 0, MAX_SLOWMODE)?,
            )
            .opt("position", a.position)
            .value();
        let created = self
            .discord
            .post(&format!("/guilds/{guild}/channels"), &body, None)
            .await?;
        Ok(format!(
            "Created new text channel: {} (ID: {})",
            s(&created, "name"),
            s(&created, "id")
        ))
    }

    #[tool(description = "Find a channel type and ID using name and server ID")]
    async fn find_channel(&self, Parameters(a): Parameters<FindChannelArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let wanted = required(&a.channel_name, "channelName")?;
        let wanted = wanted.trim_start_matches('#');
        let channels = guild_channels(&self.discord, &guild).await?;
        let found: Vec<&Value> = channels
            .iter()
            .filter(|c| s(c, "name").eq_ignore_ascii_case(wanted))
            .collect();
        match found.as_slice() {
            [] => Err(not_found(format!("No channel found with name {wanted}"))),
            [one] => Ok(format!(
                "Retrieved {} channel: {} (ID: {})",
                channel_type::name(n(one, "type")),
                s(one, "name"),
                s(one, "id")
            )),
            many => Ok(format!(
                "Retrieved {} channels named {wanted}:\n{}",
                many.len(),
                many.iter()
                    .map(|c| channel_line(c))
                    .collect::<Vec<_>>()
                    .join("\n")
            )),
        }
    }

    #[tool(description = "List of all channels")]
    async fn list_channels(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let channels = guild_channels(&self.discord, &guild).await?;
        if channels.is_empty() {
            return Err(not_found("No channels found by guildId"));
        }
        Ok(format!(
            "Retrieved {} channels:\n{}",
            channels.len(),
            channels
                .iter()
                .map(channel_line)
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }

    #[tool(
        description = "Edit settings of a text channel (name, topic, nsfw, slowmode, category, position)"
    )]
    async fn edit_text_channel(&self, Parameters(a): Parameters<EditTextArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.channel_id, "channelId")?;
        let channel = guild_channel(&self.discord, &guild, id).await?;
        let kind = n(&channel, "type");
        if kind != channel_type::TEXT && kind != channel_type::ANNOUNCEMENT {
            return Err(invalid(format!(
                "Channel {id} is a {} channel, not a text channel",
                channel_type::name(kind)
            )));
        }
        let body = Body::default()
            .opt("name", given(a.name.as_ref()))
            .opt("topic", a.topic.as_deref())
            .opt("nsfw", a.nsfw)
            .opt(
                "rate_limit_per_user",
                in_range(a.slowmode, "slowmode", 0, MAX_SLOWMODE)?,
            )
            .parent(a.category_id.as_ref())
            .opt("position", a.position)
            .non_empty("setting")?;
        let edited = self
            .discord
            .patch(&format!("/channels/{id}"), &body, a.reason.as_deref())
            .await?;
        Ok(format!(
            "Edited text channel: {} (ID: {id})",
            s(&edited, "name")
        ))
    }

    #[tool(description = "Get detailed information about a channel")]
    async fn get_channel_info(&self, Parameters(a): Parameters<ChannelArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.channel_id, "channelId")?;
        let c = guild_channel(&self.discord, &guild, id).await?;
        let kind = n(&c, "type");
        let mut out = format!(
            "**Channel info:**\n- Name: {}\n- ID: {}\n- Type: {}\n- Position: {}\n- Category ID: {}\n- Created: {}",
            s(&c, "name"),
            s(&c, "id"),
            channel_type::name(kind),
            n(&c, "position"),
            str_field(&c, "parent_id").unwrap_or("none"),
            snowflake_time(id),
        );
        if matches!(
            kind,
            channel_type::TEXT
                | channel_type::ANNOUNCEMENT
                | channel_type::FORUM
                | channel_type::MEDIA
        ) {
            let _ = write!(
                out,
                "\n- Topic: {}\n- NSFW: {}\n- Slowmode: {}s",
                str_field(&c, "topic").unwrap_or("none"),
                b(&c, "nsfw"),
                n(&c, "rate_limit_per_user"),
            );
        }
        if matches!(kind, channel_type::VOICE | channel_type::STAGE) {
            let _ = write!(
                out,
                "\n- Bitrate: {}\n- User limit: {}\n- Region: {}",
                n(&c, "bitrate"),
                n(&c, "user_limit"),
                str_field(&c, "rtc_region").unwrap_or("automatic"),
            );
        }
        let overwrites = c
            .get("permission_overwrites")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let _ = write!(out, "\n- Permission overwrites: {overwrites}");
        Ok(out)
    }

    #[tool(description = "Move a channel to another category and/or change its position")]
    async fn move_channel(&self, Parameters(a): Parameters<MoveChannelArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let id = required(&a.channel_id, "channelId")?;
        guild_channel(&self.discord, &guild, id).await?;
        if let Some(category) = given(a.category_id.as_ref()) {
            let parent = guild_channel(&self.discord, &guild, category).await?;
            if n(&parent, "type") != channel_type::CATEGORY {
                return Err(invalid(format!("{category} is not a category")));
            }
        }
        let body = Body::default()
            .parent(a.category_id.as_ref())
            .opt("position", a.position)
            .non_empty("of categoryId or position")?;
        let moved = self
            .discord
            .patch(&format!("/channels/{id}"), &body, a.reason.as_deref())
            .await?;
        Ok(format!(
            "Moved channel {} (ID: {id}). Category: {}, position: {}",
            s(&moved, "name"),
            str_field(&moved, "parent_id").unwrap_or("none"),
            n(&moved, "position"),
        ))
    }
}

/// Re-exported so the category module can build bodies the same way.
pub(super) fn category_body(name: &str) -> Value {
    json!({ "name": name, "type": channel_type::CATEGORY })
}
