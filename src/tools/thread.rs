//! Threads in text, announcement, forum and media channels.

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::GuildArgs;
use crate::args::required;
use crate::discord::{Discord, b, into_array, n, s, str_field};
use crate::error::{Result, invalid};
use crate::model::{channel_type, snowflake_time};
use crate::server::DiscordMcp;

/// One line describing a thread.
pub(super) fn thread_line(t: &Value) -> String {
    let meta = t.get("thread_metadata").unwrap_or(&Value::Null);
    format!(
        "- **{}** (ID: {}) | Parent: {} | Archived: {} | Locked: {} | Messages: {} | Members: {}",
        s(t, "name"),
        s(t, "id"),
        s(t, "parent_id"),
        b(meta, "archived"),
        b(meta, "locked"),
        n(t, "message_count"),
        n(t, "member_count"),
    )
}

/// Active threads of a guild.
pub(super) async fn active_threads(discord: &Discord, guild: &str) -> Result<Vec<Value>> {
    let active = discord
        .get(&format!("/guilds/{guild}/threads/active"))
        .await?;
    Ok(active
        .get("threads")
        .cloned()
        .map(into_array)
        .unwrap_or_default())
}

/// Arguments for `list_threads`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ListThreadsArgs {
    /// ID of the parent channel that contains the threads
    #[serde(deserialize_with = "crate::args::string")]
    channel_id: String,
}

/// Arguments for `get_thread_info`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ThreadInfoArgs {
    /// Thread ID
    #[serde(deserialize_with = "crate::args::string")]
    thread_id: String,
}

#[tool_router(router = thread_router, vis = "pub(crate)")]
impl DiscordMcp {
    #[tool(
        description = "List the threads of one channel (text, news, forum or media): active threads plus up to 100 recent archived public threads. A returned thread ID can be used as channelId in read_messages and send_message"
    )]
    async fn list_threads(&self, Parameters(a): Parameters<ListThreadsArgs>) -> Result<String> {
        let id = required(&a.channel_id, "channelId")?;
        let parent = self.discord.get(&format!("/channels/{id}")).await?;
        let kind = n(&parent, "type");
        if !matches!(
            kind,
            channel_type::TEXT
                | channel_type::ANNOUNCEMENT
                | channel_type::FORUM
                | channel_type::MEDIA
        ) {
            return Err(invalid(format!(
                "Channel {id} is a {} channel and cannot contain threads",
                channel_type::name(kind)
            )));
        }
        let mut threads: Vec<Value> = active_threads(&self.discord, s(&parent, "guild_id"))
            .await?
            .into_iter()
            .filter(|t| s(t, "parent_id") == id)
            .collect();
        let active = threads.len();
        let archived = self
            .discord
            .get(&format!("/channels/{id}/threads/archived/public?limit=100"))
            .await?;
        threads.extend(
            archived
                .get("threads")
                .cloned()
                .map(into_array)
                .unwrap_or_default(),
        );
        if threads.is_empty() {
            return Ok(format!("Channel {} has no threads", s(&parent, "name")));
        }
        Ok(format!(
            "**{} threads in {} ({active} active, {} archived):**\n{}",
            threads.len(),
            s(&parent, "name"),
            threads.len() - active,
            threads
                .iter()
                .map(thread_line)
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }

    #[tool(
        description = "Get detailed information about a thread: parent channel, owner, archived/locked state, creation time, message and member counts"
    )]
    async fn get_thread_info(&self, Parameters(a): Parameters<ThreadInfoArgs>) -> Result<String> {
        let id = required(&a.thread_id, "threadId")?;
        let t = self.discord.get(&format!("/channels/{id}")).await?;
        if !channel_type::is_thread(n(&t, "type")) {
            return Err(invalid(format!("Channel {id} is not a thread")));
        }
        let meta = t.get("thread_metadata").unwrap_or(&Value::Null);
        let tags: Vec<&str> = t
            .get("applied_tags")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        Ok(format!(
            "**Thread info:**\n- Name: {}\n- ID: {id}\n- Type: {}\n- Parent channel ID: {}\n- Owner ID: {}\n- Created: {}\n\
             - Archived: {}\n- Locked: {}\n- Auto-archive after: {} minutes\n- Messages: {}\n- Members: {}\n- Applied tag IDs: {}",
            s(&t, "name"),
            channel_type::name(n(&t, "type")),
            s(&t, "parent_id"),
            s(&t, "owner_id"),
            str_field(meta, "create_timestamp").map_or_else(|| snowflake_time(id), str::to_owned),
            b(meta, "archived"),
            b(meta, "locked"),
            n(meta, "auto_archive_duration"),
            n(&t, "message_count"),
            n(&t, "member_count"),
            if tags.is_empty() {
                "none".to_owned()
            } else {
                tags.join(", ")
            },
        ))
    }

    #[tool(description = "List all active threads in the server")]
    async fn list_active_threads(&self, Parameters(a): Parameters<GuildArgs>) -> Result<String> {
        let guild = self.discord.guild_id(a.guild_id.as_ref())?;
        let threads = active_threads(&self.discord, &guild).await?;
        if threads.is_empty() {
            return Ok("No active threads".to_owned());
        }
        Ok(format!(
            "**{} active threads:**\n{}",
            threads.len(),
            threads
                .iter()
                .map(thread_line)
                .collect::<Vec<_>>()
                .join("\n")
        ))
    }
}
