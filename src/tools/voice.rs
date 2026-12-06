//! Voice and stage channels, and members' voice state.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::channel::Body;
use crate::args::{given, in_range, required};
use crate::discord::{n, s, str_field};
use crate::error::{Result, invalid};
use crate::model::channel_type;
use crate::server::DiscordMcp;

/// Lowest bitrate Discord accepts, in bits/s.
const MIN_BITRATE: i64 = 8_000;
/// Highest bitrate any guild can use (boost level 3), in bits/s.
const MAX_BITRATE: i64 = 384_000;

/// Arguments for `create_voice_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateVoiceArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel name
    name: String,
    /// Category ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Max users (0 = unlimited, max 99)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    user_limit: Option<i64>,
    /// Audio bitrate in bits/s (e.g. 64000). Max depends on server boost level
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    bitrate: Option<i64>,
}

/// Arguments for `create_stage_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CreateStageArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// Channel name
    name: String,
    /// Category ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    category_id: Option<String>,
    /// Audio bitrate in bits/s (e.g. 64000)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    bitrate: Option<i64>,
}

/// Arguments for `edit_voice_channel`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EditVoiceArgs {
    /// Channel ID
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
    /// New channel name
    #[serde(default)]
    name: Option<String>,
    /// New bitrate in bits/s
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    bitrate: Option<i64>,
    /// New user limit (0 = unlimited)
    #[serde(default, deserialize_with = "crate::args::opt_i64")]
    user_limit: Option<i64>,
    /// Voice region (e.g. 'rotterdam', 'us-east'). Empty for automatic
    #[serde(default)]
    rtc_region: Option<String>,
}

/// Arguments for `move_member`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MoveMemberArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user to move
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// ID of the target voice channel
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
}

/// Arguments for `disconnect_member`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DisconnectArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user to disconnect
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
}

/// Arguments for `modify_voice_state`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceStateArgs {
    /// Discord server ID
    #[serde(default, deserialize_with = "crate::args::opt_string")]
    guild_id: Option<String>,
    /// ID of the user
    #[serde(deserialize_with = "crate::args::string")]
    user_id: String,
    /// Whether to server-mute the user's microphone
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    mute: Option<bool>,
    /// Whether to server-deafen the user's audio
    #[serde(default, deserialize_with = "crate::args::opt_bool")]
    deafen: Option<bool>,
}

fn bitrate(value: Option<i64>) -> Result<Option<i64>> {
    in_range(value, "bitrate", MIN_BITRATE, MAX_BITRATE)
}

impl DiscordMcp {
    async fn create_audio_channel(
        &self,
        guild_id: Option<&String>,
        kind: i64,
        name: &str,
        body: Body,
    ) -> Result<Value> {
        let guild = self.discord.guild_id(guild_id)?;
        let body = body
            .set("name", required(name, "name")?)
            .set("type", kind)
            .value();
        self.discord
            .post(&format!("/guilds/{guild}/channels"), &body, None)
            .await
    }
}

#[tool_router(router = voice_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(description = "Create a new voice channel in a guild")]
    async fn create_voice_channel(
        &self,
        Parameters(a): Parameters<CreateVoiceArgs>,
    ) -> Result<String> {
        let body = Body::default()
            .opt("parent_id", given(a.category_id.as_ref()))
            .opt("user_limit", in_range(a.user_limit, "userLimit", 0, 99)?)
            .opt("bitrate", bitrate(a.bitrate)?);
        let c = self
            .create_audio_channel(a.guild_id.as_ref(), channel_type::VOICE, &a.name, body)
            .await?;
        Ok(format!(
            "Created voice channel: {} (ID: {})",
            s(&c, "name"),
            s(&c, "id")
        ))
    }

    #[tool(description = "Create a new stage channel for audio events in a guild")]
    async fn create_stage_channel(
        &self,
        Parameters(a): Parameters<CreateStageArgs>,
    ) -> Result<String> {
        let body = Body::default()
            .opt("parent_id", given(a.category_id.as_ref()))
            .opt("bitrate", bitrate(a.bitrate)?);
        let c = self
            .create_audio_channel(a.guild_id.as_ref(), channel_type::STAGE, &a.name, body)
            .await?;
        Ok(format!(
            "Created stage channel: {} (ID: {})",
            s(&c, "name"),
            s(&c, "id")
        ))
    }

    #[tool(
        description = "Edit settings of a voice or stage channel (name, bitrate, user limit, region)"
    )]
    async fn edit_voice_channel(&self, Parameters(a): Parameters<EditVoiceArgs>) -> Result<String> {
        let id = required(&a.channel_id, "channelId")?;
        let channel = self.discord.get(&format!("/channels/{id}")).await?;
        let kind = n(&channel, "type");
        if kind != channel_type::VOICE && kind != channel_type::STAGE {
            return Err(invalid(format!(
                "Channel {id} is a {} channel, not a voice or stage channel",
                channel_type::name(kind)
            )));
        }
        let mut body = Body::default()
            .opt("name", given(a.name.as_ref()))
            .opt("bitrate", bitrate(a.bitrate)?)
            .opt("user_limit", in_range(a.user_limit, "userLimit", 0, 99)?);
        if let Some(region) = &a.rtc_region {
            body = body.set(
                "rtc_region",
                given(Some(region)).map_or(Value::Null, Value::from),
            );
        }
        let c = self
            .discord
            .patch(
                &format!("/channels/{id}"),
                &body.non_empty("setting")?,
                None,
            )
            .await?;
        Ok(format!(
            "Edited {} channel {} (ID: {id}) | Bitrate: {} | User limit: {} | Region: {}",
            channel_type::name(kind),
            s(&c, "name"),
            n(&c, "bitrate"),
            n(&c, "user_limit"),
            str_field(&c, "rtc_region").unwrap_or("automatic"),
        ))
    }

    #[tool(
        description = "Move a member to another voice channel. The member must already be connected to a voice channel."
    )]
    async fn move_member(&self, Parameters(a): Parameters<MoveMemberArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let channel = required(&a.channel_id, "channelId")?;
        self.discord
            .patch(
                &format!("/guilds/{guild}/members/{user}"),
                &json!({ "channel_id": channel }),
                None,
            )
            .await?;
        Ok(format!("Moved user {user} to voice channel {channel}"))
    }

    #[tool(description = "Disconnect a member from their current voice channel")]
    async fn disconnect_member(&self, Parameters(a): Parameters<DisconnectArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        self.discord
            .patch(
                &format!("/guilds/{guild}/members/{user}"),
                &json!({ "channel_id": Value::Null }),
                None,
            )
            .await?;
        Ok(format!("Disconnected user {user} from voice"))
    }

    #[tool(
        description = "Server mute or deafen a member across all voice channels. The member must be in a voice channel."
    )]
    async fn modify_voice_state(
        &self,
        Parameters(a): Parameters<VoiceStateArgs>,
    ) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let user = required(&a.user_id, "userId")?;
        let body = Body::default()
            .opt("mute", a.mute)
            .opt("deaf", a.deafen)
            .non_empty("of mute or deafen")?;
        let member = self
            .discord
            .patch(&format!("/guilds/{guild}/members/{user}"), &body, None)
            .await?;
        Ok(format!(
            "Updated voice state of user {user}: muted={}, deafened={}",
            member
                .get("mute")
                .and_then(Value::as_bool)
                .unwrap_or_default(),
            member
                .get("deaf")
                .and_then(Value::as_bool)
                .unwrap_or_default(),
        ))
    }
}
